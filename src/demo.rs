use anyhow::Result;

use crate::scan::{self, Page, Record, Reply};

pub struct Issues;
pub struct Catalog;
pub struct Model;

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
