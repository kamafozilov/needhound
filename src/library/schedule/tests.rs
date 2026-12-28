use super::*;
use crate::{demo, old_records::Outcome};
use discover::{Page, Report};

const TOPIC: &str = "webhook retries";
const START: i64 = 1_800_000_000;
const STEP: i64 = 6 * 3600;

fn reports(title: &str) -> Collection {
    let page = |reports| {
        Some(Page {
            checked: "2026-12-10T08:00:00Z".into(),
            error: None,
            people: vec![],
            reports,
        })
    };
    Collection {
        ask: page(vec![]),
        github: page(vec![Report {
            title: title.into(),
            id: "github:1".into(),
            published: "2026-12-09".into(),
            url: "https://github.com/example/relay/issues/1".into(),
            digest: title.into(),
            excerpt: title.into(),
        }]),
    }
}

fn enabled(path: &Path) -> Result<Library> {
    let mut db = Library::open(path)?;
    db.checkpoint(TOPIC, 0, &reports("A"))?;
    let review = db.review_schedule(TOPIC, 6, START)?;
    db.enable_schedule(&review, START)?;
    Ok(db)
}

#[test]
fn v11_preserves_a_pending_topic_and_stopped_history_without_project_consent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = enabled(dir.path())?;
    let project = db.link_folder("identity", &dir.path().join("private"), &["README.md"])?;
    let outcome = Outcome::Recommendation {
        recommendation: Box::new(demo::sample()?),
    };
    let result = db
        .record_result(&project, &[1; 32], outcome, || Ok(()))?
        .unwrap();
    let idea = result.idea_id.as_ref().unwrap();
    let save = serde_json::from_str(r#"{"revision":1,"version":0,"action":"save"}"#)?;
    assert!(db.decide(idea, save)?);
    let before = db.personal()?;
    let due = START + STEP;
    let job = db.claim_topic(TOPIC, START, due)?.unwrap();
    db.finish_topic(job, reports("B"), due)?;
    let version = db.schedule(TOPIC)?.version;
    db.stop_schedule(TOPIC, version)?;
    crate::library::tests::downgrade_to_v12(&db.db)?;
    db.db
        .execute_batch("DROP TABLE project_reviews; PRAGMA user_version=11")?;
    drop(db);
    let db = Library::open(dir.path())?;
    assert_eq!(
        db.db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?,
        13
    );
    let state = db.schedule(TOPIC)?;
    assert!(state.pending && matches!(state.mode, Mode::Manual));
    assert_eq!(
        db.pending_collection(TOPIC, state.version)?
            .reports()
            .next()
            .unwrap()
            .title,
        "B"
    );
    assert_eq!(
        db.search(TOPIC)?
            .complete
            .unwrap()
            .reports()
            .next()
            .unwrap()
            .title,
        "A"
    );
    assert_eq!(db.project_schedule(&project)?.version, 0);
    assert!(db.due_projects(due + STEP)?.is_empty());
    assert_eq!(db.results(&project)?, [result]);
    assert_eq!(db.personal()?, before);
    Ok(())
}

#[test]
fn write_contention_counts_toward_the_claim_window() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = enabled(dir.path())?;
    let other = Library::open(dir.path())?;
    let due = START + STEP;
    let tx = Transaction::new_unchecked(&other.db, TransactionBehavior::Immediate)?;
    std::thread::scope(|scope| -> Result<()> {
        let (go, started) = std::sync::mpsc::channel();
        let release = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let late = release.clone();
        let worker = scope.spawn(move || {
            go.send(()).unwrap();
            db.claim_topic_at(TOPIC, START, || {
                if late.load(std::sync::atomic::Ordering::SeqCst) {
                    due + 31
                } else {
                    due + 29
                }
            })
        });
        started.recv()?;
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert!(!worker.is_finished());
        release.store(true, std::sync::atomic::Ordering::SeqCst);
        tx.commit()?;
        assert!(worker.join().unwrap()?.is_none());
        Ok(())
    })?;
    assert_eq!(
        other.schedule(TOPIC)?.status.as_deref(),
        Some("Missed interval")
    );
    Ok(())
}

#[test]
fn v10_search_and_link_are_not_consent_and_changed_scope_stops() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    db.link_folder("identity", &dir.path().join("private"), &["README.md"])?;
    db.checkpoint(TOPIC, 0, &reports("A"))?;
    crate::library::tests::downgrade_to_v12(&db.db)?;
    db.db.execute_batch(
        "DROP TABLE project_reviews; DROP TABLE schedules; PRAGMA user_version=10",
    )?;
    drop(db);
    let mut db = Library::open(dir.path())?;
    assert_eq!(
        db.db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?,
        13
    );
    assert_eq!(db.schedule(TOPIC)?.version, 0);
    assert!(db.due_topics(START)?.is_empty());
    assert!(db.review_schedule("other", 6, START).is_err());
    assert!(db.review_schedule(TOPIC, 1, START).is_err());
    let offer = db.review_schedule(TOPIC, 6, START)?;
    assert!(db.enable_schedule(&offer, START + 300).is_err());
    db.checkpoint(TOPIC, 1, &reports("A"))?;
    assert!(db.enable_schedule(&offer, START).is_err());
    let offer = db.review_schedule(TOPIC, 24, START)?;
    db.enable_schedule(&offer, START)?;
    assert!(db.enable_schedule(&offer, START).is_err());
    db.db.execute(
        "UPDATE schedules SET scope=json_set(scope,'$.query','changed')",
        [],
    )?;
    assert!(db.schedule(TOPIC)?.scope_changed);
    assert!(db.claim_topic(TOPIC, START, offer.first)?.is_none());
    assert!(matches!(db.schedule(TOPIC)?.mode, Mode::Manual));
    assert_eq!(db.search(TOPIC)?.revision, 2);
    Ok(())
}

#[test]
fn missed_slots_restart_crash_and_manual_work_never_catch_up() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = enabled(dir.path())?;
    let claim = |n| START + n * STEP;
    assert!(db.claim_topic(TOPIC, START, claim(1) - 1)?.is_none());
    assert!(db.claim_topic(TOPIC, claim(1) + 1, claim(1) + 1)?.is_none());
    assert!(db.claim_topic(TOPIC, START, claim(7) + 120)?.is_none());
    assert!(matches!(db.schedule(TOPIC)?.mode,Mode::ReviewFirst{due,..} if due == claim(8)));
    let lock = db.collection_lock(TOPIC)?.unwrap();
    assert!(db.claim_topic(TOPIC, START, claim(8))?.is_none());
    drop(lock);
    db.checkpoint(TOPIC, 1, &Collection::default())?;
    assert!(db.claim_topic(TOPIC, START, claim(9))?.is_none());
    db.checkpoint(TOPIC, 2, &reports("A"))?;
    let lost = db.claim_topic(TOPIC, START, claim(10))?.unwrap();
    assert!(!db.current_job(&lost, claim(10) + 180)?);
    drop((lost, db));
    let db = Library::open(dir.path())?;
    assert!(db.claim_topic(TOPIC, claim(10), claim(10) + 1)?.is_none());
    assert!(db.claim_topic(TOPIC, claim(10), claim(11))?.is_some());
    Ok(())
}

#[test]
fn concurrent_claims_stop_and_replacement_reject_late_completion() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = enabled(dir.path())?;
    let other = Library::open(dir.path())?;
    let due = START + STEP;
    let (a, b) = std::thread::scope(|s| {
        let worker = s.spawn(move || other.claim_topic(TOPIC, START, due));
        (db.claim_topic(TOPIC, START, due), worker.join().unwrap())
    });
    let jobs = [a?, b?].into_iter().flatten().collect::<Vec<_>>();
    assert_eq!(jobs.len(), 1);
    let job = jobs.into_iter().next().unwrap();
    assert!(db.collection_lock(TOPIC)?.is_none());
    let stale = db.review_schedule(TOPIC, 24, due)?;
    db.stop_schedule(TOPIC, 1)?;
    assert!(db.enable_schedule(&stale, due).is_err());
    db.enable_schedule(&db.review_schedule(TOPIC, 168, due)?, due)?;
    assert!(db.stop_schedule(TOPIC, 1).is_err());
    assert!(!db.current_job(&job, due)?);
    db.finish_topic(job, reports("B"), due)?;
    assert!(!db.schedule(TOPIC)?.pending);
    assert!(matches!(
        db.schedule(TOPIC)?.mode,
        Mode::ReviewFirst { hours: 168, .. }
    ));
    Ok(())
}

#[test]
fn pending_is_separate_and_dismissals_survive_unchanged_refreshes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = enabled(dir.path())?;
    for (n, title, expect) in [
        (1, "A", false),
        (2, "B", true),
        (4, "C", true),
        (6, "B", false),
        (7, "D", true),
    ] {
        let now = START + n * STEP;
        let job = db.claim_topic(TOPIC, START, now)?.unwrap();
        let mut pages = reports(title);
        pages.ask.as_mut().unwrap().checked = "2026-12-15T08:00:00Z".into();
        db.finish_topic(job, pages, now)?;
        assert_eq!(db.schedule(TOPIC)?.pending, expect);
        if !expect {
            continue;
        }
        drop(db);
        db = Library::open(dir.path())?;
        let version = db.schedule(TOPIC)?.version;
        assert!(db.claim_topic(TOPIC, START, now + STEP)?.is_none());
        let before = db.search(TOPIC)?;
        assert_eq!(
            before.complete.unwrap().reports().next().unwrap().title,
            "A"
        );
        assert!(
            db.checkpoint(TOPIC, before.revision, &reports("E"))
                .is_err()
        );
        assert_eq!(
            db.pending_collection(TOPIC, version)?
                .reports()
                .next()
                .unwrap()
                .title,
            title
        );
        db.resolve_collection(TOPIC, version, title == "D", now + STEP)?;
        assert!(
            db.resolve_collection(TOPIC, version, true, now + STEP)
                .is_err()
        );
        if title != "D" {
            db.checkpoint(TOPIC, before.revision, &reports("A"))?;
        }
    }
    assert_eq!(
        db.search(TOPIC)?
            .complete
            .unwrap()
            .reports()
            .next()
            .unwrap()
            .title,
        "D"
    );
    assert!(db.personal()?["ideas"].as_array().unwrap().is_empty());
    Ok(())
}
