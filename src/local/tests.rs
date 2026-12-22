use std::{fs, os::unix::fs::symlink};

#[cfg(target_os = "linux")]
use rustix::fs::{CWD, Mode, mkfifoat};
use tempfile::tempdir;

use super::*;

#[test]
#[cfg(target_os = "linux")]
fn only_selected_unignored_files_are_read() -> Result<()> {
    use rustix::fs::inotify;
    use std::mem::MaybeUninit;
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
    assert!(preview.facts[0].contains("Mentions: Installation, Usage."));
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
    #[cfg(target_os = "linux")]
    mkfifoat(CWD, root.join("package.json"), Mode::RUSR | Mode::WUSR)?;
    #[cfg(target_os = "macos")]
    assert!(
        std::process::Command::new("/usr/bin/mkfifo")
            .arg(root.join("package.json"))
            .status()?
            .success()
    );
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
fn swaps_during_reads_never_expose_a_linked_file() -> Result<()> {
    use std::{thread, time::Duration};
    let dir = tempdir()?;
    let base = dir.path().canonicalize()?;
    let root = base.join("project");
    let readme = root.join("README.md");
    let private = base.join("private");
    fs::create_dir(&root)?;
    fs::write(&readme, "Testing")?;
    fs::create_dir(&private)?;
    fs::write(private.join("README.md"), "Usage")?;
    let swaps = thread::spawn({
        let (root, readme) = (root.clone(), readme.clone());
        move || -> Result<()> {
            let aside = base.join("aside");
            for _ in 0..50 {
                for (path, target) in [
                    (&readme, private.join("README.md")),
                    (&root, private.clone()),
                ] {
                    fs::rename(path, &aside)?;
                    symlink(target, path)?;
                    thread::sleep(Duration::from_millis(5));
                    fs::remove_file(path)?;
                    fs::rename(&aside, path)?;
                    thread::sleep(Duration::from_millis(30));
                }
            }
            Ok(())
        }
    });
    let (mut read, mut refused) = (0, 0);
    while !swaps.is_finished() {
        match Review::prepare(&root).and_then(|r| r.read(&["README.md".into()])) {
            Ok(snapshot) => {
                assert_eq!(
                    snapshot.facts,
                    ["README.md: word count 1. Mentions: Testing."]
                );
                read += 1;
            }
            Err(_) => refused += 1,
        }
    }
    swaps.join().unwrap()?;
    assert!(read > 0 && refused > 0, "read={read}, refused={refused}");
    Ok(())
}

#[test]
fn a_same_size_rewrite_right_after_the_preview_requires_new_consent() -> Result<()> {
    let dir = tempdir()?;
    for name in ["README.md", ".gitignore"] {
        let path = dir.path().join(name);
        for round in 0..50 {
            fs::write(dir.path().join("README.md"), "Usage one")?;
            fs::write(&path, "Usage one")?;
            let modified = fs::metadata(&path)?.modified()?;
            let review = Review::prepare(dir.path())?;
            fs::write(&path, "Usage two")?;
            File::options()
                .write(true)
                .open(&path)?
                .set_modified(modified)?;
            assert_eq!(fs::metadata(&path)?.modified()?, modified);
            assert!(
                review.read(&["README.md".into()]).is_err(),
                "{name} {round}"
            );
        }
    }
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
fn bad_inputs_produce_no_items() -> Result<()> {
    let dir = tempdir()?;
    for (name, bytes) in SOURCES
        .into_iter()
        .zip([&b"x\0y"[..], b"\xff", b"{", b" \n"])
    {
        fs::write(dir.path().join(name), bytes)?;
    }
    let preview = Review::prepare(dir.path())?.read(&SOURCES.map(String::from))?;
    assert!(preview.used.is_empty() && preview.items.is_empty());
    assert_eq!(preview.skipped.len(), 4);
    Ok(())
}

#[test]
fn a_new_link_or_replaced_ignore_directory_stops_the_read() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("project");
    let info = root.join(".git/info");
    fs::create_dir_all(&info)?;
    fs::write(info.join("exclude"), "Cargo.toml")?;
    fs::write(root.join("README.md"), "Usage")?;
    fs::write(root.join("Cargo.toml"), "[package]")?;
    fs::write(root.join("package.json"), "{}")?;
    fs::write(root.join(".gitignore"), "PACKAGE.JSON\n!package.json\n")?;
    let names = [
        "README.md".into(),
        "Cargo.toml".into(),
        "package.json".into(),
    ];
    let review = Review::prepare(&root)?;
    let snapshot = review.read(&names)?;
    assert_eq!(snapshot.used, ["README.md"]);
    assert_eq!(
        snapshot.skipped,
        ["Cargo.toml: ignored", "package.json: ignored"]
    );
    fs::hard_link(root.join("README.md"), dir.path().join("alias"))?;
    assert!(review.read(&names).is_err());
    fs::remove_file(dir.path().join("alias"))?;
    let next = Review::prepare(&root)?;
    let outside = dir.path().join("outside");
    fs::rename(&info, &outside)?;
    symlink(&outside, &info)?;
    assert!(next.read(&names).is_err());
    assert!(Review::prepare(&root).is_err());
    Ok(())
}

#[test]
fn each_file_that_cannot_be_read_says_why() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir()?;
    let root = dir.path().join("project");
    fs::create_dir(&root)?;
    let reasons = || -> Result<Vec<_>> {
        let sources = Review::prepare(&root)?.sources;
        Ok(sources.iter().map(|one| one.unavailable).collect())
    };
    assert_eq!(reasons()?, [Some(MISSING); 4]);
    let link = Some("A link to another file");
    symlink("/etc/hostname", root.join("README.md"))?;
    fs::write(dir.path().join("other"), "[package]")?;
    fs::hard_link(dir.path().join("other"), root.join("Cargo.toml"))?;
    fs::write(root.join("package.json"), vec![b' '; LIMIT as usize + 1])?;
    fs::create_dir(root.join("pyproject.toml"))?;
    assert_eq!(
        reasons()?,
        [
            link,
            link,
            Some("Larger than 64 KB"),
            Some("Not a normal file")
        ]
    );
    fs::remove_file(root.join("README.md"))?;
    fs::write(root.join("README.md"), "Usage")?;
    let readable = Review::prepare(&root)?;
    fs::set_permissions(root.join("README.md"), fs::Permissions::from_mode(0o000))?;
    assert!(readable.read(&["README.md".into()]).is_err());
    if rustix::process::geteuid().is_root() {
        return Ok(());
    }
    assert_eq!(reasons()?[0], Some("You have no permission to read it"));
    fs::write(root.join(".gitignore"), "")?;
    fs::set_permissions(root.join(".gitignore"), fs::Permissions::from_mode(0o000))?;
    let error = Review::prepare(&root).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&Refused::Rules));
    Ok(())
}

#[test]
fn a_change_time_in_the_future_is_not_called_a_change() -> Result<()> {
    let dir = tempdir()?;
    fs::write(dir.path().join("package.json"), "{}")?;
    fs::write(dir.path().join("README.md"), "Usage")?;
    SLOW.set(Duration::from_secs(3600));
    let started = Instant::now();
    let error = Review::prepare(dir.path()).unwrap_err();
    SLOW.set(Duration::ZERO);
    let Some(Refused::Future(name)) = error.downcast_ref() else {
        panic!("{error}")
    };
    assert!(SOURCES.contains(name) && started.elapsed() < Duration::from_secs(2));
    assert!(Review::prepare(dir.path()).is_ok());
    Ok(())
}

#[test]
fn a_folder_that_keeps_changing_is_refused_after_three_seconds() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("README.md");
    fs::write(&path, "Usage")?;
    let done = std::sync::atomic::AtomicBool::new(false);
    let (error, took) = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                fs::write(&path, "Usage").unwrap();
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        // A pause of the writer that is shorter than this does not look like the end of the changes.
        SLOW.set(Duration::from_secs(2));
        let started = Instant::now();
        let result = Review::prepare(dir.path());
        SLOW.set(Duration::ZERO);
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        (result.err(), started.elapsed())
    });
    assert_eq!(
        error.unwrap().downcast_ref(),
        Some(&Refused::Changing),
        "{took:?}"
    );
    assert!(took >= Duration::from_secs(3));
    Ok(())
}

#[test]
fn ignore_rules_that_make_no_sense_stop_the_read_with_their_own_reason() -> Result<()> {
    let dir = tempdir()?;
    fs::write(dir.path().join("README.md"), "Usage")?;
    for rules in [&b"*.md\xff"[..], b"a\0b", b"[z-a]"] {
        fs::write(dir.path().join(".gitignore"), rules)?;
        let error = Review::prepare(dir.path())?
            .read(&["README.md".into()])
            .err()
            .unwrap();
        assert_eq!(error.downcast_ref(), Some(&Refused::Rules));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn darwin_resolves_system_aliases_but_refuses_folded_inputs_and_private_roots() -> Result<()> {
    for alias in ["/tmp", "/var/tmp"] {
        let dir = tempfile::tempdir_in(format!("/private{alias}"))?;
        let root = dir.path().join("Demo");
        fs::create_dir(&root)?;
        fs::write(root.join("README.md"), "Usage")?;
        let alias = Path::new(alias)
            .join(dir.path().file_name().unwrap())
            .join("Demo");
        let review = Review::prepare(&alias)?;
        assert_eq!(review.root, root);
        assert_eq!(review.identity, Review::prepare(&root)?.identity);
        assert_eq!(review.read(&["README.md".into()])?.used, ["README.md"]);
    }
    let dir = tempfile::tempdir_in("/private/var/tmp")?;
    let root = dir.path().join("Demo");
    fs::create_dir(&root)?;
    fs::write(root.join("README.md"), "Usage")?;
    fs::remove_file(root.join("README.md"))?;
    fs::write(root.join("readme.md"), "private")?;
    assert!(!Review::prepare(&root)?.accepts(&["README.md".into()]));
    for name in [".GIT", ".NeedHound", "Node_Modules", "TARGET"] {
        let nested = dir.path().join(name).join("demo");
        fs::create_dir_all(&nested)?;
        assert!(Review::prepare(&nested).is_err());
        fs::remove_dir_all(dir.path().join(name))?;
    }
    Ok(())
}
