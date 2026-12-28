use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::{Recommendation, Record, Summary, packet::IdeaType};

#[derive(Deserialize)]
struct Page {
    reports: Vec<Record>,
}

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "type")]
    kind: IdeaType,
    audience: String,
    summary: Summary,
    report_ids: Vec<String>,
    alternative_id: String,
}

pub fn sample() -> Result<Recommendation> {
    let Page { mut reports } = serde_json::from_str(include_str!("../demo/issues.json"))?;
    let alternative: Record = serde_json::from_str(include_str!("../demo/alternative.json"))?;
    let reply: Reply = serde_json::from_str(include_str!("../demo/reply.json"))?;
    ensure!(
        reply.alternative_id == alternative.id,
        "Unknown alternative"
    );
    let mut cited = Vec::new();
    for id in reply.report_ids {
        let index = reports
            .iter()
            .position(|r| r.id == id)
            .context("Unknown or repeated report")?;
        cited.push(reports.swap_remove(index));
    }
    Ok(Recommendation {
        summary: reply.summary,
        reports: cited,
        alternative,
        kind: Some(reply.kind),
        audience: Some(reply.audience),
    })
}
