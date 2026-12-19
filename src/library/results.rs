use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::time::SystemTime;

use super::{GitHubRevision, Library, Recommendation};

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
    pub github: Option<GitHubRevision>,
    pub outcome: Outcome,
}

impl LocalResult {
    pub fn view(&self) -> Value {
        let mut view = json!({
            "project_id": self.project_id,
            "recorded_at": self.recorded_at,
            "idea_id": self.idea_id,
        });
        if let Some(source) = &self.github {
            view["github"] = json!(source);
        }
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

fn read(
    db: &Connection,
    project: &str,
    key: Option<&[u8]>,
    reference: Option<&str>,
) -> Result<Vec<LocalResult>> {
    let mut query = db.prepare(
        "SELECT r.recorded_at, v.idea_id, r.reason, i.snapshot, r.github
         FROM local_results r JOIN projects p ON p.id = r.project_id
         LEFT JOIN ideas i ON i.id = r.idea_id AND i.project_id = p.id
         LEFT JOIN idea_versions v ON v.snapshot_id=r.idea_id
         WHERE p.scope = 'personal' AND p.id = ?1 AND (?2 IS NULL OR r.fingerprint = ?2)
           AND (?3 IS NULL OR r.reference = ?3)
         ORDER BY r.rowid DESC",
    )?;
    let mut rows = query.query(params![project, key, reference])?;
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
            github: row
                .get::<_, Option<String>>(4)?
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?,
            outcome,
        });
    }
    Ok(results)
}

impl Library {
    pub fn github_history(&self) -> Result<Vec<Value>> {
        let mut query = self.db.prepare(
            "SELECT p.id, p.name, g.revision, g.files, g.repository_id,
                    (SELECT count(*) FROM local_results r WHERE r.project_id=p.id AND r.github IS NOT NULL)
             FROM projects p JOIN github_links g ON g.project_id=p.id
             WHERE p.scope='personal' ORDER BY p.name COLLATE NOCASE",
        )?;
        let mut rows = query.query([])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            entries.push(json!({
                "project_id":id, "repository":row.get::<_,String>(1)?,
                "commit":row.get::<_,String>(2)?,
                "files":serde_json::from_str::<Vec<String>>(&row.get::<_,String>(3)?)?,
                "repository_id":row.get::<_,i64>(4)?.to_string(),
                "count":row.get::<_,i64>(5)?, "pending":self.project_schedule(&id)?.pending
            }));
        }
        Ok(entries)
    }

    pub fn folder_version(&self, identity: &str) -> Result<Option<(String, i64)>> {
        Ok(self
            .db
            .query_row(
                "SELECT l.project_id, coalesce(r.revision,0)
             FROM local_links l LEFT JOIN project_reviews r USING(project_id)
             WHERE l.identity=?1",
                [identity],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn github_version(&self, repository_id: i64) -> Result<Option<(String, i64)>> {
        Ok(self
            .db
            .query_row(
                "SELECT g.project_id, coalesce(r.revision,0)
             FROM github_links g LEFT JOIN project_reviews r USING(project_id)
             WHERE g.repository_id=?1",
                [repository_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn results(&self, project: &str) -> Result<Vec<LocalResult>> {
        read(&self.db, project, None, None)
    }

    pub fn result_by_reference(&self, project: &str, reference: &str) -> Result<Vec<LocalResult>> {
        read(&self.db, project, None, Some(reference))
    }

    pub fn recorded(&self, project: &str, fingerprint: &[u8; 32]) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT reference FROM local_results WHERE project_id = ?1 AND fingerprint = ?2",
                params![project, fingerprint],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn record_result<G>(
        &mut self,
        project: &str,
        fingerprint: &[u8; 32],
        outcome: Outcome,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Option<LocalResult>> {
        self.record_review(project, fingerprint, None, outcome, authorize)
    }

    pub fn record_review<G>(
        &mut self,
        project: &str,
        fingerprint: &[u8; 32],
        github: Option<&GitHubRevision>,
        outcome: Outcome,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Option<LocalResult>> {
        self.record_review_at(
            project,
            fingerprint,
            github,
            SystemTime::now(),
            outcome,
            authorize,
        )
    }

    pub fn record_review_at<G>(
        &mut self,
        project: &str,
        fingerprint: &[u8; 32],
        github: Option<&GitHubRevision>,
        started: SystemTime,
        outcome: Outcome,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Option<LocalResult>> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Exclusive)?;
        let linked: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM projects p
             LEFT JOIN local_links l ON l.project_id = p.id
             LEFT JOIN github_links g ON g.project_id = p.id
             WHERE p.id = ?1 AND p.scope = 'personal'
             AND ((?2 IS NULL AND l.project_id IS NOT NULL) OR g.repository_id = ?2))",
            params![project, github.map(|g| g.repository_id)],
            |row| row.get(0),
        )?;
        ensure!(linked, "Not a linked project");
        let result = if let Some(existing) = read(&tx, project, Some(fingerprint), None)?.pop() {
            (existing.outcome == outcome).then_some(existing)
        } else {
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
                "INSERT INTO local_results (project_id, fingerprint, idea_id, reason, github) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![project, fingerprint, idea, reason, github.map(serde_json::to_string).transpose()?],
            )?;
            if let Some(id) = &idea {
                let micros =
                    i64::try_from(started.duration_since(SystemTime::UNIX_EPOCH)?.as_micros())?;
                tx.execute(
                    "INSERT INTO project_observations (snapshot_id, started) VALUES (?1, ?2)",
                    params![id, micros],
                )?;
                super::identity::queue(&tx, id, Some(project))?;
            }
            read(&tx, project, Some(fingerprint), None)?.pop()
        };
        let _grant = authorize()?;
        tx.commit()?;
        Ok(result)
    }
}
