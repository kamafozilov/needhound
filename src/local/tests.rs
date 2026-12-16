use std::{fs, mem::MaybeUninit, os::unix::fs::symlink};

use rustix::fs::{inotify, mkfifoat};
use tempfile::tempdir;

use super::*;

#[test]
fn only_selected_unignored_files_are_read() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join(".git/info"))?;
    fs::write(root.join(".git/info/exclude"), "/Cargo.toml\n")?;
    fs::write(root.join(".gitignore"), "\u{feff}*.json\n!package.json\n")?;
    fs::write(root.join("README.md"), "## Installation\n## Usage\nprivate")?;
    for name in [
        ".env",
        "secret",
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
    ] {
        fs::write(root.join(name), "private")?;
    }
    fs::create_dir(root.join("nested"))?;
    fs::write(root.join("nested/README.md"), "private")?;
    let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
    inotify::add_watch(&watch, root, inotify::WatchFlags::ACCESS)?;
    let mut buf = [MaybeUninit::uninit(); 1024];
    let mut events = inotify::Reader::new(watch, &mut buf);
    let review = Review::prepare(root)?;
    assert!(matches!(events.next(), Err(Errno::WOULDBLOCK)));
    assert_eq!(review.sources.len(), 4);
    let preview = review.read(&[
        "README.md".into(),
        "Cargo.toml".into(),
        "package.json".into(),
    ])?;
    assert_eq!(preview.used, ["README.md"]);
    assert!(preview.draft.contains("Mentions: Installation, Usage."));
    assert!(!serde_json::to_string(&preview)?.contains("private"));
    assert_eq!(
        preview.skipped,
        [
            "Cargo.toml: ignored",
            "package.json: ignored",
            "pyproject.toml: not selected"
        ]
    );
    assert_eq!(events.next()?.file_name().unwrap(), c".gitignore");
    assert_eq!(events.next()?.file_name().unwrap(), c"README.md");
    assert!(matches!(events.next(), Err(Errno::WOULDBLOCK)));
    Ok(())
}

#[test]
fn never_follows_links_or_reads_special_or_oversized_inputs() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("project");
    fs::create_dir(&root)?;
    let other = dir.path().join("private");
    fs::write(&other, "private")?;
    symlink(&other, root.join("README.md"))?;
    fs::hard_link(&other, root.join("Cargo.toml"))?;
    mkfifoat(CWD, root.join("package.json"), Mode::RUSR | Mode::WUSR)?;
    fs::write(root.join("pyproject.toml"), vec![b'x'; LIMIT as usize + 1])?;
    let review = Review::prepare(&root)?;
    assert_eq!(review.sources.len(), 4);
    for name in SOURCES {
        assert!(!review.accepts(&[name.into()]));
    }
    symlink(&root, dir.path().join("alias"))?;
    assert!(Review::prepare(&dir.path().join("alias")).is_err());
    symlink(dir.path(), root.join(".git"))?;
    assert!(Review::prepare(&root).is_err());
    fs::remove_file(root.join(".git"))?;
    symlink(&other, root.join(".ignore"))?;
    assert!(Review::prepare(&root).is_err());
    Ok(())
}

#[test]
fn stale_content_scope_and_folder_identity_require_new_consent() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("project");
    let readme = root.join("README.md");
    let selection = ["README.md".into()];
    fs::create_dir(&root)?;
    fs::write(&readme, "first")?;
    let original = Review::prepare(&root)?;
    fs::write(&readme, "second")?;
    assert!(original.read(&selection).is_err());
    let next = Review::prepare(&root)?;
    fs::write(root.join(".gitignore"), "README.md")?;
    assert!(next.read(&selection).is_err());
    fs::remove_file(root.join(".gitignore"))?;
    let before_swap = Review::prepare(&root)?;
    fs::rename(&readme, root.join("private"))?;
    symlink(root.join("private"), &readme)?;
    assert!(before_swap.read(&selection).is_err());
    fs::remove_file(&readme)?;
    fs::write(&readme, "third")?;
    let before_move = Review::prepare(&root)?;
    let moved = dir.path().join("moved");
    fs::rename(&root, &moved)?;
    fs::create_dir(&root)?;
    fs::write(&readme, "third")?;
    assert_eq!(Review::prepare(&moved)?.identity, before_move.identity);
    assert_ne!(Review::prepare(&root)?.identity, before_move.identity);
    assert!(before_move.read(&selection).is_err());
    Ok(())
}

#[test]
fn summaries_use_only_counts_and_fixed_vocabulary() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("README.md"),
        "# private\n## Testing\n<script>private</script>",
    )?;
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname='private'\n[dependencies]\nprivate='1'",
    )?;
    fs::write(
        root.join("package.json"),
        r#"{"scripts":{"test":"touch private"},"dependencies":{"private":"1"}}"#,
    )?;
    fs::write(
        root.join("pyproject.toml"),
        "[project]\ndependencies=['private']\n[tool.private]",
    )?;
    let preview = Review::prepare(root)?.read(&SOURCES.map(String::from))?;
    assert_eq!(preview.used, SOURCES);
    assert_eq!(
        preview.facts,
        [
            "README.md: word count 5. Mentions: Testing.",
            "Cargo.toml: Rust package. Top-level dependencies: 1.",
            "package.json: dependencies: 1. Scripts: 1. A test script is defined.",
            "pyproject.toml: Python. Tool sections: 1. Project dependencies: 1.",
        ]
    );
    assert!(preview.draft.ends_with(&preview.facts.join("\n")));
    assert!(!serde_json::to_string(&preview)?.contains("private"));
    assert!(!root.join("private").exists());
    Ok(())
}

#[test]
fn inherited_rules_and_nested_roots_fail_closed() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("apps/demo");
    fs::create_dir_all(&root)?;
    fs::write(root.join("README.md"), "private")?;
    let review = Review::prepare(&root)?;
    fs::write(dir.path().join(".gitignore"), "apps/demo/README.md")?;
    assert!(review.read(&["README.md".into()]).is_err());
    assert!(Review::prepare(&root).is_err());
    fs::remove_file(dir.path().join(".gitignore"))?;
    fs::create_dir(dir.path().join(".git"))?;
    assert!(Review::prepare(&root).is_err());
    Ok(())
}

#[test]
fn bad_inputs_produce_no_draft() -> Result<()> {
    let dir = tempdir()?;
    for (name, bytes) in SOURCES
        .into_iter()
        .zip([&b"x\0y"[..], b"\xff", b"{", b" \n"])
    {
        fs::write(dir.path().join(name), bytes)?;
    }
    let preview = Review::prepare(dir.path())?.read(&SOURCES.map(String::from))?;
    assert!(preview.used.is_empty() && preview.draft.is_empty());
    assert_eq!(preview.skipped.len(), 4);
    Ok(())
}
