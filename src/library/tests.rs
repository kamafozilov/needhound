use super::*;

#[test]
fn v4_upgrade_keeps_the_library_and_rejects_stale_checkpoints() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    library.seed_sample()?;
    let sample = library.ideas(Scope::Sample)?;
    library
        .db
        .execute_batch("DROP TABLE discover; PRAGMA user_version = 4")?;
    drop(library);
    let mut library = Library::open(dir.path())?;
    assert!(library.topics()?.is_empty());
    let mut collection = discover::Collection {
        github: Some(discover::Page {
            checked: "2026-12-12T12:00:00Z".into(),
            error: None,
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
        reports: vec![],
    });
    assert!(library.checkpoint("tools", 0, &collection).is_err());
    assert!(library.search("tools")?.complete.is_none());
    library.checkpoint("tools", search.revision, &collection)?;
    assert!(library.search("tools")?.complete.is_some());
    assert_eq!(library.ideas(Scope::Sample)?, sample);
    Ok(())
}

#[test]
fn v3_upgrade_preserves_old_results_and_separates_repository_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    let folder = library.link_folder("42", &dir.path().join("tide"), &["README.md"])?;
    library
        .db
        .execute_batch("DROP TABLE discover; DROP TABLE local_results; DROP TABLE github_links")?;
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
    let reference = library.recorded(&id, &[1; 32])?.unwrap();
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
    assert!(library.result_by_reference(&other, &reference)?.is_empty());
    assert_eq!(library.results(&id)?.len(), 2);
    let matched = library.result_by_reference(&id, &reference)?;
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].view()["github"]["repository"], "example/tide");
    assert_eq!(matched[0].view()["github"]["commit"], "1".repeat(40));
    Ok(())
}

#[test]
fn upgrading_v2_preserves_links_and_records_only_committed_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    let project = library.link_folder("first", &dir.path().join("first"), &["README.md"])?;
    let other = library.link_folder("other", &dir.path().join("other"), &["README.md"])?;
    library.seed_sample()?;
    let sample = library.ideas(Scope::Sample)?.pop().unwrap();
    library.db.execute_batch(
        "DROP TABLE discover; DROP TABLE github_links; DROP TABLE local_results; PRAGMA user_version = 2",
    )?;
    drop(library);
    let mut library = Library::open(dir.path())?;
    let outcome = || Outcome::Recommendation {
        recommendation: demo::sample().unwrap(),
    };
    let insufficient = || Outcome::InsufficientEvidence {
        reason: "No measurements".into(),
    };
    let key = [1; 32];
    assert!(
        library
            .record_result(&sample.project.id, &key, outcome(), || Ok(()))
            .is_err()
    );
    assert!(
        library
            .record_result(&project, &key, outcome(), || -> Result<()> {
                anyhow::bail!("expired")
            })
            .is_err()
    );
    assert!(library.ideas(Scope::Personal)?.is_empty());
    assert!(library.results(&project)?.is_empty());
    let first = library
        .record_result(&project, &key, outcome(), || Ok(()))?
        .unwrap();
    let id = first.idea_id.as_ref().unwrap();
    assert_eq!(
        library.idea(Scope::Personal, id)?.unwrap().project.id,
        project
    );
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
    assert_eq!(library.ideas(Scope::Personal)?.len(), 1);
    assert_eq!(library.ideas(Scope::Sample)?, [sample]);
    Ok(())
}

#[test]
fn folder_links_upgrade_an_existing_library_and_preserve_decisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    library.seed_sample()?;
    let mut sample = library.ideas(Scope::Sample)?.pop().unwrap();
    library.set_saved(Scope::Sample, &sample.id, 1, true)?;
    sample.saved = true;
    library.db.execute_batch(
        "DROP TABLE discover; DROP TABLE github_links; DROP TABLE local_results; DROP TABLE local_links; PRAGMA user_version = 1",
    )?;
    drop(library);
    let mut library = Library::open(dir.path())?;
    let path = dir.path().join("Rivet");
    let id = library.link_folder("first", &path, &["README.md"])?;
    assert_ne!(sample.project.id, id);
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
    assert_eq!(library.ideas(Scope::Sample)?, [sample]);
    assert!(library.ideas(Scope::Personal)?.is_empty());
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
fn sample_and_personal_projects_can_share_names_and_citation_ids() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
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
    library.set_saved(Scope::Personal, "i1", 1, true)?;
    library.seed_sample()?;
    let sample = library.ideas(Scope::Sample)?.pop().unwrap();
    assert_eq!(sample.recommendation, demo::sample()?);
    assert!(!sample.saved);
    assert!(library.idea(Scope::Sample, "i1")?.is_none());
    assert!(library.idea(Scope::Personal, &sample.id)?.is_none());
    assert!(library.set_saved(Scope::Sample, "i1", 1, false).is_err());
    assert!(
        library
            .set_saved(Scope::Personal, &sample.id, 1, true)
            .is_err()
    );
    assert!(
        library
            .set_saved(Scope::Personal, "missing", 1, true)
            .is_err()
    );
    drop(library);

    let library = Library::open(dir.path())?;
    assert_eq!(library.ideas(Scope::Sample)?, [sample]);
    let personal = library.ideas(Scope::Personal)?;
    assert_eq!(personal.len(), 1);
    assert_eq!(personal[0].recommendation, private);
    assert!(personal[0].saved);
    Ok(())
}

#[test]
fn a_revised_recommendation_keeps_its_decision_and_rejects_stale_writes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    library.seed_sample()?;
    let mut idea = library.ideas(Scope::Sample)?.pop().unwrap();
    library.set_saved(Scope::Sample, &idea.id, 1, true)?;
    idea.recommendation.summary.title = "Compare cache inputs".into();
    library.db.execute(
        "UPDATE ideas SET snapshot = ?1, revision = 2 WHERE id = ?2",
        params![serde_json::to_string(&idea.recommendation)?, idea.id],
    )?;
    assert!(
        library
            .set_saved(Scope::Sample, &idea.id, 1, false)
            .is_err()
    );
    idea.revision = 2;
    idea.saved = true;
    assert_eq!(library.idea(Scope::Sample, &idea.id)?, Some(idea));
    Ok(())
}

#[test]
fn failed_writes_do_not_leave_partial_samples_or_change_a_decision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = Library::open(dir.path())?;
    library.db.execute_batch(
        "CREATE TEMP TRIGGER fail_insert BEFORE INSERT ON ideas
         BEGIN SELECT RAISE(ABORT, 'interrupted'); END;",
    )?;
    assert!(library.seed_sample().is_err());
    let count: i64 = library
        .db
        .query_row("SELECT count(*) FROM projects", [], |r| r.get(0))?;
    assert_eq!(count, 0);
    drop(library);

    let mut library = Library::open(dir.path())?;
    library.seed_sample()?;
    let idea = library.ideas(Scope::Sample)?.pop().unwrap();
    library.set_saved(Scope::Sample, &idea.id, 1, true)?;
    library.db.pragma_update(None, "query_only", true)?;
    assert!(
        library
            .set_saved(Scope::Sample, &idea.id, 1, false)
            .is_err()
    );
    drop(library);

    let library = Library::open(dir.path())?;
    assert!(library.idea(Scope::Sample, &idea.id)?.unwrap().saved);
    Ok(())
}

#[test]
fn unsupported_or_damaged_libraries_are_not_reinitialized() -> Result<()> {
    for change in [
        "PRAGMA user_version = 6",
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
