use std::{fs, path::Path, process::Command};

fn cli(dir: &Path, args: &[&str], success: bool) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_needhound"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.success(), success, "{output:?}");
    String::from_utf8(if success {
        output.stdout
    } else {
        output.stderr
    })
    .unwrap()
}

#[test]
fn demo_requires_opt_in_and_does_not_overwrite_an_existing_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    assert!(cli(path, &["init"], false).contains("--demo"));
    assert!(cli(path, &["scan"], false).contains("init --demo"));
    assert!(!path.join(".needhound-demo").exists());
    cli(path, &["init", "--demo"], true);
    assert!(cli(path, &["ideas"], true).contains("No stored ideas"));
    cli(path, &["scan"], true);
    let config = path.join(".needhound-demo/config.toml");
    fs::write(&config, "mode = \"live\"").unwrap();
    assert!(cli(path, &["init", "--demo"], false).contains(".needhound-demo"));
    assert_eq!(fs::read_to_string(config).unwrap(), "mode = \"live\"");
    assert!(cli(path, &["scan"], false).contains("Only mode"));
    assert!(cli(path, &["ideas"], true).contains("KeyWatch"));
}

#[test]
fn ideas_opens_from_the_database_alone_after_repeat_scans() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    assert!(cli(path, &["init", "--demo"], true).contains("Offline demo"));
    assert!(cli(path, &["scan"], true).contains("Model calls: 1"));
    assert!(cli(path, &["scan"], true).contains("Model calls: 0"));

    let offline = tempfile::tempdir().unwrap();
    let library = offline.path().join(".needhound-demo");
    fs::create_dir(&library).unwrap();
    fs::copy(
        path.join(".needhound-demo/library.sqlite3"),
        library.join("library.sqlite3"),
    )
    .unwrap();
    let output = cli(offline.path(), &["ideas"], true);
    assert_eq!(output.matches("Explain build cache misses").count(), 1);
    assert!(output.contains("Our CI rebuilt the whole site"));
    assert!(output.contains("https://github.example/orchard/site/issues/17"));
    assert!(output.contains("A runner upgrade"));
    assert!(output.contains("https://github.example/harbor/worker/issues/42"));
    assert!(output.contains("KeyWatch inspect shows"));
    assert!(output.contains("https://keywatch.example/docs/inspect"));
    assert!(output.contains("cannot compare the inputs"));
}
