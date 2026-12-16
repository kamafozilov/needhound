use std::cell::Cell;

use super::*;
use crate::demo;

#[derive(Default)]
struct CountingModel(Cell<usize>);

impl Model for CountingModel {
    const VERSION: &'static str = demo::Model::VERSION;

    fn suggest(&self, reports: &[Record], alternative: &Record) -> Result<Reply> {
        self.0.set(self.0.get() + 1);
        demo::Model.suggest(reports, alternative)
    }
}

#[test]
fn repeat_scan_reuses_analysis_but_changed_evidence_revises_the_idea() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    store::initialize(&db)?;
    let model = CountingModel::default();
    run(&mut db, &demo::Issues, &demo::Catalog, &model)?;
    run(&mut db, &demo::Issues, &demo::Catalog, &model)?;
    assert_eq!(model.0.get(), 1);
    assert_eq!(store::ideas(&db)?.len(), 1);

    let mut page = demo::Issues.changes(None)?.unwrap();
    page.reports[0].text.push_str(" Still happening.");
    assert_eq!(store::collect(&mut db, page)?, (0, 1));
    run(&mut db, &demo::Issues, &demo::Catalog, &model)?;
    assert_eq!(model.0.get(), 2);
    let ideas = store::ideas(&db)?;
    assert_eq!(ideas.len(), 1);
    assert!(ideas[0].reports[0].text.ends_with("Still happening."));
    Ok(())
}

struct Interrupted;

impl Catalog for Interrupted {
    fn lookup(&self, _: &[Record]) -> Result<Record> {
        anyhow::bail!("Interrupted after collection")
    }
}

struct NoChanges;

impl Source for NoChanges {
    fn changes(&self, checkpoint: Option<&str>) -> Result<Option<Page>> {
        assert_eq!(checkpoint, Some("issues-v1"));
        Ok(None)
    }
}

#[test]
fn resume_after_collection_uses_only_durable_reports() -> Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    let mut db = Connection::open(file.path())?;
    store::initialize(&db)?;
    let model = CountingModel::default();
    let err = run(&mut db, &demo::Issues, &Interrupted, &model).unwrap_err();
    assert_eq!(err.to_string(), "Interrupted after collection");
    assert_eq!(model.0.get(), 0);
    drop(db);

    let mut db = Connection::open(file.path())?;
    assert_eq!(store::reports(&db)?.len(), 2);
    assert!(store::ideas(&db)?.is_empty());
    let stats = run(&mut db, &NoChanges, &demo::Catalog, &model)?;
    assert_eq!((stats.new, stats.updated), (0, 0));
    assert_eq!(model.0.get(), 1);
    assert_eq!(store::ideas(&db)?[0].reports.len(), 2);
    Ok(())
}

struct InvalidCitation;

impl Model for InvalidCitation {
    const VERSION: &'static str = "invalid";

    fn suggest(&self, reports: &[Record], alternative: &Record) -> Result<Reply> {
        let mut reply = demo::Model.suggest(reports, alternative)?;
        reply.report_ids.push("missing#99".into());
        Ok(reply)
    }
}

#[test]
fn unknown_evidence_does_not_mark_analysis_complete() -> Result<()> {
    let mut db = Connection::open_in_memory()?;
    store::initialize(&db)?;
    let err = run(&mut db, &demo::Issues, &demo::Catalog, &InvalidCitation).unwrap_err();
    assert!(err.to_string().contains("missing#99"));
    assert!(store::ideas(&db)?.is_empty());
    assert!(store::fingerprint(&db)?.is_none());
    run(&mut db, &demo::Issues, &demo::Catalog, &demo::Model)?;
    assert_eq!(store::ideas(&db)?.len(), 1);
    Ok(())
}

#[test]
fn reply_cannot_substitute_an_issue_for_the_alternative() -> Result<()> {
    let reports = demo::Issues.changes(None)?.unwrap().reports;
    let alternative = demo::Catalog.lookup(&reports)?;
    let mut reply = demo::Model.suggest(&reports, &alternative)?;
    reply.alternative_id = reports[0].id.clone();
    assert!(reply.resolve(reports, alternative).is_err());
    Ok(())
}
