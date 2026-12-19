use super::*;
use crate::{
    github::tests::{COMMIT, fixture, logged},
    summary::Context,
    web::browsing::router,
};
use needhound::Outcome;
use serde_json::json;

mod folders;

const REPO: &str = "/api/public/github";
const FILES: &str = "/api/public/github/files";
const TOPIC: &str = "/api/public/discover";
const CHOICE: &str = r#"{"repository":"example/tide"}"#;
const SEARCH: &str = r#"{"topic":"webhook retries","retry":false}"#;

fn write(path: &str, method: &str, session: &str) -> request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .header(SESSION, session)
}

fn browser(db: Library, log: impl Fn(&str) + Clone + Send + Sync + 'static) -> Result<Router> {
    let search = sources::fixture("complete".into(), log.clone());
    router(
        HOST,
        db,
        move |name| logged(name, log.clone()),
        search,
        Box::new(|| panic!("unexpected folder dialog")),
    )
}

#[test]
fn public_pages_share_the_gate_not_other_launch_permissions() -> Result<()> {
    let dir = tempdir()?;
    let mut db = Library::open(dir.path())?;
    db.seed_sample()?;
    let local = db.link_folder("private", &dir.path().join("local-marker"), &["README.md"])?;
    db.record_result(
        &local,
        &[1; 32],
        Outcome::InsufficientEvidence {
            reason: "private".into(),
        },
        || Ok(()),
    )?;
    let app = browser(db, |_| panic!("unexpected request"))?;
    let session = token(&app);
    for page in ["/github", "/discover"] {
        let html = send(&app, get(page), "", StatusCode::OK);
        assert!(html.contains(&session) && !html.contains("local-marker"));
        send(
            &app,
            get(page).header("sec-fetch-site", "cross-site"),
            "",
            StatusCode::FORBIDDEN,
        );
    }
    for (path, body) in [(REPO, CHOICE), (TOPIC, SEARCH)] {
        assert_eq!(
            send(
                &app,
                get(path).header(SESSION, &session),
                "",
                StatusCode::OK
            ),
            "[]"
        );
        send(&app, write(path, "PUT", "bad"), body, StatusCode::FORBIDDEN);
        send(
            &app,
            write(path, "PUT", &session).header("host", "localhost"),
            body,
            StatusCode::FORBIDDEN,
        );
        send(
            &app,
            write(path, "PUT", &session).header("origin", "http://127.0.0.1:1"),
            body,
            StatusCode::FORBIDDEN,
        );
        send(
            &app,
            write(path, "PUT", &session),
            &" ".repeat(1025),
            StatusCode::PAYLOAD_TOO_LARGE,
        );
        let sample = super::router(HOST, Library::open(dir.path())?)?;
        send(
            &sample,
            get(path).header(SESSION, token(&sample)),
            "",
            StatusCode::NOT_FOUND,
        );
    }
    for path in [
        "/api/public/discover/agent/share",
        "/api/public/discover/schedule/list",
        "/api/share",
        "/api/project",
        "/api/library/agent/share",
        &format!("{REPO}/{local}/results"),
    ] {
        send(
            &app,
            get(path).header(SESSION, &session),
            "",
            StatusCode::NOT_FOUND,
        );
    }
    for value in [
        "/private/project",
        "https://user@github.com/x/y",
        "https://github.com/x/y?token=secret",
        "https://elsewhere.invalid/x/y",
    ] {
        send(
            &app,
            write(REPO, "PUT", &session),
            &json!({"repository":value}).to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
        );
    }
    send(
        &app,
        write(TOPIC, "PUT", &session),
        &SEARCH.replace("webhook retries", "secret repo:x/y"),
        StatusCode::UNPROCESSABLE_ENTITY,
    );
    Ok(())
}

#[test]
fn tabs_cannot_exchange_or_repeat_repository_approvals() -> Result<()> {
    let dir = tempdir()?;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let app = browser(Library::open(dir.path())?, move |path| {
        log.lock().unwrap().push(path.to_string())
    })?;
    let session = token(&app);
    let select = || send(&app, write(REPO, "PUT", &session), CHOICE, StatusCode::OK);
    let check = |body: &str, status| send(&app, write(REPO, "POST", &session), body, status);
    let read = |body: &str, status| send(&app, write(FILES, "POST", &session), body, status);
    let old = select();
    let current = select();
    assert_ne!(old, current);
    check(&old, StatusCode::CONFLICT);
    check(
        &current.replace("example/tide", "example/wave"),
        StatusCode::CONFLICT,
    );
    check(&current, StatusCode::CONFLICT);
    let cancel = select();
    send(
        &app,
        write(REPO, "DELETE", &session),
        &cancel,
        StatusCode::NO_CONTENT,
    );
    check(&cancel, StatusCode::CONFLICT);
    assert!(calls.lock().unwrap().is_empty());
    let files = || {
        let choice = select();
        let plan: Value = serde_json::from_str(&check(&choice, StatusCode::OK)).unwrap();
        check(&choice, StatusCode::CONFLICT);
        assert_eq!(plan["github"]["commit"], COMMIT);
        json!({"nonce":plan["nonce"],"repository":plan["github"]["repository"],"commit":COMMIT,"files":["README.md"]}).to_string()
    };
    let old = files();
    let wrong = files();
    read(&old, StatusCode::CONFLICT);
    read(&wrong.replace(COMMIT, "other"), StatusCode::CONFLICT);
    read(&files().replace("README.md", ".env"), StatusCode::CONFLICT);
    let valid = files();
    assert_eq!(calls.lock().unwrap().len(), 12);
    let preview = read(&valid, StatusCode::OK);
    read(&valid, StatusCode::CONFLICT);
    assert!(preview.contains("CI, cache") && !preview.contains("private-marker"));
    let stale = files();
    let mut other = Library::open(dir.path())?;
    other.link_github(&fixture(false).0.check().unwrap().github, &["Cargo.toml"])?;
    read(&stale, StatusCode::CONFLICT);
    assert_eq!(calls.lock().unwrap().len(), 16);
    Ok(())
}

#[test]
fn simultaneous_approval_cannot_repeat_a_lookup_or_block_home() -> Result<()> {
    use std::{sync::mpsc, time::Duration};
    let dir = tempdir()?;
    let (started, wait) = mpsc::channel();
    let (resume, finish) = mpsc::channel();
    let finish = Arc::new(Mutex::new(finish));
    let app = browser(Library::open(dir.path())?, move |path| {
        if path.starts_with("/repos/") {
            started.send(()).unwrap();
            finish
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(10))
                .unwrap();
        }
    })?;
    let session = token(&app);
    let approval = send(&app, write(REPO, "PUT", &session), CHOICE, StatusCode::OK);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            send(
                &app,
                write(REPO, "POST", &session),
                &approval,
                StatusCode::OK,
            )
        });
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
        send(
            &app,
            write(REPO, "POST", &session),
            &approval,
            StatusCode::LOCKED,
        );
        send(
            &app,
            get("/api/library").header(SESSION, &session),
            "",
            StatusCode::OK,
        );
        resume.send(()).unwrap();
    });
    send(
        &app,
        write(REPO, "POST", &session),
        &approval,
        StatusCode::CONFLICT,
    );
    Ok(())
}

#[test]
fn identical_search_reviews_remain_one_use_across_tabs_and_restarts() -> Result<()> {
    let dir = tempdir()?;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let app = browser(Library::open(dir.path())?, move |p| {
        log.lock().unwrap().push(p.to_string())
    })?;
    let session = token(&app);
    let review = || send(&app, write(TOPIC, "PUT", &session), SEARCH, StatusCode::OK);
    let collect = |body: &str, status| send(&app, write(TOPIC, "POST", &session), body, status);
    let first = review();
    let second = review();
    assert_ne!(first, second);
    collect(&first, StatusCode::CONFLICT);
    collect(
        &second.replace(
            "\"ask\":",
            "\"url\":\"https://elsewhere.invalid/\",\"ask\":",
        ),
        StatusCode::UNPROCESSABLE_ENTITY,
    );
    collect(&second.replace("is:issue", "is:pr"), StatusCode::CONFLICT);
    collect(&second, StatusCode::CONFLICT);
    let plan = review();
    let other = browser(Library::open(dir.path())?, |_| panic!("unexpected request"))?;
    send(
        &other,
        write(TOPIC, "POST", &token(&other)),
        &plan,
        StatusCode::CONFLICT,
    );
    assert!(calls.lock().unwrap().is_empty());
    collect(&plan, StatusCode::NO_CONTENT);
    collect(&plan, StatusCode::CONFLICT);
    let history = send(
        &other,
        get(&format!("{TOPIC}/webhook%20retries")).header(SESSION, token(&other)),
        "",
        StatusCode::OK,
    );
    assert!(history.contains("Webhook retries drop custom headers"));
    assert_eq!(calls.lock().unwrap().len(), 13);
    Ok(())
}

#[test]
#[ignore = "loopback fixture for tests/public_reviews.py"]
fn serve_fixture() -> Result<()> {
    use std::io::Write;
    let Ok(mode) = std::env::var("NEEDHOUND_BROWSER_FIXTURE") else {
        return Ok(());
    };
    let mut db = Library::open(&std::env::current_dir()?.join(".needhound"))?;
    if db.github_history()?.is_empty() {
        let review = fixture(false).0.check().unwrap();
        let snapshot = review.read(&["README.md".into()]).unwrap();
        let mut source = review.github;
        source.commit = "a".repeat(40);
        let id = db.link_github(&source, &["README.md"])?;
        let context = Context {
            project_id: id.clone(),
            draft: snapshot.draft,
        };
        let (_, key) = context.inputs(&snapshot.facts, true)?;
        db.record_review(
            &id,
            &key,
            Some(&source),
            Outcome::InsufficientEvidence {
                reason: "No measurements of cache misses.".into(),
            },
            || Ok(()),
        )?;
    }
    let log = |path: &str| {
        let mut output = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open("requests")
            .unwrap();
        writeln!(output, "{path}").unwrap();
    };
    let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.set_nonblocking(true)?;
    let app = router(
        &socket.local_addr()?.to_string(),
        db,
        move |name| logged(name, log),
        sources::fixture(mode, log),
        Box::new(|| {
            let mut command = tokio::process::Command::new("/bin/sh");
            command.args([
                "-c",
                r#"echo opened >> dialogs
if test -d "Demo project"; then printf '%s/Demo project/\n' "$PWD"; else echo; fi"#,
            ]);
            command
        }),
    )?;
    listen(socket, app)
}
