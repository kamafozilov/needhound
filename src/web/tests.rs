use std::fs;

use axum::{
    body::{Body, to_bytes},
    http::request,
};
use needhound::{Placement, Recommendation, old_records::Outcome};
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::runtime::Builder;
use tower::ServiceExt;

use super::*;
use fixture::Fixture;

mod activity;
mod background;
mod browsing;
mod discover;
mod fixture;
mod projects;
mod removal;
mod runs;
mod schedules;
mod sources;

const PORT: u16 = 48901;
const HOST: &str = "127.0.0.1:48901";
const ORIGIN: &str = "http://127.0.0.1:48901";
const SESSION: &str = "x-needhound-session";

fn send(app: &Router, request: request::Builder, body: &str, expected: StatusCode) -> String {
    let request = request.body(Body::from(body.to_owned())).unwrap();
    Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let response = app.clone().oneshot(request).await.unwrap();
            let status = response.status();
            let headers = response.headers().clone();
            assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
            assert_eq!(headers[header::CACHE_CONTROL], "no-store");
            assert_eq!(headers["x-content-type-options"], "nosniff");
            assert!(
                headers[header::CONTENT_SECURITY_POLICY]
                    .to_str()
                    .unwrap()
                    .contains("frame-ancestors 'none'")
            );
            let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
            let text = String::from_utf8(bytes.to_vec()).unwrap();
            assert_eq!(status, expected, "{text}");
            text
        })
}

fn get(path: &str) -> request::Builder {
    Request::get(path).header(header::HOST, HOST)
}

fn token(app: &Router) -> String {
    let html = send(app, get("/"), "", StatusCode::OK);
    html.split_once("name=\"needhound-session\" content=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
        .to_owned()
}

#[test]
fn browser_boundary_applies_to_pages_and_api_calls() -> Result<()> {
    let dir = tempdir()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    let session = || get("/api/library").header(SESSION, &app.session);
    for request in [
        Request::get("/"),
        Request::get("/").header("host", "localhost:48901"),
        Request::get("/").header("host", "127.0.0.1:48902"),
        get("/").header("host", HOST),
        get("/").header("sec-fetch-site", "same-site"),
        get("/assets/js/main.js").header("sec-fetch-site", "cross-site"),
        get("/").header("origin", "null"),
        get("/api/library"),
        get("/api/unknown"),
        get("/api/library").header(SESSION, "wrong"),
        session().header("origin", "http://127.0.0.1:48902"),
        Request::options("/api/library")
            .header("host", HOST)
            .header("origin", "http://localhost:48901"),
    ] {
        let body: Value =
            serde_json::from_str(&send(&app.app, request, "", StatusCode::FORBIDDEN))?;
        assert_eq!(body["error"]["code"], "session");
    }
    for path in [
        "/needhound.sqlite3",
        "/files",
        "/Cargo.toml",
        "/web/index.html",
    ] {
        let html = send(&app.app, get(path), "", StatusCode::NOT_FOUND);
        assert!(html.contains("<main id=\"main\""));
    }
    for path in ["/assets/../Cargo.toml", "/assets/index.html", "/assets/js"] {
        send(&app.app, get(path), "", StatusCode::NOT_FOUND);
    }
    for path in [
        "unknown",
        "ideas",
        "project",
        "library/agent/share",
        "library/activity",
    ] {
        let path = format!("/api/{path}");
        if path == "/api/library/activity" {
            app.call("GET", &path, Value::Null, StatusCode::METHOD_NOT_ALLOWED);
        } else {
            app.refuse("GET", &path, Value::Null, "not_found");
        }
    }
    Ok(())
}

#[test]
fn every_address_opens_the_shell_with_the_saved_theme() -> Result<()> {
    let dir = tempdir()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    let before = app.get("/api/state")["version"].clone();
    let pages = PAGES.map(|page| {
        page.replace("{topic}", "webhook%20retries")
            .replace(['{', '}'], "")
    });
    let shell = send(&app.app, get("/"), "", StatusCode::OK);
    assert!(shell.contains("data-theme=\"system\"") && !shell.contains("{{"));
    for page in pages.iter().map(String::as_str).chain(["/?for=projects"]) {
        assert_eq!(
            send(&app.app, get(page), "", StatusCode::OK),
            shell,
            "{page}"
        );
    }
    for page in [
        "/unknown",
        "/library/other",
        "/ideas",
        "/settings/other",
        "/runs",
    ] {
        assert_eq!(send(&app.app, get(page), "", StatusCode::NOT_FOUND), shell);
    }
    for old in ["/github", "/folder", "/library"] {
        send(&app.app, get(old), "", StatusCode::SEE_OTHER);
    }
    assert_eq!(app.get("/api/state")["version"], before);
    assert_eq!(app.calls(), 0);
    app.call(
        "PUT",
        "/api/settings",
        json!({"theme":"dark"}),
        StatusCode::OK,
    );
    let shell = send(&app.app, get("/projects"), "", StatusCode::OK);
    assert!(shell.contains("data-theme=\"dark\""));
    Ok(())
}

#[test]
fn every_frontend_file_is_embedded_and_builds_no_html_from_text() -> Result<()> {
    fn walk(dir: &std::path::Path, found: &mut Vec<String>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(&path, found)?;
            } else {
                let name = path.strip_prefix(concat!(env!("CARGO_MANIFEST_DIR"), "/web"))?;
                found.push(name.to_str().unwrap().to_owned());
            }
        }
        Ok(())
    }
    let mut found = vec![];
    walk(
        concat!(env!("CARGO_MANIFEST_DIR"), "/web").as_ref(),
        &mut found,
    )?;
    found.retain(|name| name != "index.html");
    found.sort();
    let mut listed = assets::FILES
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    listed.sort();
    assert_eq!(found, listed);
    let used = assets::SHELL
        .split('"')
        .filter_map(|part| part.strip_prefix("/assets/"));
    for name in used {
        assert!(listed.contains(&name), "{name}");
    }
    assert!(!assets::SHELL.contains("<style") && !assets::SHELL.contains(" style="));
    for (name, bytes) in assets::FILES {
        let Ok(text) = str::from_utf8(bytes) else {
            continue;
        };
        for word in [
            "innerHTML",
            "insertAdjacentHTML",
            "outerHTML",
            "document.write",
        ] {
            assert!(!text.contains(word), "{name}: {word}");
        }
        if name.starts_with("js/views/") {
            assert!(!text.contains("fetch("), "{name}");
        }
        if name.ends_with(".js") {
            assert!(!text.contains("/mock/"), "{name}");
        }
    }
    let fonts = assets::FILES
        .iter()
        .filter(|(name, _)| name.ends_with(".woff2"));
    assert!(fonts.map(|(_, bytes)| bytes.len()).sum::<usize>() < 250_000);
    Ok(())
}

#[test]
fn settings_change_one_at_a_time_and_survive_a_restart() -> Result<()> {
    let dir = tempdir()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    let state = app.get("/api/state");
    assert_eq!(
        state["settings"],
        json!({"theme":"system", "sharing_blocked":false})
    );
    assert_eq!(
        state["counts"],
        json!({"home":0, "updates":0, "pending":0, "projects":0})
    );
    assert_eq!(state["runner"], json!({"active":false}));
    assert_eq!(state["collecting"], json!([]));
    assert_eq!(
        (&state["run"], &state["last_run"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(
        (state["port"].as_u64(), state["now"].as_i64()),
        (Some(48901), Some(fixture::START))
    );
    assert_eq!(state["welcome"], true);
    for body in [
        json!({}),
        json!({"theme":"dark", "sharing_blocked":true}),
        json!({"theme":"blue"}),
        json!({"welcome":true}),
        json!({"port":1}),
    ] {
        app.refuse("PUT", "/api/settings", body, "invalid");
    }
    assert_eq!(app.get("/api/state")["version"], state["version"]);
    for body in [
        json!({"theme":"light"}),
        json!({"sharing_blocked":true}),
        json!({"welcome":false}),
    ] {
        app.call("PUT", "/api/settings", body, StatusCode::OK);
    }
    assert!(app.get("/api/state")["version"].as_u64() > state["version"].as_u64());
    let again = Fixture::new(Library::open(dir.path())?)?;
    let state = again.get("/api/state");
    assert_eq!(
        state["settings"],
        json!({"theme":"light", "sharing_blocked":true})
    );
    assert_eq!(state["welcome"], false);
    assert_ne!(again.session, app.session);
    let data = again.get("/api/data");
    assert_eq!(
        data["counts"],
        json!({"projects":0, "topics":0, "ideas":0, "runs":0})
    );
    assert!(data["bytes"].as_u64() > Some(0));
    Ok(())
}

#[test]
fn unknown_things_are_not_found_and_unchecked_agents_say_so() -> Result<()> {
    let dir = tempdir()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    app.refuse("GET", "/api/runs/x", Value::Null, "not_found");
    app.refuse("GET", "/api/projects/x/results", Value::Null, "not_found");
    let agents = app.get("/api/agents");
    assert_eq!(agents[0]["found"], Value::Null);
    assert_eq!(agents[1]["agent"], "codex");
    Ok(())
}

#[test]
fn the_example_comes_from_the_program_and_is_never_in_the_library() -> Result<()> {
    let dir = tempdir()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    let before = app.get("/api/state");
    let example = app.get("/api/example");
    assert_eq!(example["example"], true);
    let found = &example["recommendation"];
    assert_eq!(found["type"], "improvement");
    assert_eq!(found["summary"]["gap_line"], "Two keys cannot be compared");
    assert_eq!(found["reports"].as_array().unwrap().len(), 2);
    assert_eq!(app.get("/api/state"), before);
    assert_eq!(app.get("/api/library")["ideas"], json!([]));
    let action = json!({"revision":1, "version":0, "action":"save"});
    app.refuse("PUT", "/api/library/example", action, "not_found");
    Ok(())
}

pub(super) fn recommendation() -> Result<Recommendation> {
    needhound::demo::sample()
}

#[test]
fn personal_decisions_require_a_fresh_version() -> Result<()> {
    let dir = tempdir()?;
    let mut db = Library::open(dir.path())?;
    // An old library can hold the example that `serve --sample` stored.
    rusqlite::Connection::open(dir.path().join("needhound.sqlite3"))?.execute_batch(&format!(
        "INSERT INTO projects (id, scope, name) VALUES ('old', 'sample', 'Rivet');
         INSERT INTO ideas (id, project_id, revision, snapshot) VALUES ('example-idea', 'old', 1, '{}')",
        serde_json::to_string(&recommendation()?)?.replace('\'', "''")
    ))?;
    let project = db.link_folder("folder", &dir.path().join("private-name"), &["README.md"])?;
    let second = db.link_folder("second", &dir.path().join("second"), &["README.md"])?;
    for key in [1, 2] {
        let recommendation = Box::new(recommendation()?);
        let outcome = Outcome::Recommendation { recommendation };
        db.record_result(&project, &[key; 32], outcome, || Ok(()))?;
    }
    let pending = db.personal()?["pending"][0]["snapshot"].clone();
    db.place(pending.as_str().unwrap(), Placement::Separate)?;
    let ideas = db.ideas()?;
    let (id, reference) = (&ideas[1].id, db.recorded(&project, &[1; 32])?.unwrap());
    let app = Fixture::new(db)?;
    let path = format!("/api/library/{id}");
    let body = |revision, action: &str| json!({"revision":revision, "version":0, "action":action});
    let write = |origin: Option<&str>, session: &str| {
        let request = Request::put(&path)
            .header("host", HOST)
            .header("content-type", "application/json")
            .header(SESSION, session);
        match origin {
            Some(origin) => request.header("origin", origin),
            None => request,
        }
    };
    let text = body(1, "implement").to_string();
    for request in [
        write(Some(ORIGIN), "wrong"),
        write(None, &app.session),
        write(Some("null"), &app.session),
        write(Some("http://127.0.0.1:48902"), &app.session),
        write(Some(ORIGIN), &app.session).header("origin", ORIGIN),
    ] {
        send(&app.app, request, &text, StatusCode::FORBIDDEN);
    }
    let long = " ".repeat(1025);
    let large = send(
        &app.app,
        app.request("PUT", &path),
        &long,
        StatusCode::PAYLOAD_TOO_LARGE,
    );
    assert!(large.contains("too_large"));
    let other = "/api/library/example-idea";
    app.refuse("PUT", other, body(1, "implement"), "stale");
    app.refuse("PUT", "/api/library/removed", body(1, "save"), "not_found");
    app.refuse("PUT", &path, body(2, "implement"), "stale");
    app.refuse("PUT", &path, body(1, "close"), "invalid");
    let mut extra = body(1, "implement");
    extra["scope"] = json!("sample");
    app.refuse("PUT", &path, extra, "invalid");
    app.call("PUT", &path, body(1, "implement"), StatusCode::OK);
    app.refuse("PUT", &path, body(1, "dismiss"), "stale");
    let library = app.get("/api/library");
    assert_eq!(library["projects"][0]["mark"], 0);
    assert!(!library.to_string().contains("example-idea"));
    let results = app.get(&format!("/api/projects/{project}/results"));
    assert_eq!(results.as_array().unwrap().len(), 2);
    let one = app.get(&format!("/api/projects/{project}/results/{reference}"));
    assert_eq!(one, results[1]);
    let elsewhere = format!("/api/projects/{second}/results/{reference}");
    app.refuse("GET", &elsewhere, Value::Null, "not_found");
    assert_eq!(one["ideas"], json!([id]));
    assert_eq!(
        (&one["reason"], &one["agent"]),
        (&Value::Null, &Value::Null)
    );
    app.refuse("GET", "/api/projects/old/results", Value::Null, "not_found");
    assert_eq!(app.get("/api/state")["counts"]["home"], 1);
    assert_eq!(app.get("/api/projects").as_array().unwrap().len(), 2);
    Ok(())
}

#[test]
fn a_library_that_cannot_be_read_is_a_local_error() -> Result<()> {
    let dir = tempdir()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    let db = rusqlite::Connection::open(dir.path().join("needhound.sqlite3"))?;
    db.execute_batch("DROP TABLE settings")?;
    app.refuse("GET", "/api/state", Value::Null, "local");
    send(&app.app, get("/"), "", StatusCode::OK);
    Ok(())
}

#[test]
fn reject_public_directories_and_linked_libraries() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let home = tempdir()?;
    let directory = home.path().join(".needhound");
    fs::create_dir(&directory)?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755))?;
    assert!(private_library(&directory).is_err());
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
    drop(private_library(&directory)?);
    fs::hard_link(
        directory.join("needhound.sqlite3"),
        home.path().join("alias"),
    )?;
    assert!(private_library(&directory).is_err());
    Ok(())
}
