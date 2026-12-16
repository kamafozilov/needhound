use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::store;

#[cfg(test)]
mod tests;

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Record {
    pub id: String,
    pub text: String,
    pub url: String,
}

#[derive(Deserialize)]
pub struct Page {
    pub checkpoint: String,
    pub reports: Vec<Record>,
}

pub trait Source {
    fn changes(&self, checkpoint: Option<&str>) -> Result<Option<Page>>;
}

pub trait Catalog {
    fn lookup(&self, reports: &[Record]) -> Result<Record>;
}

pub trait Model {
    const VERSION: &'static str;
    fn suggest(&self, reports: &[Record], alternative: &Record) -> Result<Reply>;
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Summary {
    pub title: String,
    pub observation: String,
    pub proposal: String,
    pub gap: String,
}

#[derive(Deserialize)]
pub struct Reply {
    pub summary: Summary,
    pub report_ids: Vec<String>,
    pub alternative_id: String,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Idea {
    pub summary: Summary,
    pub reports: Vec<Record>,
    pub alternative: Record,
}

impl Reply {
    pub(crate) fn resolve(self, mut reports: Vec<Record>, alternative: Record) -> Result<Idea> {
        ensure!(
            self.alternative_id == alternative.id,
            "Unknown alternative ID: {}",
            self.alternative_id
        );
        let mut cited = Vec::new();
        for id in self.report_ids {
            let index = reports
                .iter()
                .position(|r| r.id == id)
                .with_context(|| format!("Unknown or repeated report ID: {id}"))?;
            cited.push(reports.swap_remove(index));
        }
        ensure!(cited.len() >= 2, "Expected at least two report IDs");
        Ok(Idea {
            summary: self.summary,
            reports: cited,
            alternative,
        })
    }
}

#[derive(Debug, Default)]
pub struct Stats {
    pub new: usize,
    pub updated: usize,
    pub model_calls: usize,
    pub outcome: &'static str,
}

pub fn run<M: Model>(
    db: &mut Connection,
    source: &impl Source,
    catalog: &impl Catalog,
    model: &M,
) -> Result<Stats> {
    let mut stats = Stats::default();
    if let Some(page) = source.changes(store::checkpoint(db)?.as_deref())? {
        (stats.new, stats.updated) = store::collect(db, page)?;
    }
    let reports = store::reports(db)?;
    if reports.len() < 2 {
        stats.outcome = "not enough reports";
        return Ok(stats);
    }
    let alternative = catalog.lookup(&reports)?;
    let input = serde_json::to_vec(&("prompt-v1", M::VERSION, &reports, &alternative))?;
    let fingerprint = Sha256::digest(input);
    let previous = store::fingerprint(db)?;
    if previous.as_deref() == Some(fingerprint.as_slice()) {
        stats.outcome = "unchanged";
        return Ok(stats);
    }
    let reply = model.suggest(&reports, &alternative)?;
    stats.model_calls += 1;
    let idea = reply.resolve(reports, alternative)?;
    store::save(db, fingerprint.as_slice(), &idea)?;
    stats.outcome = if previous.is_some() {
        "1 revised"
    } else {
        "1 added"
    };
    Ok(stats)
}
