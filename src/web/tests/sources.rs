use super::*;
use crate::public::{Endpoint, Error};
use serde_json::json;

pub(super) const PATH: &str = "/search/issues?q=%22webhook%20retries%22%20is%3Aissue%20is%3Aopen%20is%3Apublic%20in%3Atitle%2Cbody&sort=created&order=desc&per_page=10";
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
