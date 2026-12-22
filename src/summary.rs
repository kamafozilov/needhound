use needhound::{
    Record,
    packet::{Item, ItemState},
};
use serde::Serialize;
use sha2::{Digest, Sha256};

mod manifest;
mod passages;
pub(crate) mod secrets;
#[cfg(test)]
mod tests;

/// The longest text of one item, in bytes.
pub(crate) const LONGEST: usize = 2000;
/// More items than a person can look through. The read says that the rest is left out.
const MOST: usize = 500;

pub(crate) const LIMIT: u64 = 64 * 1024;
pub(crate) const SOURCES: [&str; 4] = ["README.md", "Cargo.toml", "package.json", "pyproject.toml"];

/// `false`, or why nobody can select this file.
pub(crate) fn reason<S: serde::Serializer>(
    unavailable: &Option<&'static str>,
    to: S,
) -> Result<S::Ok, S::Error> {
    match unavailable {
        Some(reason) => to.serialize_str(reason),
        None => to.serialize_bool(false),
    }
}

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
    /// Keeps what one file offers, or says why it offers nothing.
    pub(crate) fn add(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        if bytes.trim_ascii().is_empty() {
            return Err("empty");
        }
        let fact = match extract(name, bytes) {
            Some(fact) => fact,
            None if plain(bytes).is_none() => return Err("not plain text"),
            None if name == "package.json" => return Err("not valid JSON"),
            None => return Err("not valid TOML"),
        };
        let items = items(name, bytes);
        if items.is_empty() {
            return Err("no text to choose from");
        }
        self.used.push(name.into());
        self.facts.push(fact);
        if items.len() == MOST {
            let left = format!("{name}: everything after the first {MOST} items");
            self.skipped.push(left);
        }
        self.items.extend(items);
        Ok(())
    }
}

fn plain(bytes: &[u8]) -> Option<String> {
    let text = str::from_utf8(bytes)
        .ok()?
        .trim_start_matches('\u{feff}')
        .trim();
    let binary = text.chars().any(|c| c.is_control() && !c.is_whitespace());
    (!text.is_empty() && !binary).then(|| text.replace("\r\n", "\n").replace('\r', "\n"))
}

/// Every piece of text that a person may choose to share from one file. An item that nobody can choose
/// keeps its place and its heading, but not its text.
pub(crate) fn items(file: &str, bytes: &[u8]) -> Vec<Item> {
    let Some(text) = plain(bytes) else {
        return vec![];
    };
    let mut items = Vec::new();
    let mut offer = |id: String, heading: String, text: String, secret: bool| {
        let state = if secret {
            ItemState::Secret
        } else if secrets::hidden(&text) {
            ItemState::Unavailable
        } else {
            ItemState::New
        };
        items.push(Item {
            id: format!("{file}#{id}"),
            file: file.into(),
            heading: Some(heading),
            text: if state == ItemState::New {
                text
            } else {
                String::new()
            },
            state,
        });
    };
    if file == "README.md" {
        let mut number = 0;
        for passage in passages::passages(&text) {
            let heading = match passage.heading {
                None => "Start of the file".into(),
                Some(heading) if secrets::found(&heading) || secrets::hidden(&heading) => {
                    "Heading left out".into()
                }
                Some(heading) => short(heading),
            };
            let secret = passage.key || secrets::found(&passage.text);
            // A secret that is cut in two would no longer look like one.
            let pieces = if secret {
                vec![passage.text]
            } else {
                pieces(&passage.text)
            };
            for piece in pieces {
                number += 1;
                offer(number.to_string(), heading.clone(), piece, secret);
            }
        }
        items.truncate(MOST);
        return items;
    }
    let parts = match file {
        "Cargo.toml" => manifest::cargo(&text),
        "package.json" => manifest::package(&text),
        "pyproject.toml" => manifest::python(&text),
        _ => None,
    };
    for part in parts.unwrap_or_default() {
        let secret = secrets::found(&part.text);
        let pieces = if secret {
            vec![part.text]
        } else {
            pieces(&part.text)
        };
        for (at, piece) in pieces.into_iter().enumerate() {
            let id = match at {
                0 => part.id.to_owned(),
                at => format!("{}-{}", part.id, at + 1),
            };
            offer(id, part.heading.into(), piece, secret);
        }
    }
    items
}

fn short(heading: String) -> String {
    if heading.chars().count() <= 120 {
        return heading;
    }
    let cut = heading.chars().take(119).collect::<String>();
    format!("{}…", cut.trim_end())
}

/// Cuts a long text at the best place: before a line that is not indented, then at a line, a sentence, a word.
fn pieces(text: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while rest.len() > LONGEST {
        let window = &rest[..rest.floor_char_boundary(LONGEST)];
        let late = |at: &usize| *at >= LONGEST / 4;
        let cut = window
            .rmatch_indices('\n')
            .map(|(at, _)| at)
            .filter(late)
            .find(|at| !rest[at + 1..].starts_with([' ', '\t', '\n', '}', ')', ']']))
            .or_else(|| window.rfind('\n').filter(late))
            .or_else(|| window.rfind(". ").map(|at| at + 1).filter(late))
            .or_else(|| window.rfind(", ").map(|at| at + 1).filter(late))
            .or_else(|| window.rfind(' ').filter(late))
            .unwrap_or(window.len());
        pieces.push(rest[..cut].trim_end().to_owned());
        rest = rest[cut..].trim_start_matches('\n');
        if !rest.starts_with("  ") {
            rest = rest.trim_start();
        }
    }
    pieces.push(rest.to_owned());
    pieces.retain(|piece| !piece.is_empty());
    pieces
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
