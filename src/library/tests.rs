use super::*;
use crate::{demo, old_records::Outcome};

pub(super) use migrate::tests::downgrade_to_v12;

pub(super) fn downgrade_to_v8(db: &Connection) -> Result<()> {
    downgrade_to_v12(db)?;
    db.execute_batch(
        "DROP TABLE project_reviews; DROP TABLE schedules; DROP TABLE project_reads; DROP VIEW idea_versions; DROP TABLE idea_links; DROP TABLE project_observations;
         DROP TABLE gap_checks; PRAGMA user_version=8",
    )?;
    Ok(())
}

fn downgrade_to_v6(db: &Connection) -> Result<()> {
    downgrade_to_v8(db)?;
    db.execute_batch(
        "DROP TABLE agent_notes; DROP TRIGGER project_idea; DROP TRIGGER discover_idea;
         ALTER TABLE decisions RENAME TO events",
    )?;
    db.execute_batch(SCHEMA_V1[2])?;
    db.execute_batch(
        "INSERT INTO decisions SELECT idea_id, state='saved' FROM events;
         DROP TABLE events; DROP TABLE idea_ids; PRAGMA user_version=6",
    )?;
    Ok(())
}

#[test]
fn v9_activity_never_invents_reads_or_loses_results_on_interruption() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    old_example(&db.db)?;
    let root = dir.path().join("private-marker").join("tide");
    let project = db.link_folder("identity", &root, &["README.md"])?;
    db.link_folder("empty", &dir.path().join("unused"), &["README.md"])?;
    let outcome = Outcome::Recommendation {
        recommendation: Box::new(demo::sample()?),
    };
    let result = db
        .record_result(&project, &[1; 32], outcome, || Ok(()))?
        .unwrap();
    let id = result.idea_id.as_ref().unwrap();
    assert!(db.decide(id, change(0, "save"))?);
    let before = db.personal()?;
    downgrade_to_v12(&db.db)?;
    db.db
        .execute_batch("DROP TABLE project_reviews; DROP TABLE schedules; DROP TABLE project_reads; PRAGMA user_version=9")?;
    drop(db);

    let db = Library::open(dir.path())?;
    let entries = db.activity()?;
    assert_eq!(entries.len(), 1);
    assert!(entries[0]["read"].is_null());
    assert_eq!(entries[0]["analysis"]["idea_id"], *id);
    assert!(!entries[0].to_string().contains("private-marker"));
    let source = ReadSource::Folder("identity", &root);
    let stale = db.begin_read(source)?.unwrap();
    let attempt = db.begin_read(source)?.unwrap();
    drop(db);

    let mut db = Library::open(dir.path())?;
    db.end_without_link(stale, None)?;
    assert!(
        db.link(source, &["Cargo.toml"], Some((Some(stale), 0)))
            .is_err()
    );
    assert_eq!(db.activity()?[0]["read"]["status"], "incomplete");
    db.end_without_link(attempt, Some(1))?;
    assert_eq!(db.activity()?[0]["read"]["status"], "skipped");
    assert_eq!(db.personal()?, before);
    assert_eq!(db.results(&project)?, [result]);
    Ok(())
}

/// The example that `serve --sample` once stored. It stays in an old library and is never a project or an idea.
pub(super) fn old_example(db: &Connection) -> Result<(String, String)> {
    let project: String = db.query_row(
        "INSERT INTO projects (scope, name) VALUES ('sample', 'Rivet') RETURNING id",
        [],
        |r| r.get(0),
    )?;
    let idea = db.query_row(
        "INSERT INTO ideas (project_id, revision, snapshot) VALUES (?1, 1, ?2) RETURNING id",
        params![project, serde_json::to_string(&demo::sample()?)?],
        |r| r.get(0),
    )?;
    Ok((project, idea))
}

fn unchanged_example(db: &Library, (project, idea): &(String, String)) -> Result<()> {
    let row: (String, i64, String) = db.db.query_row(
        "SELECT project_id, revision, snapshot FROM ideas WHERE id=?1",
        [idea],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let snapshot = serde_json::to_string(&demo::sample()?)?;
    assert_eq!(row, (project.clone(), 1, snapshot));
    let shown = db.personal()?.to_string();
    assert!(!shown.contains(project.as_str()) && !shown.contains(idea.as_str()));
    Ok(())
}

fn change(version: i64, action: &str) -> Change {
    serde_json::from_value(serde_json::json!({
        "revision":1, "version":version, "action":action
    }))
    .unwrap()
}

#[test]
fn v7_notes_are_scoped_append_only_and_independent_of_decisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let example = old_example(&db.db)?;
    let project = db.link_folder("local", &dir.path().join("private"), &["README.md"])?;
    let other = db.link_folder("other", &dir.path().join("other"), &["README.md"])?;
    let result = db
        .record_result(
            &project,
            &[1; 32],
            Outcome::Recommendation {
                recommendation: Box::new(demo::sample()?),
            },
            || Ok(()),
        )?
        .unwrap();
    let id = result.idea_id.as_ref().unwrap();
    assert!(db.decide(id, change(0, "save"))?);
    downgrade_to_v8(&db.db)?;
    db.db
        .execute_batch("DROP TABLE agent_notes; PRAGMA user_version=7")?;
    drop(db);
    let mut db = Library::open(dir.path())?;
    let target = |version| IdeaTarget {
        idea_id: id.clone(),
        project_id: Some(project.clone()),
        revision: 1,
        decision_version: version,
    };
    for invalid in [
        IdeaTarget {
            idea_id: example.1,
            project_id: Some(example.0),
            ..target(0)
        },
        IdeaTarget {
            project_id: Some(other),
            ..target(1)
        },
        IdeaTarget {
            project_id: None,
            ..target(1)
        },
        IdeaTarget {
            revision: 2,
            ..target(1)
        },
        target(0),
    ] {
        assert!(db.review_idea(invalid).is_err());
    }
    let mut other_launch = Library::open(dir.path())?;
    let note = EvidenceNote {
        source: "Test run".into(),
        observation: "Tests passed".into(),
    };
    for (version, action) in [(1, "dismiss"), (2, "restore"), (3, "implement")] {
        let stale = db.review_idea(target(version))?;
        assert!(other_launch.decide(id, change(version, action))?);
        assert!(!stale.active(&db));
        assert!(db.receive_note(&stale, 14, &note, || Ok(())).is_err());
    }
    let original = db.personal()?;
    let review = db.review_idea(target(4))?;
    assert_eq!(review.packet()["decision"], "implemented");
    assert!(!review.packet().to_string().contains("private"));
    assert!(
        db.receive_note(&review, 14, &note, || -> Result<()> {
            anyhow::bail!("revoked")
        })
        .is_err()
    );
    for (source, observation) in [
        ("", "Tests passed"),
        ("Test run", ""),
        ("Test run", "Two\nlines"),
        ("Test run", &"x".repeat(1025)),
        (&"x".repeat(161), "Tests passed"),
    ] {
        let wrong = EvidenceNote {
            source: source.into(),
            observation: observation.into(),
        };
        assert!(db.receive_note(&review, 14, &wrong, || Ok(())).is_err());
    }
    assert_eq!(db.personal()?, original);
    assert!(db.receive_note(&review, 14, &note, || Ok(()))?);
    db.db
        .execute("UPDATE agent_notes SET received='2026-01-01 00:00:00'", [])?;
    let first = db.personal()?;
    assert!(!other_launch.receive_note(&review, 15, &note, || Ok(()))?);
    assert_eq!(db.personal()?, first);
    let update = EvidenceNote {
        source: "Test run".into(),
        observation: "A second case failed".into(),
    };
    assert!(db.receive_note(&review, 16, &update, || Ok(()))?);
    drop(db);
    let mut db = Library::open(dir.path())?;
    let mut current = db.personal()?;
    let notes = current["ideas"][0]["notes"].take();
    assert_eq!(notes.as_array().unwrap().len(), 2);
    assert_eq!(notes[0]["bridge_pid"], 16);
    assert_eq!(notes[1], first["ideas"][0]["notes"][0]);
    current["ideas"][0]["notes"] = serde_json::json!([]);
    assert_eq!(current, original);
    assert_eq!(db.results(&project)?, [result]);
    db.db.execute(
        "UPDATE ideas SET revision=2 WHERE project_id=?1",
        [&project],
    )?;
    assert!(!review.active(&db));
    assert!(db.receive_note(&review, 17, &update, || Ok(())).is_err());
    Ok(())
}

#[test]
fn migrating_mixed_bookmarks_keeps_the_original_results_and_decision_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    let example = old_example(&library.db)?;
    let project = library.link_folder("local", &dir.path().join("example"), &["README.md"])?;
    let result = || Outcome::Recommendation {
        recommendation: Box::new(demo::sample().unwrap()),
    };
    let first = library
        .record_result(&project, &[1; 32], result(), || Ok(()))?
        .unwrap();
    let id = first.idea_id.as_ref().unwrap();
    library
        .record_result(&project, &[2; 32], result(), || Ok(()))?
        .unwrap();
    let pending = library.personal()?;
    library.place(
        pending["pending"][0]["snapshot"].as_str().unwrap(),
        Placement::Separate,
    )?;
    let second = library.results(&project)?.remove(0);
    downgrade_to_v6(&library.db)?;
    library.db.execute(
        "INSERT INTO decisions VALUES (?1,1),(?2,1),(?3,0)",
        params![example.1, id, second.idea_id],
    )?;
    drop(library);

    let mut library = Library::open(dir.path())?;
    let other = Library::open(dir.path())?;
    let feed = library.personal()?;
    let ideas = feed["ideas"].as_array().unwrap();
    assert_eq!(ideas.len(), 2);
    assert_eq!(ideas[0]["history"][0]["state"], "active");
    assert_eq!(ideas[1]["id"], *id);
    assert_eq!(ideas[1]["history"][0]["state"], "saved");
    assert!(ideas[1]["history"][0]["decided_at"].is_null());
    assert!(!library.decide(&example.1, change(1, "dismiss"))?);
    assert!(!library.decide(id, change(1, "undo"))?);
    assert!(library.decide(id, change(1, "save"))?);
    assert!(library.decide(id, change(1, "dismiss"))?);
    assert!(!other.decide(id, change(1, "implement"))?);
    assert!(!other.decide(id, change(2, "save"))?);
    assert_eq!(
        library
            .record_result(&project, &[1; 32], result(), || Ok(()))?
            .as_ref(),
        Some(&first)
    );
    assert_eq!(other.decision(id)?, "dismissed");
    assert!(other.decide(id, change(2, "undo"))?);
    assert_eq!(library.decision(id)?, "saved");
    assert!(!library.decide(id, change(1, "dismiss"))?);
    assert!(library.decide(id, change(3, "implement"))?);
    assert!(!other.decide(id, change(4, "unsave"))?);
    assert!(other.decide(id, change(4, "restore"))?);
    assert_eq!(library.decision(id)?, "active");
    assert_eq!(library.decision(&example.1)?, "saved");
    assert_eq!(
        library.personal()?["ideas"][1]["history"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert_eq!(library.results(&project)?, [second, first]);
    Ok(())
}

#[test]
fn discover_review_survives_upgrade_refresh_and_conflicting_retries() -> Result<()> {
    use discover::{Collection, Page, Report, Selection};
    use serde_json::json;
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let page = |reports| {
        Some(Page {
            checked: "first".into(),
            error: None,
            people: vec![],
            reports,
        })
    };
    let report = |id: &str, text: &str| Report {
        id: id.into(),
        url: format!("https://example.invalid/{id}"),
        published: "2026-12-15".into(),
        title: "Webhook replay".into(),
        excerpt: text.into(),
        digest: text.into(),
    };
    let mut collection = Collection {
        ask: page(vec![report("hn:1", "Replaying bills customers again.")]),
        github: page(vec![
            report(
                "github:2",
                "Relay shows headers but sends a duplicate receipt.",
            ),
            report("github:3", "Replaying bills customers again."),
        ]),
    };
    let mut clipped = report("github:4", "Replaying bills customers again.");
    clipped.digest = "different truncated tail".into();
    collection.github.as_mut().unwrap().reports.push(clipped);
    db.checkpoint("replay", 0, &collection)?;
    downgrade_to_v6(&db.db)?;
    db.db
        .execute_batch("DROP TABLE discover_analyses; PRAGMA user_version = 5")?;
    drop(db);
    let mut db = Library::open(dir.path())?;
    let select = |revision, ids: &[&str]| Selection {
        topic: "replay".into(),
        revision,
        ids: ids.iter().map(|s| s.to_string()).collect(),
    };
    let ids = ["hn:1", "github:2"];
    for bad in [
        &["hn:1", "github:3"],
        &["hn:1", "github:4"],
        &["hn:1", "hn:1"],
        &["hn:1", "missing"],
    ] {
        assert!(db.review_reports(select(1, bad)).is_err());
    }
    let original = db.review_reports(select(1, &ids))?;
    let candidate = || {
        serde_json::from_value(json!({
        "kind":"candidate", "title":"Preview replay", "need":"Avoid real side effects",
        "proposal":"Let testers preview deliveries", "alternative":"Relay",
        "existing_capability":"Shows headers", "gap":"Still sends receipts",
        "reports":[{"id":"hn:1","quote":"bills customers again"},{"id":"github:2","quote":"sends a duplicate receipt"}],
        "comparison":{"id":"github:2","quote":"Relay shows headers"}
    })).unwrap()
    };
    let support = || {
        json!({"kind":"supported","source":"Relay 2 manual, Replay","observation":"Replay still sends.",
        "independent":true,"same_need":true,"gap_confirmed":true})
    };
    assert!(
        db.receive_analysis(&original, candidate(), || -> Result<()> {
            anyhow::bail!("revoked")
        })
        .is_err()
    );
    assert!(db.previous_analysis(&original)?.is_none());
    let a = db.receive_analysis(&original, candidate(), || Ok(()))?;
    assert_eq!(db.receive_analysis(&original, candidate(), || Ok(()))?, a);
    let weak = || discover::Reply::InsufficientEvidence {
        reason: "Only a lead".into(),
    };
    assert!(db.receive_analysis(&original, weak(), || Ok(())).is_err());
    for (field, value) in [
        ("independent", json!(false)),
        ("same_need", json!(false)),
        ("gap_confirmed", json!(false)),
        ("source", json!(" ")),
        ("observation", json!("\u{2800}")),
    ] {
        let mut check = support();
        check[field] = value;
        assert!(
            db.assess("replay", 1, &a, serde_json::from_value(check)?)
                .is_err()
        );
    }
    assert!(
        db.analyses("replay", &db.search("replay")?)?[0]
            .idea_id
            .is_none()
    );
    db.checkpoint("other", 0, &collection)?;
    let mut other = select(1, &ids);
    other.topic = "other".into();
    let second_topic = db.review_reports(other)?;
    assert!(db.previous_analysis(&second_topic)?.is_none());
    assert!(
        db.assess("other", 1, &a, serde_json::from_value(support())?)
            .is_err()
    );
    db.checkpoint("replay", 1, &collection)?;
    assert!(
        db.assess("replay", 1, &a, serde_json::from_value(support())?)
            .is_err()
    );
    db.assess("replay", 2, &a, serde_json::from_value(support())?)?;
    let saved = db
        .analyses("replay", &db.search("replay")?)?
        .remove(0)
        .idea_id
        .unwrap();
    downgrade_to_v6(&db.db)?;
    let snapshot = |db: &Library| {
        db.db.query_row(
        "SELECT json_array(reviewed, reply, received, assessment, assessed) FROM discover_analyses WHERE idea_id=?1",
        [&saved], |r| r.get::<_, String>(0),
    )
    };
    let original_record = snapshot(&db)?;
    drop(db);
    let mut db = Library::open(dir.path())?;
    assert_eq!(snapshot(&db)?, original_record);
    assert!(db.decide(&saved, change(0, "save"))?);
    assert_eq!(db.decision(&saved)?, "saved");
    assert!(
        db.assess("replay", 2, &a, serde_json::from_value(support())?)
            .is_err()
    );
    let mut ask = collection.ask.take().unwrap();
    db.checkpoint("replay", 2, &collection)?;
    let previous = db.personal()?;
    assert_eq!(previous["ideas"][0]["analysis"]["current"], false);
    assert_eq!(previous["ideas"][0]["history"][0]["state"], "saved");
    assert!(db.decide(&saved, change(1, "dismiss"))?);
    assert!(db.review_reports(select(3, &ids)).is_err());
    assert!(!original.active(&db));
    let old_report = ask.reports.pop().unwrap();
    ask.reports.push(report("hn:1", "New body"));
    collection.ask = Some(ask);
    db.checkpoint("replay", 3, &collection)?;
    assert!(db.review_reports(select(1, &ids)).is_err());
    assert!(
        db.receive_analysis(&original, candidate(), || Ok(()))
            .is_err()
    );
    let changed = db.review_reports(select(4, &ids))?;
    assert!(db.previous_analysis(&changed)?.is_none());
    assert!(
        db.receive_analysis(&changed, candidate(), || Ok(()))
            .is_err()
    );
    let b = db.receive_analysis(&changed, weak(), || Ok(()))?;
    assert_ne!(a, b);
    assert!(
        db.assess("replay", 4, &b, serde_json::from_value(support())?)
            .is_err()
    );
    collection.ask = page(vec![]);
    db.checkpoint("replay", 4, &collection)?;
    assert!(db.review_reports(select(5, &ids)).is_err());
    collection.ask = page(vec![old_report]);
    collection.ask.as_mut().unwrap().checked = "later".into();
    db.checkpoint("replay", 5, &collection)?;
    drop(db);
    let db = Library::open(dir.path())?;
    let reviewed = db.review_reports(select(6, &["github:2", "hn:1"]))?;
    assert_eq!(db.previous_analysis(&reviewed)?, Some(a));
    let history = db.analyses("replay", &db.search("replay")?)?;
    assert_eq!(history.len(), 2);
    assert!(!history[0].current && history[1].current);
    assert_eq!(history[1].idea_id.as_ref(), Some(&saved));
    let feed = db.personal()?;
    assert_eq!(feed["ideas"].as_array().unwrap().len(), 1);
    assert_eq!(feed["ideas"][0]["history"][0]["state"], "dismissed");
    assert_eq!(feed["ideas"][0]["id"], saved);
    assert!(feed["projects"].as_array().unwrap().is_empty());
    assert_eq!(
        serde_json::to_value(&history[1])?["reviewed"]["ask_checked"],
        "first"
    );
    Ok(())
}

#[test]
fn v4_upgrade_keeps_the_library_and_rejects_stale_checkpoints() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let library = Library::open(dir.path())?;
    let example = old_example(&library.db)?;
    downgrade_to_v6(&library.db)?;
    library.db.execute_batch(
        "DROP TABLE discover_analyses; DROP TABLE discover; PRAGMA user_version = 4",
    )?;
    drop(library);
    let mut library = Library::open(dir.path())?;
    assert!(library.topics()?.is_empty());
    let mut collection = discover::Collection {
        github: Some(discover::Page {
            checked: "2026-12-12T12:00:00Z".into(),
            error: None,
            people: vec![],
            reports: vec![],
        }),
        ask: None,
    };
    library.checkpoint("tools", 0, &collection)?;
    drop(library);
    let mut library = Library::open(dir.path())?;
    let search = library.search("tools")?;
    assert!(search.complete.is_none() && search.partial.unwrap().github.is_some());
    collection.ask = Some(discover::Page {
        checked: "2026-12-12T12:02:00Z".into(),
        error: None,
        people: vec![],
        reports: vec![],
    });
    assert!(library.checkpoint("tools", 0, &collection).is_err());
    assert!(library.search("tools")?.complete.is_none());
    library.checkpoint("tools", search.revision, &collection)?;
    assert!(library.search("tools")?.complete.is_some());
    unchanged_example(&library, &example)?;
    Ok(())
}

#[test]
fn v3_upgrade_preserves_old_results_and_separates_repository_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    let folder = library.link_folder("42", &dir.path().join("tide"), &["README.md"])?;
    downgrade_to_v6(&library.db)?;
    library
        .db
        .execute_batch("DROP TABLE discover_analyses; DROP TABLE discover; DROP TABLE local_results; DROP TABLE github_links")?;
    library.db.execute_batch(RESULTS_V3)?;
    library.db.execute(
        "INSERT INTO local_results(project_id, fingerprint, reason) VALUES (?1, ?2, 'No tests')",
        params![folder, [1u8; 32]],
    )?;
    library.db.pragma_update(None, "user_version", 3)?;
    drop(library);

    let mut library = Library::open(dir.path())?;
    let missing = || Outcome::InsufficientEvidence {
        reason: "No tests".into(),
    };
    let old = library.results(&folder)?.pop().unwrap();
    assert_eq!(old.outcome, missing());
    assert!(old.github.is_none());
    assert_eq!(
        library.record_result(&folder, &[1; 32], missing(), || Ok(()))?,
        Some(old)
    );
    let mut source = GitHubRevision {
        repository_id: 42,
        repository: "example/tide".into(),
        commit: "1".repeat(40),
    };
    let files = ["README.md"];
    let id = library.link_github(&source, &files)?;
    assert_ne!(folder, id);
    assert!(
        library
            .record_review(&folder, &[1; 32], Some(&source), missing(), || Ok(()))
            .is_err()
    );
    assert!(
        library
            .record_result(&id, &[1; 32], missing(), || Ok(()))
            .is_err()
    );
    let first = library
        .record_review(&id, &[1; 32], Some(&source), missing(), || Ok(()))?
        .unwrap();
    source.commit = "2".repeat(40);
    source.repository = "example/renamed".into();
    assert_eq!(library.link_github(&source, &files)?, id);
    assert_eq!(
        library.record_review(&id, &[1; 32], Some(&source), missing(), || Ok(()))?,
        Some(first)
    );
    library.record_review(&id, &[2; 32], Some(&source), missing(), || Ok(()))?;
    source.repository_id = 43;
    let other = library.link_github(&source, &files)?;
    assert_ne!(other, id);
    drop(library);
    let library = Library::open(dir.path())?;
    assert!(library.results(&other)?.is_empty());
    let results = library.results(&id)?;
    assert_eq!(results.len(), 2);
    let origin = results[1].github.as_ref().unwrap();
    assert_eq!(origin.repository, "example/tide");
    assert_eq!(origin.commit, "1".repeat(40));
    Ok(())
}

#[test]
fn upgrading_v2_preserves_links_and_records_only_committed_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    let project = library.link_folder("first", &dir.path().join("first"), &["README.md"])?;
    let other = library.link_folder("other", &dir.path().join("other"), &["README.md"])?;
    let example = old_example(&library.db)?;
    downgrade_to_v6(&library.db)?;
    library.db.execute_batch(
        "DROP TABLE discover_analyses; DROP TABLE discover; DROP TABLE github_links; DROP TABLE local_results; PRAGMA user_version = 2",
    )?;
    drop(library);
    let mut library = Library::open(dir.path())?;
    let outcome = || Outcome::Recommendation {
        recommendation: Box::new(demo::sample().unwrap()),
    };
    let insufficient = || Outcome::InsufficientEvidence {
        reason: "No measurements".into(),
    };
    let key = [1; 32];
    assert!(
        library
            .record_result(&example.0, &key, outcome(), || Ok(()))
            .is_err()
    );
    assert!(
        library
            .record_result(&project, &key, outcome(), || -> Result<()> {
                anyhow::bail!("expired")
            })
            .is_err()
    );
    assert!(library.ideas()?.is_empty());
    assert!(library.results(&project)?.is_empty());
    let first = library
        .record_result(&project, &key, outcome(), || Ok(()))?
        .unwrap();
    let id = first.idea_id.as_ref().unwrap();
    assert_eq!(library.idea(id)?.unwrap().project.id, project);
    drop(library);
    let mut library = Library::open(dir.path())?;
    let retry = library
        .record_result(&project, &key, outcome(), || Ok(()))?
        .unwrap();
    assert_eq!(first, retry);
    assert!(
        library
            .record_result(&project, &key, insufficient(), || Ok(()))?
            .is_none()
    );
    assert!(library.results(&other)?.is_empty());
    let missing = library
        .record_result(&other, &key, insufficient(), || Ok(()))?
        .unwrap();
    assert!(missing.idea_id.is_none());
    assert_eq!(library.results(&project)?, [first]);
    assert_eq!(library.results(&other)?, [missing]);
    assert_eq!(library.ideas()?.len(), 1);
    unchanged_example(&library, &example)?;
    Ok(())
}

#[test]
fn folder_links_upgrade_an_existing_library_and_preserve_decisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let library = Library::open(dir.path())?;
    let example = old_example(&library.db)?;
    library.db.execute(
        "INSERT INTO decisions VALUES (?1, 1, 'saved', NULL)",
        [&example.1],
    )?;
    downgrade_to_v6(&library.db)?;
    library.db.execute_batch(
        "DROP TABLE discover_analyses; DROP TABLE discover; DROP TABLE github_links; DROP TABLE local_results; DROP TABLE local_links; PRAGMA user_version = 1",
    )?;
    drop(library);
    let mut library = Library::open(dir.path())?;
    let path = dir.path().join("Rivet");
    let id = library.link_folder("first", &path, &["README.md"])?;
    assert_ne!(example.0, id);
    drop(library);
    let mut library = Library::open(dir.path())?;
    let moved = dir.path().join("Renamed");
    assert_eq!(id, library.link_folder("first", &moved, &["package.json"])?);
    assert_ne!(id, library.link_folder("second", &path, &["README.md"])?);
    let row: (String, String, String) = library.db.query_row(
        "SELECT name, root, files FROM local_links JOIN projects ON projects.id = project_id
         WHERE project_id = ?1 AND scope = 'personal'",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!(
        row,
        (
            "Renamed".into(),
            moved.display().to_string(),
            r#"["package.json"]"#.into()
        )
    );
    unchanged_example(&library, &example)?;
    assert_eq!(library.decision(&example.1)?, "saved");
    assert!(library.ideas()?.is_empty());
    Ok(())
}

#[test]
fn failed_links_leave_no_project() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    library.db.execute_batch(
        "CREATE TEMP TRIGGER fail_insert BEFORE INSERT ON local_links
         BEGIN SELECT RAISE(ABORT, 'interrupted'); END;",
    )?;
    assert!(
        library
            .link_folder("folder", dir.path(), &["README.md"])
            .is_err()
    );
    let count: i64 = library
        .db
        .query_row("SELECT count(*) FROM projects", [], |r| r.get(0))?;
    assert_eq!(count, 0);
    Ok(())
}

#[test]
fn a_stored_example_cannot_be_opened_or_decided_and_shares_no_text() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let library = Library::open(dir.path())?;
    let mut private = demo::sample()?;
    private.reports[0].text = "Private observation".into();
    library.db.execute(
        "INSERT INTO projects (id, scope, name) VALUES ('p1', 'personal', 'Rivet')",
        [],
    )?;
    library.db.execute(
        "INSERT INTO ideas (id, project_id, revision, snapshot) VALUES ('i1', 'p1', 1, ?1)",
        [serde_json::to_string(&private)?],
    )?;
    assert!(library.decide("i1", change(0, "save"))?);
    let example = old_example(&library.db)?;
    assert!(library.idea(&example.1)?.is_none());
    assert!(!library.decide(&example.1, change(0, "save"))?);
    assert!(library.decide("missing", change(0, "save")).is_err());
    drop(library);

    let library = Library::open(dir.path())?;
    unchanged_example(&library, &example)?;
    let ideas = library.ideas()?;
    assert_eq!(ideas.len(), 1);
    assert_eq!(ideas[0].recommendation, private);
    assert!(ideas[0].saved);
    Ok(())
}

/// A library with one idea.
fn one_idea(dir: &Path) -> Result<(Library, String)> {
    let mut library = Library::open(dir)?;
    let project = library.link_folder("folder", &dir.join("tide"), &["README.md"])?;
    let result = library.record_result(&project, &[1; 32], found()?, || Ok(()))?;
    Ok((library, result.unwrap().idea_id.unwrap()))
}

fn found() -> Result<Outcome> {
    Ok(Outcome::Recommendation {
        recommendation: Box::new(demo::sample()?),
    })
}

#[test]
fn a_revised_recommendation_keeps_its_decision_and_rejects_stale_writes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (library, id) = one_idea(dir.path())?;
    assert!(library.decide(&id, change(0, "save"))?);
    let mut idea = library.idea(&id)?.unwrap();
    idea.recommendation.summary.title = "Compare cache inputs".into();
    library.db.execute(
        "UPDATE ideas SET snapshot = ?1, revision = 2 WHERE id = ?2",
        params![serde_json::to_string(&idea.recommendation)?, id],
    )?;
    assert!(!library.decide(&id, change(1, "unsave"))?);
    idea.revision = 2;
    assert!(idea.saved);
    assert_eq!(library.idea(&id)?, Some(idea));
    Ok(())
}

#[test]
fn failed_writes_do_not_leave_partial_results_or_change_a_decision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut library, id) = one_idea(dir.path())?;
    assert!(library.decide(&id, change(0, "save"))?);
    let project = library.idea(&id)?.unwrap().project.id;
    library.db.execute_batch(
        "CREATE TEMP TRIGGER fail_insert BEFORE INSERT ON project_observations
         BEGIN SELECT RAISE(ABORT, 'interrupted'); END;",
    )?;
    let failed = library.record_result(&project, &[2; 32], found()?, || Ok(()));
    assert!(failed.is_err());
    assert_eq!(library.results(&project)?.len(), 1);
    let ideas: i64 = library
        .db
        .query_row("SELECT count(*) FROM ideas", [], |r| r.get(0))?;
    assert_eq!(ideas, 1);
    library.db.pragma_update(None, "query_only", true)?;
    assert!(library.decide(&id, change(1, "unsave")).is_err());
    drop(library);

    let library = Library::open(dir.path())?;
    assert!(library.idea(&id)?.unwrap().saved);
    Ok(())
}

#[test]
fn unsupported_or_damaged_libraries_are_not_reinitialized() -> Result<()> {
    for change in [
        "PRAGMA user_version = 14",
        "PRAGMA user_version = 12",
        "DROP TABLE settings",
        "DROP TRIGGER project_mark",
        "DROP INDEX one_open_run",
        "PRAGMA user_version = 11",
        "DROP TABLE project_reviews",
        "PRAGMA user_version = 10",
        "DROP TABLE schedules",
        "PRAGMA user_version = 9",
        "DROP TABLE project_reads",
        "PRAGMA user_version = 8",
        "DROP VIEW idea_versions",
        "DROP TABLE idea_links",
        "PRAGMA user_version = 7",
        "DROP TABLE agent_notes",
        "PRAGMA user_version = 6",
        "DROP TRIGGER discover_idea",
        "DROP TABLE discover_analyses",
        "DROP TABLE discover",
        "DROP TABLE github_links",
        "DROP TABLE local_results",
        "PRAGMA user_version = 1",
        "PRAGMA user_version = -1",
        "PRAGMA application_id = 0",
        "DROP TABLE decisions",
        "ALTER TABLE ideas DROP COLUMN snapshot",
    ] {
        let dir = tempfile::tempdir()?;
        let library = Library::open(dir.path())?;
        library.db.execute_batch(change)?;
        drop(library);
        let db = dir.path().join("needhound.sqlite3");
        let original = fs::read(&db)?;
        assert!(Library::open(dir.path()).is_err(), "{change}");
        assert_eq!(fs::read(db)?, original);
    }
    Ok(())
}

#[test]
fn an_action_waits_while_a_schedule_writes_on_a_slow_disk() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let id = db.link_folder("old", Path::new("/code/tide"), &["README.md"])?;
    let writes = |time: Duration| {
        let path = dir.path().join("needhound.sqlite3");
        let (locked, ready) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || {
            let other = Connection::open(path).unwrap();
            other.execute_batch("BEGIN IMMEDIATE").unwrap();
            locked.send(()).unwrap();
            std::thread::sleep(time);
            other.execute_batch("COMMIT").unwrap();
        });
        ready.recv().unwrap();
        writer
    };
    let place = |root: &str, identity: &str| Place::Folder {
        root: root.into(),
        identity: identity.into(),
    };
    let (old, new) = (place("/code/tide", "old"), place("/work/tide", "new"));
    let writer = writes(Duration::from_millis(200));
    db.move_project(&id, &old, &new)?;
    writer.join().unwrap();
    assert_eq!(db.project_place(&id)?, Some(new));

    let writer = writes(Duration::from_secs(6));
    db.set_setting("theme", &Theme::Dark)?;
    writer.join().unwrap();
    assert_eq!(db.settings()?.theme, Theme::Dark);
    Ok(())
}
