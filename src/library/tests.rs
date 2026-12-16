use super::*;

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
        "PRAGMA user_version = 2",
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
