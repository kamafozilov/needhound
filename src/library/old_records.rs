//! Records in the form that earlier versions wrote, for tests only. Old libraries still hold such rows.

use std::{path::Path, time::SystemTime};

use anyhow::{Result, ensure};
use rusqlite::{Connection, TransactionBehavior, params};

use super::{
    GitHubRevision, Idea, Library, ReadSource, Recommendation,
    decisions::history,
    discover::{Collection, Reply, Reviewed},
    identity::queue,
    schedule::Job,
};

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Recommendation { recommendation: Box<Recommendation> },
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

fn read(db: &Connection, project: &str, key: Option<&[u8]>) -> Result<Vec<LocalResult>> {
    let mut query = db.prepare(
        "SELECT r.recorded_at, v.idea_id, r.reason, i.snapshot, r.github
         FROM local_results r JOIN projects p ON p.id = r.project_id
         LEFT JOIN ideas i ON i.id = r.idea_id AND i.project_id = p.id
         LEFT JOIN idea_versions v ON v.snapshot_id=r.idea_id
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
    pub fn link_folder(&mut self, identity: &str, root: &Path, files: &[&str]) -> Result<String> {
        self.link(ReadSource::Folder(identity, root), files, None)
    }

    pub fn link_github(&mut self, source: &GitHubRevision, files: &[&str]) -> Result<String> {
        self.link(ReadSource::GitHub(source), files, None)
    }

    pub fn link(
        &mut self,
        source: ReadSource<'_>,
        files: &[&str],
        read: Option<(Option<i64>, usize)>,
    ) -> Result<String> {
        self.save_link(source, files, read, None).map(|(id, _)| id)
    }

    pub fn idea(&self, id: &str) -> Result<Option<Idea>> {
        Ok(self.ideas()?.into_iter().find(|idea| idea.id == id))
    }

    pub fn decision(&self, id: &str) -> Result<String> {
        Ok(history(&self.db, id, 1)?
            .pop()
            .map_or_else(|| "active".into(), |d| d.state))
    }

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
        let result = if let Some(existing) = read(&tx, project, Some(fingerprint))?.pop() {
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
                queue(&tx, &[id], Some(project))?;
            }
            read(&tx, project, Some(fingerprint))?.pop()
        };
        let _grant = authorize()?;
        tx.commit()?;
        Ok(result)
    }

    pub fn receive_analysis<G>(
        &mut self,
        reviewed: &Reviewed,
        reply: Reply,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<String> {
        self.save_analysis(reviewed, reply, None, authorize)
    }

    pub fn claim_topic(&self, topic: &str, runner_started: i64, now: i64) -> Result<Option<Job>> {
        self.claim_topic_at(topic, runner_started, || now)
    }

    pub fn finish_topic(&self, job: Job, pages: Collection, now: i64) -> Result<()> {
        self.finish_topic_at(job, pages, || Some(now))
    }
}
