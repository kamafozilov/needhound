use super::*;
use crate::github::tests::{COMMIT, UPDATED, fixture, scheduled};
use needhound::schedule::Mode;
use rustix::{fs::inotify, io::Errno};
use serde_json::json;
use std::{
    fs,
    mem::MaybeUninit,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const PROJECT: &str = "/api/project";
const REVIEW: &str = "/api/project/schedule/review";
const FILES: &str = r#"{"files":["README.md"]}"#;

fn call(app: &Router, method: &str, path: &str, body: &str, status: StatusCode) -> String {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .header(SESSION, token(app));
    send(app, request, body, status)
}

fn plan(app: &Router, version: i64) -> String {
    call(
        app,
        "PUT",
        REVIEW,
        &json!({"hours":6,"files":["README.md"],"version":version}).to_string(),
        StatusCode::OK,
    )
}

fn enable(app: &Router) -> Result<(String, i64)> {
    let offer = plan(app, 0);
    let view: Value = serde_json::from_str(&offer)?;
    call(app, "POST", REVIEW, &offer, StatusCode::OK);
    Ok((
        view["consent"]["project"]["id"].as_str().unwrap().into(),
        view["consent"]["first"].as_i64().unwrap(),
    ))
}

fn folder(dir: &Path) -> Result<Router> {
    let root = dir.join("tide");
    fs::create_dir_all(&root)?;
    fs::write(root.join("README.md"), "CI private-marker")?;
    fs::write(root.join(".gitignore"), "Cargo.toml\n# private-marker")?;
    let app = project::router(HOST, &root, dir.join("data"))?;
    call(&app, "POST", PROJECT, FILES, StatusCode::OK);
    Ok(app)
}

#[test]
fn only_a_fresh_one_use_review_can_enable_a_project() -> Result<()> {
    let dir = tempdir()?;
    let app = folder(dir.path())?;
    let db = Library::open(&dir.path().join("data"))?;
    assert!(db.due_projects(i64::MAX)?.is_empty());
    let old = plan(&app, 0);
    let next = folder(dir.path())?;
    call(
        &app,
        "GET",
        "/api/project/schedule",
        "",
        StatusCode::CONFLICT,
    );
    call(&next, "POST", REVIEW, &old, StatusCode::CONFLICT);
    call(&app, "POST", REVIEW, &old, StatusCode::CONFLICT);
    let cancelled = plan(&next, 0);
    call(&next, "DELETE", REVIEW, &cancelled, StatusCode::NO_CONTENT);
    call(&next, "POST", REVIEW, &cancelled, StatusCode::CONFLICT);
    let offer = plan(&next, 0);
    let consent: needhound::schedule::ProjectConsent =
        serde_json::from_value(serde_json::from_str::<Value>(&offer)?["consent"].clone())?;
    assert!(
        db.enable_project(&consent, || consent.first - 6 * 3600 + 300)
            .is_err()
    );
    for (from, to) in [
        ("README.md", "Cargo.toml"),
        ("tide", "copy"),
        ("\"hours\":6", "\"hours\":24"),
        (".gitignore", ".ignore"),
    ] {
        assert!(offer.contains(from));
        call(
            &next,
            "POST",
            REVIEW,
            &offer.replace(from, to),
            StatusCode::CONFLICT,
        );
    }
    call(&next, "POST", REVIEW, &offer, StatusCode::OK);
    call(&next, "POST", REVIEW, &offer, StatusCode::CONFLICT);
    let replace = plan(&next, 1);
    let id = db.due_projects(i64::MAX)?.pop().unwrap();
    db.stop_project(&id, 1)?;
    call(&next, "POST", REVIEW, &replace, StatusCode::CONFLICT);
    assert!(matches!(db.project_schedule(&id)?.mode, Mode::Manual));
    assert!(db.topics()?.is_empty());
    call(&next, "GET", "/api/share", "", StatusCode::GONE);
    Ok(())
}

#[test]
fn linking_a_replacement_invalidates_displaced_offers_even_in_manual() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("tide");
    let first = folder(dir.path())?;
    let old = plan(&first, 0);
    fs::rename(&root, dir.path().join("prior"))?;
    let second = folder(dir.path())?;
    call(&first, "POST", REVIEW, &old, StatusCode::CONFLICT);
    let (id, _) = enable(&second)?;
    fs::rename(&root, dir.path().join("another"))?;
    fs::rename(dir.path().join("prior"), &root)?;
    let app = project::router(HOST, &dir.path().join("./tide/"), dir.path().join("data"))?;
    call(&app, "POST", PROJECT, FILES, StatusCode::OK);
    let db = Library::open(&dir.path().join("data"))?;
    assert!(matches!(db.project_schedule(&id)?.mode, Mode::Manual));
    assert!(db.due_projects(i64::MAX)?.is_empty());
    Ok(())
}

#[test]
fn ignore_changes_during_admission_block_content() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("README.md");
    fs::write(&path, "Testing")?;
    let review = crate::local::Review::prepare(dir.path())?;
    let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
    inotify::add_watch(&watch, &path, inotify::WatchFlags::ACCESS)?;
    let result = review.read_checked(&["README.md".into()], Some(&[]), || {
        fs::write(dir.path().join(".ignore"), "README.md").unwrap();
        true
    });
    assert!(result.is_err());
    let mut buf = [MaybeUninit::uninit(); 512];
    assert!(matches!(
        inotify::Reader::new(watch, &mut buf).next(),
        Err(Errno::WOULDBLOCK)
    ));
    Ok(())
}

#[test]
fn changed_rules_replacement_and_links_stop_before_content() -> Result<()> {
    for mode in ["rules", "extra", "root", "link", "ancestor", "binding"] {
        let dir = tempdir()?;
        let (id, due) = enable(&folder(dir.path())?)?;
        let root = dir.path().join("tide");
        let data = dir.path().join("data");
        let db = Library::open(&data)?;
        match mode {
            "rules" => fs::write(root.join(".gitignore"), "[!a-z]*.md")?,
            "extra" => fs::write(root.join(".ignore"), "ignored")?,
            "root" => {
                fs::rename(&root, dir.path().join("old"))?;
                fs::create_dir(&root)?;
                fs::write(root.join("README.md"), "Deployment private-marker")?;
                fs::write(root.join(".gitignore"), "Cargo.toml\n# private-marker")?;
            }
            "link" => fs::hard_link(root.join("README.md"), root.join("other"))?,
            "ancestor" => fs::write(dir.path().join(".ignore"), "readme.md")?,
            _ => {
                rusqlite::Connection::open(data.join("needhound.sqlite3"))?.execute(
                    "UPDATE schedules SET scope=json_set(scope,'$.files[0]','Cargo.toml')",
                    [],
                )?;
            }
        }
        let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
        inotify::add_watch(&watch, root.join("README.md"), inotify::WatchFlags::ACCESS)?;
        runner::project_tick(&db, due - 1, |_| panic!(), || due, || false)?;
        let mut buf = [MaybeUninit::uninit(); 512];
        assert!(
            matches!(
                inotify::Reader::new(watch, &mut buf).next(),
                Err(Errno::WOULDBLOCK)
            ),
            "{mode}"
        );
        let state = db.project_schedule(&id)?;
        assert!(
            matches!(state.mode, Mode::Manual) && !state.pending,
            "{mode}"
        );
        assert_eq!(db.activity()?[0]["read"]["status"], "complete");
        assert!(
            !fs::read(data.join("needhound.sqlite3"))?
                .windows(14)
                .any(|w| w == b"private-marker")
        );
    }
    Ok(())
}

#[test]
fn project_claims_exclude_manual_reads_and_stop_invalidates_completion() -> Result<()> {
    let dir = tempdir()?;
    let (id, due) = enable(&folder(dir.path())?)?;
    let data = dir.path().join("data");
    let root = dir.path().join("tide");
    let db = Library::open(&data)?;
    let other = Library::open(&data)?;
    let job = db.claim_project(&id, due - 1, || due)?.unwrap();
    let app = project::router(HOST, &root, data.clone())?;
    call(&app, "POST", PROJECT, FILES, StatusCode::LOCKED);
    assert!(other.claim_project(&id, due - 1, || due)?.is_none());
    other.stop_project(&id, 1)?;
    assert!(!db.current_job(&job, due)?);
    db.finish_project(job, Err("late"), || Some(due))?;
    assert_eq!(db.project_schedule(&id)?.status.as_deref(), Some("Stopped"));
    Ok(())
}

#[test]
fn prior_result_skips_a_prompt_and_only_one_launch_can_use_a_pending_snapshot() -> Result<()> {
    let dir = tempdir()?;
    let (id, due) = enable(&folder(dir.path())?)?;
    let data = dir.path().join("data");
    let root = dir.path().join("tide");
    let mut db = Library::open(&data)?;
    fs::write(root.join("README.md"), "Testing database")?;
    let snapshot = crate::local::Review::prepare(&root)?.read(&["README.md".into()])?;
    let context = crate::agent::Context {
        project_id: id.clone(),
        draft: snapshot.draft,
    };
    let (_, key) = context.inputs(&snapshot.facts, false)?;
    db.record_result(
        &id,
        &key,
        needhound::Outcome::InsufficientEvidence {
            reason: "Check the observation".into(),
        },
        || Ok(()),
    )?;
    runner::project_tick(&db, due - 1, |_| panic!(), || due, || false)?;
    assert_eq!(
        db.project_schedule(&id)?.status.as_deref(),
        Some("No new observations")
    );
    fs::write(root.join("README.md"), "Deployment")?;
    runner::project_tick(&db, due - 1, |_| panic!(), || due + 21600, || false)?;
    let state = db.project_schedule(&id)?;
    assert!(state.pending);
    let open = || project::draft(HOST, &id, data.clone());
    let first = open()?;
    let manual = project::router(HOST, &root, data.clone())?;
    call(&manual, "POST", PROJECT, FILES, StatusCode::LOCKED);
    let keep = |app: &Router, version: i64, status| {
        call(
            app,
            "POST",
            PROJECT,
            &json!({"version":version,"keep":true}).to_string(),
            status,
        )
    };
    let share = json!({"recipient":"cli","context":context}).to_string();
    db.stop_project(&id, state.version)?;
    keep(&first, state.version, StatusCode::CONFLICT);
    call(
        &first,
        "POST",
        "/api/share",
        &share,
        StatusCode::UNPROCESSABLE_ENTITY,
    );
    let (a, b) = (open()?, open()?);
    fs::remove_dir_all(root)?;
    keep(&a, state.version + 1, StatusCode::OK);
    call(&b, "GET", PROJECT, "", StatusCode::GONE);
    keep(&b, state.version + 1, StatusCode::CONFLICT);
    call(
        &b,
        "POST",
        "/api/share",
        &share,
        StatusCode::UNPROCESSABLE_ENTITY,
    );
    assert!(!db.project_schedule(&id)?.pending);
    assert_eq!(db.results(&id)?.len(), 1);
    Ok(())
}

fn repository(data: &Path) -> Result<Router> {
    let (target, _) = fixture(false);
    let app = project::github(HOST, target, data.to_owned())?;
    call(&app, "PUT", PROJECT, "", StatusCode::OK);
    call(
        &app,
        "POST",
        PROJECT,
        &json!({"files":["README.md"],"commit":COMMIT}).to_string(),
        StatusCode::OK,
    );
    Ok(app)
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
        let dir = tempdir()?;
        let data = dir.path().join("data");
        let app = repository(&data)?;
        let offer = plan(&app, 0);
        for (from, to) in [
            ("Example/tide", "Example/other"),
            ("main", "next"),
            ("\"repository_id\":42", "\"repository_id\":43"),
        ] {
            assert!(offer.contains(from));
            call(
                &app,
                "POST",
                REVIEW,
                &offer.replace(from, to),
                StatusCode::CONFLICT,
            );
        }
        let (id, due) = enable(&app)?;
        let db = Library::open(&data)?;
        let log = Arc::new(Mutex::new(Vec::new()));
        let asleep = Arc::new(AtomicBool::new(false));
        let target = |name: &str| {
            assert_eq!(name, "Example/tide");
            let (calls, asleep, id) = (log.clone(), asleep.clone(), id.clone());
            let other = Mutex::new(Library::open(&data)?);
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
        crate::web::discover::schedule::tick(&db, due - 1, &|_, _| panic!(), || due, || false)?;
        runner::project_tick(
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

#[test]
#[ignore = "controlled project slot for tests/browser.py"]
fn run_slot() -> Result<()> {
    let Ok(mode) = std::env::var("NEEDHOUND_BROWSER_FIXTURE") else {
        return Ok(());
    };
    let db = Library::open(&std::env::current_dir()?.join(".needhound"))?;
    let due: i64 = std::env::var("NEEDHOUND_FIXTURE_DUE")?.parse()?;
    runner::project_tick(
        &db,
        due - 1,
        |name| {
            assert_eq!(name, "Example/tide");
            Ok(scheduled(mode.clone(), |path| {
                use std::io::Write;
                let mut log = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open("scheduled-requests")
                    .unwrap();
                writeln!(log, "{path}").unwrap();
            }))
        },
        || due,
        || false,
    )
}
