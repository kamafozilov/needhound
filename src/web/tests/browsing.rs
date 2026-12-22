use needhound::ReadSource;

use super::{fixture::Fixture, *};
use crate::github::tests::{COMMIT, fixture};

mod folders;

const REPO: &str = "/api/public/github";
const FILES: &str = "/api/public/github/files";
const TOPIC: &str = "/api/public/discover";

fn quiet(db: Library, log: impl Fn(&str) + Clone + Send + Sync + 'static) -> Result<Fixture> {
    let picker = Box::new(|| panic!("unexpected folder dialog"));
    Fixture::with(db, "complete", picker, log)
}

#[test]
fn preparing_checks_the_session_the_name_and_the_size_without_a_request() -> Result<()> {
    let dir = tempdir()?;
    let app = quiet(Library::open(dir.path())?, |_| panic!("unexpected request"))?;
    for (path, body) in [
        (REPO, json!({"repository":"example/tide"})),
        (TOPIC, json!({"topic":"webhook retries","retry":false})),
    ] {
        let write = || app.request("PUT", path);
        for request in [
            write().header(SESSION, "bad"),
            write().header("host", "localhost"),
            write().header("origin", "http://127.0.0.1:1"),
        ] {
            send(&app.app, request, &body.to_string(), StatusCode::FORBIDDEN);
        }
        let long = " ".repeat(1025);
        send(&app.app, write(), &long, StatusCode::PAYLOAD_TOO_LARGE);
        app.call("PUT", path, body, StatusCode::OK);
    }
    for value in [
        "/private/project",
        "https://user@github.com/x/y",
        "https://github.com/x/y?token=secret",
        "https://elsewhere.invalid/x/y",
    ] {
        let error = app.refuse("PUT", REPO, json!({"repository":value}), "invalid");
        assert_eq!(error["field"], "repository");
    }
    Ok(())
}

#[test]
fn tabs_cannot_exchange_or_repeat_repository_approvals() -> Result<()> {
    let dir = tempdir()?;
    let app = quiet(Library::open(dir.path())?, |_| {})?;
    let old = app.select();
    let current = app.select();
    assert_ne!(old, current);
    app.refuse("POST", REPO, old, "stale");
    let mut other = current.clone();
    other["repository"] = json!("example/wave");
    app.refuse("POST", REPO, other, "stale");
    app.refuse("POST", REPO, current, "used");
    let cancel = app.select();
    app.call("DELETE", REPO, cancel.clone(), StatusCode::NO_CONTENT);
    app.refuse("POST", REPO, cancel, "used");
    assert_eq!(app.calls(), 0);
    let choice = app.select();
    let plan = app.call("POST", REPO, choice.clone(), StatusCode::OK);
    app.refuse("POST", REPO, choice, "used");
    assert_eq!(plan["github"]["commit"], COMMIT);
    assert_eq!(plan["github"]["repository_id"], "42");
    assert_eq!(
        (&plan["project_id"], &plan["renamed"]),
        (&Value::Null, &Value::Null)
    );
    assert!(!plan.to_string().contains(".env") && !plan.to_string().contains("marker"));
    app.call(
        "DELETE",
        REPO,
        json!({"repository":"example/tide", "nonce":plan["nonce"]}),
        StatusCode::NO_CONTENT,
    );
    let before = app.calls();
    let cancelled = json!({"nonce":plan["nonce"], "repository":plan["github"]["repository"],
        "commit":COMMIT, "files":["README.md"]});
    app.refuse("POST", FILES, cancelled, "used");
    assert_eq!(app.calls(), before);
    assert_eq!(app.get("/api/projects"), json!([]));
    let (old, wrong) = (app.plan(), app.plan());
    app.refuse("POST", FILES, old, "stale");
    for (key, value) in [
        ("commit", json!("other")),
        ("repository", json!("Example/other")),
        ("files", json!([".env"])),
        ("files", json!(["package.json"])),
        ("files", json!([])),
    ] {
        let mut body = if key == "commit" {
            wrong.clone()
        } else {
            app.plan()
        };
        body[key] = value;
        app.refuse("POST", FILES, body, "stale");
    }
    let valid = app.plan();
    let before = app.calls();
    let preview = app.call("POST", FILES, valid.clone(), StatusCode::OK);
    assert_eq!(app.calls(), before + 1);
    app.refuse("POST", FILES, valid, "used");
    assert_eq!(preview["items"][0]["file"], "README.md");
    assert!(
        preview["items"][0]["text"]
            .as_str()
            .unwrap()
            .contains("CI cache.")
    );
    assert!(preview["read"].is_string() && !preview.to_string().contains("private-marker"));
    assert_eq!(app.get("/api/projects")[0]["eligible"], true);
    let stale = app.plan();
    let mut db = Library::open(dir.path())?;
    let mut github = fixture(false).0.check().unwrap().github;
    github.repository = "Example/before".into();
    db.link(ReadSource::GitHub(&github), &["Cargo.toml"], None)?;
    app.refuse("POST", FILES, stale, "stale");
    let plan = app.call("POST", REPO, app.select(), StatusCode::OK);
    assert_eq!(plan["renamed"], "Example/before");
    assert_eq!(plan["files"], json!(["Cargo.toml"]));
    assert_eq!(plan["project_id"], preview["project_id"]);
    Ok(())
}

#[test]
fn a_failed_download_links_nothing_and_says_why() -> Result<()> {
    use crate::public::Error;
    let dir = fixture::private()?;
    for (at, error, code) in [
        (0, Error::NotPublic, "repository_not_public"),
        (0, Error::Unavailable, "github_unavailable"),
        (2, Error::Invalid, "github_invalid"),
        (4, Error::Limited, "github_limit"),
    ] {
        let error = Arc::new(Mutex::new(Some(error)));
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let outside = Outside {
            select: Box::new(move |_| {
                let (error, count) = (error.clone(), count.clone());
                Ok(crate::github::tests::failing(move || {
                    let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    (n == at).then(|| error.lock().unwrap().take().unwrap())
                }))
            }),
            fetch: Box::new(|_, _| panic!("unexpected search")),
            picker: Box::new(|| panic!("unexpected folder dialog")),
            clock: Box::new(|| fixture::START),
        };
        let app = open(PORT, Library::open(dir.path())?, outside)?.0;
        let session = token(&app);
        let post = |method: &str, path: &str, body: Value| -> Value {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("host", HOST)
                .header("origin", ORIGIN)
                .header("content-type", "application/json")
                .header(SESSION, &session)
                .body(Body::from(body.to_string()))
                .unwrap();
            Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let response = app.clone().oneshot(request).await.unwrap();
                    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                    serde_json::from_slice(&bytes).unwrap()
                })
        };
        let choice = post("PUT", REPO, json!({"repository":"example/tide"}));
        let mut answer = post("POST", REPO, choice);
        if at == 4 {
            let body = json!({"nonce":answer["nonce"], "repository":"Example/tide",
                "commit":COMMIT, "files":["README.md", "Cargo.toml"]});
            answer = post("POST", FILES, body);
        }
        assert_eq!(answer["error"]["code"], code);
        assert_eq!(Library::open(dir.path())?.projects()?, Vec::<Value>::new());
    }
    Ok(())
}

#[test]
fn simultaneous_approval_cannot_repeat_a_lookup_or_block_home() -> Result<()> {
    use std::{sync::mpsc, time::Duration};
    let dir = tempdir()?;
    let (started, wait) = mpsc::channel();
    let (resume, finish) = mpsc::channel();
    let finish = Arc::new(Mutex::new(finish));
    let app = quiet(Library::open(dir.path())?, move |path| {
        if path.starts_with("/repos/") {
            started.send(()).unwrap();
            finish
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(10))
                .unwrap();
        }
    })?;
    let approval = app.select();
    std::thread::scope(|scope| {
        scope.spawn(|| app.call("POST", REPO, approval.clone(), StatusCode::OK));
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
        app.refuse("POST", REPO, approval.clone(), "busy");
        app.get("/api/library");
        resume.send(()).unwrap();
    });
    app.refuse("POST", REPO, approval, "used");
    Ok(())
}

#[test]
fn a_search_review_belongs_to_one_launch() -> Result<()> {
    let dir = tempdir()?;
    let app = quiet(Library::open(dir.path())?, |_| {})?;
    let first = app.review_search();
    let second = app.review_search();
    assert_ne!(first, second);
    app.refuse("POST", TOPIC, first, "stale");
    let mut extra = second.clone();
    extra["plan"]["url"] = json!("https://elsewhere.invalid/");
    app.refuse("POST", TOPIC, extra, "invalid");
    let other = quiet(Library::open(dir.path())?, |_| panic!("unexpected request"))?;
    other.refuse("POST", TOPIC, second.clone(), "stale");
    assert_eq!(app.calls(), 0);
    app.call("POST", TOPIC, second, StatusCode::NO_CONTENT);
    let history = other.get(&format!("{TOPIC}/webhook%20retries"));
    assert!(
        history
            .to_string()
            .contains("Webhook retries drop custom headers")
    );
    assert_eq!(app.calls(), 13);
    Ok(())
}
