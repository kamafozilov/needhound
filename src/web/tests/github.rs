use super::*;
use crate::github::tests::{COMMIT, fixture};

const PROJECT: &str = "/api/project";

fn write(method: &str, session: &str) -> request::Builder {
    Request::builder()
        .method(method)
        .uri(PROJECT)
        .header("host", HOST)
        .header("content-type", "application/json")
        .header(SESSION, session)
        .header("origin", ORIGIN)
}

#[test]
fn cancel_before_or_after_metadata_never_reads_a_blob_or_links() -> Result<()> {
    for check in [false, true] {
        let home = tempdir()?;
        let data = home.path().join("data");
        let (target, calls) = fixture(false);
        let app = project::github(HOST, target, data.clone())?;
        let session = token(&app);
        let scope = get(PROJECT).header(SESSION, &session);
        assert_eq!(
            send(&app, scope, "", StatusCode::OK),
            r#"{"repository":"example/tide"}"#
        );
        send(&app, write("PUT", "other"), "", StatusCode::FORBIDDEN);
        send(
            &app,
            write("PUT", &session).header("origin", "https://invalid.example"),
            "",
            StatusCode::FORBIDDEN,
        );
        send(
            &app,
            write("POST", &session),
            r#"{"files":["README.md"]}"#,
            StatusCode::UNPROCESSABLE_ENTITY,
        );
        assert!(calls.lock().unwrap().is_empty());
        if check {
            let review = send(&app, write("PUT", &session), "", StatusCode::OK);
            assert!(
                review.contains(COMMIT) && !review.contains(".env") && !review.contains("marker")
            );
            send(&app, write("PUT", &session), "", StatusCode::GONE);
            for body in [
                serde_json::json!({"files":["README.md"]}),
                serde_json::json!({"files":["README.md"],"commit":"other"}),
                serde_json::json!({"files":["README.md"],"commit":COMMIT,"repository":"other"}),
                serde_json::json!({"files":["package.json"],"commit":COMMIT}),
            ] {
                send(
                    &app,
                    write("POST", &session),
                    &body.to_string(),
                    StatusCode::UNPROCESSABLE_ENTITY,
                );
            }
        }
        send(&app, write("DELETE", &session), "", StatusCode::NO_CONTENT);
        send(&app, write("PUT", &session), "", StatusCode::GONE);
        send(
            &app,
            write("POST", &session),
            r#"{"files":["README.md"]}"#,
            StatusCode::GONE,
        );
        assert_eq!(calls.lock().unwrap().len(), if check { 3 } else { 0 });
        assert!(!data.exists());
    }
    Ok(())
}

#[test]
fn second_blob_failure_discards_the_whole_read() -> Result<()> {
    let home = tempdir()?;
    let data = home.path().join("data");
    let (target, calls) = fixture(true);
    let app = project::github(HOST, target, data.clone())?;
    let session = token(&app);
    send(&app, write("PUT", &session), "", StatusCode::OK);
    let body = serde_json::json!({"commit":COMMIT,"files":["README.md","Cargo.toml"]});
    send(
        &app,
        write("POST", &session),
        &body.to_string(),
        StatusCode::TOO_MANY_REQUESTS,
    );
    send(
        &app,
        write("POST", &session),
        &body.to_string(),
        StatusCode::GONE,
    );
    assert_eq!(calls.lock().unwrap().len(), 5);
    assert!(!data.exists());
    Ok(())
}

#[test]
#[ignore = "loopback fixture for tests/browser.py"]
fn serve_fixture() -> Result<()> {
    let directory = std::env::current_dir()?.join(".needhound");
    let Ok(mode) = std::env::var("NEEDHOUND_BROWSER_FIXTURE") else {
        return Ok(());
    };
    let (target, _) = fixture(mode == "limited");
    let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.set_nonblocking(true)?;
    let app = project::github(&socket.local_addr()?.to_string(), target, directory)?;
    listen(socket, app)
}
