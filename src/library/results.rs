use anyhow::{Result, ensure};
use rusqlite::{Connection, TransactionBehavior, params};
use serde_json::{Value, json};

use super::{Library, Recommendation};

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Recommendation { recommendation: Recommendation },
    InsufficientEvidence { reason: String },
}

#[derive(Debug, PartialEq)]
pub struct LocalResult {
    pub project_id: String,
    pub recorded_at: String,
    pub idea_id: Option<String>,
    pub outcome: Outcome,
}

impl LocalResult {
    pub fn view(&self) -> Value {
        let mut view = json!({
            "project_id": self.project_id,
            "recorded_at": self.recorded_at,
            "idea_id": self.idea_id,
        });
        match &self.outcome {
            Outcome::InsufficientEvidence { reason } => {
                view["kind"] = json!("insufficient_evidence");
                view["agent_claims"] = json!({"reason":reason});
            }
            Outcome::Recommendation { recommendation } => {
                view["kind"] = json!("recommendation");
                view["reviewed_observations"] = Value::Array(
                    recommendation
                        .reports
                        .iter()
                        .map(|r| json!({"id":r.id, "text":r.text}))
                        .collect(),
                );
                view["agent_claims"] = json!({
                    "title": recommendation.summary.title,
                    "trigger": recommendation.summary.observation,
                    "proposal": recommendation.summary.proposal,
                    "alternative": recommendation.alternative.id,
                    "existing_capability": recommendation.alternative.text,
                    "gap": recommendation.summary.gap,
                });
            }
        }
        view
    }
}

fn read(db: &Connection, project: &str, key: Option<&[u8]>) -> Result<Vec<LocalResult>> {
    let mut query = db.prepare(
        "SELECT r.recorded_at, r.idea_id, r.reason, i.snapshot
         FROM local_results r JOIN projects p ON p.id = r.project_id
         LEFT JOIN ideas i ON i.id = r.idea_id AND i.project_id = p.id
         WHERE p.scope = 'personal' AND p.id = ?1 AND (?2 IS NULL OR r.fingerprint = ?2)
         ORDER BY r.rowid DESC",
    )?;
    let mut rows = query.query(params![project, key])?;
    let mut results = Vec::new();
    while let Some(row) = rows.next()? {
        let outcome = match row.get(2)? {
            Some(reason) => Outcome::InsufficientEvidence { reason },
            None => Outcome::Recommendation {
                recommendation: serde_json::from_str(&row.get::<_, String>(3)?)?,
            },
        };
        results.push(LocalResult {
            project_id: project.to_owned(),
            recorded_at: row.get(0)?,
            idea_id: row.get(1)?,
            outcome,
        });
    }
    Ok(results)
}

impl Library {
    pub fn results(&self, project: &str) -> Result<Vec<LocalResult>> {
        read(&self.db, project, None)
    }

    pub fn record_result<G>(
        &mut self,
        project: &str,
        fingerprint: &[u8; 32],
        outcome: Outcome,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Option<LocalResult>> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Exclusive)?;
        let result = if let Some(existing) = read(&tx, project, Some(fingerprint))?.pop() {
            (existing.outcome == outcome).then_some(existing)
        } else {
            let linked: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM local_links l JOIN projects p ON p.id = l.project_id
                 WHERE p.id = ?1 AND p.scope = 'personal')",
                [project],
                |row| row.get(0),
            )?;
            ensure!(linked, "Not a linked project");
            let (idea, reason) = match outcome {
                Outcome::Recommendation { recommendation } => {
                    let id: String = tx.query_row(
                        "INSERT INTO ideas (project_id, revision, snapshot) VALUES (?1, 1, ?2) RETURNING id",
                        params![project, serde_json::to_string(&recommendation)?],
                        |row| row.get(0),
                    )?;
                    (Some(id), None)
                }
                Outcome::InsufficientEvidence { reason } => (None, Some(reason)),
            };
            tx.execute(
                "INSERT INTO local_results (project_id, fingerprint, idea_id, reason) VALUES (?1, ?2, ?3, ?4)",
                params![project, fingerprint, idea, reason],
            )?;
            read(&tx, project, Some(fingerprint))?.pop()
        };
        let _grant = authorize()?;
        tx.commit()?;
        Ok(result)
    }
}
