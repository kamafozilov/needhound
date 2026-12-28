//! What a manifest offers: the name and description, dependency names with their versions, script names and
//! tool names. Never a command, a path or an address.

use serde_json::{Map, Value};

pub(super) struct Part {
    pub(super) id: &'static str,
    pub(super) heading: &'static str,
    pub(super) text: String,
}

const ABOUT: (&str, &str) = ("about", "Name and description");
const DEPENDENCIES: (&str, &str) = ("dependencies", "Dependencies");
const DEVELOPMENT: (&str, &str) = ("dev-dependencies", "Development dependencies");

fn parts<const N: usize>(found: [((&'static str, &'static str), Option<String>); N]) -> Vec<Part> {
    found
        .into_iter()
        .filter_map(|((id, heading), text)| {
            text.filter(|text| !text.is_empty())
                .map(|text| Part { id, heading, text })
        })
        .collect()
}

fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn about(name: Option<&str>, description: Option<&str>) -> Option<String> {
    let known = [name, description].into_iter().flatten().map(line);
    let known = known.filter(|text| !text.is_empty()).collect::<Vec<_>>();
    (!known.is_empty()).then(|| known.join(". "))
}

fn names<'a>(names: impl Iterator<Item = &'a String>) -> String {
    names.map(|name| line(name)).collect::<Vec<_>>().join(", ")
}

/// A version stays as it is written. An address or a path is only named as one.
fn dependency(name: &str, version: Option<&str>) -> String {
    let name = line(name);
    match version.map(line).as_deref() {
        None | Some("") => name,
        Some(version) if version.starts_with("npm:") => format!("{name} {version}"),
        Some(version) if version.starts_with("workspace:") => format!("{name} (workspace)"),
        Some(version) if version.contains(['/', '\\', ':', '@']) => format!("{name} (link)"),
        Some(version) => format!("{name} {version}"),
    }
}

fn cargo_dependencies(table: Option<&toml::Value>) -> Vec<String> {
    let Some(table) = table.and_then(toml::Value::as_table) else {
        return vec![];
    };
    table
        .iter()
        .map(|(name, value)| {
            let field = |key| value.get(key);
            let version = value.as_str().or(field("version").and_then(|v| v.as_str()));
            match version {
                Some(version) => dependency(name, Some(version)),
                None if field("workspace").is_some() => format!("{} (workspace)", line(name)),
                None if field("path").is_some() => format!("{} (path)", line(name)),
                None if field("git").is_some() || field("url").is_some() => {
                    format!("{} (link)", line(name))
                }
                None => line(name),
            }
        })
        .collect()
}

fn listed(mut all: Vec<String>) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    all.retain(|one| !one.is_empty() && seen.insert(one.clone()));
    (!all.is_empty()).then(|| all.join(", "))
}

pub(super) fn cargo(text: &str) -> Option<Vec<Part>> {
    let manifest: toml::Table = toml::from_str(text).ok()?;
    let workspace = manifest.get("workspace");
    let package = manifest.get("package");
    let word = |key: &str| {
        [package, workspace.and_then(|w| w.get("package"))]
            .into_iter()
            .flatten()
            .find_map(|table| table.get(key)?.as_str())
    };
    let collect = |key: &str| {
        let targets = manifest.get("target").and_then(|t| t.as_table());
        let targets = targets.into_iter().flat_map(|t| t.values());
        let mut all = cargo_dependencies(manifest.get(key));
        all.extend(targets.flat_map(|target| cargo_dependencies(target.get(key))));
        listed(all)
    };
    Some(parts([
        (ABOUT, about(word("name"), word("description"))),
        (DEPENDENCIES, collect("dependencies")),
        (DEVELOPMENT, collect("dev-dependencies")),
        (
            ("build-dependencies", "Build dependencies"),
            collect("build-dependencies"),
        ),
        (
            ("workspace-dependencies", "Workspace dependencies"),
            listed(cargo_dependencies(
                workspace.and_then(|w| w.get("dependencies")),
            )),
        ),
    ]))
}

pub(super) fn package(text: &str) -> Option<Vec<Part>> {
    let package: Map<String, Value> = serde_json::from_str(text).ok()?;
    let word = |key: &str| package.get(key).and_then(Value::as_str);
    let table = |key: &str| package.get(key).and_then(Value::as_object);
    let dependencies = |key| {
        let table = table(key)?;
        listed(
            table
                .iter()
                .map(|(name, version)| dependency(name, version.as_str()))
                .collect(),
        )
    };
    Some(parts([
        (ABOUT, about(word("name"), word("description"))),
        (DEPENDENCIES, dependencies("dependencies")),
        (DEVELOPMENT, dependencies("devDependencies")),
        (
            ("scripts", "Script names"),
            table("scripts").map(|scripts| names(scripts.keys())),
        ),
    ]))
}

/// "requests>=2; python_version<'3.12'" as it is written, but without an address.
fn requirement(text: &str) -> String {
    match text.split_once('@') {
        Some((name, _)) => format!("{} (link)", line(name)),
        None => line(text),
    }
}

pub(super) fn python(text: &str) -> Option<Vec<Part>> {
    let manifest: toml::Table = toml::from_str(text).ok()?;
    let project = manifest.get("project");
    let tools = manifest.get("tool").and_then(|t| t.as_table());
    let poetry = tools.and_then(|t| t.get("poetry"));
    let word = |key: &str| {
        [project, poetry]
            .into_iter()
            .flatten()
            .find_map(|table| table.get(key)?.as_str())
    };
    let mut dependencies = project
        .and_then(|p| p.get("dependencies")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|one| one.as_str().map(requirement))
        .collect::<Vec<_>>();
    dependencies.extend(cargo_dependencies(
        poetry.and_then(|p| p.get("dependencies")),
    ));
    Some(parts([
        (ABOUT, about(word("name"), word("description"))),
        (DEPENDENCIES, listed(dependencies)),
        (
            ("tools", "Tool sections"),
            tools.map(|tools| names(tools.keys())),
        ),
    ]))
}
