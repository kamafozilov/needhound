use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use needhound::schedule::{Mode, ProjectConsent};

use super::{
    fixture::{Calls, Fixture, SCHEDULE, SLOT, START, private, tide},
    *,
};
use crate::{
    github::tests::{UPDATED, scheduled},
    web::runner::{project_tick, topic_tick},
};

const FILES: [&str; 1] = ["README.md"];

fn scheduled_folder(data: &Path, root: &Path) -> Result<(Fixture, String, i64)> {
    let app = Fixture::new(Library::open(data)?)?;
    let id = app.folder(root, &FILES);
    let offer = app.offer("project", &id, 0);
    app.enable(&offer);
    Ok((app, id, offer["consent"]["first"].as_i64().unwrap()))
}

#[test]
fn a_newer_read_a_stop_or_time_ends_an_older_project_offer() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let id = app.folder(&root, &FILES);
    let db = Library::open(data.path())?;
    assert!(db.due_projects(i64::MAX)?.is_empty());
    let old = app.offer("project", &id, 0);
    let next = Fixture::new(Library::open(data.path())?)?;
    assert_eq!(next.folder(&root, &FILES), id);
    app.not_enabled(&old, "stale");
    app.no_offer("project", &id, 0, "busy");
    let offer = next.offer("project", &id, 0);
    let consent: ProjectConsent = serde_json::from_value(offer["consent"].clone())?;
    let late = db.enable_project(&consent, || consent.first - SLOT + 300);
    assert!(late.is_err());
    next.enable(&offer);
    let replace = next.offer("project", &id, 1);
    db.stop_project(&id, 1)?;
    next.not_enabled(&replace, "stale");
    assert!(matches!(db.project_schedule(&id)?.mode, Mode::Manual));
    assert!(db.topics()?.is_empty());
    Ok(())
}

#[test]
fn linking_a_replacement_invalidates_displaced_offers_even_in_manual() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let first = app.folder(&root, &FILES);
    let old = app.offer("project", &first, 0);
    let prior = dir.path().join("prior");
    fs::rename(&root, &prior)?;
    tide(dir.path())?;
    let second = app.folder(&root, &FILES);
    assert_ne!(first, second);
    app.not_enabled(&old, "stale");
    app.enable(&app.offer("project", &second, 0));
    fs::rename(&root, dir.path().join("another"))?;
    fs::rename(&prior, &root)?;
    assert_eq!(app.folder(&root, &FILES), first);
    let db = Library::open(data.path())?;
    assert!(matches!(db.project_schedule(&second)?.mode, Mode::Manual));
    assert!(db.due_projects(i64::MAX)?.is_empty());
    Ok(())
}

#[cfg(target_os = "linux")]
mod access {
    use std::mem::MaybeUninit;

    use rustix::{fs::inotify, io::Errno};

    use super::*;

    fn unread(watch: rustix::fd::OwnedFd) -> bool {
        let mut buf = [MaybeUninit::uninit(); 512];
        matches!(
            inotify::Reader::new(watch, &mut buf).next(),
            Err(Errno::WOULDBLOCK)
        )
    }

    fn watch(path: &Path) -> Result<rustix::fd::OwnedFd> {
        let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
        inotify::add_watch(&watch, path, inotify::WatchFlags::ACCESS)?;
        Ok(watch)
    }

    #[test]
    fn ignore_changes_during_admission_block_content() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.path().join("README.md");
        fs::write(&path, "Testing")?;
        let review = crate::local::Review::prepare(dir.path())?;
        let watch = watch(&path)?;
        let result = review.read_checked(&["README.md".into()], Some(&[]), || {
            fs::write(dir.path().join(".ignore"), "README.md").unwrap();
            true
        });
        assert!(result.is_err() && unread(watch));
        Ok(())
    }

    #[test]
    fn changed_rules_replacement_and_links_stop_before_content() -> Result<()> {
        for mode in ["rules", "extra", "root", "link", "ancestor", "binding"] {
            let (dir, data) = (private()?, private()?);
            let root = tide(dir.path())?;
            let (_app, id, due) = scheduled_folder(data.path(), &root)?;
            let db = Library::open(data.path())?;
            match mode {
                "rules" => fs::write(root.join(".gitignore"), "[!a-z]*.md")?,
                "extra" => fs::write(root.join(".ignore"), "ignored")?,
                "root" => {
                    fs::rename(&root, dir.path().join("old"))?;
                    tide(dir.path())?;
                }
                "link" => fs::hard_link(root.join("README.md"), root.join("other"))?,
                "ancestor" => fs::write(dir.path().join(".ignore"), "readme.md")?,
                _ => {
                    rusqlite::Connection::open(data.path().join("needhound.sqlite3"))?.execute(
                        "UPDATE schedules SET scope=json_set(scope,'$.files[0]','Cargo.toml')",
                        [],
                    )?;
                }
            }
            let watch = watch(&root.join("README.md"))?;
            project_tick(&db, due - 1, |_| panic!(), || due, || false)?;
            assert!(unread(watch), "{mode}");
            let state = db.project_schedule(&id)?;
            assert!(
                matches!(state.mode, Mode::Manual) && !state.pending,
                "{mode}"
            );
            assert_eq!(db.activity()?[0]["read"]["status"], "complete");
            assert!(
                !fs::read(data.path().join("needhound.sqlite3"))?
                    .windows(14)
                    .any(|w| w == b"private-marker")
            );
        }
        Ok(())
    }
}

#[test]
fn project_claims_exclude_manual_reads_and_stop_invalidates_completion() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let (app, id, due) = scheduled_folder(data.path(), &root)?;
    let db = Library::open(data.path())?;
    let other = Library::open(data.path())?;
    let job = db.claim_project(&id, due - 1, || due)?.unwrap();
    let body = json!({"nonce":app.choose(&root)["nonce"], "files":FILES});
    app.refuse("POST", "/api/folder", body, "busy");
    assert!(other.claim_project(&id, due - 1, || due)?.is_none());
    other.stop_project(&id, 1)?;
    assert!(!db.current_job(&job, due)?);
    db.finish_project(job, Err("late"), || Some(due))?;
    assert_eq!(db.project_schedule(&id)?.status.as_deref(), Some("Stopped"));
    Ok(())
}

#[test]
fn an_earlier_result_skips_a_prompt_and_only_one_launch_uses_a_pending_read() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let (app, id, due) = scheduled_folder(data.path(), &root)?;
    let mut db = Library::open(data.path())?;
    fs::write(root.join("README.md"), "Testing database")?;
    let snapshot = crate::local::Review::prepare(&root)?.read(&["README.md".into()])?;
    let key = crate::summary::earlier_key(&id, &snapshot.facts, false)?;
    let reason = "Check the observation".into();
    db.record_result(&id, &key, Outcome::InsufficientEvidence { reason }, || {
        Ok(())
    })?;
    let reference = db.recorded(&id, &key)?;
    project_tick(&db, due - 1, |_| panic!(), || due, || false)?;
    let status = db.project_schedule(&id)?.status;
    assert_eq!(status.as_deref(), Some("No new observations"));
    // The text was first read a minute ago, and the result came half a minute later.
    app.preview(&root, &FILES);
    rusqlite::Connection::open(data.path().join("needhound.sqlite3"))?.execute_batch(
        "UPDATE project_state SET items=json_set(items,'$[0]',unixepoch()-60);
         UPDATE local_results SET recorded_at=datetime('now','-30 seconds')",
    )?;
    assert_eq!(app.preview(&root, &FILES)["recorded"], json!(reference));
    fs::write(root.join("README.md"), "Deployment")?;
    project_tick(&db, due - 1, |_| panic!(), || due + SLOT, || false)?;
    let state = db.project_schedule(&id)?;
    assert!(state.pending);
    let body = json!({"nonce":app.choose(&root)["nonce"], "files":FILES});
    app.refuse("POST", "/api/folder", body, "pending_review");
    let path = format!("{SCHEDULE}/pending");
    let inspect = |app: &Fixture, version: i64| {
        let choice = json!({"kind":"project", "target":id, "version":version});
        let ticket = app.call("PUT", &path, choice, StatusCode::OK);
        json!({"kind":"project", "target":id, "nonce":ticket["nonce"], "keep":true})
    };
    let displaced = inspect(&app, state.version);
    db.stop_project(&id, state.version)?;
    app.refuse("POST", &path, displaced, "stale");
    let other = Fixture::new(Library::open(data.path())?)?;
    let (a, b) = (
        inspect(&app, state.version + 1),
        inspect(&other, state.version + 1),
    );
    fs::remove_dir_all(root)?;
    let kept = app.call("POST", &path, a, StatusCode::OK);
    assert_eq!(kept["project_id"], json!(id));
    other.refuse("POST", &path, b, "stale");
    assert!(!db.project_schedule(&id)?.pending);
    assert_eq!(db.results(&id)?.len(), 1);
    Ok(())
}

#[test]
fn public_identity_and_each_request_are_checked_before_following_a_branch() -> Result<()> {
    for (mode, count) in [
        ("branch", 1),
        ("replacement", 1),
        ("private", 1),
        ("rename", 1),
        ("missing", 3),
        ("limited", 4),
        ("invalid", 4),
        ("stop", 1),
        ("sleep", 1),
        ("same", 4),
        ("changed", 4),
    ] {
        let data = private()?;
        let app = Fixture::new(Library::open(data.path())?)?;
        let id = app.read();
        app.enable(&app.offer("project", &id, 0));
        let due = START + SLOT;
        let db = Library::open(data.path())?;
        let log = Calls::default();
        let asleep = Arc::new(AtomicBool::new(false));
        let target = |name: &str| {
            assert_eq!(name, "Example/tide");
            let (calls, asleep, id) = (log.clone(), asleep.clone(), id.clone());
            let other = Mutex::new(Library::open(data.path())?);
            Ok(scheduled(mode.into(), move |path| {
                calls.lock().unwrap().push(path.to_owned());
                if mode == "stop" {
                    other.lock().unwrap().stop_project(&id, 1).unwrap()
                }
                if mode == "sleep" {
                    asleep.store(true, Ordering::SeqCst)
                }
            }))
        };
        topic_tick(&db, due - 1, &|_, _| panic!(), || due, || false)?;
        project_tick(
            &db,
            due - 1,
            target,
            || due,
            || asleep.load(Ordering::SeqCst),
        )?;
        let calls = log.lock().unwrap();
        assert_eq!(calls.len(), count, "{mode}");
        assert_eq!(calls[0], "/repos/Example/tide");
        assert!(
            calls
                .iter()
                .skip(1)
                .all(|p| p.starts_with("/repositories/42/"))
        );
        let state = db.project_schedule(&id)?;
        assert_eq!(state.pending, mode == "changed");
        assert_eq!(
            matches!(state.mode, Mode::ReviewFirst { .. }),
            matches!(mode, "same" | "changed" | "sleep")
        );
        if state.pending {
            let draft = db.project_draft(&id, state.version)?;
            assert_eq!(draft.commit.as_deref(), Some(UPDATED));
            assert!(draft.facts[0].contains("Deployment"));
        }
        assert_eq!(db.activity()?[0]["read"]["status"], "complete");
        assert!(db.results(&id)?.is_empty());
    }
    Ok(())
}
