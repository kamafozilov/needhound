use super::*;
use crate::{demo, old_records::Outcome};
use discover::{Collection, Page, Report, Selection};

fn outcome(title: &str, observation: &str, proposal: &str) -> Result<Outcome> {
    let mut recommendation = demo::sample()?;
    recommendation.summary.title = title.into();
    recommendation.summary.proposal = proposal.into();
    recommendation.reports[0].text = observation.into();
    let recommendation = Box::new(recommendation);
    Ok(Outcome::Recommendation { recommendation })
}

fn unlinked(db: &Library) -> Result<Value> {
    let mut feed = db.personal()?;
    for idea in feed["ideas"].as_array_mut().unwrap() {
        idea.as_object_mut().unwrap().remove("linked").unwrap();
    }
    Ok(feed)
}

fn pending(db: &Library) -> Result<String> {
    Ok(db.personal()?["pending"][0]["snapshot"]
        .as_str()
        .unwrap()
        .into())
}

fn decide(db: &Library, id: &str, revision: i64, version: i64, action: &str) -> Result<bool> {
    db.decide(
        id,
        serde_json::from_value(json!({ "revision":revision, "version":version, "action":action }))?,
    )
}

/// The current decision about the idea that this analysis became or was linked to.
fn decided(db: &Library, reference: &str) -> Result<Option<String>> {
    let id: Option<String> = db.db.query_row(
        "SELECT v.idea_id FROM discover_analyses a JOIN idea_versions v ON v.snapshot_id=a.idea_id
         WHERE reference=?1",
        [reference],
        |r| r.get(0),
    )?;
    id.map(|id| db.decision(&id)).transpose()
}

#[test]
fn v8_project_revisions_preserve_exports_notes_and_decisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let project = db.link_folder("one", &dir.path().join("tide"), &["README.md"])?;
    let new = |n| outcome("Compare cache keys", n, "Help maintainers compare runs");
    let original = db
        .record_result(&project, &[1; 32], new("Two misses")?, || Ok(()))?
        .unwrap();
    let id = original.idea_id.as_deref().unwrap();
    let target = |revision, decision_version| IdeaTarget {
        idea_id: id.to_string(),
        project_id: Some(project.clone()),
        revision,
        decision_version,
    };
    let same = |revision, decision_version, advance| Placement::Same {
        gap_version: 0,
        target: target(revision, decision_version),
        advance,
    };
    assert!(decide(&db, id, 1, 0, "save")?);
    let first = db.review_idea(target(1, 1))?;
    let note = EvidenceNote {
        source: "Tests".into(),
        observation: "Fix passed".into(),
    };
    assert!(db.receive_note(&first, 20, &note, || Ok(()))?);
    let before = unlinked(&db)?;
    crate::library::tests::downgrade_to_v8(&db.db)?;
    drop(db);
    let mut db = Library::open(dir.path())?;
    assert_eq!(unlinked(&db)?, before);
    assert!(first.active(&db));
    let reworded = outcome(
        "Check the key",
        "Two misses",
        "Compare keys for maintainers",
    )?;
    assert!(
        db.record_result(&project, &[2; 32], reworded, || Ok(()))?
            .unwrap()
            .idea_id
            .is_none()
    );
    let key = pending(&db)?;
    assert!(!decide(&db, &key, 1, 0, "dismiss")?);
    assert!(
        db.review_idea(IdeaTarget {
            idea_id: key.clone(),
            ..target(1, 0)
        })
        .is_err()
    );
    let compare = || Placement::Compare {
        gap_version: 0,
        target: target(1, 1),
    };
    let preview = db.place(&key, compare())?;
    assert_eq!(preview["can_advance"], false);
    assert_eq!(
        preview["changes"],
        json!([
            { "id":"Title", "before":"Compare cache keys", "after":"Check the key", "repeated":false },
            { "id":"Proposal", "before":"Help maintainers compare runs",
              "after":"Compare keys for maintainers", "repeated":false },
        ])
    );
    assert!(db.place(&key, same(1, 1, true)).is_err());
    db.place(&key, same(1, 1, false))?;
    assert_eq!(db.personal()?["ideas"][0]["linked"], json!([key]));
    assert_eq!(unlinked(&db)?, before);
    assert_eq!(db.results(&project)?[0].idea_id.as_deref(), Some(id));
    assert!(db.place(&key, Placement::Separate).is_err());

    db.record_result(&project, &[3; 32], new("Three misses")?, || Ok(()))?;
    let key = pending(&db)?;
    assert!(db.place(&key, same(1, 0, true)).is_err());
    let preview = db.place(&key, compare())?;
    assert_eq!(preview["changes"][0]["before"], "Two misses");
    assert_eq!(preview["changes"][0]["after"], "Three misses");
    db.place(&key, same(1, 1, true))?;
    assert!(!first.active(&db));
    assert!(db.receive_note(&first, 21, &note, || Ok(())).is_err());
    assert!(!decide(&db, id, 1, 1, "dismiss")?);
    assert!(!decide(&db, &key, 2, 0, "save")?);
    let second = db.review_idea(target(2, 1))?;
    assert_eq!(second.packet()["decision"], "saved");
    assert_eq!(
        second.packet()["recommendation"]["reports"][0]["text"],
        "Three misses"
    );
    assert!(!second.packet().to_string().contains("Two misses"));
    assert!(db.receive_note(&second, 22, &note, || Ok(()))?);
    let feed = unlinked(&db)?;
    let current = &feed["ideas"][0];
    assert_eq!(current["updates"][0]["changes"], preview["changes"]);
    assert_eq!(current["history"], before["ideas"][0]["history"]);
    assert_eq!(current["notes"][1], before["ideas"][0]["notes"][0]);
    assert_eq!(current["notes"][0]["revision"], 2);
    assert_eq!(
        db.record_result(&project, &[3; 32], new("Three misses")?, || Ok(()))?
            .unwrap()
            .idea_id
            .as_deref(),
        Some(id)
    );
    assert_eq!(
        db.record_result(&project, &[1; 32], new("Two misses")?, || Ok(()))?
            .unwrap(),
        original
    );
    db.record_result(&project, &[4; 32], new("Two misses")?, || Ok(()))?;
    let key = pending(&db)?;
    assert!(db.place(&key, same(2, 1, true)).is_err());
    db.place(&key, same(2, 1, false))?;
    assert_eq!(unlinked(&db)?, feed);

    assert!(decide(&db, id, 2, 1, "implement")?);
    for (n, text) in [(5, "Four misses"), (6, "Five misses")] {
        db.record_result(&project, &[n; 32], new(text)?, || Ok(()))?;
    }
    let queue = db.personal()?;
    let latest = queue["pending"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["recommendation"]["reports"][0]["text"] == "Five misses")
        .unwrap()["snapshot"]
        .as_str()
        .unwrap();
    assert!(db.place(latest, same(2, 1, true)).is_err());
    db.place(latest, same(2, 2, true))?;
    let older = pending(&db)?;
    assert!(db.place(&older, same(2, 2, true)).is_err());
    assert!(db.place(&older, same(3, 2, true)).is_err());
    db.place(&older, same(3, 2, false))?;
    drop(db);
    let db = Library::open(dir.path())?;
    assert_eq!(db.decision(id)?, "implemented");
    assert_eq!(db.ideas()?.len(), 1);
    assert_eq!(db.idea(id)?.unwrap().revision, 3);
    assert_eq!(db.results(&project)?.last(), Some(&original));
    assert!(decide(&db, id, 3, 2, "undo")?);
    assert!(db.idea(id)?.unwrap().saved);
    Ok(())
}

#[test]
fn a_pending_match_requires_the_current_gap_check_even_after_reopening() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let project = db.link_folder("one", &dir.path().join("project"), &["README.md"])?;
    for (key, evidence) in [(1, "Two misses"), (2, "Three misses")] {
        db.record_result(
            &project,
            &[key; 32],
            outcome("Cache", evidence, "Compare keys")?,
            || Ok(()),
        )?;
    }
    let snapshot = pending(&db)?;
    let id = db.ideas()?.remove(0).id;
    let target = || IdeaTarget {
        idea_id: id.clone(),
        project_id: Some(project.clone()),
        revision: 1,
        decision_version: 0,
    };
    let compare = |gap_version| Placement::Compare {
        target: target(),
        gap_version,
    };
    let same = |gap_version, advance| Placement::Same {
        target: target(),
        gap_version,
        advance,
    };
    let other = Library::open(dir.path())?;
    for (version, source) in [(0, Some("Release 3.1")), (1, None)] {
        assert_eq!(db.place(&snapshot, compare(version))?["can_advance"], true);
        other.check_gap(GapCheck {
            target: target(),
            version,
            source: source.map(str::to_owned),
        })?;
        let before = unlinked(&db)?;
        for stale in 0..=version {
            assert!(db.place(&snapshot, compare(stale)).is_err());
            assert!(db.place(&snapshot, same(stale, false)).is_err());
            assert!(db.place(&snapshot, same(stale, true)).is_err());
        }
        assert_eq!(unlinked(&db)?, before);
    }
    db.place(&snapshot, same(2, false))?;
    assert_eq!(db.idea(&id)?.unwrap().revision, 1);
    assert_eq!(db.results(&project)?[0].idea_id.as_ref(), Some(&id));
    Ok(())
}

#[test]
fn late_project_results_and_confirmed_fixes_do_not_replace_decisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let project = db.link_folder("one", &dir.path().join("project"), &["README.md"])?;
    let old_read = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
    let first = db
        .record_result(
            &project,
            &[1; 32],
            outcome("Check cache", "Two misses", "Compare keys")?,
            || Ok(()),
        )?
        .unwrap();
    let id = first.idea_id.unwrap();
    assert!(decide(&db, &id, 1, 0, "save")?);
    let target = || IdeaTarget {
        idea_id: id.clone(),
        project_id: Some(project.clone()),
        revision: 1,
        decision_version: 1,
    };
    db.record_review_at(
        &project,
        &[2; 32],
        None,
        old_read,
        outcome("Old", "One miss", "Compare keys")?,
        || Ok(()),
    )?;
    let key = pending(&db)?;
    assert!(
        db.place(
            &key,
            Placement::Same {
                gap_version: 0,
                target: target(),
                advance: true
            }
        )
        .is_err()
    );
    let approval = db.review_idea(target())?;
    let check = |version, source: Option<&str>| GapCheck {
        target: target(),
        version,
        source: source.map(str::to_owned),
    };
    assert!(db.check_gap(check(0, Some("  "))).is_err());
    db.check_gap(check(0, Some("Upstream changelog 2.0")))?;
    assert!(!approval.active(&db));
    assert!(db.check_gap(check(0, None)).is_err());
    drop(db);
    let db = Library::open(dir.path())?;
    assert_eq!(db.decision(&id)?, "saved");
    let feed = db.personal()?;
    assert_eq!(
        feed["ideas"][0]["checks"][0]["source"],
        "Upstream changelog 2.0"
    );
    assert!(
        !db.review_idea(target())?
            .packet()
            .to_string()
            .contains("Upstream")
    );
    db.check_gap(check(1, None))?;
    assert!(!approval.active(&db));
    assert_eq!(db.decision(&id)?, "saved");
    Ok(())
}

#[test]
fn a_similar_project_or_different_outcome_cannot_inherit_a_decision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let example = crate::library::tests::old_example(&db.db)?;
    let github = GitHubRevision {
        repository_id: 7,
        repository: "example/tide".into(),
        commit: "1".repeat(40),
    };
    let local = db.link_folder("one", &dir.path().join("tide"), &["README.md"])?;
    let remote = db.link_github(&github, &["README.md"])?;
    let duplicate = db.link_folder("two", &dir.path().join("copy/tide"), &["README.md"])?;
    let original = || outcome("Debug cache", "Two misses", "Let developers compare inputs");
    for project in [&local, &duplicate] {
        db.record_result(project, &[1; 32], original()?, || Ok(()))?;
    }
    let first = db
        .record_review(&remote, &[1; 32], Some(&github), original()?, || Ok(()))?
        .unwrap();
    let id = first.idea_id.as_ref().unwrap();
    assert!(decide(&db, id, 1, 0, "dismiss")?);
    let changed = GitHubRevision {
        commit: "2".repeat(40),
        ..github.clone()
    };
    db.record_review(
        &remote,
        &[2; 32],
        Some(&changed),
        outcome(
            "Debug cache",
            "Three misses",
            "Show storage charges to billing admins",
        )?,
        || Ok(()),
    )?;
    let key = pending(&db)?;
    let mut other = vec![example];
    for idea in db.ideas()? {
        if &idea.id != id {
            other.push((idea.project.id, idea.id));
        }
    }
    assert_eq!(other.len(), 3);
    for (project, idea) in other {
        let target = IdeaTarget {
            idea_id: idea,
            project_id: Some(project),
            revision: 1,
            decision_version: 0,
        };
        assert!(
            db.place(
                &key,
                Placement::Same {
                    gap_version: 0,
                    target,
                    advance: false
                }
            )
            .is_err()
        );
    }
    db.place(&key, Placement::Separate)?;
    assert_eq!(db.decision(&key)?, "active");
    assert_eq!(db.decision(id)?, "dismissed");
    assert_eq!(db.results(&remote)?[1], first);
    assert_eq!(db.idea(&key)?.unwrap().github, Some(changed));
    assert_eq!(db.ideas()?.len(), 4);
    Ok(())
}

fn support(db: &mut Library, topic: &str, account: &str, text: &str) -> Result<String> {
    let page = |id: &str, excerpt: &str| {
        Some(Page {
            checked: if topic == "older" {
                "2026-12-11T12:00:00Z"
            } else {
                "2026-12-12T12:00:00Z"
            }
            .into(),
            error: None,
            people: vec![],
            reports: vec![Report {
                id: id.into(),
                url: format!("https://example.invalid/{id}"),
                published: "2026-12-10".into(),
                title: topic.into(),
                excerpt: excerpt.into(),
                digest: if id == "hn:1" {
                    "same body".into()
                } else {
                    excerpt.to_owned() + id
                },
            }],
        })
    };
    let mut collection = Collection {
        ask: page(account, text),
        github: page("github:1", "Relay shows headers but replay charges twice."),
    };
    let mut ids = vec![account.into(), "github:1".into()];
    if topic == "uncited" {
        collection
            .ask
            .as_mut()
            .unwrap()
            .reports
            .extend(page("hn:9", "Unrelated incident").unwrap().reports);
        ids.push("hn:9".into());
    }
    db.checkpoint(topic, 0, &collection)?;
    let review = db.review_reports(Selection {
        topic: topic.into(),
        revision: 1,
        ids,
    })?;
    let reference = db.receive_analysis(&review, serde_json::from_value(json!({
        "kind":"candidate", "title":topic, "proposal":"Preview replay", "need":"Test without side effects",
        "reports":[{"id":account,"quote":text},{"id":"github:1","quote":"replay charges twice"}],
        "alternative":"Relay", "comparison":{"id":"github:1","quote":"Relay shows headers"},
        "existing_capability":"Shows headers", "gap":"Still charges"
    }))?, || Ok(()))?;
    db.assess(
        topic,
        1,
        &reference,
        discover::Assessment::Supported {
            independent: true,
            same_need: true,
            gap_confirmed: true,
            source: "Relay".into(),
            observation: format!("Still charges on {topic}"),
        },
    )?;
    Ok(reference)
}

#[test]
fn discover_topics_share_only_confirmed_needs_not_project_revisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let original = support(&mut db, "retry", "hn:1", "Sent two receipts")?;
    let id = db.personal()?["ideas"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(decide(&db, &id, 1, 0, "dismiss")?);
    let target = |revision| IdeaTarget {
        idea_id: id.clone(),
        project_id: None,
        revision,
        decision_version: 1,
    };
    let stale = db.review_idea(target(1))?;
    let before = unlinked(&db)?;
    let copy = support(&mut db, "receipt", "hn:2", "Sent two receipts")?;
    let key = pending(&db)?;
    assert!(decided(&db, &copy)?.is_none());
    assert!(
        db.place(
            &key,
            Placement::Same {
                gap_version: 0,
                target: target(1),
                advance: true
            }
        )
        .is_err()
    );
    db.place(
        &key,
        Placement::Same {
            gap_version: 0,
            target: target(1),
            advance: false,
        },
    )?;
    assert_eq!(unlinked(&db)?, before);
    assert!(stale.active(&db));
    for (topic, account, text) in [
        ("older", "hn:8", "Outdated account"),
        ("excerpt", "hn:1", "Another window into one long report"),
        ("uncited", "hn:1", "Sent two receipts"),
    ] {
        support(&mut db, topic, account, text)?;
        let key = pending(&db)?;
        assert!(
            db.place(
                &key,
                Placement::Same {
                    gap_version: 0,
                    target: target(1),
                    advance: true
                }
            )
            .is_err()
        );
        db.place(
            &key,
            Placement::Same {
                gap_version: 0,
                target: target(1),
                advance: false,
            },
        )?;
        assert_eq!(unlinked(&db)?, before);
    }
    let new = support(&mut db, "payment", "hn:3", "A second debit")?;
    let key = pending(&db)?;
    let project = db.link_folder("one", &dir.path().join("payment"), &["README.md"])?;
    let local = db
        .record_result(
            &project,
            &[1; 32],
            outcome("payment", "A second debit", "Preview replay")?,
            || Ok(()),
        )?
        .unwrap();
    let wrong = IdeaTarget {
        idea_id: local.idea_id.unwrap(),
        revision: 1,
        decision_version: 0,
        project_id: Some(project),
    };
    assert!(
        db.place(
            &key,
            Placement::Same {
                gap_version: 0,
                target: wrong,
                advance: true
            }
        )
        .is_err()
    );
    db.place(
        &key,
        Placement::Same {
            gap_version: 0,
            target: target(1),
            advance: true,
        },
    )?;
    drop(db);
    let db = Library::open(dir.path())?;
    assert!(!stale.active(&db));
    let current = db.review_idea(target(2))?;
    assert_eq!(current.packet()["discover"]["title"], "payment");
    assert!(!current.packet().to_string().contains("Still charges on"));
    for reference in [&original, &copy, &new] {
        assert_eq!(decided(&db, reference)?.as_deref(), Some("dismissed"));
    }
    let feed = db.personal()?;
    let ideas = feed["ideas"].as_array().unwrap();
    assert_eq!(ideas.len(), 2);
    let idea = ideas.iter().find(|i| i["id"] == id).unwrap();
    assert_eq!(idea["revision"], 2);
    assert_eq!(idea["analysis"]["reviewed"]["selection"]["revision"], 1);
    assert_eq!(idea["analysis"]["reference"], new);
    assert!(decide(&db, &id, 2, 1, "restore")?);
    assert_eq!(decided(&db, &original)?.as_deref(), Some("active"));
    Ok(())
}
