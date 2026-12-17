use anyhow::Result;
use needhound::{GitHubRevision, Library, Record};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

pub(crate) const LIMIT: u64 = 64 * 1024;
pub(crate) const SOURCES: [&str; 4] = ["README.md", "Cargo.toml", "package.json", "pyproject.toml"];

#[derive(Serialize)]
pub struct Snapshot {
    pub used: Vec<String>,
    pub skipped: Vec<String>,
    pub facts: Vec<String>,
    pub draft: String,
    #[cfg(target_os = "linux")]
    #[serde(skip)]
    pub rules: Vec<needhound::schedule::Rule>,
}

impl Snapshot {
    pub fn new(used: Vec<String>, facts: Vec<String>, skipped: Vec<String>) -> Self {
        let draft = if facts.is_empty() {
            String::new()
        } else {
            format!(
                "Suggest one project improvement based on these observations. Compare it with an existing solution and explain the remaining gap. If evidence is insufficient, say what is missing.\n\n{}",
                facts.join("\n")
            )
        };
        Snapshot {
            used,
            skipped,
            facts,
            draft,
            #[cfg(target_os = "linux")]
            rules: vec![],
        }
    }
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub project_id: String,
    pub draft: String,
}

impl Context {
    pub fn inputs(&self, facts: &[String], github: bool) -> Result<(Vec<Record>, [u8; 32])> {
        let evidence = facts
            .iter()
            .filter(|fact| self.draft.lines().any(|line| line == *fact))
            .filter_map(|fact| {
                let (id, text) = fact.split_once(": ")?;
                Some(Record {
                    id: id.into(),
                    text: text.into(),
                    url: String::new(),
                })
            })
            .collect::<Vec<_>>();
        let kind = if github { "github-v1" } else { "local-v1" };
        let inputs = serde_json::to_vec(&(kind, self, &evidence))?;
        Ok((evidence, Sha256::digest(inputs).into()))
    }
}

pub struct Link {
    #[cfg(target_os = "linux")]
    pub started: std::time::SystemTime,
    pub id: String,
    pub facts: Vec<String>,
    pub github: Option<GitHubRevision>,
    pub library: Arc<Mutex<Library>>,
}

impl Link {
    pub fn recorded(&self, draft: &str) -> Result<Option<String>> {
        let context = Context {
            project_id: self.id.clone(),
            draft: draft.into(),
        };
        let (_, key) = context.inputs(&self.facts, self.github.is_some())?;
        self.library.lock().unwrap().recorded(&self.id, &key)
    }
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
