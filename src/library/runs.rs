use std::time::SystemTime;

use rusqlite::Row;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use super::*;
use crate::packet::{Item, Run, RunState, Target, TargetKind};

#[cfg(test)]
mod tests;

pub struct ProjectInput {
    pub id: String,
    pub started: SystemTime,
    pub github: Option<GitHubRevision>,
    pub items: Vec<Item>,
}

pub enum Source {
    Project(ProjectInput),
    Discover(discover::Reviewed),
    Idea(IdeaReview),
}

pub struct Review {
    pub source: Source,
    pub question: Option<String>,
}

impl ProjectInput {
    pub fn fingerprint(&self, question: Option<&str>) -> Result<[u8; 32]> {
        let items: Vec<_> = self.items.iter().map(|i| (&i.id, &i.text)).collect();
        Ok(Sha256::digest(serde_json::to_vec(&("run-v1", &self.id, items, question))?).into())
    }
}

fn word(value: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_value(value)?
        .as_str()
        .context("Expected a word")?
        .to_owned())
}

fn parse<T: DeserializeOwned>(text: Option<String>) -> Result<Option<T>> {
    Ok(text.map(|t| serde_json::from_str(&t)).transpose()?)
}

const COLUMNS: &str = "id, kind, target, agent, allow_result, state, started, expires, read_at,
     ended, client, bytes, items, question, refused, late, result";

impl Library {
    pub fn save_run(&self, run: &Run) -> Result<()> {
        let project: Option<String> = match run.target.kind {
            TargetKind::Project => Some(run.target.id.clone()),
            TargetKind::Topic => None,
            TargetKind::Idea => self
                .db
                .query_row(
                    "SELECT project_id FROM idea_versions WHERE idea_id=?1 AND is_current",
                    [&run.target.id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten(),
        };
        self.db.execute(
            &format!(
                "INSERT INTO agent_runs ({COLUMNS}, project_id)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
                 ON CONFLICT(id) DO UPDATE SET allow_result=excluded.allow_result,
                 state=excluded.state, expires=excluded.expires, read_at=excluded.read_at,
                 ended=excluded.ended, client=excluded.client, refused=excluded.refused,
                 late=excluded.late, result=excluded.result"
            ),
            params![
                run.id,
                word(&run.target.kind)?,
                run.target.id,
                word(&run.agent)?,
                run.allow_result,
                word(&run.state)?,
                run.started,
                run.expires,
                run.read_at,
                run.ended,
                run.client.as_ref().map(serde_json::to_string).transpose()?,
                run.bytes,
                serde_json::to_string(&run.items)?,
                run.question,
                run.refused,
                run.late,
                run.result.as_ref().map(serde_json::to_string).transpose()?,
                project
            ],
        )?;
        Ok(())
    }

    pub fn run(&self, id: &str) -> Result<Option<Run>> {
        self.find_run("id=?1", Some(id))
    }

    pub fn open_run(&self) -> Result<Option<Run>> {
        self.find_run("ended IS NULL AND ?1 IS NULL", None)
    }

    pub fn last_run(&self) -> Result<Option<Run>> {
        self.find_run(
            "ended IS NOT NULL AND ?1 IS NULL ORDER BY ended DESC, rowid DESC",
            None,
        )
    }

    fn find_run(&self, filter: &str, id: Option<&str>) -> Result<Option<Run>> {
        let mut query = self.db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM agent_runs WHERE {filter} LIMIT 1"
        ))?;
        let mut rows = query.query([id])?;
        rows.next()?.map(|row| self.read_run(row)).transpose()
    }

    fn read_run(&self, row: &Row<'_>) -> Result<Run> {
        let named = |i: usize| -> Result<serde_json::Value> { Ok(row.get::<_, String>(i)?.into()) };
        let kind: TargetKind = serde_json::from_value(named(1)?)?;
        let target: String = row.get(2)?;
        let state: RunState = serde_json::from_value(named(5)?)?;
        Ok(Run {
            id: row.get(0)?,
            target: Target {
                name: self.target_name(kind, &target)?,
                kind,
                id: target,
            },
            agent: serde_json::from_value(named(3)?)?,
            allow_result: row.get(4)?,
            state,
            started: row.get(6)?,
            expires: row.get(7)?,
            read_at: row.get(8)?,
            ended: row.get(9)?,
            client: parse(row.get(10)?)?,
            asking: None,
            bytes: row.get(11)?,
            items: serde_json::from_str(&row.get::<_, String>(12)?)?,
            question: row.get(13)?,
            refused: row.get(14)?,
            late: row.get(15)?,
            result: parse(row.get(16)?)?,
            start: None,
        })
    }

    pub fn target_name(&self, kind: TargetKind, id: &str) -> Result<String> {
        let sql = match kind {
            TargetKind::Topic => return Ok(id.into()),
            TargetKind::Project => "SELECT name FROM projects WHERE id=?1",
            TargetKind::Idea => {
                "SELECT coalesce(json_extract(i.snapshot,'$.summary.title'), json_extract(a.reply,'$.title'))
                 FROM idea_versions v LEFT JOIN ideas i ON i.id=v.snapshot_id
                 LEFT JOIN discover_analyses a ON a.idea_id=v.snapshot_id
                 WHERE v.idea_id=?1 AND v.is_current"
            }
        };
        Ok(self
            .db
            .query_row(sql, [id], |r| r.get(0))
            .optional()?
            .unwrap_or_else(|| "Removed".into()))
    }

    pub fn recover(&self, now: i64) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "UPDATE agent_runs SET state='interrupted', ended=?1 WHERE ended IS NULL",
            [now],
        )?;
        tx.execute(
            "UPDATE events SET outcome='interrupted', ended=?1,
             text='NeedHound stopped before this finished' WHERE ended IS NULL",
            [now],
        )?;
        tx.commit()?;
        Ok(())
    }
}
