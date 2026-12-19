use axum::{
    body::{Body, to_bytes},
    http::{Request, request},
};
use serde_json::Value;
use tempfile::tempdir;
use tower::ServiceExt;

use super::*;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod background;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod browsing;
#[cfg(target_os = "linux")]
mod discover;
#[cfg(target_os = "linux")]
mod github;
#[cfg(target_os = "linux")]
mod schedules;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod sources;

const HOST: &str = "127.0.0.1:48901";
const ORIGIN: &str = "http://127.0.0.1:48901";
const SESSION: &str = "x-needhound-session";
const SAVE: &str = r#"{"revision":1,"saved":true}"#;

fn send(app: &Router, request: request::Builder, body: &str, expected: StatusCode) -> String {
    let request = request.body(Body::from(body.to_owned())).unwrap();
    Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), expected);
            let headers = response.headers();
            assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
            if expected == StatusCode::OK {
                assert_eq!(headers[header::CACHE_CONTROL], "no-store");
                assert!(
                    headers[header::CONTENT_SECURITY_POLICY]
                        .to_str()
                        .unwrap()
                        .contains("frame-ancestors 'none'")
                );
            }
            let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
            String::from_utf8(bytes.to_vec()).unwrap()
        })
}

fn get(path: &str) -> request::Builder {
    Request::get(path).header(header::HOST, HOST)
}

fn token(app: &Router) -> String {
    let html = send(app, get("/"), "", StatusCode::OK);
    assert!(!html.contains("Rivet"));
    html.split_once("name=\"needhound-session\" content=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
        .to_owned()
}

fn list(app: &Router, token: &str) -> Value {
    let request = get("/api/ideas").header(SESSION, token);
    serde_json::from_str(&send(app, request, "", StatusCode::OK)).unwrap()
}

#[cfg(target_os = "linux")]
mod local {
    use std::{fs, mem::MaybeUninit};

    use rustix::{fs::inotify, io::Errno};

    use super::*;

    const PROJECT: &str = "/api/project";
    const APPROVE: &str = r#"{"files":["README.md"]}"#;

    fn post() -> request::Builder {
        Request::post(PROJECT)
            .header("host", HOST)
            .header("content-type", "application/json")
    }

    #[test]
    fn other_origins_invalid_choices_and_cancel_never_read_or_link() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path().join("repo");
        let data = dir.path().join("data");
        fs::create_dir(&root)?;
        fs::write(root.join("README.md"), "private")?;
        fs::write(root.join(".gitignore"), "*.tmp")?;
        let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
        inotify::add_watch(&watch, &root, inotify::WatchFlags::ACCESS)?;
        let app = project::router(HOST, &root, data.clone())?;
        let session = token(&app);
        let foreign = "http://127.0.0.1:48902";
        let delete = || {
            Request::delete(PROJECT)
                .header("host", HOST)
                .header(SESSION, &session)
        };
        for request in [
            get(PROJECT),
            get(PROJECT)
                .header(SESSION, &session)
                .header("origin", foreign),
            post().header("origin", ORIGIN),
            post().header(SESSION, &session),
            post().header(SESSION, &session).header("origin", foreign),
            delete().header("origin", foreign),
        ] {
            send(&app, request, APPROVE, StatusCode::FORBIDDEN);
        }
        for path in ["/api/ideas", "/api/project/README.md", "/.env"] {
            send(
                &app,
                get(path).header(SESSION, &session),
                "",
                StatusCode::NOT_FOUND,
            );
        }
        let valid = || post().header(SESSION, &session).header("origin", ORIGIN);
        for body in [
            r#"{"files":[]}"#,
            r#"{"files":["README.md","README.md"]}"#,
            r#"{"files":["README.md"],"root":"/tmp"}"#,
            r#"{"files":["../README.md"]}"#,
            r#"{"files":[".env"]}"#,
            r#"{"files":["Cargo.toml"]}"#,
        ] {
            send(&app, valid(), body, StatusCode::UNPROCESSABLE_ENTITY);
        }
        let scope = send(
            &app,
            get(PROJECT).header(SESSION, &session),
            "",
            StatusCode::OK,
        );
        assert!(scope.contains("README.md") && !scope.contains("private"));
        send(
            &app,
            delete().header("origin", ORIGIN),
            "",
            StatusCode::NO_CONTENT,
        );
        send(&app, valid(), APPROVE, StatusCode::GONE);
        let mut buf = [MaybeUninit::uninit(); 512];
        assert!(matches!(
            inotify::Reader::new(watch, &mut buf).next(),
            Err(Errno::WOULDBLOCK)
        ));
        assert!(!data.exists());
        Ok(())
    }

    #[test]
    fn project_exclusions_cover_case_sensitive_and_folded_matches_before_reading() -> Result<()> {
        for (rule, name, ignored) in [
            ("[!a-z]*.md", "README.md", true),
            ("[!r]EADME.md", "README.md", true),
            ("[!A-Z]*.json", "package.json", true),
            ("readme.md", "README.md", true),
            ("*.json", "README.md", false),
        ] {
            let dir = tempdir()?;
            let root = dir.path().join("repo");
            let data = dir.path().join("data");
            fs::create_dir(&root)?;
            fs::write(root.join(".gitignore"), rule)?;
            fs::write(root.join(name), r#"{"name":"private"}"#)?;
            let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
            inotify::add_watch(&watch, root.join(name), inotify::WatchFlags::ACCESS)?;
            let app = project::router(HOST, &root, data.clone())?;
            let request = post().header(SESSION, token(&app)).header("origin", ORIGIN);
            let body = serde_json::json!({"files":[name]}).to_string();
            let result: Value = serde_json::from_str(&send(&app, request, &body, StatusCode::OK))?;
            let snapshot = &result["snapshot"];
            let mut buf = [MaybeUninit::uninit(); 512];
            let mut events = inotify::Reader::new(watch, &mut buf);
            if ignored {
                assert!(matches!(events.next(), Err(Errno::WOULDBLOCK)), "{rule}");
                assert_eq!(
                    snapshot["skipped"],
                    serde_json::json!([format!("{name}: ignored")])
                );
                assert_eq!(snapshot["used"], serde_json::json!([]));
                assert_eq!(snapshot["facts"], serde_json::json!([]));
                assert_eq!(snapshot["draft"], "");
                assert!(result["project_id"].is_null() && !data.exists());
            } else {
                assert!(events.next()?.events().contains(inotify::ReadFlags::ACCESS));
                assert_eq!(snapshot["used"], serde_json::json!([name]));
                assert_eq!(
                    snapshot["facts"],
                    serde_json::json!(["README.md: word count 1."])
                );
                assert!(
                    snapshot["draft"]
                        .as_str()
                        .unwrap()
                        .contains("word count 1.")
                );
                assert!(
                    result["project_id"].is_string() && data.join("needhound.sqlite3").exists()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn sharing_requires_a_successful_review_and_an_explicit_scoped_request() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path().join("repo");
        let data = dir.path().join("data");
        fs::create_dir(&root)?;
        fs::write(root.join("README.md"), "CI")?;
        let app = project::router(HOST, &root, data.clone())?;
        let session = token(&app);
        let prepare = || {
            Request::post("/api/share")
                .header("host", HOST)
                .header("content-type", "application/json")
        };
        let authenticated = || prepare().header(SESSION, &session).header("origin", ORIGIN);
        let returning = || {
            Request::put("/api/return")
                .header("host", HOST)
                .header("content-type", "application/json")
        };
        for request in [
            returning().header("origin", ORIGIN),
            returning().header(SESSION, &session),
            returning()
                .header(SESSION, &session)
                .header("origin", "null"),
        ] {
            send(&app, request, "{}", StatusCode::FORBIDDEN);
        }
        let proposal = |id: &str, draft: &str| {
            serde_json::json!({
                "recipient":"codex", "context":{"project_id":id,"draft":draft}
            })
            .to_string()
        };
        send(
            &app,
            authenticated(),
            &proposal("unknown", "CI"),
            StatusCode::UNPROCESSABLE_ENTITY,
        );
        assert!(!data.exists());
        let request = post().header(SESSION, &session).header("origin", ORIGIN);
        let preview: Value = serde_json::from_str(&send(&app, request, APPROVE, StatusCode::OK))?;
        let id = preview["project_id"].as_str().unwrap();
        let mut library = Library::open(&data)?;
        library.seed_sample()?;
        let sample_id = &library.ideas(Scope::Sample)?[0].project.id;
        let body = proposal(id, &"a".repeat(4096));
        for request in [
            prepare().header("origin", ORIGIN),
            prepare().header(SESSION, &session).header("origin", "null"),
        ] {
            send(&app, request, &body, StatusCode::FORBIDDEN);
        }
        for draft in [
            "",
            "  \n",
            "a\u{202e}b",
            "a\u{e0061}b",
            "a\u{e0100}b",
            "/tmp/root",
            "..\\README",
            &"a".repeat(4097),
        ] {
            send(
                &app,
                authenticated(),
                &proposal(id, draft),
                StatusCode::UNPROCESSABLE_ENTITY,
            );
        }
        send(
            &app,
            authenticated(),
            &proposal(sample_id, "CI"),
            StatusCode::UNPROCESSABLE_ENTITY,
        );
        send(
            &app,
            get("/api/share").header(SESSION, &session),
            "",
            StatusCode::GONE,
        );
        let prepared = send(&app, authenticated(), &body, StatusCode::OK);
        assert!(!prepared.contains("aaa") && !prepared.contains(id));
        send(&app, get("/api/access"), "", StatusCode::FORBIDDEN);
        let inspection = send(
            &app,
            get("/api/access").header(SESSION, &session),
            "",
            StatusCode::OK,
        );
        let access: Value = serde_json::from_str(&inspection)?;
        assert_eq!(access["context"]["project_id"], id);
        assert_eq!(access["offer"]["released"], false);
        assert_eq!(access["mode"], "folder");
        assert!(!inspection.contains("repo"));
        let revoke = Request::delete("/api/share")
            .header("host", HOST)
            .header("content-type", "application/json")
            .header(SESSION, &session)
            .header("origin", ORIGIN);
        send(&app, revoke, r#"{"channel":"stale"}"#, StatusCode::CONFLICT);
        send(&app, authenticated(), &body, StatusCode::CONFLICT);
        let sample = router(HOST, library)?;
        send(
            &sample,
            prepare()
                .header(SESSION, token(&sample))
                .header("origin", ORIGIN),
            &body,
            StatusCode::NOT_FOUND,
        );
        Ok(())
    }

    #[test]
    fn consent_is_single_use_and_only_success_creates_a_link() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path().join("repo");
        let data = dir.path().join("data");
        fs::create_dir(&root)?;
        let readme = root.join("README.md");
        fs::write(&readme, "first")?;
        let launch = || project::router(HOST, &root, data.clone());
        let approve = |app: &Router, expected| {
            let request = post().header(SESSION, token(app)).header("origin", ORIGIN);
            send(app, request, APPROVE, expected)
        };
        let stale = launch()?;
        fs::write(&readme, "")?;
        approve(&stale, StatusCode::CONFLICT);
        approve(&stale, StatusCode::GONE);
        let empty: Value = serde_json::from_str(&approve(&launch()?, StatusCode::OK))?;
        assert!(empty["project_id"].is_null());
        assert!(!data.exists());
        fs::write(&readme, "## Usage\nprivate")?;
        let app = launch()?;
        send(
            &app,
            get("/api/library/activity").header(SESSION, token(&app)),
            "",
            StatusCode::NOT_FOUND,
        );
        let result = approve(&app, StatusCode::OK);
        assert!(!result.contains("private"));
        let preview: Value = serde_json::from_str(&result)?;
        assert!(preview["project_id"].is_string());
        assert!(
            preview["snapshot"]["draft"]
                .as_str()
                .unwrap()
                .contains("Usage")
        );
        approve(&app, StatusCode::GONE);
        let mut library = Library::open(&data)?;
        assert!(library.ideas(Scope::Sample)?.is_empty());
        library.seed_sample()?;
        let sample = router(HOST, library)?;
        send(
            &sample,
            get(PROJECT).header(SESSION, token(&sample)),
            "",
            StatusCode::NOT_FOUND,
        );
        Ok(())
    }
}

#[test]
fn browser_boundary_applies_to_pages_and_api_calls() -> Result<()> {
    let dir = tempdir()?;
    let app = router(HOST, Library::open(dir.path())?)?;
    let session = token(&app);
    assert_eq!(list(&app, &session), serde_json::json!([]));
    for request in [
        Request::get("/"),
        Request::get("/").header("host", "localhost:48901"),
        Request::get("/").header("host", "127.0.0.1:48902"),
        get("/").header("host", HOST),
        get("/").header("sec-fetch-site", "same-site"),
        get("/app.js").header("sec-fetch-site", "cross-site"),
        get("/").header("origin", "null"),
        get("/api/ideas"),
        get("/api/ideas").header(SESSION, "wrong"),
        get("/api/ideas")
            .header(SESSION, &session)
            .header("origin", "http://127.0.0.1:48902"),
        Request::options("/api/ideas")
            .header("host", HOST)
            .header("origin", "http://localhost:48901"),
    ] {
        send(&app, request, "", StatusCode::FORBIDDEN);
    }
    for path in [
        "/needhound.sqlite3",
        "/files",
        "/Cargo.toml",
        "/web/index.html",
    ] {
        send(
            &app,
            get(path).header(SESSION, &session),
            "",
            StatusCode::NOT_FOUND,
        );
    }
    Ok(())
}

#[test]
#[cfg(target_os = "linux")]
fn only_the_personal_launch_can_block_new_reviews() -> Result<()> {
    let dir = tempdir()?;
    let open = || Library::open(dir.path());
    let app = library_router(HOST, open()?)?;
    let session = token(&app);
    let path = "/api/library/agent/access";
    let block = || {
        Request::put(path)
            .header("host", HOST)
            .header("content-type", "application/json")
    };
    send(&app, get(path), "", StatusCode::FORBIDDEN);
    send(
        &app,
        block().header("origin", ORIGIN),
        "true",
        StatusCode::FORBIDDEN,
    );
    send(
        &app,
        block().header(SESSION, &session),
        "true",
        StatusCode::FORBIDDEN,
    );
    let authorized = || block().header("origin", ORIGIN).header(SESSION, &session);
    send(&app, authorized(), "true", StatusCode::NO_CONTENT);
    send(&app, authorized(), "false", StatusCode::CONFLICT);
    let inspect = |router: &Router, expected| {
        let response = send(
            router,
            get(path).header(SESSION, token(router)),
            "",
            StatusCode::OK,
        );
        assert_eq!(
            serde_json::from_str::<Value>(&response).unwrap()["blocked"],
            expected
        );
    };
    inspect(&app, true);
    inspect(&library_router(HOST, open()?)?, false);
    let discover = super::discover::router(HOST, open()?)?;
    send(
        &discover,
        Request::put("/api/discover/agent/access")
            .header("host", HOST)
            .header("origin", ORIGIN)
            .header(SESSION, token(&discover)),
        "true",
        StatusCode::METHOD_NOT_ALLOWED,
    );
    for other in [discover, router(HOST, open()?)?] {
        send(
            &other,
            get(path).header(SESSION, token(&other)),
            "",
            StatusCode::NOT_FOUND,
        );
    }
    Ok(())
}

#[test]
#[cfg(target_os = "linux")]
fn personal_decisions_require_a_fresh_version_and_a_separate_launch() -> Result<()> {
    let dir = tempdir()?;
    let data = dir.path().join("private");
    let mut db = project::private_library(&data)?;
    db.seed_sample()?;
    let sample = db.ideas(Scope::Sample)?.remove(0);
    let project = db.link_folder("folder", &dir.path().join("private-name"), &["README.md"])?;
    for key in [1, 2] {
        let outcome = needhound::Outcome::Recommendation {
            recommendation: db.ideas(Scope::Sample)?.remove(0).recommendation,
        };
        db.record_result(&project, &[key; 32], outcome, || Ok(()))?;
    }
    let pending = db.personal()?["pending"][0]["snapshot"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(db.ideas(Scope::Personal)?.len(), 1);
    db.place(&pending, needhound::Placement::Separate)?;
    let ideas = db.ideas(Scope::Personal)?;
    let id = &ideas[1].id;
    let reference = db.recorded(&project, &[1; 32])?.unwrap();
    let app = library_router(HOST, db)?;
    let session = token(&app);
    let path = format!("/api/library/{id}");
    let write = |id: &str| {
        Request::put(format!("/api/library/{id}"))
            .header("host", HOST)
            .header("content-type", "application/json")
            .header("origin", ORIGIN)
            .header(SESSION, &session)
    };
    let body = r#"{"revision":1,"version":0,"action":"implement"}"#;
    send(&app, get("/api/library"), "", StatusCode::FORBIDDEN);
    send(
        &app,
        get("/api/library/activity"),
        "",
        StatusCode::FORBIDDEN,
    );
    let activity = send(
        &app,
        get("/api/library/activity").header(SESSION, &session),
        "",
        StatusCode::OK,
    );
    assert!(activity.contains(&project) && !activity.contains(&sample.id));
    send(
        &app,
        write(id).header("origin", "null"),
        body,
        StatusCode::FORBIDDEN,
    );
    send(&app, write(&sample.id), body, StatusCode::CONFLICT);
    send(
        &app,
        write(id),
        &body.replace("\"revision\":1", "\"revision\":2"),
        StatusCode::CONFLICT,
    );
    send(
        &app,
        write(id),
        &body.replace("implement", "close"),
        StatusCode::UNPROCESSABLE_ENTITY,
    );
    for url in ["/api/share", "/api/project", "/api/discover", "/api/ideas"] {
        send(
            &app,
            get(url).header(SESSION, &session),
            "",
            StatusCode::NOT_FOUND,
        );
    }
    let archive = project::results(HOST, &format!("{project}:{reference}"), data.clone())?;
    send(&app, write(id), body, StatusCode::OK);
    send(
        &app,
        write(id),
        &body.replace("implement", "dismiss"),
        StatusCode::CONFLICT,
    );
    let archive_get =
        |id: &str| get(&format!("/api/project/{id}/decision")).header(SESSION, token(&archive));
    assert_eq!(
        send(&archive, archive_get(id), "", StatusCode::OK),
        "\"implemented\""
    );
    send(
        &archive,
        archive_get(&ideas[0].id),
        "",
        StatusCode::NOT_FOUND,
    );
    let sample_app = router(HOST, Library::open(&data)?)?;
    let discover_app = super::discover::router(HOST, Library::open(&data)?)?;
    for other in [&archive, &sample_app, &discover_app] {
        let session = token(other);
        send(
            other,
            get("/api/library/activity").header(SESSION, &session),
            "",
            StatusCode::NOT_FOUND,
        );
        send(
            other,
            Request::put(format!("/api/library/review/{pending}"))
                .header("host", HOST)
                .header("origin", ORIGIN)
                .header(SESSION, &session),
            r#"{"action":"separate"}"#,
            StatusCode::NOT_FOUND,
        );
        send(
            other,
            get("/api/library").header(SESSION, &session),
            "",
            StatusCode::NOT_FOUND,
        );
        send(
            other,
            Request::put(&path)
                .header("host", HOST)
                .header("origin", ORIGIN)
                .header(SESSION, session),
            body,
            StatusCode::NOT_FOUND,
        );
    }
    Ok(())
}

#[test]
fn only_an_authenticated_same_origin_decision_persists() -> Result<()> {
    let dir = tempdir()?;
    let mut library = Library::open(dir.path())?;
    library.seed_sample()?;
    let app = router(HOST, library)?;
    let session = token(&app);
    let ideas = list(&app, &session);
    let id = ideas[0]["id"].as_str().unwrap();
    let path = format!("/api/ideas/{id}/saved");
    let put = || {
        Request::put(&path)
            .header("host", HOST)
            .header("content-type", "application/json")
    };
    for request in [
        put().header("origin", ORIGIN),
        put().header(SESSION, &session),
        put().header(SESSION, &session).header("origin", "null"),
        put()
            .header(SESSION, &session)
            .header("origin", "http://127.0.0.1:48902"),
        put()
            .header(SESSION, &session)
            .header("origin", ORIGIN)
            .header("origin", ORIGIN),
    ] {
        send(&app, request, SAVE, StatusCode::FORBIDDEN);
    }
    let valid = || put().header(SESSION, &session).header("origin", ORIGIN);
    send(
        &app,
        get(&path).header(SESSION, &session),
        "",
        StatusCode::METHOD_NOT_ALLOWED,
    );
    send(
        &app,
        valid(),
        &" ".repeat(1025),
        StatusCode::PAYLOAD_TOO_LARGE,
    );
    send(
        &app,
        valid(),
        r#"{"revision":2,"saved":true}"#,
        StatusCode::CONFLICT,
    );
    send(
        &app,
        valid(),
        r#"{"revision":1,"saved":true,"scope":"personal"}"#,
        StatusCode::UNPROCESSABLE_ENTITY,
    );
    assert_eq!(list(&app, &session), ideas);
    let saved: Value = serde_json::from_str(&send(&app, valid(), SAVE, StatusCode::OK))?;
    assert_eq!(saved["saved"], true);
    assert_eq!(saved["id"], id);
    drop(app);

    let restarted = router(HOST, Library::open(dir.path())?)?;
    send(
        &restarted,
        get("/api/ideas").header(SESSION, session),
        "",
        StatusCode::FORBIDDEN,
    );
    assert_eq!(list(&restarted, &token(&restarted))[0], saved);
    Ok(())
}
