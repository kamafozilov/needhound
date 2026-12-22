use needhound::{
    Record,
    packet::{Item, ItemState},
};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub(crate) const LIMIT: u64 = 64 * 1024;
pub(crate) const SOURCES: [&str; 4] = ["README.md", "Cargo.toml", "package.json", "pyproject.toml"];

#[derive(Default, Serialize)]
pub struct Snapshot {
    pub used: Vec<String>,
    pub skipped: Vec<String>,
    pub facts: Vec<String>,
    #[serde(skip)]
    pub items: Vec<Item>,
    #[serde(skip)]
    pub rules: Vec<needhound::schedule::Rule>,
}

impl Snapshot {
    pub(crate) fn add(&mut self, name: &str, bytes: &[u8]) -> bool {
        let Some(fact) = extract(name, bytes) else {
            return false;
        };
        self.used.push(name.into());
        self.facts.push(fact);
        self.items.extend(items(name, bytes));
        true
    }
}

pub(crate) fn items(file: &str, bytes: &[u8]) -> Vec<Item> {
    extract(file, bytes)
        .iter()
        .filter_map(|fact| fact.split_once(": "))
        .map(|(id, text)| Item {
            id: id.into(),
            file: file.into(),
            heading: None,
            text: text.into(),
            state: ItemState::New,
        })
        .collect()
}

pub(crate) fn earlier_key(
    project: &str,
    facts: &[String],
    github: bool,
) -> serde_json::Result<[u8; 32]> {
    let draft = format!(
        "Suggest one project improvement based on these observations. Compare it with an existing solution and explain the remaining gap. If evidence is insufficient, say what is missing.\n\n{}",
        facts.join("\n")
    );
    let evidence = facts
        .iter()
        .filter_map(|fact| fact.split_once(": "))
        .map(|(id, text)| Record {
            id: id.into(),
            text: text.into(),
            url: String::new(),
            heading: None,
        })
        .collect::<Vec<_>>();
    #[derive(Serialize)]
    struct Context<'a> {
        project_id: &'a str,
        draft: String,
    }
    let context = Context {
        project_id: project,
        draft,
    };
    let kind = if github { "github-v1" } else { "local-v1" };
    let inputs = serde_json::to_vec(&(kind, context, evidence))?;
    Ok(Sha256::digest(inputs).into())
}

pub(crate) fn extract(name: &str, bytes: &[u8]) -> Option<String> {
    let text = str::from_utf8(bytes)
        .ok()?
        .trim_start_matches('\u{feff}')
        .trim();
    if text.is_empty() || text.chars().any(|c| c.is_control() && !c.is_whitespace()) {
        return None;
    }
    match name {
        "README.md" => {
            let mut fact = format!("README.md: word count {}.", text.split_whitespace().count());
            let mut mentions = Vec::new();
            for word in [
                "Installation",
                "Setup",
                "Usage",
                "Configuration",
                "Testing",
                "Deployment",
                "Troubleshooting",
                "API",
                "CLI",
                "CI",
                "cache",
                "database",
                "Docker",
                "authentication",
                "monitoring",
            ] {
                if text
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| w.eq_ignore_ascii_case(word))
                {
                    mentions.push(word);
                }
            }
            if !mentions.is_empty() {
                fact.push_str(&format!(" Mentions: {}.", mentions.join(", ")));
            }
            Some(fact)
        }
        "package.json" => {
            let package: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(text).ok()?;
            let deps = package.get("dependencies").and_then(|v| v.as_object());
            let scripts = package.get("scripts").and_then(|v| v.as_object());
            let mut fact = format!(
                "package.json: dependencies: {}. Scripts: {}.",
                deps.map_or(0, |d| d.len()),
                scripts.map_or(0, |s| s.len())
            );
            if scripts.is_some_and(|s| s.get("test").is_some_and(|value| value.is_string())) {
                fact.push_str(" A test script is defined.");
            }
            Some(fact)
        }
        "Cargo.toml" => {
            let manifest: toml::Table = toml::from_str(text).ok()?;
            let kind = if manifest.contains_key("workspace") {
                "workspace"
            } else if manifest.contains_key("package") {
                "package"
            } else {
                return None;
            };
            let dependencies = manifest
                .get("dependencies")
                .and_then(|v| v.as_table())
                .map_or(0, |d| d.len());
            Some(format!(
                "Cargo.toml: Rust {kind}. Top-level dependencies: {dependencies}."
            ))
        }
        "pyproject.toml" => {
            let manifest: toml::Table = toml::from_str(text).ok()?;
            let tools = manifest
                .get("tool")
                .and_then(|v| v.as_table())
                .map_or(0, |t| t.len());
            let deps = manifest
                .get("project")
                .and_then(|p| p.get("dependencies"))
                .and_then(|d| d.as_array());
            let mut fact = format!("pyproject.toml: Python. Tool sections: {tools}.");
            if let Some(deps) = deps {
                fact.push_str(&format!(" Project dependencies: {}.", deps.len()));
            }
            Some(fact)
        }
        _ => None,
    }
}

#[test]
fn results_from_before_evidence_items_are_still_recognised() {
    let facts = ["README.md: word count 2. Mentions: CI.".to_owned()];
    let hex = |github| {
        earlier_key("p1", &facts, github)
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    assert_eq!(
        hex(false),
        "ac556c57fc8d2fccf856b6582489ba597173ca66da081755b2eccaf2a8424a3c"
    );
    assert_eq!(
        hex(true),
        "1c7a4e8a8be11d07abb576d5542bc8fbeb05858bd709295dc1e47df732b40d21"
    );
}
