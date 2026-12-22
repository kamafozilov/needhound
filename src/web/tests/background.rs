use anyhow::Context;
use needhound::{GitHubRevision, ReadSource, schedule::Mode};
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use super::{fixture::*, *};
use crate::{
    github::tests::{UPDATED, scheduled},
    web::{
        runner,
        schedules::{Run, work},
    },
};

fn until(what: &str, check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn status(db: &Library, kind: &str, target: &str) -> Option<String> {
    match kind {
        "discover" => db.schedule(target),
        _ => db.project_schedule(target),
    }
    .unwrap()
    .status
}

#[test]
fn continuous_clock_counts_awake_time() {
    let before = runner::boot();
    std::thread::sleep(Duration::from_millis(20));
    let after = runner::boot();
    assert!(after - before >= Duration::from_millis(20));
    assert!(runner::suspended() < after);
}

#[test]
fn schedule_offers_are_one_use_versioned_and_bound_to_this_launch() -> Result<()> {
    let dir = private()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    let initial = app.state();
    assert_eq!(initial["runner"], json!({"active":false}));
    assert_eq!(initial["targets"], json!([]));
    app.no_offer("discover", TOPIC, 0, "busy");
    app.search();
    let id = app.read();
    let searched = app.calls();
    let topic = app.target("discover");
    let project = app.target("project");
    assert_eq!(topic["eligible"], true);
    assert_eq!(project["eligible"], true);
    assert_eq!(project["files"], json!(["README.md"]));
    app.no_offer("discover", TOPIC, 1, "stale");
    app.refuse(
        "PUT",
        &format!("{SCHEDULE}/review"),
        json!({"kind":"discover","target":TOPIC,"version":0,"hours":12}),
        "invalid",
    );
    let replaced = app.offer("discover", TOPIC, 0);
    let cancelled = app.offer("discover", TOPIC, 0);
    app.not_enabled(&replaced, "stale");
    app.call(
        "DELETE",
        &format!("{SCHEDULE}/review"),
        json!({"kind":"discover","target":TOPIC,"nonce":cancelled["nonce"]}),
        StatusCode::NO_CONTENT,
    );
    app.not_enabled(&cancelled, "used");
    let offer = app.offer("discover", TOPIC, 0);
    assert_eq!(offer["consent"]["first"], START + SLOT);
    assert!(
        offer["consent"]["scope"]["query"]
            .as_str()
            .unwrap()
            .contains("is:issue")
    );
    let mut swapped = offer.clone();
    swapped["kind"] = json!("project");
    app.not_enabled(&swapped, "stale");
    let offer = app.offer("discover", TOPIC, 0);
    swapped = offer.clone();
    swapped["target"] = json!("other topic");
    app.not_enabled(&swapped, "stale");
    let offer = app.offer("discover", TOPIC, 0);
    app.clock.store(START + 300, Ordering::SeqCst);
    app.not_enabled(&offer, "expired");
    app.clock.store(START, Ordering::SeqCst);
    let offer = app.offer("discover", TOPIC, 0);
    app.enable(&offer);
    app.not_enabled(&offer, "used");
    let db = Library::open(dir.path())?;
    assert!(matches!(
        db.schedule(TOPIC)?.mode,
        Mode::ReviewFirst {
            hours: 6,
            due
        } if due == START + SLOT
    ));
    let replace = app.offer("discover", TOPIC, 1);
    app.call(
        "POST",
        &format!("{SCHEDULE}/stop"),
        json!({"kind":"discover","target":TOPIC,"version":1}),
        StatusCode::OK,
    );
    app.refuse(
        "POST",
        &format!("{SCHEDULE}/stop"),
        json!({"kind":"discover","target":TOPIC,"version":1}),
        "stale",
    );
    app.not_enabled(&replace, "stale");
    assert!(matches!(db.schedule(TOPIC)?.mode, Mode::Manual));
    let project = app.offer("project", &id, 0);
    assert_eq!(
        project["consent"]["project"]["scope"]["source"]["repository"],
        "Example/tide"
    );
    let other = Fixture::new(Library::open(dir.path())?)?;
    assert_eq!(other.target("project")["eligible"], false);
    other.no_offer("project", &id, 0, "busy");
    other.not_enabled(&project, "stale");
    app.enable(&project);
    assert!(matches!(
        db.project_schedule(&id)?.mode,
        Mode::ReviewFirst { .. }
    ));
    assert_eq!(app.target("project")["eligible"], true);
    let stale = app.offer("project", &id, 1);
    app.read();
    app.not_enabled(&stale, "stale");
    assert_eq!(db.project_schedule(&id)?.version, 1);
    assert_eq!(app.calls(), searched + 4);
    assert_eq!(other.calls(), 0);
    assert_eq!(app.state()["runner"]["active"], false);
    Ok(())
}

#[test]
fn browser_runner_skips_missed_and_busy_slots_and_pauses_an_unlinked_folder() -> Result<()> {
    let dir = private()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    app.search();
    let id = app.read();
    for (kind, target) in [("discover", TOPIC), ("project", id.as_str())] {
        let offer = app.offer(kind, target, 0);
        app.enable(&offer);
    }
    let db = Library::open(dir.path())?;
    rusqlite::Connection::open(dir.path().join("needhound.sqlite3"))?.execute(
        "INSERT INTO schedules(kind,target,version,hours,due,scope) VALUES('project','folder-marker',1,6,?1,?2)",
        rusqlite::params![
            START + SLOT,
            json!({"source":{"kind":"folder","root":"/private-marker","identity":"x","rules":[]},
                "files":["README.md"]}).to_string()
        ],
    )?;
    assert!(
        db.due_projects(START + SLOT)?
            .contains(&"folder-marker".to_owned())
    );
    let project = &db.projects()?[0];
    let revision = GitHubRevision {
        repository_id: project["repository_id"].as_str().unwrap().parse()?,
        repository: "Example/tide".into(),
        commit: project["commit"].as_str().unwrap().into(),
    };
    let busy = Library::open(dir.path())?;
    let lock = busy.manual_lock(ReadSource::GitHub(&revision))?;
    assert!(lock.is_some());
    let before = app.calls();
    let started = app.runner(true);
    assert_eq!(started["active"], true);
    assert_eq!(started["started"], START + 1);
    app.updated.store(true, Ordering::SeqCst);
    app.clock.store(START + SLOT, Ordering::SeqCst);
    until("a scheduled collection", || {
        status(&db, "discover", TOPIC).as_deref() == Some("Ready to review")
            && status(&db, "project", &id).as_deref() == Some("Skipped busy target")
    });
    assert_eq!(app.calls(), before + 13);
    assert_eq!(app.runner(false), json!({"active":false}));
    assert_eq!(
        status(&db, "project", "folder-marker").as_deref(),
        Some("Scope changed. Review again")
    );
    assert!(db.due_projects(START + SLOT)?.is_empty());
    drop(lock);
    let missed = START + 2 * SLOT + 40;
    app.remote.store(true, Ordering::SeqCst);
    app.clock.store(missed, Ordering::SeqCst);
    let calls = app.calls();
    app.runner(true);
    until("a skipped slot", || {
        status(&db, "project", &id).as_deref() == Some("Missed interval")
    });
    app.runner(false);
    assert_eq!(app.calls(), calls);
    assert!(matches!(
        db.project_schedule(&id)?.mode,
        Mode::ReviewFirst { due, .. } if due == START + 3 * SLOT
    ));
    let pending = app.target("discover");
    assert_eq!(pending["schedule"]["pending"], true);
    let version = pending["schedule"]["version"].as_i64().unwrap();
    let path = format!("{SCHEDULE}/pending");
    let choice = |version: i64| json!({"kind":"discover","target":TOPIC,"version":version});
    let inspect = |version| app.call("PUT", &path, choice(version), StatusCode::OK);
    let keep = |ticket: &Value| json!({"kind":ticket["kind"],"target":ticket["target"],"nonce":ticket["nonce"],"keep":true});
    let refuse = |ticket: &Value, code| app.refuse("POST", &path, keep(ticket), code);
    app.refuse("PUT", &path, choice(version - 1), "stale");
    let first = inspect(version);
    assert!(first["view"]["leads"].to_string().contains("still fail"));
    let second = inspect(version);
    refuse(&first, "stale");
    db.stop_schedule(TOPIC, version)?;
    refuse(&second, "stale");
    let current = db.schedule(TOPIC)?.version;
    let revision = db.search(TOPIC)?.revision;
    let ticket = inspect(current);
    let kept = app.call("POST", &path, keep(&ticket), StatusCode::OK);
    assert_eq!(kept, Value::Null);
    refuse(&ticket, "used");
    app.refuse("PUT", &path, choice(current), "already_reviewed");
    assert!(!db.schedule(TOPIC)?.pending);
    assert_eq!(db.search(TOPIC)?.revision, revision + 1);
    assert_eq!(app.calls(), calls);
    Ok(())
}

#[test]
fn a_folder_schedule_reads_only_approved_files_and_waits_for_review() -> Result<()> {
    let dir = private()?;
    let data = private()?;
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let id = app.folder(&root, &["README.md"]);
    let listed = app.listed(&id);
    assert_eq!(listed["source"], "folder");
    assert_eq!(listed["eligible"], true);
    assert_eq!(listed["root"], json!(root));
    let project = &app.get("/api/projects")[0];
    assert_eq!(
        (&listed["mark"], &listed["state"]),
        (&project["mark"], &project["state"])
    );
    assert_eq!(listed["mark"], 0);
    assert_eq!(listed["files"], json!(["README.md"]));
    assert_eq!(listed["schedule"]["mode"], "manual");
    for hours in [1, 12, 25] {
        app.refuse(
            "PUT",
            &format!("{SCHEDULE}/review"),
            json!({"kind":"project","target":id,"version":0,"hours":hours}),
            "invalid",
        );
    }
    let stale = app.offer("project", &id, 0);
    app.folder(&root, &["README.md"]);
    app.not_enabled(&stale, "stale");
    let offer = app.offer("project", &id, 0);
    let scope = &offer["consent"]["project"]["scope"];
    assert_eq!(scope["files"], json!(["README.md"]));
    assert_eq!(scope["source"]["root"], json!(root));
    assert_eq!(scope["source"]["rules"][0]["name"], ".gitignore");
    assert!(!offer.to_string().contains("private-marker"));
    app.enable(&offer);
    app.not_enabled(&offer, "used");
    let other = Fixture::new(Library::open(data.path())?)?;
    assert_eq!(other.listed(&id)["eligible"], false);
    assert_eq!(other.state()["runner"]["active"], false);
    other.no_offer("project", &id, 1, "busy");

    let db = Library::open(data.path())?;
    fs::write(root.join("README.md"), "Deployment private-marker")?;
    #[cfg(target_os = "linux")]
    let watch = {
        use rustix::fs::inotify;
        let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
        inotify::add_watch(&watch, &root, inotify::WatchFlags::ACCESS)?;
        watch
    };
    app.clock.store(START + SLOT, Ordering::SeqCst);
    assert_eq!(status(&db, "project", &id), None);
    app.clock.store(START, Ordering::SeqCst);
    app.runner(true);
    app.clock.store(START + SLOT, Ordering::SeqCst);
    until("a scheduled folder read", || {
        db.project_schedule(&id).unwrap().pending
    });
    app.runner(false);
    #[cfg(target_os = "linux")]
    {
        let mut buf = [std::mem::MaybeUninit::uninit(); 1024];
        let mut events = rustix::fs::inotify::Reader::new(&watch, &mut buf);
        for name in [c".gitignore", c"README.md"] {
            assert_eq!(events.next()?.file_name().unwrap(), name);
        }
        assert!(matches!(events.next(), Err(rustix::io::Errno::WOULDBLOCK)));
    }
    let plan = app.call("PUT", "/api/folder", json!({"path":root}), StatusCode::OK);
    app.refuse(
        "POST",
        "/api/folder",
        json!({"nonce":plan["nonce"],"files":["README.md"]}),
        "pending_review",
    );
    let listed = app.listed(&id);
    assert_eq!(listed["eligible"], false);
    let ticket = app.call(
        "PUT",
        &format!("{SCHEDULE}/pending"),
        json!({"kind":"project","target":id,"version":listed["schedule"]["version"]}),
        StatusCode::OK,
    );
    assert_eq!(ticket["view"]["root"], json!(root));
    assert_eq!(ticket["view"]["repository"], Value::Null);
    assert_eq!(ticket["view"]["files"], json!(["README.md"]));
    assert!(ticket["view"]["facts"].to_string().contains("Deployment"));
    assert!(!ticket.to_string().contains("private-marker"));
    let summary = app.call(
        "POST",
        &format!("{SCHEDULE}/pending"),
        json!({"kind":"project","target":id,"nonce":ticket["nonce"],"keep":true}),
        StatusCode::OK,
    );
    assert_eq!(summary["github"], Value::Null);
    assert_eq!(summary["snapshot"]["used"], json!(["README.md"]));
    assert_eq!(app.listed(&id)["eligible"], true);

    fs::write(root.join("README.md"), "Usage")?;
    app.clock.store(START + 2 * SLOT + 40, Ordering::SeqCst);
    runner::project_tick(&db, START, |_| panic!(), || START + 2 * SLOT + 40, || false)?;
    assert_eq!(
        status(&db, "project", &id).as_deref(),
        Some("Missed interval")
    );
    assert!(!db.project_schedule(&id)?.pending);
    assert_eq!(app.calls() + other.calls(), 0);
    Ok(())
}

#[test]
fn a_changed_folder_pauses_and_needs_a_new_review() -> Result<()> {
    for change in ["root", "rules", "extra", "ancestor", "link", "missing"] {
        let dir = private()?;
        let data = private()?;
        let root = tide(dir.path())?;
        let app = Fixture::new(Library::open(data.path())?)?;
        let id = app.folder(&root, &["README.md"]);
        app.enable(&app.offer("project", &id, 0));
        let outside = dir.path().join("outside");
        match change {
            "root" => {
                fs::rename(&root, &outside)?;
                tide(dir.path())?;
            }
            "rules" => fs::write(root.join(".gitignore"), "package.json")?,
            "extra" => fs::write(root.join(".ignore"), "package.json")?,
            "ancestor" => fs::write(dir.path().join(".gitignore"), "package.json")?,
            "link" => {
                fs::write(&outside, "Deployment")?;
                fs::remove_file(root.join("README.md"))?;
                std::os::unix::fs::symlink(&outside, root.join("README.md"))?;
            }
            _ => fs::remove_file(root.join("README.md"))?,
        }
        let db = Library::open(data.path())?;
        let due = START + SLOT;
        runner::project_tick(&db, START, |_| panic!(), || due, || false)?;
        app.clock.store(due, Ordering::SeqCst);
        let listed = app.listed(&id);
        assert_eq!(listed["schedule"]["mode"], "manual", "{change}");
        assert_eq!(listed["schedule"]["pending"], false, "{change}");
        assert_eq!(listed["eligible"], false, "{change}");
        assert!(
            listed["schedule"]["status"]
                .as_str()
                .unwrap()
                .starts_with("Paused. "),
            "{change}"
        );
        let version = listed["schedule"]["version"].as_i64().unwrap();
        app.no_offer("project", &id, version, "busy");
        if change == "rules" {
            assert_eq!(app.folder(&root, &["README.md"]), id);
            app.enable(&app.offer("project", &id, version));
            assert!(app.listed(&id)["schedule"]["status"].is_null());
        }
    }
    Ok(())
}

#[test]
fn stopping_the_runner_blocks_further_requests_and_late_results() -> Result<()> {
    let dir = private()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    app.search();
    let id = app.read();
    let offer = app.offer("project", &id, 0);
    app.enable(&offer);
    let db = Library::open(dir.path())?;
    let run = Run::new(START + 1);
    let calls = Calls::default();
    let (log, stopping) = (calls.clone(), run.clone());
    let select = move |_: &str| {
        let (log, stopping) = (log.clone(), stopping.clone());
        Ok(scheduled("changed".into(), move |path| {
            log.lock().unwrap().push(path.to_owned());
            stopping.stop();
        }))
    };
    let unused = |_: crate::public::Endpoint, _: &str| -> crate::public::Result<Vec<u8>> {
        panic!("unexpected Discover request")
    };
    work(&db, &run, &unused, &select, &|| START + SLOT);
    assert_eq!(*calls.lock().unwrap(), ["/repos/Example/tide"]);
    let state = db.project_schedule(&id)?;
    assert_eq!(state.status.as_deref(), Some("Unfinished"));
    assert!(!state.pending);
    Ok(())
}

#[test]
fn a_ready_summary_is_inspected_and_used_once_without_source_calls() -> Result<()> {
    let dir = private()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    let id = app.read();
    let offer = app.offer("project", &id, 0);
    app.enable(&offer);
    app.remote.store(true, Ordering::SeqCst);
    app.runner(true);
    app.clock.store(START + SLOT, Ordering::SeqCst);
    let db = Library::open(dir.path())?;
    until("a scheduled read", || {
        db.project_schedule(&id).unwrap().pending
    });
    app.runner(false);
    let calls = app.calls();
    let version = db.project_schedule(&id)?.version;
    let body = json!({"kind":"project","target":id,"version":version});
    let ticket = app.call(
        "PUT",
        &format!("{SCHEDULE}/pending"),
        body.clone(),
        StatusCode::OK,
    );
    assert_eq!(ticket["view"]["commit"], UPDATED);
    assert!(
        ticket["view"]["facts"][0]
            .as_str()
            .unwrap()
            .contains("Deployment")
    );
    let choice = json!({"kind":"project","target":id,"nonce":ticket["nonce"],"keep":true});
    let mut other = choice.clone();
    other["kind"] = json!("discover");
    app.refuse("POST", &format!("{SCHEDULE}/pending"), other, "stale");
    let closed = app.call(
        "PUT",
        &format!("{SCHEDULE}/pending"),
        body.clone(),
        StatusCode::OK,
    );
    let close = json!({"kind":"project","target":id,"nonce":closed["nonce"]});
    app.call(
        "DELETE",
        &format!("{SCHEDULE}/pending"),
        close.clone(),
        StatusCode::NO_CONTENT,
    );
    let mut late = close;
    late["keep"] = json!(true);
    app.refuse("POST", &format!("{SCHEDULE}/pending"), late, "used");
    assert!(db.project_schedule(&id)?.pending);
    let ticket = app.call(
        "PUT",
        &format!("{SCHEDULE}/pending"),
        body.clone(),
        StatusCode::OK,
    );
    let choice = json!({"kind":"project","target":id,"nonce":ticket["nonce"],"keep":true});
    let summary = app.call(
        "POST",
        &format!("{SCHEDULE}/pending"),
        choice.clone(),
        StatusCode::OK,
    );
    assert_eq!(summary["github"]["commit"], UPDATED);
    assert!(
        summary["snapshot"]["facts"]
            .to_string()
            .contains("Deployment")
    );
    assert_eq!(summary["recorded"], Value::Null);
    app.refuse("POST", &format!("{SCHEDULE}/pending"), choice, "used");
    app.refuse(
        "PUT",
        &format!("{SCHEDULE}/pending"),
        body,
        "already_reviewed",
    );
    let state = db.project_schedule(&id)?;
    assert!(!state.pending);
    assert_eq!(state.status.as_deref(), Some("Opened for review"));
    assert_eq!(app.calls(), calls);
    Ok(())
}

#[test]
fn target_locks_exclude_another_process() -> Result<()> {
    let dir = private()?;
    let db = Library::open(dir.path())?;
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            "web::tests::background::hold_lock",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("NEEDHOUND_LOCK_HOLDER", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().ends_with("held")));
    assert!(db.collection_lock(TOPIC)?.is_none());
    drop(child.stdin.take());
    assert!(child.wait()?.success());
    assert!(db.collection_lock(TOPIC)?.is_some());
    Ok(())
}

#[test]
#[ignore = "lock holder for target_locks_exclude_another_process"]
fn hold_lock() -> Result<()> {
    let Ok(dir) = std::env::var("NEEDHOUND_LOCK_HOLDER") else {
        return Ok(());
    };
    let db = Library::open(std::path::Path::new(&dir))?;
    let _lock = db.collection_lock(TOPIC)?.context("Lock busy")?;
    println!("held");
    std::io::stdin().lines().for_each(drop);
    Ok(())
}

fn hooked(
    data: &std::path::Path,
    hook: impl Fn() + Clone + Send + Sync + 'static,
) -> Result<Fixture> {
    let picker = Box::new(|| panic!("unexpected folder dialog"));
    let app = Fixture::with(Library::open(data)?, "complete", picker, move |_| hook())?;
    app.search();
    app.enable(&app.offer("discover", TOPIC, 0));
    Ok(app)
}

#[test]
fn a_crash_turns_the_switch_off_and_says_so() -> Result<()> {
    let dir = private()?;
    let crash = Arc::new(AtomicBool::new(false));
    let armed = crash.clone();
    let app = hooked(dir.path(), move || {
        assert!(!armed.load(Ordering::SeqCst), "a planned crash")
    })?;
    crash.store(true, Ordering::SeqCst);
    app.runner(true);
    app.clock.store(START + SLOT, Ordering::SeqCst);
    until("the switch to turn off", || {
        app.state()["runner"]["active"] == false
    });
    let failure = app.state()["runner"]["failure"].clone();
    assert!(failure.as_str().unwrap().starts_with("NeedHound could not"));
    let db = Library::open(dir.path())?;
    until("the open line to end", || db.reading().unwrap().is_empty());
    assert!(!db.schedule(TOPIC)?.pending);
    crash.store(false, Ordering::SeqCst);
    assert_eq!(app.runner(true)["failure"], Value::Null);
    app.runner(false);
    Ok(())
}

#[test]
fn a_new_start_waits_for_the_last_request_of_the_one_before() -> Result<()> {
    let dir = private()?;
    let (hold, held) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (wait, inside) = (hold.clone(), held.clone());
    let app = hooked(dir.path(), move || {
        while wait.load(Ordering::SeqCst) {
            inside.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(10));
        }
    })?;
    let id = app.read();
    app.clock.store(START + 30, Ordering::SeqCst);
    app.enable(&app.offer("project", &id, 0));
    let db = Library::open(dir.path())?;
    hold.store(true, Ordering::SeqCst);
    app.runner(true);
    app.clock.store(START + SLOT, Ordering::SeqCst);
    until("a request to start", || held.load(Ordering::SeqCst));
    app.runner(false);
    app.clock.store(START + SLOT + 90, Ordering::SeqCst);
    app.runner(true);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(status(&db, "project", &id), None, "Two workers at once");
    hold.store(false, Ordering::SeqCst);
    until("the second worker", || {
        status(&db, "project", &id).as_deref() == Some("Missed interval")
    });
    app.runner(false);
    assert!(!db.schedule(TOPIC)?.pending);
    Ok(())
}
