use super::*;

// Printed by Claude Code 2.1.354 and Codex CLI 0.179.0 on 22 December 2026.
const USER: &str = "needhound:
  Scope: User config (available in all your projects)
  Status: - Not checked (folder not trusted; run `claude` here)
  Type: stdio
  Command: /home/dana/my tools/needhound
  Args: mcp

To remove this server, run: claude mcp remove needhound -s user
";
const CODEX: &str = r#"{"name":"needhound","enabled":true,"disabled_reason":null,"transport":{"type":"stdio",
    "command":"/opt/needhound","args":["mcp"],"env":null,"env_vars":[],"cwd":null},"enabled_tools":null}"#;

fn output(success: bool, errors: &str) -> Output {
    Output {
        success,
        code: Some(i32::from(!success)),
        text: String::new(),
        errors: errors.into(),
    }
}

fn mine(program: &str, off: bool) -> Entry {
    let program = program.into();
    Entry::Ours { program, off }
}

#[test]
fn only_an_entry_that_starts_needhound_mcp_for_this_user_is_ours() {
    assert_eq!(
        claude_entry(USER),
        mine("/home/dana/my tools/needhound", false)
    );
    for (old, new) in [
        ("User config (", "Local config ("),
        ("User config (", "Project config ("),
        ("Type: stdio", "Type: http"),
        ("tools/needhound", "tools/other"),
        ("Args: mcp", "Args: mcp 3"),
        ("Args: mcp", "Args: mcp\n  Args: other"),
        ("  Args: mcp\n", ""),
        ("  Command: ", "  Program: "),
    ] {
        assert!(USER.contains(old));
        assert_eq!(claude_entry(&USER.replace(old, new)), Entry::Taken, "{new}");
    }
    assert_eq!(codex_entry(CODEX), mine("/opt/needhound", false));
    let off = CODEX.replace("\"enabled\":true", "\"enabled\":false");
    assert_eq!(codex_entry(&off), mine("/opt/needhound", true));
    for (old, new) in [
        ("stdio", "streamable_http"),
        ("/opt/needhound", "npx"),
        ("[\"mcp\"]", "[\"mcp\",\"3\"]"),
        ("[\"mcp\"]", "[]"),
        ("{", "["),
    ] {
        assert_eq!(codex_entry(&CODEX.replace(old, new)), Entry::Taken, "{new}");
    }
}

#[test]
fn a_sign_in_keeps_two_facts_and_nothing_about_the_person() {
    let claude = |signed: bool, method: &str| {
        let text = json!({"loggedIn":signed, "authMethod":method, "email":"dana@example.com",
            "orgName":"Example", "subscriptionType":"max"});
        claude_account(&text.to_string())
    };
    assert_eq!(claude(false, "none"), (Some(false), None));
    for (method, kept) in [
        ("claude.ai", Some("account")),
        ("oauth_token", Some("account")),
        ("api_key", Some("api_key")),
        ("api_key_helper", Some("api_key")),
        ("third_party", Some("provider")),
        ("dana@example.com", None),
    ] {
        assert_eq!(claude(true, method), (Some(true), kept));
    }
    assert_eq!(claude_account("Not logged in"), (None, None));
    for (text, method) in [
        ("Logged in using ChatGPT", Some("account")),
        (
            "Logged in using workload identity\nAccount email: dana@example.com",
            Some("account"),
        ),
        ("Logged in using Amazon Bedrock API key", Some("provider")),
        (
            "A warning\nAPI key configured - sk-abcde***vwxyz",
            Some("api_key"),
        ),
        ("dana@example.com", None),
    ] {
        assert_eq!(codex_account(&output(true, text)), (Some(true), method));
    }
    assert_eq!(
        codex_account(&output(false, "Not logged in\n")),
        (Some(false), None)
    );
    let broken = output(false, "Error checking login status: dana@example.com");
    assert_eq!(codex_account(&broken), (None, None));
}

#[test]
fn versions_messages_and_commands_are_safe_to_show() {
    assert_eq!(
        version("2.1.354 (Claude Code)\n").as_deref(),
        Some("2.1.354")
    );
    assert_eq!(version("codex-cli 0.179.0\n").as_deref(), Some("0.179.0"));
    assert_eq!(version("dana@example.com"), None);
    let shown = output(false, "\u{1b}[31merror:\u{1b}[0m unknown\toption\n");
    assert_eq!(shown.message(), "error: unknown option");
    // Printed by Codex CLI 0.179.0 for a settings file with a missing quote.
    let codex = "Error: failed to load bootstrap configuration\n\nCaused by:\n    1: TOML parse error at line 4, column 9\n         |\n       4 | HEADER = \"k2j3h4\n         |         ^\n       invalid basic string";
    let shown = output(false, codex).message();
    assert!(!shown.contains("k2j3h4") && shown.contains("invalid basic string"));
    let token = format!("Cannot use ghp_{}", "a1B2c3D4".repeat(5));
    for text in [&token, "Error: dana@private.example has no access"] {
        assert_eq!(output(false, text).message(), HIDDEN);
    }
    assert_eq!(
        output(false, &"я".repeat(900)).message().chars().count(),
        500
    );
    assert_eq!(
        output(false, " ").message(),
        "It ended with code 1 and said nothing."
    );
    assert_eq!(
        quoted("/usr/local/bin/needhound"),
        "/usr/local/bin/needhound"
    );
    assert_eq!(quoted("/home/dana/it's here"), r"'/home/dana/it'\''s here'");
    assert_eq!(quoted("/home/$(id)"), "'/home/$(id)'");
}
