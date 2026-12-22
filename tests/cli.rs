use std::process::Command;

fn needhound(args: &[&str]) -> (bool, String) {
    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_needhound"))
        .env("HOME", home.path())
        .args(args)
        .output()
        .unwrap();
    assert!(!home.path().join(".needhound").exists(), "{args:?}");
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8(text).unwrap())
}

#[test]
fn help_lists_only_the_commands_that_work() {
    let (success, help) = needhound(&["--help"]);
    assert!(success);
    for word in ["start", "status", "stop", "mcp"] {
        assert!(help.contains(&format!("\n  {word} ")), "{word}");
    }
    for word in ["serve", "background", "scan", "run-schedules", "context"] {
        assert!(!help.contains(&format!("\n  {word} ")), "{word}");
    }
}

#[test]
fn removed_commands_change_nothing() {
    for args in [
        &["serve", "--library"][..],
        &["run-schedules"],
        &["context", "1"],
        &["result", "1"],
        &["idea", "1"],
        &["init", "--demo"],
        &["scan"],
        &["ideas"],
    ] {
        let (success, error) = needhound(args);
        assert!(!success && error.contains("unrecognized subcommand"));
    }
    let (success, error) = needhound(&["mcp", "1"]);
    assert!(!success && error.contains("unexpected argument"));
}
