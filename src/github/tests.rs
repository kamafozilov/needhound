use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;

pub const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";
const README: &str = "292066479069dfcd748722149072a67fe508bf22";
const MANIFEST: &str = "264f58c7698faaf0d5f9df77590571c2a912555e";
const TEXT: &[u8] = b"CI cache. <script>private-marker</script>";
const CARGO: &[u8] = b"[package]\nname=\"private-marker\"";

type Calls = Arc<Mutex<Vec<String>>>;

pub const UPDATED: &str = "3333333333333333333333333333333333333333";

pub fn scheduled(mode: String, log: impl Fn(&str) + Send + Sync + 'static) -> Target {
    let (target, _) = fixture(false);
    let fetch = move |path: &str, raw: bool| {
        log(path);
        let bytes = if mode == "next" {
            b"Testing the database private-marker".as_slice()
        } else {
            b"Deployment with Docker private-marker".as_slice()
        };
        let hash = Sha1::new()
            .chain_update(format!("blob {}\0", bytes.len()))
            .chain_update(bytes)
            .finalize();
        let sha = hash.iter().map(|b| format!("{b:02x}")).collect::<String>();
        if raw {
            if mode == "limited" {
                return Err(Error::Limited);
            }
            if path == format!("/repositories/42/git/blobs/{sha}") {
                return Ok(if mode == "invalid" {
                    TEXT.to_vec()
                } else {
                    bytes.to_vec()
                });
            }
            return (target.fetch)(path, true);
        }
        let lookup = if path == "/repos/Example/tide" {
            "/repos/example/tide"
        } else {
            path
        };
        let mut response: Value = serde_json::from_slice(&(target.fetch)(lookup, false)?).unwrap();
        if path.starts_with("/repos/") {
            match mode.as_str() {
                "private" => response["private"] = json!(true),
                "replacement" => response["id"] = json!(77),
                "branch" => response["default_branch"] = json!("next"),
                "rename" => response["full_name"] = json!("Example/Tide"),
                _ => {}
            }
        } else if path.contains("/branches/") {
            response["commit"]["sha"] = json!(UPDATED);
        } else if mode == "missing" {
            response["tree"][0]["mode"] = json!("120000");
        } else if mode != "same" {
            response["tree"][0]["size"] = json!(bytes.len());
            response["tree"][0]["sha"] = json!(sha);
        }
        Ok(response.to_string().into_bytes())
    };
    Target {
        repository: "Example/tide".into(),
        fetch: Box::new(fetch),
    }
}

pub fn logged(input: &str, log: impl Fn(&str) + Send + Sync + 'static) -> anyhow::Result<Target> {
    let mut target = Target::new(input)?;
    let (fixed, _) = fixture(false);
    target.fetch = Box::new(move |path, raw| {
        log(path);
        (fixed.fetch)(
            &path.replace("/repos/Example/tide", "/repos/example/tide"),
            raw,
        )
    });
    Ok(target)
}

pub fn failing(error: impl Fn() -> Option<Error> + Send + Sync + 'static) -> Target {
    let (mut target, _) = fixture(false);
    let fetch = target.fetch;
    target.fetch = Box::new(move |path, raw| match error() {
        Some(error) => Err(error),
        None => fetch(path, raw),
    });
    target
}

pub fn fixture(fail: bool) -> (Target, Calls) {
    let calls = Calls::default();
    let log = calls.clone();
    let fetch = move |path: &str, raw: bool| {
        log.lock().unwrap().push(path.into());
        if raw {
            if path == format!("/repositories/42/git/blobs/{README}") {
                return Ok(TEXT.to_vec());
            }
            assert_eq!(path, format!("/repositories/42/git/blobs/{MANIFEST}"));
            return if fail {
                Err(Error::Limited)
            } else {
                Ok(CARGO.to_vec())
            };
        }
        let body = match path {
            "/repos/example/tide" => json!({
                "id":42, "full_name":"Example/tide", "default_branch":"main",
                "private":false, "visibility":"public", "url":"https://invalid.example/",
            }),
            "/repositories/42/branches/main" => json!({
                "name":"main", "commit":{"sha":COMMIT,"commit":{"tree":{"sha":TREE}}}
            }),
            _ => {
                assert_eq!(path, format!("/repositories/42/git/trees/{TREE}"));
                json!({"sha":TREE,"truncated":false,"tree":[
                    {"path":"README.md","mode":"100644","type":"blob","size":TEXT.len(),"sha":README},
                    {"path":"Cargo.toml","mode":"100644","type":"blob","size":CARGO.len(),"sha":MANIFEST},
                    {"path":"package.json","mode":"120000","type":"blob","size":5,"sha":README},
                    {"path":"pyproject.toml","mode":"100644","type":"blob","size":65537,"sha":README},
                    {"path":".env","mode":"100644","type":"blob","size":5,"sha":README}
                ]})
            }
        };
        Ok(body.to_string().into_bytes())
    };
    (
        Target {
            repository: "example/tide".into(),
            fetch: Box::new(fetch),
        },
        calls,
    )
}

#[test]
fn only_a_clean_github_repository_is_a_target() {
    for name in ["example/tide", "https://github.com/example/tide"] {
        assert_eq!(Target::new(name).unwrap().repository, "example/tide");
    }
    for name in [
        "",
        "../repo",
        "owner/..",
        "owner/%2f",
        "owner/./repo",
        "owner/a#b",
        "owner/repo?token=x",
        "owner/repo\n",
        "owner/repo/branch",
        "git@github.com:owner/repo",
        "https://example.org/a/b",
        "https://user:pass@github.com/a/b",
        "http://github.com/a/b",
        "https://github.com:443/a/b",
        "https://github.com/a/b/",
    ] {
        assert!(Target::new(name).is_err(), "{name}");
    }
}

#[test]
fn private_mismatched_or_incomplete_metadata_stops_before_any_content() {
    for (key, value, count) in [
        ("/private", json!(true), 1),
        ("/visibility", json!("internal"), 1),
        ("/full_name", json!("different/repo"), 1),
        ("/default_branch", json!("../outside"), 1),
        ("/commit/sha", json!("abc"), 2),
        ("/commit/commit/tree/sha", json!("/other"), 2),
        ("/truncated", json!(true), 3),
        ("/tree/0/sha", json!("https://example.org/"), 3),
        ("/tree/1/path", json!("README.md"), 3),
    ] {
        let (mut target, calls) = fixture(false);
        let fetch = target.fetch;
        target.fetch = Box::new(move |path, raw| {
            assert!(!raw);
            let mut body: Value = serde_json::from_slice(&fetch(path, raw)?).unwrap();
            if let Some(slot) = body.pointer_mut(key) {
                *slot = value.clone();
            }
            Ok(body.to_string().into_bytes())
        });
        assert!(target.check().is_err(), "{key}");
        assert_eq!(calls.lock().unwrap().len(), count);
    }
}

#[test]
fn exact_selection_and_git_object_must_match() {
    let (target, calls) = fixture(false);
    let mut review = target.check().unwrap();
    for name in ["package.json", "pyproject.toml", "src/lib.rs", ".env"] {
        assert!(!review.accepts(&[name.into()]));
    }
    assert!(!review.accepts(&[]));
    assert!(!review.accepts(&["README.md".into(), "README.md".into()]));
    assert_eq!(calls.lock().unwrap().len(), 3);
    let readme = ["README.md".into()];
    let preview = review.read(&readme).unwrap();
    assert_eq!(preview.used, ["README.md"]);
    assert_eq!(calls.lock().unwrap().len(), 4);
    assert!(preview.facts[0].contains("CI, cache"));
    assert!(!preview.facts.join("").contains("marker"));
    review.fetch = Box::new(|_, _| Ok(vec![b'a'; TEXT.len()]));
    assert!(matches!(review.read(&readme), Err(Error::Invalid)));
}
