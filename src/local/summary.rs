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
