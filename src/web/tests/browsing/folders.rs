use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use tokio::process::Command;

use super::*;

const API: &str = "/api/folder";

fn service(data: &Path, picker: impl Fn() -> Command + Send + Sync + 'static) -> Result<Fixture> {
    Fixture::with(Library::open(data)?, "complete", Box::new(picker), |_| {
        panic!("unexpected request")
    })
}

fn choose(root: &Path) -> Command {
    let mut picker = Command::new("/usr/bin/printf");
    picker.arg("%s/\n").arg(root);
    picker
}

fn dialog(app: &Fixture) -> Value {
    app.call("PUT", API, json!({}), StatusCode::OK)
}

fn approval(offer: &Value) -> Value {
    json!({"nonce":offer["nonce"], "files":["README.md", "package.json"]})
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
    app.call("GET", API, Value::Null, StatusCode::METHOD_NOT_ALLOWED);
    for method in ["PUT", "POST", "DELETE"] {
        for request in [
            app.request(method, API).header(SESSION, "bad"),
            app.request(method, API).header("host", "localhost"),
            app.request(method, API)
                .header("origin", "http://127.0.0.1:1"),
            app.request(method, API)
                .header("sec-fetch-site", "cross-site"),
            Request::builder()
                .method(method)
                .uri(API)
                .header("host", HOST)
                .header(SESSION, &app.session),
        ] {
            send(&app.app, request, "{}", StatusCode::FORBIDDEN);
        }
        app.refuse(method, API, json!({"root":"/private"}), "invalid");
    }
    for (method, limit) in [("PUT", 8192), ("POST", 1024)] {
        send(
            &app.app,
            app.request(method, API),
            &" ".repeat(limit + 1),
            StatusCode::PAYLOAD_TOO_LARGE,
        );
    }
    app.refuse("GET", "/api/folder/README.md", Value::Null, "not_found");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(dialog(&app).is_null());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn a_dialog_that_cannot_open_or_is_already_open_says_so() -> Result<()> {
    use std::sync::mpsc;
    let dir = tempdir()?;
    let missing = service(dir.path(), || Command::new("/missing/dialog"))?;
    missing.refuse("PUT", API, json!({}), "no_dialog");
    let (at, opened) = mpsc::channel();
    let app = service(dir.path(), move || {
        at.send(()).unwrap();
        let mut picker = Command::new("/bin/sh");
        picker.args(["-c", "sleep 1; echo"]);
        picker
    })?;
    std::thread::scope(|scope| {
        scope.spawn(|| assert!(dialog(&app).is_null()));
        opened.recv().unwrap();
        app.refuse("PUT", API, json!({}), "dialog_open");
        app.refuse("PUT", API, json!({"path":"/tmp"}), "dialog_open");
    });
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
    let offer = dialog(&app);
    assert!(!offer.to_string().contains("private-marker"));
    assert!(offer.get("identity").is_none());
    assert_eq!(
        offer["sources"][0],
        json!({"name":"README.md","size":20,"unavailable":false})
    );
    assert_eq!(
        (&offer["project_id"], &offer["files"]),
        (&Value::Null, &json!([]))
    );
    let cancel = json!({"nonce": offer["nonce"]});
    app.call("DELETE", API, cancel, StatusCode::NO_CONTENT);
    app.refuse("POST", API, approval(&offer), "used");
    for names in [
        vec![],
        vec!["README.md", "README.md"],
        vec!["../README.md"],
        vec![".env"],
        vec![".gitignore"],
        vec!["Cargo.toml"],
    ] {
        let offer = dialog(&app);
        let body = json!({"nonce":offer["nonce"], "files":names});
        app.refuse("POST", API, body, "stale");
    }
    assert_eq!(app.get("/api/projects"), json!([]));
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
    let root = dir.path().canonicalize()?.join("project");
    let data = dir.path().join("library");
    project(&root)?;
    let launch = || {
        let path = root.clone();
        service(&data, move || choose(&path))
    };
    let app = launch()?;
    let first = dialog(&app);
    let second = app.choose(&root);
    app.refuse("POST", API, approval(&first), "stale");
    let result = app.call("POST", API, approval(&second), StatusCode::OK);
    let text = result.to_string();
    assert!(text.contains("Mentions: Usage") && text.contains("package.json: ignored"));
    assert!(!result["snapshot"].to_string().contains("private-marker"));
    assert!(!text.contains("touch ran"));
    assert_eq!(
        result["items"],
        json!([{"id":"README.md#1", "file":"README.md", "heading":"Start of the file",
            "text":"Usage private-marker", "state":"new"}])
    );
    for file in fs::read_dir(&data)? {
        let file = file?;
        if file.file_name() == "agent.sock" {
            continue;
        }
        let bytes = fs::read(file.path())?;
        assert!(!bytes.windows(14).any(|part| part == b"private-marker"));
    }
    assert_eq!(result["expires"], fixture::START + 1800);
    app.refuse("POST", API, approval(&second), "used");
    let stale = dialog(&app);
    assert_eq!(stale["project_id"], result["project_id"]);
    assert_eq!(stale["files"], json!(["README.md"]));
    let identity = crate::local::Review::prepare(&root)?.identity;
    Library::open(&data)?.link_folder(&identity, &root, &["README.md"])?;
    app.refuse("POST", API, approval(&stale), "stale");
    let moved = dialog(&app);
    fs::rename(&root, dir.path().join("moved"))?;
    project(&root)?;
    app.refuse("POST", API, approval(&moved), "stale");
    let pending = dialog(&app);
    drop(app);
    let restarted = launch()?;
    restarted.refuse("POST", API, approval(&pending), "stale");
    assert_eq!(restarted.get("/api/projects").as_array().unwrap().len(), 1);
    Ok(())
}

#[test]
fn only_a_read_with_usable_text_creates_a_project() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("project");
    fs::create_dir(&root)?;
    let readme = root.join("README.md");
    let app = service(&dir.path().join("library"), || panic!("unexpected dialog"))?;
    let read = |offer: &Value| json!({"nonce":offer["nonce"], "files":["README.md"]});
    fs::write(&readme, "")?;
    let empty = app.call("POST", API, read(&app.choose(&root)), StatusCode::OK);
    assert_eq!(
        (&empty["project_id"], &empty["read"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(empty["snapshot"]["used"], json!([]));
    assert_eq!(app.get("/api/projects"), json!([]));
    fs::write(&readme, "## Usage")?;
    let offer = app.choose(&root);
    fs::write(&readme, "## Usage changed")?;
    app.refuse("POST", API, read(&offer), "stale");
    assert_eq!(app.get("/api/projects"), json!([]));
    let id = app.folder(&root, &["README.md"]);
    let project = &app.get("/api/projects")[0];
    assert_eq!(
        (&project["id"], &project["state"]),
        (&json!(id), &json!("linked"))
    );
    assert_eq!(project["eligible"], true);
    Ok(())
}

#[test]
fn ignore_rules_cover_both_letter_cases_before_reading() -> Result<()> {
    for (rule, name, ignored) in [
        ("[!a-z]*.md", "README.md", true),
        ("[!r]EADME.md", "README.md", true),
        ("[!A-Z]*.json", "package.json", true),
        ("readme.md", "README.md", true),
        ("*.json", "README.md", false),
    ] {
        let dir = tempdir()?;
        let root = dir.path().join("project");
        fs::create_dir(&root)?;
        fs::write(root.join(".gitignore"), rule)?;
        fs::write(root.join(name), r#"{"name":"private"}"#)?;
        #[cfg(target_os = "linux")]
        let watch = {
            use rustix::fs::inotify;
            let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
            inotify::add_watch(&watch, root.join(name), inotify::WatchFlags::ACCESS)?;
            watch
        };
        let app = service(&dir.path().join("library"), || panic!("unexpected dialog"))?;
        let body = json!({"nonce":app.choose(&root)["nonce"], "files":[name]});
        let result = app.call("POST", API, body, StatusCode::OK);
        #[cfg(target_os = "linux")]
        {
            let mut buf = [std::mem::MaybeUninit::uninit(); 512];
            let mut events = rustix::fs::inotify::Reader::new(&watch, &mut buf);
            assert_eq!(events.next().is_err(), ignored, "{rule}");
        }
        let snapshot = &result["snapshot"];
        if ignored {
            assert_eq!(snapshot["skipped"], json!([format!("{name}: ignored")]));
            assert_eq!(
                (&snapshot["used"], &result["items"]),
                (&json!([]), &json!([]))
            );
            assert_eq!(app.get("/api/projects"), json!([]));
        } else {
            assert_eq!(snapshot["used"], json!([name]));
            assert_eq!(snapshot["facts"], json!(["README.md: word count 1."]));
            assert!(result["project_id"].is_string());
        }
    }
    Ok(())
}

#[test]
fn a_typed_path_and_the_dialog_give_the_same_reason() -> Result<()> {
    let dir = tempdir()?;
    let home = dir.path().canonicalize()?;
    let data = home.join("library");
    let path = |name: &str| home.join(name).to_str().unwrap().to_owned();
    for name in ["plain", "repo/inner", "rules", "app/node_modules/one"] {
        fs::create_dir_all(home.join(name))?;
    }
    fs::write(home.join("repo/.gitignore"), "")?;
    fs::write(home.join("file"), "")?;
    std::os::unix::fs::symlink(home.join("plain"), home.join("link"))?;
    std::os::unix::fs::symlink(home.join("file"), home.join("rules/.gitignore"))?;
    let app = service(&data, || panic!("unexpected dialog"))?;
    for (path, code) in [
        ("plain".to_owned(), "folder_not_absolute"),
        (path("missing"), "folder_not_found"),
        (path("file"), "folder_not_found"),
        (path("link"), "folder_linked"),
        (path("repo/inner"), "folder_nested"),
        (path("repo/missing"), "folder_not_found"),
        (path("app/node_modules/one"), "folder_excluded"),
        (path("library"), "folder_library"),
        (path(""), "folder_library"),
        (path("rules"), "folder_rules"),
        (path("plain/../plain"), "folder_unsupported"),
        (path("plain\u{202e}"), "folder_unsupported"),
    ] {
        let error = app.refuse("PUT", API, json!({"path":path}), code);
        assert_eq!(error["field"], "path");
        if path.starts_with('/') {
            let chosen = path.clone();
            let app = service(&data, move || {
                let mut picker = Command::new("/usr/bin/printf");
                picker.arg("%s\n").arg(&chosen);
                picker
            })?;
            app.refuse("PUT", API, json!({}), code);
        }
    }
    let changing = home.join("plain/README.md");
    let file = fs::File::create(&changing)?;
    file.set_modified(std::time::SystemTime::now())?;
    app.choose(&home.join("plain"));
    Ok(())
}
