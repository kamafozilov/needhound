use anyhow::{Context, Result};
use rusqlite::Connection;

use crate::scan::{self, Catalog as _, Model as _, Page, Record, Reply, Source};

pub use crate::scan::Stats;
pub use crate::store::{ideas, initialize};

pub(crate) struct Issues;
pub(crate) struct Catalog;
pub(crate) struct Model;

pub fn scan(db: &mut Connection) -> Result<Stats> {
    scan::run(db, &Issues, &Catalog, &Model)
}

pub(crate) fn sample() -> Result<scan::Idea> {
    let reports = Issues
        .changes(None)?
        .context("Missing sample reports")?
        .reports;
    let alternative = Catalog.lookup(&reports)?;
    Model
        .suggest(&reports, &alternative)?
        .resolve(reports, alternative)
}

impl scan::Source for Issues {
    fn changes(&self, checkpoint: Option<&str>) -> Result<Option<Page>> {
        let page: Page = serde_json::from_str(include_str!("../demo/issues.json"))?;
        Ok((checkpoint != Some(&page.checkpoint)).then_some(page))
    }
}

impl scan::Catalog for Catalog {
    fn lookup(&self, _reports: &[Record]) -> Result<Record> {
        Ok(serde_json::from_str(include_str!(
            "../demo/alternative.json"
        ))?)
    }
}

impl scan::Model for Model {
    const VERSION: &'static str = "demo-v1";

    fn suggest(&self, _reports: &[Record], _alternative: &Record) -> Result<Reply> {
        Ok(serde_json::from_str(include_str!("../demo/reply.json"))?)
    }
}
