use needhound::{
    discover::{Collection, Reply, Selection},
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

#[test]
fn a_person_turns_a_candidate_into_an_idea() -> Result<()> {
    let dir = tempdir()?;
    let mut db = saved_topic(dir.path())?;
    let search = db.search(TOPIC)?;
    let leads = search.complete.as_ref().unwrap().leads();
    let reports = leads
        .iter()
        .take(2)
        .map(|lead| &lead[0])
        .collect::<Vec<_>>();
    let ids = reports.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    let revision = search.revision;
    let reviewed = db.review_reports(Selection {
        topic: TOPIC.into(),
        revision,
        ids: ids.clone(),
    })?;
    let quote = |i: usize| {
        let words = reports[i].excerpt.split_whitespace().collect::<Vec<_>>();
        json!({"id":ids[i], "quote":words[1..5].join(" ")})
    };
    let last = reports[1].excerpt.split_whitespace().collect::<Vec<_>>();
    let reply: Reply =
        serde_json::from_value(json!({"kind":"candidate", "title":"Preview a retry",
        "need":"Teams cannot see the next attempt", "proposal":"Show it first",
        "reports":[quote(0), quote(1)], "alternative":"Relay",
        "comparison":{"id":ids[1], "quote":last[last.len() - 4..].join(" ")},
        "existing_capability":"It sends events again", "gap":"No preview"}))?;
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
