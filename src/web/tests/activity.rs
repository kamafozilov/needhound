use std::sync::atomic::{AtomicBool, Ordering};

use needhound::{
    packet::{Agent, Client, Run, RunState, Target, TargetKind},
    schedule::Mode,
};

use super::{fixture::*, *};
use crate::{
    github::tests::scheduled,
    web::{
        runner::{project_tick, topic_tick},
        schedules::{Run as Runner, work},
    },
};

const FILES: [&str; 1] = ["README.md"];
const DUE: i64 = START + SLOT;
const PENDING: &str = "/api/public/schedule/pending";

fn log(app: &Fixture, query: &str) -> Value {
    app.get(&format!("/api/activity{query}"))
}

fn newest(app: &Fixture) -> Value {
    log(app, "")["events"][0].clone()
}

fn read_folder(db: &Library, now: i64) -> Result<()> {
    project_tick(db, START, |_| panic!(), || now, || false)
}

fn sql(data: &std::path::Path, text: &str) -> Result<()> {
    Ok(rusqlite::Connection::open(data.join("needhound.sqlite3"))?.execute_batch(text)?)
}

fn inspect(app: &Fixture, kind: &str, id: &str) -> Value {
    let version = app.listed(id)["schedule"]["version"].clone();
    let body = json!({"kind":kind, "target":id, "version":version});
    app.call("PUT", PENDING, body, StatusCode::OK)
}

fn settle(app: &Fixture, offer: &Value, keep: bool) {
    let now = offer["updated"].as_i64().unwrap() + 60;
    app.clock.store(now, Ordering::SeqCst);
    let body = json!({"kind":offer["kind"], "target":offer["target"], "nonce":offer["nonce"], "keep":keep});
    app.call("POST", PENDING, body, StatusCode::OK);
}

fn scheduled_topic(data: &std::path::Path) -> Result<(Fixture, Library)> {
    let app = Fixture::new(Library::open(data)?)?;
    app.search();
    app.enable(&app.offer("discover", TOPIC, 0));
    Ok((app, Library::open(data)?))
}

#[test]
fn a_scheduled_read_counts_changed_items_and_never_stores_their_text() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let id = app.folder(&root, &FILES);
    app.enable(&app.offer("project", &id, 0));
    let db = Library::open(data.path())?;
    let page = format!("/projects/{id}");

    read_folder(&db, DUE)?;
    let same = newest(&app);
    assert_eq!(
        (&same["kind"], &same["outcome"]),
        (&json!("schedule"), &json!("nothing"))
    );
    assert_eq!(
        (&same["text"], &same["link"]),
        (&json!("Nothing new"), &json!(page))
    );

    fs::write(
        root.join("README.md"),
        "Deployment private-marker second-marker",
    )?;
    read_folder(&db, DUE + SLOT)?;
    let found = newest(&app);
    assert_eq!(found["outcome"], "done");
    assert_eq!(
        found["text"],
        "1 item is new or changed. It waits for your review"
    );
    assert_eq!(
        found["target"],
        json!({"kind":"project", "id":id, "name":"tide"})
    );
    assert_eq!(
        (&found["started"], &found["ended"]),
        (&json!(DUE + SLOT), &json!(DUE + SLOT))
    );
    assert_eq!(
        (&found["left_computer"], &found["out"]),
        (&json!(false), &Value::Null)
    );
    assert_eq!(found["link"], json!(format!("/schedule/project/{id}")));
    let offer = inspect(&app, "project", &id);
    assert_eq!(offer["changed"], 1);
    assert!(!offer.to_string().contains("marker"));
    let stored = db.project_draft(&id, db.project_schedule(&id)?.version)?;
    assert_eq!(stored.items.len(), 1);
    assert!(!serde_json::to_string(&stored)?.contains("marker"));
    for file in fs::read_dir(data.path())? {
        let path = file?.path();
        if !path.is_file() {
            continue;
        }
        let bytes = fs::read(path)?;
        assert!(!bytes.windows(13).any(|w| w == b"second-marker"));
    }

    settle(&app, &offer, false);
    let decided = newest(&app);
    assert_eq!(
        (&decided["kind"], &decided["link"]),
        (&json!("check"), &json!(page))
    );
    assert_eq!(decided["text"], "You discarded what the schedule found");
    read_folder(&db, DUE + 2 * SLOT)?;
    assert_eq!(app.listed(&id)["schedule"]["status"], "No new observations");

    fs::write(root.join("README.md"), "Testing database third-marker")?;
    read_folder(&db, DUE + 3 * SLOT)?;
    settle(&app, &inspect(&app, "project", &id), true);
    read_folder(&db, DUE + 4 * SLOT)?;
    assert_eq!(
        app.listed(&id)["schedule"]["pending"],
        true,
        "It was opened, but never read"
    );
    settle(&app, &inspect(&app, "project", &id), true);
    app.folder(&root, &FILES);
    read_folder(&db, DUE + 5 * SLOT)?;
    assert_eq!(app.listed(&id)["schedule"]["status"], "No new observations");
    assert_eq!(app.calls(), 0);
    Ok(())
}

#[test]
fn a_review_without_an_earlier_count_shows_its_stored_facts() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let id = app.folder(&root, &FILES);
    app.enable(&app.offer("project", &id, 0));
    let db = Library::open(data.path())?;
    sql(data.path(), "UPDATE project_state SET items=NULL")?;
    read_folder(&db, DUE)?;
    assert_eq!(app.listed(&id)["schedule"]["status"], "No new observations");
    fs::write(root.join("README.md"), "Deployment")?;
    read_folder(&db, DUE + SLOT)?;
    sql(
        data.path(),
        "UPDATE schedules SET pending=json_remove(pending,'$.items','$.changed')",
    )?;
    let offer = inspect(&app, "project", &id);
    assert_eq!(offer["changed"], Value::Null);
    assert!(
        offer["view"]["facts"][0]
            .as_str()
            .unwrap()
            .contains("Deployment")
    );
    settle(&app, &offer, false);
    Ok(())
}

#[test]
fn a_discarded_report_stays_away_and_only_new_reports_are_named() -> Result<()> {
    let data = private()?;
    let (app, db) = scheduled_topic(data.path())?;
    let tick = |mode: &str, now: i64| {
        topic_tick(
            &db,
            START,
            &sources::fixture(mode.into(), |_| {}),
            || now,
            || false,
        )
    };
    tick("updated", DUE)?;
    let found = newest(&app);
    assert_eq!(found["text"], "1 new report waits for your review");
    assert_eq!(
        found["out"],
        json!({"left":"GitHub and hn.algolia.com", "what":"The words “webhook retries”"})
    );
    assert_eq!(found["link"], "/schedule/discover/webhook%20retries");
    let offer = inspect(&app, "discover", TOPIC);
    assert_eq!(offer["view"]["new"], json!(["github:134"]));
    assert!(offer["view"]["leads"].as_array().unwrap().len() > 1);
    settle(&app, &offer, false);
    assert_eq!(newest(&app)["text"], "You discarded the new reports");

    let fewer = |endpoint, path: &str| {
        let updated = sources::fixture("updated".into(), |_| {});
        let mut answer: Value = serde_json::from_slice(&updated(endpoint, path)?).unwrap();
        if let Some(items) = answer.get_mut("items") {
            items.as_array_mut().unwrap().remove(4);
        }
        Ok(answer.to_string().into_bytes())
    };
    topic_tick(&db, START, &fewer, || DUE + SLOT, || false)?;
    assert_eq!(app.listed(TOPIC)["schedule"]["status"], "No new evidence");

    tick("limited", DUE + 2 * SLOT)?;
    let failed = newest(&app);
    assert_eq!(failed["outcome"], "failed");
    assert_eq!(
        failed["text"],
        "GitHub refused more requests for now. The schedule is paused"
    );
    let listed = app.listed(TOPIC);
    assert_eq!(listed["schedule"]["mode"], "manual");
    assert_eq!(listed["eligible"], true);
    Ok(())
}

#[test]
fn a_read_that_stops_early_says_why_and_a_restart_never_repeats_it() -> Result<()> {
    let data = private()?;
    let (app, db) = scheduled_topic(data.path())?;
    let stopped = Arc::new(AtomicBool::new(false));
    let listed = Arc::new(Mutex::new(vec![]));
    let (seen, stopping) = (listed.clone(), stopped.clone());
    let page = Fixture::new(Library::open(data.path())?)?;
    let fetch = move |endpoint, path: &str| {
        seen.lock().unwrap().push(newest(&page));
        stopping.store(true, Ordering::SeqCst);
        sources::fixture("updated".into(), |_| {})(endpoint, path)
    };
    topic_tick(
        &db,
        START,
        &fetch,
        || DUE,
        || stopped.load(Ordering::SeqCst),
    )?;
    let open = &listed.lock().unwrap()[0];
    assert_eq!(
        (&open["ended"], &open["outcome"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(open["text"], "Checking GitHub and Ask HN");
    let ended = newest(&app);
    assert_eq!(ended["outcome"], "stopped");
    assert!(
        ended["text"]
            .as_str()
            .unwrap()
            .starts_with("You turned schedules off")
    );

    let next = DUE + SLOT;
    let other = Mutex::new(Library::open(data.path())?);
    let fetch = move |endpoint, path: &str| {
        let other = other.lock().unwrap();
        if other.schedule(TOPIC).unwrap().version == 1 {
            other.stop_schedule(TOPIC, 1).unwrap();
        }
        sources::fixture("updated".into(), |_| {})(endpoint, path)
    };
    topic_tick(&db, START, &fetch, || next, || false)?;
    let ended = newest(&app);
    assert_eq!(ended["outcome"], "stopped");
    assert!(
        ended["text"]
            .as_str()
            .unwrap()
            .starts_with("The schedule changed")
    );
    assert!(!db.schedule(TOPIC)?.pending);

    let version = db.schedule(TOPIC)?.version;
    app.enable(&app.offer("discover", TOPIC, version));
    let job = db.claim_topic(TOPIC, START, DUE)?.unwrap();
    assert_eq!(db.reading()?, [TOPIC]);
    drop(job);
    let again = Fixture::new(Library::open(data.path())?)?;
    assert!(db.reading()?.is_empty());
    let ended = log(&again, "")["events"][1].clone();
    assert_eq!(ended["outcome"], "interrupted");
    assert_eq!(again.state()["runner"], json!({"active":false}));
    assert_eq!(again.listed(TOPIC)["schedule"]["running"], false);
    assert_eq!(again.calls(), 0);
    Ok(())
}

#[test]
fn a_library_that_cannot_be_written_stops_every_schedule_and_says_so() -> Result<()> {
    let data = private()?;
    let (app, db) = scheduled_topic(data.path())?;
    let broken = Library::open(data.path())?;
    sql(
        data.path(),
        "CREATE TRIGGER broken BEFORE UPDATE OF pending ON schedules
         BEGIN SELECT raise(ABORT, 'broken'); END",
    )?;
    let run = Runner::new(START + 1);
    let fetch = sources::fixture("updated".into(), |_| {});
    work(&broken, &run, &fetch, &|_| panic!(), &|| DUE);
    assert!(
        run.failure()
            .unwrap()
            .ends_with("Turn schedules on to try again.")
    );
    assert!(db.reading()?.is_empty());
    let ended = newest(&app);
    assert_eq!(ended["outcome"], "failed");
    assert!(ended["text"].as_str().unwrap().contains("could not write"));
    assert!(!db.schedule(TOPIC)?.pending);
    Ok(())
}

#[test]
fn a_paused_project_can_be_set_up_again_after_one_new_read() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let id = app.folder(&root, &FILES);
    app.enable(&app.offer("project", &id, 0));
    let db = Library::open(data.path())?;
    let away = dir.path().join("away");
    fs::rename(&root, &away)?;
    read_folder(&db, DUE)?;
    let paused = app.listed(&id);
    assert_eq!(
        paused["schedule"]["status"],
        "Paused. The folder was not found"
    );
    assert_eq!(
        (&paused["eligible"], &paused["state"]),
        (&json!(false), &json!("not_found"))
    );
    assert_eq!(
        newest(&app)["text"],
        "The folder was not found. The schedule is paused"
    );
    fs::rename(&away, &root)?;
    app.folder(&root, &FILES);
    let read = app.listed(&id);
    assert_eq!(
        (&read["eligible"], &read["state"]),
        (&json!(true), &json!("linked"))
    );
    let version = read["schedule"]["version"].as_i64().unwrap();
    app.enable(&app.offer("project", &id, version));
    assert_eq!(app.listed(&id)["schedule"]["status"], Value::Null);
    Ok(())
}

#[test]
fn a_changed_repository_needs_a_new_read_but_an_outage_does_not() -> Result<()> {
    for (mode, eligible) in [("limited", true), ("branch", false), ("private", false)] {
        let data = private()?;
        let app = Fixture::new(Library::open(data.path())?)?;
        let id = app.read();
        app.enable(&app.offer("project", &id, 0));
        let db = Library::open(data.path())?;
        let target = |_: &str| Ok(scheduled(mode.into(), |_| {}));
        project_tick(&db, START, target, || DUE, || false)?;
        assert!(matches!(db.project_schedule(&id)?.mode, Mode::Manual));
        assert_eq!(app.listed(&id)["eligible"], eligible, "{mode}");
        let out = &newest(&app)["out"];
        assert_eq!(*out, json!({"left":"GitHub", "what":"The repository name"}));
    }
    Ok(())
}

#[test]
fn a_disconnected_project_is_never_read_or_scheduled() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let id = app.folder(&root, &FILES);
    app.enable(&app.offer("project", &id, 0));
    fs::write(root.join("README.md"), "Deployment")?;
    sql(data.path(), "UPDATE project_state SET state='disconnected'")?;
    assert_eq!(app.listed(&id)["eligible"], false);
    app.no_offer("project", &id, 1, "busy");
    let db = Library::open(data.path())?;
    read_folder(&db, DUE)?;
    let state = db.project_schedule(&id)?;
    assert!(matches!(state.mode, Mode::Manual) && !state.pending);
    assert!(db.reading()?.is_empty());
    Ok(())
}

fn run(id: &str, target: (TargetKind, &str), started: i64) -> Run {
    Run {
        id: id.into(),
        target: Target {
            kind: target.0,
            id: target.1.into(),
            name: String::new(),
        },
        agent: Agent::Claude,
        allow_result: true,
        state: RunState::Expired,
        started,
        expires: started + 600,
        read_at: None,
        ended: Some(started + 600),
        client: None,
        asking: None,
        bytes: 1284,
        items: vec![],
        question: None,
        refused: None,
        late: false,
        result: None,
        start: None,
    }
}

#[test]
fn activity_joins_runs_filters_by_target_and_continues_where_a_part_ended() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let mut db = Library::open(data.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    assert_eq!(
        log(&app, ""),
        json!({"targets":[], "events":[], "more":null})
    );
    app.search();
    let id = app.folder(&root, &FILES);
    let outcome = Outcome::Recommendation {
        recommendation: Box::new(recommendation()?),
    };
    let result = db
        .record_result(&id, &[1; 32], outcome, || Ok(()))?
        .unwrap();
    let idea = result.idea_id.unwrap();

    db.save_run(&run("unread", (TargetKind::Topic, TOPIC), START + 5))?;
    let mut read = run("read", (TargetKind::Idea, &idea), START + 6);
    read.read_at = Some(START + 10);
    read.client = Some(Client {
        name: "codex-mcp-client".into(),
        version: None,
        matches: false,
    });
    db.save_run(&read)?;
    let all = log(&app, "");
    let kinds: Vec<_> = all["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["kind"])
        .collect();
    assert_eq!(kinds, ["run", "run", "read", "search"]);
    let [read, unread] = [&all["events"][0], &all["events"][1]];
    assert_eq!(read["out"], json!({"left":"Codex", "bytes":1284}));
    assert_eq!(read["text"], "The time ended before a result came");
    assert_eq!(
        (&read["mark"], &read["link"]),
        (&json!(0), &json!("/runs/read"))
    );
    assert_eq!(read["target"]["kind"], "idea");
    assert_eq!(
        (&unread["out"], &unread["left_computer"]),
        (&Value::Null, &json!(false))
    );
    assert_eq!(unread["text"], "The time ended. Nothing was read");

    let mine = log(&app, &format!("?target={id}"));
    assert_eq!(mine["events"].as_array().unwrap().len(), 2);
    assert_eq!(mine["targets"], all["targets"]);
    assert_eq!(
        log(&app, "?target=webhook+retries")["events"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(log(&app, "?target=unknown")["events"], json!([]));
    let [project, topic] = [&all["targets"][0], &all["targets"][1]];
    assert_eq!(
        (&project["name"], &project["mark"]),
        (&json!("tide"), &json!(0))
    );
    assert_eq!(
        project["attempt"]["text"],
        "The time ended before a result came"
    );
    assert_eq!(
        project["complete"],
        json!({"at":START, "text":"README.md, 1 item found"})
    );
    assert_eq!(topic["attempt"]["text"], "The time ended. Nothing was read");
    assert_eq!(topic["complete"]["at"], START);

    for n in 0..70 {
        let event = db.begin_event(
            "read",
            (TargetKind::Project, &id),
            None,
            START + 100 + n / 9,
        )?;
        db.end_event(event, "done", &format!("Read {n}"), START + 200)?;
    }
    let (mut seen, mut place) = (vec![], String::new());
    loop {
        let part = log(&app, &format!("?before={place}"));
        seen.extend(
            part["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["id"].clone()),
        );
        db.begin_event("read", (TargetKind::Project, &id), None, START + 999)?;
        match part["more"].as_str() {
            Some(more) => place = more.into(),
            None => break,
        }
    }
    assert_eq!(seen.len(), 74);
    let once: std::collections::HashSet<_> = seen.iter().map(Value::to_string).collect();
    assert_eq!(once.len(), 74);
    for place in ["x", "1.2", "1.2.3.4"] {
        let path = format!("/api/activity?before={place}");
        app.refuse("GET", &path, Value::Null, "invalid");
    }
    Ok(())
}

#[test]
fn records_from_before_the_list_still_name_the_last_attempt() -> Result<()> {
    let (dir, data) = (private()?, private()?);
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    app.folder(&root, &FILES);
    app.search();
    sql(
        data.path(),
        "DELETE FROM events; UPDATE project_reads SET status='incomplete'",
    )?;
    let all = log(&app, "");
    assert_eq!(all["events"], json!([]));
    let [project, topic] = [&all["targets"][0], &all["targets"][1]];
    assert_eq!(
        project["attempt"]["text"],
        "A read started and has not finished"
    );
    assert_eq!(project["complete"], Value::Null);
    assert_eq!(topic["complete"]["text"], "The search finished");
    Ok(())
}
