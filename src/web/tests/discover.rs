use super::*;
use crate::public::{Endpoint, Error};
use crate::web::discover::with_sources;
use serde_json::json;

const API: &str = "/api/discover";
const BODY: &str = r#"{"topic":"webhook retries","retry":false}"#;
const PATH: &str = "/search/issues?q=%22webhook%20retries%22%20is%3Aissue%20is%3Aopen%20is%3Apublic%20in%3Atitle%2Cbody&sort=created&order=desc&per_page=10";
const COPY: &str = "I replay a webhook from staging and send a second receipt to the customer.";

fn issue(n: u64, title: &str, body: &str) -> Value {
    json!({
        "id": n + 100, "number": n, "title": title, "body": body, "state":"open",
        "created_at": "2026-12-12T12:00:00Z", "user":{"login":"profile-marker"},
        "url": format!("https://api.github.com/repos/example/relay/issues/{n}"),
        "repository_url": "https://api.github.com/repos/example/relay",
        "html_url": format!("https://github.com/example/relay/issues/{n}")
    })
}

fn fixture(
    mode: String,
    log: impl Fn(&str) + Send + Sync + 'static,
) -> Box<crate::discover::Fetch> {
    Box::new(move |endpoint, path| {
        log(path);
        let data = match (endpoint, path) {
            (Endpoint::GitHub, path) => {
                if mode == "limited" {
                    return Err(Error::Limited);
                }
                if path.contains("unrelated") {
                    return Ok(json!({"incomplete_results":false,"items":[]})
                        .to_string()
                        .into_bytes());
                }
                assert_eq!(path, PATH);
                let copy = issue(19, "Webhook retries send two receipts", COPY);
                let mut second = issue(
                    34,
                    "Webhook retries stop after a timeout",
                    "Our worker loses the payload after the first timeout. We have to ask the sender to run the entire export again.",
                );
                if mode == "unsafe" {
                    second["html_url"] = json!("https://elsewhere.invalid/");
                }
                json!({"incomplete_results":mode == "incomplete","items":[
                    copy, copy, second,
                    issue(41, "Webhook retries drop custom headers", "The manual replay drops our signature and the receiver rejects the request. The log includes <img src='https://elsewhere.invalid/'>"),
                    issue(47, "Inspect webhook retries before delivery", "Replaying the last request triggers a real payment. Relay shows headers but its replay always sends the event. Is there a dry run?"),
                    {"pull_request":null,"title":"PR marker"},
                    {"state":"closed","title":"Closed marker"}
                ]})
            }
            (Endpoint::Ask, "/v0/askstories.json") => {
                if mode == "interrupt" {
                    std::thread::park();
                }
                json!([5, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16])
            }
            (Endpoint::Ask, "/v0/item/5.json") => {
                if mode == "offline" {
                    return Err(Error::Unavailable);
                }
                if mode == "removed" {
                    Value::Null
                } else {
                    json!({"id":5,"type":"story","title":"Ask HN: How do you test webhook retries safely?",
                        "time":1797163200,"text":format!("<p>{}</p>", COPY.to_lowercase()),"by":"profile-marker"})
                }
            }
            (Endpoint::Ask, "/v0/item/6.json") => json!({"id":6,"type":"story","time":1797249600,
                "title":"Ask HN: Can I trace webhook retries across queues?",
                "text":"<p>Three workers log the same request with different IDs. I can&#x27;t follow the chain.</p>"}),
            (Endpoint::Ask, "/v0/item/7.json") => {
                json!({"id":7,"type":"story","title":"Show HN: webhook retries"})
            }
            (Endpoint::Ask, "/v0/item/8.json") => json!({"id":8,"type":"comment"}),
            (Endpoint::Ask, "/v0/item/9.json") => json!({"id":9,"deleted":true}),
            (Endpoint::Ask, "/v0/item/10.json") => json!({"id":10,"dead":true}),
            (Endpoint::Ask, "/v0/item/11.json") => json!({"id":11,"type":"story","time":1797163200,
                "title":"Ask HN: Delayed webhook retries", "text":"See https://github.com/example/relay/issues/19"}),
            (
                Endpoint::Ask,
                "/v0/item/12.json" | "/v0/item/13.json" | "/v0/item/14.json" | "/v0/item/15.json",
            ) => Value::Null,
            _ => panic!("unexpected request"),
        };
        Ok(data.to_string().into_bytes())
    })
}

fn write(method: &str, token: &str) -> request::Builder {
    Request::builder()
        .uri(API)
        .method(method)
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header(SESSION, token)
        .header("content-type", "application/json")
}

#[test]
fn only_exact_review_can_read_public_sources_once() -> Result<()> {
    let dir = tempdir()?;
    let mut library = Library::open(dir.path())?;
    library.link_folder(
        "private",
        &dir.path().join("private-marker"),
        &["README.md"],
    )?;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let app = with_sources(
        HOST,
        library,
        fixture("complete".into(), move |path| {
            log.lock().unwrap().push(path.to_string())
        }),
    )?;
    let token = token(&app);
    assert_eq!(
        send(&app, get(API).header(SESSION, &token), "", StatusCode::OK),
        "[]"
    );
    for path in ["/api/project", "/api/share", "/api/return", "/api/ideas"] {
        send(
            &app,
            get(path).header(SESSION, &token),
            "",
            StatusCode::NOT_FOUND,
        );
    }
    for topic in [
        "",
        "   ",
        "\" repo:secret",
        "foo\nbar",
        "a/b",
        "https://elsewhere.invalid",
        "x&sort=x",
        &"a".repeat(65),
    ] {
        send(
            &app,
            write("PUT", &token),
            &json!({"topic":topic,"retry":false}).to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
        );
    }
    let review = || send(&app, write("PUT", &token), BODY, StatusCode::OK);
    let plan = review();
    assert!(
        plan.contains("is:issue is:open is:public in:title,body")
            && !plan.contains("private-marker")
    );
    send(&app, write("POST", "other"), &plan, StatusCode::FORBIDDEN);
    send(
        &app,
        write("POST", &token).header("origin", "https://elsewhere.invalid"),
        &plan,
        StatusCode::FORBIDDEN,
    );
    send(
        &app,
        write("POST", &token),
        &plan.replace("is:issue", "is:pr"),
        StatusCode::CONFLICT,
    );
    send(&app, write("POST", &token), &plan, StatusCode::CONFLICT);
    send(
        &app,
        write("DELETE", &token),
        &review(),
        StatusCode::NO_CONTENT,
    );
    send(&app, write("POST", &token), &plan, StatusCode::CONFLICT);
    assert!(calls.lock().unwrap().is_empty());
    send(
        &app,
        write("POST", &token),
        &review(),
        StatusCode::NO_CONTENT,
    );
    send(&app, write("POST", &token), &plan, StatusCode::CONFLICT);
    assert_eq!(calls.lock().unwrap().len(), 13);
    let view = send(
        &app,
        get("/api/discover/webhook%20retries").header(SESSION, &token),
        "",
        StatusCode::OK,
    );
    assert!(!view.contains("marker"));
    let result: Value = serde_json::from_str(&view)?;
    let leads = result["complete"]["leads"].as_array().unwrap();
    assert_eq!(leads.len(), 5);
    assert!(leads.iter().any(|g| g.as_array().unwrap().len() == 3));
    Ok(())
}

#[test]
fn bad_pages_never_replace_a_complete_search() -> Result<()> {
    let dir = tempdir()?;
    for mode in ["complete", "incomplete", "unsafe", "offline", "removed"] {
        let app = with_sources(
            HOST,
            Library::open(dir.path())?,
            fixture(mode.into(), |_| {}),
        )?;
        let token = token(&app);
        let plan = send(&app, write("PUT", &token), BODY, StatusCode::OK);
        send(&app, write("POST", &token), &plan, StatusCode::NO_CONTENT);
        let search = Library::open(dir.path())?.search("webhook retries")?;
        assert!(!search.unchanged);
        assert_eq!(
            search.partial.is_none(),
            matches!(mode, "complete" | "removed")
        );
        assert_eq!(
            search.complete.unwrap().ask.unwrap().reports.len(),
            if mode == "removed" { 2 } else { 3 }
        );
    }
    Ok(())
}

#[test]
#[ignore = "loopback fixture for tests/browser.py"]
fn serve_fixture() -> Result<()> {
    use std::io::Write;
    let Ok(mode) = std::env::var("NEEDHOUND_BROWSER_FIXTURE") else {
        return Ok(());
    };
    let library = Library::open(&std::env::current_dir()?.join(".needhound"))?;
    let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.set_nonblocking(true)?;
    let fetch = fixture(mode, |path| {
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("requests")
            .unwrap();
        writeln!(log, "{path}").unwrap();
    });
    let app = with_sources(&socket.local_addr()?.to_string(), library, fetch)?;
    listen(socket, app)
}
