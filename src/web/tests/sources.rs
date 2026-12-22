use super::*;
use crate::public::{Endpoint, Error};
use serde_json::json;

pub(super) const PATH: &str = "/search/issues?q=%22webhook%20retries%22%20is%3Aissue%20is%3Aopen%20is%3Apublic%20in%3Atitle%2Cbody&per_page=10";
pub(super) const ASK: &str = "/api/v1/search?query=webhook%20retries&tags=ask_hn&hitsPerPage=20&typoTolerance=false&attributesToRetrieve=title,story_text,created_at_i,author,_tags&attributesToHighlight=%5B%5D";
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

pub(super) fn post(n: u64, title: &str, text: &str) -> Value {
    json!({
        "objectID": n.to_string(), "title": title, "story_text": text,
        "created_at_i": 1_797_163_200 + n, "author": format!("profile-marker-{n}"),
        "_tags": ["story", format!("author_profile-marker-{n}"), format!("story_{n}"), "ask_hn"]
    })
}

pub(super) fn fixture(
    mode: String,
    log: impl Fn(&str) + Send + Sync + 'static,
) -> Box<crate::discover::Fetch> {
    Box::new(move |endpoint, path| {
        log(path);
        if mode == "down" {
            return Err(Error::Unavailable);
        }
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
                if mode == "updated" {
                    second["title"] = json!("Webhook retries still fail after a timeout");
                }
                json!({"incomplete_results":mode == "incomplete","items":[
                    copy, copy, second,
                    issue(41, "Webhook retries drop custom headers", "The manual replay drops our signature and the receiver rejects the request. The log includes <img src='https://elsewhere.invalid/'>"),
                    issue(47, "Inspect webhook retries before delivery", "Replaying the last request triggers a real payment. Relay shows headers but its replay always sends the event. Is there a dry run?"),
                    {"pull_request":null,"title":"PR marker"},
                    {"state":"closed","title":"Closed marker"}
                ]})
            }
            (Endpoint::Ask, path) => {
                match mode.as_str() {
                    "interrupt" => std::thread::park(),
                    "offline" => return Err(Error::Unavailable),
                    "ask_limited" => return Err(Error::Limited),
                    "ask_moved" => return Err(Error::NotPublic),
                    "ask_text" => return Ok(b"<html>Down for repairs</html>".into()),
                    _ => {}
                }
                if path.contains("unrelated") {
                    return Ok(json!({"hits":[]}).to_string().into_bytes());
                }
                assert_eq!(path, ASK);
                let mut hits = vec![
                    post(
                        5,
                        "Ask HN: How do you test webhook retries safely?",
                        &COPY.to_lowercase(),
                    ),
                    post(
                        5,
                        "Ask HN: How do you test webhook retries safely?",
                        &COPY.to_lowercase(),
                    ),
                    post(
                        6,
                        "Ask HN: Can I trace webhook retries across queues?",
                        "Three workers log the same request with different IDs. I can&#x27;t follow the chain.",
                    ),
                    post(7, "Show HN: webhook retries", "Try it"),
                    post(
                        11,
                        "Ask HN: Delayed webhook retries",
                        "See https://github.com/example/relay/issues/19",
                    ),
                    post(
                        12,
                        "Ask HN: What do you use for payments?",
                        &format!(
                            "One webhook.<p>{}<p>No retries.",
                            "Another subject. ".repeat(30)
                        ),
                    ),
                ];
                match mode.as_str() {
                    "removed" => hits.retain(|hit| hit["objectID"] != "5"),
                    "ask_many" => {
                        hits = (1..=21)
                            .map(|n| post(n, "Ask HN: Webhook retries?", ""))
                            .collect()
                    }
                    "ask_comment" => hits[2]["_tags"] = json!(["comment"]),
                    "ask_id" => hits[2]["objectID"] = json!("6/../../elsewhere"),
                    "ask_time" => hits[2]["created_at_i"] = json!("yesterday"),
                    _ => {}
                }
                json!({"hits":hits})
            }
            (Endpoint::Blob, _) => panic!("unexpected request"),
        };
        Ok(data.to_string().into_bytes())
    })
}
