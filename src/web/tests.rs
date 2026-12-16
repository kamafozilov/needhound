use axum::{
    body::{Body, to_bytes},
    http::{Request, request},
};
use serde_json::Value;
use tempfile::tempdir;
use tower::ServiceExt;

use super::*;

const HOST: &str = "127.0.0.1:48901";
const ORIGIN: &str = "http://127.0.0.1:48901";
const SESSION: &str = "x-needhound-session";
const SAVE: &str = r#"{"revision":1,"saved":true}"#;

fn send(app: &Router, request: request::Builder, body: &str, expected: StatusCode) -> String {
    let request = request.body(Body::from(body.to_owned())).unwrap();
    Builder::new_current_thread()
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
