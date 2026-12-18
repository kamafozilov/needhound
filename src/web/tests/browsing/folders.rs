use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use tokio::process::Command;

use super::*;

const API: &str = "/api/folder";

fn service(data: &Path, picker: impl Fn() -> Command + Send + Sync + 'static) -> Result<Router> {
    router(
        HOST,
        Library::open(data)?,
        |_| panic!("unexpected repository"),
        sources::fixture("complete".into(), |_| panic!("unexpected request")),
        Box::new(picker),
    )
}

fn choose(root: &Path) -> Command {
    let mut picker = Command::new("/usr/bin/printf");
    picker.arg("%s/\n").arg(root);
    picker
}

fn select(app: &Router, session: &str) -> Value {
    let body = send(app, write(API, "PUT", session), "{}", StatusCode::OK);
    serde_json::from_str(&body).unwrap()
}

fn approve(app: &Router, session: &str, offer: &Value, expected: StatusCode) -> String {
    let body = json!({"nonce": offer["nonce"], "files": ["README.md", "package.json"]});
    send(
        app,
        write(API, "POST", session),
        &body.to_string(),
        expected,
    )
}

fn project(root: &Path) -> Result<()> {
    fs::create_dir(root)?;
    fs::write(root.join("README.md"), "Usage private-marker")?;
    fs::write(
        root.join("package.json"),
        r#"{"scripts":{"test":"touch ran"}}"#,
    )?;
    fs::write(root.join(".gitignore"), "*.json\n")?;
    fs::write(root.join(".env"), "private")?;
    Ok(())
}

#[test]
fn only_a_same_origin_action_can_open_the_dialog() -> Result<()> {
    let dir = tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let app = service(dir.path(), move || {
        count.fetch_add(1, Ordering::SeqCst);
        let mut picker = Command::new("/usr/bin/printf");
        picker.arg("\n");
        picker
    })?;
    let session = token(&app);
    send(&app, get("/folder"), "", StatusCode::OK);
    send(
        &app,
        get(API).header(SESSION, &session),
        "",
        StatusCode::METHOD_NOT_ALLOWED,
    );
    for method in ["PUT", "POST", "DELETE"] {
        for request in [
            write(API, method, "bad"),
            write(API, method, &session).header("host", "localhost"),
            write(API, method, &session).header("origin", "http://127.0.0.1:1"),
            write(API, method, &session).header("sec-fetch-site", "cross-site"),
            Request::builder()
                .method(method)
                .uri(API)
                .header("host", HOST)
                .header(SESSION, &session),
        ] {
            send(&app, request, "{}", StatusCode::FORBIDDEN);
        }
        send(
            &app,
            write(API, method, &session),
            r#"{"root":"/private"}"#,
            StatusCode::UNPROCESSABLE_ENTITY,
        );
    }
    send(
        &app,
        write(API, "PUT", &session),
        &" ".repeat(1025),
        StatusCode::PAYLOAD_TOO_LARGE,
    );
    send(
        &app,
        get("/api/folder/README.md").header(SESSION, &session),
        "",
        StatusCode::NOT_FOUND,
    );
    let sample = super::super::router(HOST, Library::open(dir.path())?)?;
    send(
        &sample,
        write(API, "PUT", &token(&sample)),
        "{}",
        StatusCode::NOT_FOUND,
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(select(&app, &session).is_null());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn cancellation_and_invalid_names_read_nothing_and_save_no_link() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("project");
    let data = dir.path().join("library");
    project(&root)?;
    #[cfg(target_os = "linux")]
    let watch = {
        use rustix::fs::inotify;
        let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
        inotify::add_watch(&watch, &root, inotify::WatchFlags::ACCESS)?;
        watch
    };
    let app = service(&data, move || choose(&root))?;
    let session = token(&app);
    let offer = select(&app, &session);
    assert!(!offer.to_string().contains("private-marker"));
    assert!(offer.get("identity").is_none());
    let cancel = json!({"nonce": offer["nonce"]});
    send(
        &app,
        write(API, "DELETE", &session),
        &cancel.to_string(),
        StatusCode::NO_CONTENT,
    );
    approve(&app, &session, &offer, StatusCode::CONFLICT);
    for names in [
        vec![],
        vec!["README.md", "README.md"],
        vec!["../README.md"],
        vec![".env"],
        vec![".gitignore"],
    ] {
        let offer = select(&app, &session);
        let body = json!({"nonce":offer["nonce"], "files":names});
        send(
            &app,
            write(API, "POST", &session),
            &body.to_string(),
            StatusCode::CONFLICT,
        );
    }
    let db = Library::open(&data)?;
    assert_eq!(db.personal()?["projects"], json!([]));
    #[cfg(target_os = "linux")]
    {
        let mut buf = [std::mem::MaybeUninit::uninit(); 1024];
        let mut events = rustix::fs::inotify::Reader::new(&watch, &mut buf);
        assert!(matches!(events.next(), Err(rustix::io::Errno::WOULDBLOCK)));
    }
    Ok(())
}

#[test]
fn a_prompt_binds_one_review_to_a_root_and_a_launch() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("project");
    let data = dir.path().join("library");
    project(&root)?;
    let launch = || {
        let path = root.clone();
        service(&data, move || choose(&path))
    };
    let app = launch()?;
    let session = token(&app);
    let first = select(&app, &session);
    let second = select(&app, &session);
    approve(&app, &session, &first, StatusCode::CONFLICT);
    let result = approve(&app, &session, &second, StatusCode::OK);
    assert!(result.contains("Mentions: Usage") && result.contains("package.json: ignored"));
    assert!(!result.contains("private-marker") && !result.contains("touch ran"));
    approve(&app, &session, &second, StatusCode::CONFLICT);
    let stale = select(&app, &session);
    let identity = crate::local::Review::prepare(&root)?.identity;
    Library::open(&data)?.link_folder(&identity, &root, &["README.md"])?;
    approve(&app, &session, &stale, StatusCode::CONFLICT);
    let moved = select(&app, &session);
    fs::rename(&root, dir.path().join("moved"))?;
    project(&root)?;
    approve(&app, &session, &moved, StatusCode::CONFLICT);
    let pending = select(&app, &session);
    drop(app);
    let restarted = launch()?;
    approve(
        &restarted,
        &token(&restarted),
        &pending,
        StatusCode::CONFLICT,
    );
    assert_eq!(
        Library::open(&data)?.personal()?["projects"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    Ok(())
}

#[test]
fn the_library_and_its_ancestors_are_not_projects() -> Result<()> {
    let dir = tempdir()?;
    let data = dir.path().join("library");
    for path in [data.clone(), dir.path().to_owned()] {
        let app = service(&data, move || choose(&path))?;
        send(
            &app,
            write(API, "PUT", &token(&app)),
            "{}",
            StatusCode::UNPROCESSABLE_ENTITY,
        );
    }
    Ok(())
}
