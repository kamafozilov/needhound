use needhound::{
    discover::{Collection, Reply, Reviewed, Selection},
    schedule::Mode,
};
use serde_json::json;

use super::{
    fixture::{Calls, Fixture, TOPIC},
    sources::{PATH, fixture},
    *,
};
use crate::web::runner::topic_tick;

const API: &str = "/api/public/discover";
const SAVED: &str = "/api/public/discover/webhook%20retries";

fn unused() -> crate::web::browsing::folder::Picker {
    Box::new(|| panic!("unexpected folder dialog"))
}

#[test]
fn only_exact_review_can_read_public_sources_once() -> Result<()> {
    let dir = tempdir()?;
    let mut library = Library::open(dir.path())?;
    library.link_folder(
        "private",
        &dir.path().join("private-marker"),
        &["README.md"],
    )?;
    let app = Fixture::new(library)?;
    assert_eq!(app.get(API), json!([]));
    app.refuse("GET", SAVED, Value::Null, "not_found");
    for topic in [
        "",
        "   ",
        "\" repo:secret",
        "foo\nbar",
        "a/b",
        "https://elsewhere.invalid",
        "x&sort=x",
        &"a".repeat(65),
    ] {
        let error = app.refuse("PUT", API, json!({"topic":topic,"retry":false}), "invalid");
        assert_eq!(error["field"], "topic");
    }
    let plan = app.review_search();
    let query = plan["plan"]["query"].as_str().unwrap();
    assert!(query.contains("is:issue is:open is:public in:title,body"));
    assert!(!plan.to_string().contains("private-marker"));
    let text = plan.to_string();
    for request in [
        app.request("POST", API).header(SESSION, "other"),
        app.request("POST", API)
            .header("origin", "https://elsewhere.invalid"),
    ] {
        send(&app.app, request, &text, StatusCode::FORBIDDEN);
    }
    let mut changed = plan.clone();
    changed["plan"]["query"] = json!(query.replace("is:issue", "is:pr"));
    app.refuse("POST", API, changed, "stale");
    app.refuse("POST", API, plan, "used");
    let cancelled = app.review_search();
    app.call("DELETE", API, cancelled.clone(), StatusCode::NO_CONTENT);
    app.refuse("POST", API, cancelled, "used");
    assert_eq!(app.calls(), 0);
    let plan = app.review_search();
    app.call("POST", API, plan.clone(), StatusCode::NO_CONTENT);
    app.refuse("POST", API, plan, "used");
    assert_eq!(app.calls(), 13);
    let result = app.get(SAVED);
    assert!(!result.to_string().contains("marker"));
    assert_eq!(result["stage"], Value::Null);
    let leads = result["complete"]["leads"].as_array().unwrap();
    assert_eq!(leads.len(), 5);
    assert!(leads.iter().any(|g| g.as_array().unwrap().len() == 3));
    let listed = app.get(API);
    assert_eq!(
        listed[0]["checked"],
        result["complete"]["github"]["checked"]
    );
    assert_eq!(
        (&listed[0]["topic"], &listed[0]["leads"]),
        (&json!(TOPIC), &json!(5))
    );
    assert_eq!(listed[0]["partial"], false);
    assert_eq!(app.get("/api/state")["collecting"], json!([]));
    Ok(())
}

#[test]
fn a_running_search_names_the_real_stage() -> Result<()> {
    use std::sync::mpsc;
    let dir = tempdir()?;
    let (at, reached) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let wait = Arc::new(Mutex::new(wait));
    let log = move |path: &str| {
        if path == PATH || path == "/v0/askstories.json" {
            at.send(()).unwrap();
            wait.lock().unwrap().recv().unwrap();
        }
    };
    let app = Fixture::with(Library::open(dir.path())?, "limited", unused(), log)?;
    std::thread::scope(|scope| {
        scope.spawn(|| app.search());
        for stage in [
            json!({"github":"checking", "ask":"waiting"}),
            json!({"github":"failed", "ask":"checking"}),
        ] {
            reached.recv().unwrap();
            let state = app.get("/api/state");
            assert_eq!(state["collecting"], json!([TOPIC]));
            assert_eq!(app.get(SAVED)["stage"], stage);
            app.refuse("POST", API, app.review_search(), "busy");
            go.send(()).unwrap();
        }
    });
    let saved = app.get(SAVED);
    assert_eq!(saved["stage"], Value::Null);
    assert_eq!(
        saved["partial"]["github"]["error"],
        "Rate limited or denied"
    );
    assert_eq!(app.get(API)[0]["partial"], true);
    Ok(())
}

/// A search that waits at one address until the test lets it go on.
struct Held {
    app: Fixture,
    reached: std::sync::mpsc::Receiver<()>,
    go: std::sync::mpsc::Sender<()>,
}

fn held(path: &std::path::Path, at: &'static str) -> Result<Held> {
    use std::sync::mpsc;
    let (tell, reached) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let wait = Arc::new(Mutex::new(wait));
    let log = move |path: &str| {
        if path == at {
            tell.send(()).unwrap();
            wait.lock().unwrap().recv().unwrap();
        }
    };
    let app = Fixture::with(Library::open(path)?, "complete", unused(), log)?;
    Ok(Held { app, reached, go })
}

fn events(path: &std::path::Path) -> Result<Vec<(String, Option<String>)>> {
    let db = rusqlite::Connection::open(path.join("needhound.sqlite3"))?;
    let mut rows = db.prepare("SELECT outcome, text FROM events ORDER BY id")?;
    let rows = rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[test]
fn stop_prevents_the_next_request_and_keeps_what_finished() -> Result<()> {
    for (at, sent, github) in [
        (PATH, 1, false),
        ("/v0/askstories.json", 2, true),
        ("/v0/item/6.json", 4, true),
    ] {
        let dir = tempdir()?;
        let Held { app, reached, go } = held(dir.path(), at)?;
        std::thread::scope(|scope| {
            let search = scope.spawn(|| app.search());
            reached.recv().unwrap();
            app.call(
                "POST",
                &format!("{SAVED}/stop"),
                json!({}),
                StatusCode::NO_CONTENT,
            );
            let stopped = app.get(SAVED);
            assert_eq!(stopped["stage"], Value::Null);
            assert_eq!(stopped["stopped"], json!({"github":github, "ask":false}));
            assert_eq!(app.get("/api/state")["collecting"], json!([]));
            go.send(()).unwrap();
            search.join().unwrap();
            assert_eq!(app.get(SAVED), stopped, "A late answer was saved");
        });
        assert_eq!(app.calls(), sent, "A request left after Stop at {at}");
        let [(outcome, _)] = &events(dir.path())?[..] else {
            panic!("One search is one event");
        };
        assert_eq!(outcome, "stopped");
        let listed = app.get(API);
        assert_eq!(listed[0]["unfinished"], true);

        let body = json!({"topic":TOPIC, "retry":true});
        let plan = app.call("PUT", API, body, StatusCode::OK);
        assert_eq!(plan["plan"]["query"].is_null(), github);
        assert_eq!(plan["plan"]["ask"], true);
    }
    Ok(())
}

#[test]
fn a_new_search_can_start_while_the_stopped_one_still_waits_for_an_answer() -> Result<()> {
    let dir = tempdir()?;
    let Held { app, reached, go } = held(dir.path(), "/v0/item/12.json")?;
    std::thread::scope(|scope| {
        let first = scope.spawn(|| app.search());
        reached.recv().unwrap();
        app.call(
            "POST",
            &format!("{SAVED}/stop"),
            json!({}),
            StatusCode::NO_CONTENT,
        );
        let second = scope.spawn(|| app.search());
        go.send(()).unwrap();
        go.send(()).unwrap();
        first.join().unwrap();
        second.join().unwrap();
    });
    let saved = app.get(SAVED);
    assert_eq!(saved["partial"], Value::Null);
    assert_eq!(saved["stopped"], Value::Null);
    assert_eq!(saved["complete"]["leads"].as_array().unwrap().len(), 5);
    Ok(())
}

#[test]
fn a_repeat_that_stops_before_a_source_finishes_changes_nothing() -> Result<()> {
    let dir = tempdir()?;
    drop(saved_topic(dir.path())?);
    let Held { app, reached, go } = held(dir.path(), PATH)?;
    let before = app.get(SAVED);
    std::thread::scope(|scope| {
        scope.spawn(|| app.search());
        reached.recv().unwrap();
        app.call(
            "POST",
            &format!("{SAVED}/stop"),
            json!({}),
            StatusCode::NO_CONTENT,
        );
        go.send(()).unwrap();
    });
    let after = app.get(SAVED);
    assert_eq!(after["complete"], before["complete"]);
    assert_eq!(after["partial"], Value::Null);
    let db = Library::open(dir.path())?;
    let id = db.search(TOPIC)?.complete.unwrap().leads()[0][0].id.clone();
    db.review_reports(Selection {
        topic: TOPIC.into(),
        revision: after["revision"].as_i64().unwrap(),
        ids: vec![id],
    })?;
    Ok(())
}

#[test]
fn a_restart_keeps_the_finished_source_and_waits_for_a_new_approval() -> Result<()> {
    let dir = tempdir()?;
    let Held { app, reached, go } = held(dir.path(), "/v0/item/6.json")?;
    std::thread::scope(|scope| -> Result<()> {
        scope.spawn(|| app.search());
        reached.recv()?;
        drop(app.live.serving());
        go.send(())?;
        Ok(())
    })?;
    assert_eq!(app.calls(), 4, "A request left after NeedHound stopped");
    drop(app);

    let app = Fixture::new(Library::open(dir.path())?)?;
    let saved = app.get(SAVED);
    assert_eq!(saved["interrupted"], json!({"github":true, "ask":false}));
    assert_eq!(
        (&saved["stopped"], &saved["stage"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(events(dir.path())?[0].0, "interrupted");
    assert_eq!(app.calls(), 0);
    let body = json!({"topic":TOPIC, "retry":true});
    let plan = app.call("PUT", API, body, StatusCode::OK);
    assert_eq!(plan["plan"]["query"], Value::Null);
    app.call("POST", API, plan, StatusCode::NO_CONTENT);
    assert_eq!(app.calls(), 12, "GitHub was asked again");
    let saved = app.get(SAVED);
    assert_eq!(saved["interrupted"], Value::Null);
    assert_eq!(saved["complete"]["leads"].as_array().unwrap().len(), 5);
    Ok(())
}

#[test]
fn ask_hn_never_receives_the_topic() -> Result<()> {
    let dir = tempdir()?;
    let asked = Arc::new(Mutex::new(vec![]));
    let log = asked.clone();
    let app = Fixture::with(
        Library::open(dir.path())?,
        "complete",
        unused(),
        move |path| {
            log.lock().unwrap().push(path.to_owned());
        },
    )?;
    app.search();
    app.call("POST", API, app.review_search(), StatusCode::NO_CONTENT);
    let asked = asked.lock().unwrap();
    let (github, ask): (Vec<_>, Vec<_>) = asked.iter().partition(|path| *path == PATH);
    assert_eq!((github.len(), ask.len()), (2, 24));
    for path in ask {
        let item = path
            .strip_prefix("/v0/item/")
            .and_then(|rest| rest.strip_suffix(".json"));
        assert!(
            path == "/v0/askstories.json" || item.is_some_and(|id| id.parse::<u64>().is_ok()),
            "Ask HN received {path}"
        );
    }
    Ok(())
}

#[test]
fn a_search_that_cannot_be_saved_says_so() -> Result<()> {
    let dir = tempdir()?;
    let Held { app, reached, go } = held(dir.path(), PATH)?;
    let other = rusqlite::Connection::open(dir.path().join("needhound.sqlite3"))?;
    std::thread::scope(|scope| -> Result<()> {
        let search = scope.spawn(|| {
            app.refuse("POST", API, app.review_search(), "local");
        });
        reached.recv()?;
        other.execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON discover BEGIN SELECT RAISE(ABORT, 'full'); END",
        )?;
        go.send(())?;
        search.join().unwrap();
        Ok(())
    })?;
    assert_eq!(app.calls(), 1, "A search went on without its checkpoint");
    let saved = app.get(SAVED);
    assert!(
        saved["unsaved"]
            .as_str()
            .unwrap()
            .ends_with("Nothing was saved.")
    );
    assert_eq!(
        (&saved["stopped"], &saved["interrupted"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(events(dir.path())?[0].0, "failed");

    app.refuse("POST", API, app.review_search(), "local");
    assert_eq!(
        app.calls(),
        1,
        "A search that cannot be saved contacted GitHub"
    );
    other.execute_batch("DROP TRIGGER full")?;
    let plan = app.review_search();
    std::thread::scope(|scope| {
        scope.spawn(|| app.call("POST", API, plan, StatusCode::NO_CONTENT));
        reached.recv().unwrap();
        go.send(()).unwrap();
    });
    assert_eq!(app.get(SAVED)["unsaved"], Value::Null);
    Ok(())
}

#[test]
fn an_approval_covers_only_the_topic_as_it_was() -> Result<()> {
    let dir = tempdir()?;
    let mut db = saved_topic(dir.path())?;
    let app = Fixture::new(Library::open(dir.path())?)?;
    let plan = app.review_search();
    let same = db.search(TOPIC)?.complete.unwrap();
    db.checkpoint(TOPIC, 1, &same)?;
    app.refuse("POST", API, plan, "stale");

    let plan = app.review_search();
    let start = 1_800_000_000;
    let offer = db.review_schedule(TOPIC, 6, start)?;
    db.enable_schedule(&offer, start)?;
    let fetch = fixture("complete".into(), |_| {});
    topic_tick(&db, start, &fetch, || offer.first, || false)?;
    assert!(db.schedule(TOPIC)?.pending);
    app.refuse("POST", API, plan, "pending_review");
    assert_eq!(app.calls(), 0);
    assert_eq!(app.get(SAVED)["interrupted"], Value::Null);
    Ok(())
}

#[test]
fn one_topic_has_one_name() -> Result<()> {
    let dir = tempdir()?;
    drop(saved_topic(dir.path())?);
    let app = Fixture::new(Library::open(dir.path())?)?;
    let plan = |topic| {
        let body = json!({"topic":topic});
        app.call("PUT", API, body, StatusCode::OK)["plan"]["topic"].clone()
    };
    assert_eq!(plan("  Webhook   RETRIES "), TOPIC);
    assert_eq!(plan("CI  cache"), "CI cache");
    Ok(())
}

#[test]
fn bad_pages_never_replace_a_complete_search() -> Result<()> {
    let dir = tempdir()?;
    for mode in ["complete", "incomplete", "unsafe", "offline", "removed"] {
        let app = Fixture::with(Library::open(dir.path())?, mode, unused(), |_| {})?;
        app.search();
        let search = Library::open(dir.path())?.search(TOPIC)?;
        assert!(!search.unchanged);
        assert_eq!(
            search.partial.is_none(),
            matches!(mode, "complete" | "removed")
        );
        assert_eq!(
            search.complete.unwrap().ask.unwrap().reports.len(),
            if mode == "removed" { 2 } else { 3 }
        );
    }
    Ok(())
}

fn saved_topic(path: &std::path::Path) -> Result<Library> {
    let mut db = Library::open(path)?;
    let fetch = fixture("removed".into(), |_| {});
    db.checkpoint(
        TOPIC,
        0,
        &Collection {
            github: Some(crate::discover::collect(&fetch, TOPIC, true)),
            ask: Some(crate::discover::collect(&fetch, TOPIC, false)),
        },
    )?;
    Ok(db)
}

/// Two chosen reports, and a correct candidate about them.
fn chosen(db: &Library) -> Result<(Reviewed, Value)> {
    let search = db.search(TOPIC)?;
    let leads = search.complete.as_ref().unwrap().leads();
    let reports = leads
        .iter()
        .take(2)
        .map(|lead| &lead[0])
        .collect::<Vec<_>>();
    let ids = reports.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    let reviewed = db.review_reports(Selection {
        topic: TOPIC.into(),
        revision: search.revision,
        ids: ids.clone(),
    })?;
    let quote = |i: usize| {
        let words = reports[i].excerpt.split_whitespace().collect::<Vec<_>>();
        json!({"id":ids[i], "quote":words[1..5].join(" ")})
    };
    let last = reports[1].excerpt.split_whitespace().collect::<Vec<_>>();
    let candidate = json!({"kind":"candidate", "title":"Preview a retry",
        "need":"Teams cannot see the next attempt", "proposal":"Show it first",
        "reports":[quote(0), quote(1)], "alternative":"Relay",
        "comparison":{"id":ids[1], "quote":last[last.len() - 4..].join(" ")},
        "existing_capability":"It sends events again", "gap":"No preview"});
    Ok((reviewed, candidate))
}

#[test]
fn a_candidate_quotes_two_reports_and_another_passage() -> Result<()> {
    let dir = tempdir()?;
    let mut db = saved_topic(dir.path())?;
    let (_, good) = chosen(&db)?;
    let [first, second] = [0, 1].map(|i| good["reports"][i].clone());
    let other = db.search(TOPIC)?.complete.unwrap().leads()[2][0].clone();
    let unchosen = json!({"id":other.id, "quote":other.excerpt});
    let complete = db.search(TOPIC)?.complete.unwrap();
    let text = |i: usize| complete.leads()[i][0].excerpt.clone();
    let (one, two) = (text(0), text(1));
    let shared = one
        .split_whitespace()
        .find(|word| two.contains(word))
        .unwrap();
    let [here, there] = [&first, &second].map(|r| json!({"id":r["id"], "quote":shared}));
    let mut returns = |field: &str, value: Value| -> Result<String> {
        let mut candidate = good.clone();
        candidate[field] = value;
        let (reviewed, _) = chosen(&db)?;
        db.receive_analysis(&reviewed, serde_json::from_value(candidate)?, || Ok(()))
    };
    for (field, value) in [
        ("reports", json!([first])),
        ("reports", json!([first, first])),
        ("reports", json!([first, here])),
        ("reports", json!([here, there])),
        ("reports", json!([first, unchosen])),
        ("comparison", first.clone()),
        ("comparison", unchosen.clone()),
        ("comparison", json!({"id":second["id"], "quote":"made up"})),
        ("comparison", Value::Null),
        ("gap", json!("\u{2800}")),
        ("alternative", json!("")),
        ("project_id", json!("not allowed")),
    ] {
        assert!(returns(field, value.clone()).is_err(), "{field}: {value}");
    }
    returns("gap", json!("No preview"))?;
    Ok(())
}

#[test]
fn another_question_about_the_same_reports_gets_its_own_result() -> Result<()> {
    let dir = tempdir()?;
    let mut db = saved_topic(dir.path())?;
    let mut references = Vec::new();
    for question in [None, Some("Is this one team?"), Some("Who pays for it?")] {
        let reviewed = chosen(&db)?.0.asking(question.map(Into::into));
        let weak = |reason: &str| Reply::InsufficientEvidence {
            reason: reason.into(),
        };
        let reference = db.receive_analysis(&reviewed, weak("One team"), || Ok(()))?;
        assert!(
            db.receive_analysis(&reviewed, weak("Two teams"), || Ok(()))
                .is_err()
        );
        assert_eq!(db.previous_analysis(&reviewed)?.as_ref(), Some(&reference));
        references.push(reference);
    }
    references.sort();
    references.dedup();
    assert_eq!(references.len(), 3);
    let app = Fixture::new(db)?;
    let results = app.get(SAVED)["analyses"].clone();
    assert_eq!(
        results[0]["reviewed"]["question"], "Who pays for it?",
        "The screen cannot say what was asked"
    );
    assert_eq!(results[2]["reviewed"]["question"], Value::Null);
    Ok(())
}

#[test]
fn a_check_without_a_gap_gives_no_idea() -> Result<()> {
    let dir = tempdir()?;
    let mut db = saved_topic(dir.path())?;
    let (reviewed, candidate) = chosen(&db)?;
    let revision = db.search(TOPIC)?.revision;
    let mut references = Vec::new();
    for question in ["Is it solved?", "Is it one team?"] {
        let reply = serde_json::from_value(candidate.clone())?;
        let reviewed = reviewed.clone().asking(Some(question.into()));
        references.push(db.receive_analysis(&reviewed, reply, || Ok(()))?);
    }
    let app = Fixture::new(db)?;
    for (reference, assessment) in references.iter().zip([
        json!({"kind":"solved", "source":"Relay 5", "observation":"It has a preview"}),
        json!({"kind":"insufficient_evidence", "reason":"One team wrote both"}),
    ]) {
        let check = json!({"revision":revision, "assessment":assessment});
        let path = format!("{SAVED}/{reference}/check");
        let placed = app.call("PUT", &path, check, StatusCode::OK);
        assert_eq!(placed, json!({"id":null, "snapshot":null}));
    }
    assert_eq!(app.get("/api/library")["ideas"], json!([]));
    for result in app.get(SAVED)["analyses"].as_array().unwrap() {
        assert_eq!(result["idea_id"], Value::Null);
        assert_ne!(result["assessment"], Value::Null);
    }
    Ok(())
}

#[test]
fn a_person_turns_a_candidate_into_an_idea() -> Result<()> {
    let dir = tempdir()?;
    let mut db = saved_topic(dir.path())?;
    let (reviewed, candidate) = chosen(&db)?;
    let revision = db.search(TOPIC)?.revision;
    let reply = serde_json::from_value(candidate)?;
    let reference = db.receive_analysis(&reviewed, reply, || Ok(()))?;
    let app = Fixture::new(db)?;
    let path = format!("{SAVED}/{reference}/check");
    let check = |revision: i64, confirmed: bool, source: &str| {
        json!({"revision":revision, "assessment":{"kind":"supported", "independent":true,
            "same_need":true, "gap_confirmed":confirmed, "source":source,
            "observation":"The release notes list no preview"}})
    };
    app.refuse("PUT", &path, check(revision + 1, true, "Relay 4"), "stale");
    app.refuse("PUT", &path, check(revision, false, "Relay 4"), "invalid");
    let error = app.refuse("PUT", &path, check(revision, true, ""), "invalid");
    assert_eq!(error["field"], "source");
    let mut large = check(revision, true, "Relay 4");
    large["assessment"]["observation"] = json!("a".repeat(4096));
    app.refuse("PUT", &path, large, "too_large");
    let placed = app.call(
        "PUT",
        &path,
        check(revision, true, "Relay 4"),
        StatusCode::OK,
    );
    assert_eq!(placed["snapshot"], Value::Null);
    app.refuse(
        "PUT",
        &path,
        check(revision, true, "Relay 4"),
        "already_reviewed",
    );
    let library = app.get("/api/library");
    assert_eq!(library["ideas"][0]["id"], placed["id"]);
    assert_eq!(app.get(API)[0]["analyses"], 1);
    assert_eq!(app.calls(), 0);
    Ok(())
}

#[test]
fn suspend_during_collection_blocks_followup_and_late_write() -> Result<()> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tempdir()?;
    let db = saved_topic(dir.path())?;
    let start = 1_800_000_000;
    let plan = db.review_schedule(TOPIC, 6, start)?;
    db.enable_schedule(&plan, start)?;
    let sleeping = Arc::new(AtomicBool::new(false));
    let changed = sleeping.clone();
    let fetch = fixture("complete".into(), move |path| {
        assert_eq!(path, PATH);
        changed.store(true, Ordering::SeqCst);
    });
    topic_tick(
        &db,
        start,
        &fetch,
        || plan.first,
        || sleeping.load(Ordering::SeqCst),
    )?;
    assert!(!db.schedule(TOPIC)?.pending);
    assert_eq!(db.search(TOPIC)?.revision, 1);
    assert!(db.due_topics(plan.first + 1)?.is_empty());
    Ok(())
}

#[test]
fn scheduled_failures_pause_and_stop_during_an_item_prevents_the_next_request() -> Result<()> {
    let dir = tempdir()?;
    let db = saved_topic(dir.path())?;
    let before = serde_json::to_string(&db.search(TOPIC)?.complete)?;
    let mut time = 1_800_000_000;
    for mode in ["limited", "offline", "stop", "complete"] {
        let offer = db.review_schedule(TOPIC, 6, time)?;
        db.enable_schedule(&offer, time)?;
        let version = db.schedule(TOPIC)?.version;
        let other = Mutex::new(Library::open(dir.path())?);
        let calls = Calls::default();
        let log = calls.clone();
        let fetch = fixture(mode.into(), move |path| {
            log.lock().unwrap().push(path.to_string());
            if mode == "stop" && path == "/v0/item/5.json" {
                other.lock().unwrap().stop_schedule(TOPIC, version).unwrap();
            }
        });
        topic_tick(&db, time, &fetch, || offer.first, || false)?;
        let state = db.schedule(TOPIC)?;
        let log = calls.lock().unwrap();
        assert_eq!(log.first().unwrap(), PATH);
        assert_eq!(
            log.len(),
            match mode {
                "limited" => 1,
                "complete" => 13,
                _ => 3,
            }
        );
        assert_eq!(state.pending, mode == "complete");
        assert_eq!(
            matches!(state.mode, Mode::ReviewFirst { .. }),
            mode == "complete"
        );
        assert_eq!(serde_json::to_string(&db.search(TOPIC)?.complete)?, before);
        assert!(db.search(TOPIC)?.partial.is_none());
        time = offer.first;
    }
    assert!(db.analyses(TOPIC, &db.search(TOPIC)?)?.is_empty());
    Ok(())
}
