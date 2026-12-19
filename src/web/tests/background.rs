use super::*;
use crate::{
    github::tests::{UPDATED, logged, scheduled},
    web::{
        browsing::with_clock,
        runner,
        schedules::{Run, work},
    },
};
use needhound::{GitHubRevision, ReadSource, schedule::Mode};
use serde_json::json;
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, AtomicI64, Ordering},
    time::{Duration, Instant},
};

const START: i64 = 1_800_000_000;
const SLOT: i64 = 6 * 3600;
const SCHEDULE: &str = "/api/public/schedule";
const TOPIC: &str = "webhook retries";

type Calls = Arc<Mutex<Vec<String>>>;

struct Fixture {
    app: Router,
    session: String,
    clock: Arc<AtomicI64>,
    calls: Calls,
    updated: Arc<AtomicBool>,
    remote: Arc<AtomicBool>,
}

impl Fixture {
    fn new(db: Library) -> Result<Self> {
        let calls = Calls::default();
        let clock = Arc::new(AtomicI64::new(START));
        let updated = Arc::new(AtomicBool::new(false));
        let remote = Arc::new(AtomicBool::new(false));
        let record = |calls: &Calls| {
            let calls = calls.clone();
            move |path: &str| calls.lock().unwrap().push(path.to_owned())
        };
        let complete = sources::fixture("complete".into(), record(&calls));
        let changed = sources::fixture("updated".into(), record(&calls));
        let flag = updated.clone();
        let fetch: Box<crate::discover::Fetch> = Box::new(move |endpoint, path| {
            if flag.load(Ordering::SeqCst) {
                changed(endpoint, path)
            } else {
                complete(endpoint, path)
            }
        });
        let (log, flag) = (record(&calls), remote.clone());
        let select = move |name: &str| {
            if flag.load(Ordering::SeqCst) {
                Ok(scheduled("changed".into(), log.clone()))
            } else {
                logged(name, log.clone())
            }
        };
        let time = clock.clone();
        let app = with_clock(
            HOST,
            db,
            select,
            fetch,
            Box::new(|| panic!("unexpected folder dialog")),
            Arc::new(move || time.load(Ordering::SeqCst)),
        )?;
        let session = token(&app);
        Ok(Self {
            app,
            session,
            clock,
            calls,
            updated,
            remote,
        })
    }

    fn call(&self, method: &str, path: &str, body: Value, status: StatusCode) -> Value {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("host", HOST)
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .header(SESSION, &self.session);
        let text = send(&self.app, request, &body.to_string(), status);
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    fn state(&self) -> Value {
        let request = get(SCHEDULE).header(SESSION, &self.session);
        serde_json::from_str(&send(&self.app, request, "", StatusCode::OK)).unwrap()
    }

    fn target(&self, kind: &str) -> Value {
        self.state()["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["kind"] == kind && t["source"] != "folder")
            .unwrap()
            .clone()
    }

    fn calls(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    fn search(&self) {
        let ticket = self.call(
            "PUT",
            "/api/public/discover",
            json!({"topic":TOPIC,"retry":false}),
            StatusCode::OK,
        );
        self.call(
            "POST",
            "/api/public/discover",
            ticket,
            StatusCode::NO_CONTENT,
        );
    }

    fn read(&self) -> String {
        let choice = self.call(
            "PUT",
            "/api/public/github",
            json!({"repository":"example/tide"}),
            StatusCode::OK,
        );
        let plan = self.call("POST", "/api/public/github", choice, StatusCode::OK);
        let preview = self.call(
            "POST",
            "/api/public/github/files",
            json!({"nonce":plan["nonce"],"repository":plan["github"]["repository"],
                "commit":plan["github"]["commit"],"files":["README.md"]}),
            StatusCode::OK,
        );
        preview["project_id"].as_str().unwrap().to_owned()
    }

    fn offer(&self, kind: &str, target: &str, version: i64, status: StatusCode) -> Value {
        self.call(
            "PUT",
            &format!("{SCHEDULE}/review"),
            json!({"kind":kind,"target":target,"version":version,"hours":6}),
            status,
        )
    }

    fn enable(&self, offer: &Value, status: StatusCode) {
        self.call(
            "POST",
            &format!("{SCHEDULE}/review"),
            json!({"kind":offer["kind"],"target":offer["target"],"nonce":offer["nonce"]}),
            status,
        );
    }

    fn runner(&self, active: bool) -> Value {
        self.call(
            "PUT",
            &format!("{SCHEDULE}/runner"),
            json!({"active":active}),
            StatusCode::OK,
        )
    }
}

fn private() -> Result<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir()?;
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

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
    app.offer("discover", TOPIC, 0, StatusCode::CONFLICT);
    app.search();
    let id = app.read();
    let searched = app.calls();
    let topic = app.target("discover");
    let project = app.target("project");
    assert_eq!(topic["eligible"], true);
    assert_eq!(project["eligible"], true);
    assert_eq!(project["files"], json!(["README.md"]));
    app.offer("discover", TOPIC, 1, StatusCode::CONFLICT);
    app.call(
        "PUT",
        &format!("{SCHEDULE}/review"),
        json!({"kind":"discover","target":TOPIC,"version":0,"hours":12}),
        StatusCode::CONFLICT,
    );
    let replaced = app.offer("discover", TOPIC, 0, StatusCode::OK);
    let cancelled = app.offer("discover", TOPIC, 0, StatusCode::OK);
    app.enable(&replaced, StatusCode::CONFLICT);
    app.call(
        "DELETE",
        &format!("{SCHEDULE}/review"),
        json!({"kind":"discover","target":TOPIC,"nonce":cancelled["nonce"]}),
        StatusCode::NO_CONTENT,
    );
    app.enable(&cancelled, StatusCode::CONFLICT);
    let offer = app.offer("discover", TOPIC, 0, StatusCode::OK);
    assert_eq!(offer["consent"]["first"], START + SLOT);
    assert!(
        offer["consent"]["scope"]["query"]
            .as_str()
            .unwrap()
            .contains("is:issue")
    );
    let mut swapped = offer.clone();
    swapped["kind"] = json!("project");
    app.enable(&swapped, StatusCode::CONFLICT);
    let offer = app.offer("discover", TOPIC, 0, StatusCode::OK);
    swapped = offer.clone();
    swapped["target"] = json!("other topic");
    app.enable(&swapped, StatusCode::CONFLICT);
    let offer = app.offer("discover", TOPIC, 0, StatusCode::OK);
    app.clock.store(START + 300, Ordering::SeqCst);
    app.enable(&offer, StatusCode::CONFLICT);
    app.clock.store(START, Ordering::SeqCst);
    let offer = app.offer("discover", TOPIC, 0, StatusCode::OK);
    app.enable(&offer, StatusCode::OK);
    app.enable(&offer, StatusCode::CONFLICT);
    let db = Library::open(dir.path())?;
    assert!(matches!(
        db.schedule(TOPIC)?.mode,
        Mode::ReviewFirst {
            hours: 6,
            due
        } if due == START + SLOT
    ));
    let replace = app.offer("discover", TOPIC, 1, StatusCode::OK);
    app.call(
        "POST",
        &format!("{SCHEDULE}/stop"),
        json!({"kind":"discover","target":TOPIC,"version":1}),
        StatusCode::OK,
    );
    app.call(
        "POST",
        &format!("{SCHEDULE}/stop"),
        json!({"kind":"discover","target":TOPIC,"version":1}),
        StatusCode::CONFLICT,
    );
    app.enable(&replace, StatusCode::CONFLICT);
    assert!(matches!(db.schedule(TOPIC)?.mode, Mode::Manual));
    let project = app.offer("project", &id, 0, StatusCode::OK);
    assert_eq!(
        project["consent"]["project"]["scope"]["source"]["repository"],
        "Example/tide"
    );
    let other = Fixture::new(Library::open(dir.path())?)?;
    assert_eq!(other.target("project")["eligible"], false);
    other.offer("project", &id, 0, StatusCode::CONFLICT);
    other.enable(&project, StatusCode::CONFLICT);
    app.enable(&project, StatusCode::OK);
    assert!(matches!(
        db.project_schedule(&id)?.mode,
        Mode::ReviewFirst { .. }
    ));
    assert_eq!(app.target("project")["eligible"], true);
    let stale = app.offer("project", &id, 1, StatusCode::OK);
    app.read();
    app.enable(&stale, StatusCode::CONFLICT);
    assert_eq!(db.project_schedule(&id)?.version, 1);
    assert_eq!(app.calls(), searched + 4);
    assert_eq!(other.calls(), 0);
    assert_eq!(app.state()["runner"]["active"], false);
    Ok(())
}

#[test]
fn browser_runner_skips_missed_and_busy_slots_and_leaves_folders_alone() -> Result<()> {
    let dir = private()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    app.search();
    let id = app.read();
    for (kind, target) in [("discover", TOPIC), ("project", id.as_str())] {
        let offer = app.offer(kind, target, 0, StatusCode::OK);
        app.enable(&offer, StatusCode::OK);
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
        db.due_projects_from(START + SLOT, &["git_hub"])?
            .iter()
            .all(|t| t == &id)
    );
    let history = db.github_history()?;
    let revision = GitHubRevision {
        repository_id: history[0]["repository_id"].as_str().unwrap().parse()?,
        repository: "Example/tide".into(),
        commit: history[0]["commit"].as_str().unwrap().into(),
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
    assert_eq!(status(&db, "project", "folder-marker"), None);
    assert!(
        db.due_projects(START + SLOT)?
            .contains(&"folder-marker".to_owned())
    );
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
    let inspect = |version: i64, status| {
        app.call(
            "PUT",
            &format!("{SCHEDULE}/pending"),
            json!({"kind":"discover","target":TOPIC,"version":version}),
            status,
        )
    };
    let resolve = |ticket: &Value, keep: bool, status| {
        app.call(
            "POST",
            &format!("{SCHEDULE}/pending"),
            json!({"kind":ticket["kind"],"target":ticket["target"],"nonce":ticket["nonce"],"keep":keep}),
            status,
        )
    };
    inspect(version - 1, StatusCode::CONFLICT);
    let first = inspect(version, StatusCode::OK);
    assert!(first["view"]["leads"].to_string().contains("still fail"));
    let second = inspect(version, StatusCode::OK);
    resolve(&first, true, StatusCode::CONFLICT);
    db.stop_schedule(TOPIC, version)?;
    resolve(&second, true, StatusCode::CONFLICT);
    let current = db.schedule(TOPIC)?.version;
    let revision = db.search(TOPIC)?.revision;
    let ticket = inspect(current, StatusCode::OK);
    assert_eq!(resolve(&ticket, true, StatusCode::OK), Value::Null);
    resolve(&ticket, true, StatusCode::CONFLICT);
    assert!(!db.schedule(TOPIC)?.pending);
    assert_eq!(db.search(TOPIC)?.revision, revision + 1);
    assert_eq!(app.calls(), calls);
    Ok(())
}

#[test]
fn stopping_the_runner_blocks_further_requests_and_late_results() -> Result<()> {
    let dir = private()?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    app.search();
    let id = app.read();
    let offer = app.offer("project", &id, 0, StatusCode::OK);
    app.enable(&offer, StatusCode::OK);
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
    let offer = app.offer("project", &id, 0, StatusCode::OK);
    app.enable(&offer, StatusCode::OK);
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
    app.call(
        "POST",
        &format!("{SCHEDULE}/pending"),
        other,
        StatusCode::CONFLICT,
    );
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
        summary["snapshot"]["draft"]
            .as_str()
            .unwrap()
            .contains("Deployment")
    );
    assert_eq!(summary["recorded"], Value::Null);
    app.call(
        "POST",
        &format!("{SCHEDULE}/pending"),
        choice,
        StatusCode::CONFLICT,
    );
    app.call(
        "PUT",
        &format!("{SCHEDULE}/pending"),
        body,
        StatusCode::CONFLICT,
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

#[test]
#[ignore = "loopback fixture for tests/schedules.py"]
fn serve_fixture() -> Result<()> {
    use std::io::Write;
    if std::env::var("NEEDHOUND_BROWSER_FIXTURE").is_err() {
        return Ok(());
    }
    let home = std::env::current_dir()?;
    let db = private_library(&home.join(".needhound"))?;
    let path = home.clone();
    let log = move |request: &str| {
        let mut output = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path.join("requests"))
            .unwrap();
        writeln!(output, "{request}").unwrap();
    };
    let switched = {
        let home = home.clone();
        move || home.join("scheduled").exists()
    };
    let complete = sources::fixture("complete".into(), log.clone());
    let changed = sources::fixture("updated".into(), log.clone());
    let (scheduled_now, select_now) = (switched.clone(), switched);
    let fetch: Box<crate::discover::Fetch> = Box::new(move |endpoint, path| {
        if scheduled_now() {
            changed(endpoint, path)
        } else {
            complete(endpoint, path)
        }
    });
    let select = move |name: &str| {
        if select_now() {
            Ok(scheduled("changed".into(), log.clone()))
        } else {
            logged(name, log.clone())
        }
    };
    let clock = move || {
        let offset = std::fs::read_to_string(home.join("offset")).unwrap_or_default();
        runner::now() + offset.trim().parse::<i64>().unwrap_or(0)
    };
    let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.set_nonblocking(true)?;
    let app = with_clock(
        &socket.local_addr()?.to_string(),
        db,
        select,
        fetch,
        Box::new(|| panic!("unexpected folder dialog")),
        Arc::new(clock),
    )?;
    listen(socket, app)
}
