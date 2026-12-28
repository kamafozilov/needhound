use std::{
    collections::HashSet,
    fs::{self, File, TryLockError},
};

use rusqlite::Transaction;
use serde_json::{Value, json};

use super::*;

#[cfg(test)]
mod tests;

/// What the person removes. A topic keeps the analyses that became ideas.
#[derive(Clone, Debug, PartialEq)]
pub enum Removal {
    Project(String),
    Topic(String),
    Everything,
}

const PROJECT: [&str; 20] = [
    "DELETE FROM agent_notes WHERE idea_id IN (SELECT id FROM ideas WHERE project_id=?1)",
    "DELETE FROM gap_checks WHERE idea_id IN (SELECT id FROM ideas WHERE project_id=?1)",
    "DELETE FROM decisions WHERE idea_id IN (SELECT id FROM ideas WHERE project_id=?1)",
    "DELETE FROM idea_links WHERE snapshot_id IN (SELECT id FROM ideas WHERE project_id=?1)
     OR idea_id IN (SELECT id FROM ideas WHERE project_id=?1)",
    "DELETE FROM project_observations WHERE snapshot_id IN (SELECT id FROM ideas WHERE project_id=?1)",
    "DELETE FROM agent_runs WHERE project_id=?1 OR target=?1
     OR target IN (SELECT id FROM ideas WHERE project_id=?1)",
    "DELETE FROM result_agents WHERE reference IN
     (SELECT reference FROM local_results WHERE project_id=?1)",
    "DELETE FROM result_ideas WHERE reference IN
     (SELECT reference FROM local_results WHERE project_id=?1)",
    "DELETE FROM local_results WHERE project_id=?1",
    "DELETE FROM idea_ids WHERE id IN (SELECT id FROM ideas WHERE project_id=?1)",
    "DELETE FROM ideas WHERE project_id=?1",
    "DELETE FROM shared_items WHERE project_id=?1",
    "DELETE FROM schedules WHERE kind='project' AND target=?1",
    "DELETE FROM events WHERE target_kind='project' AND target=?1",
    "DELETE FROM project_reviews WHERE project_id=?1",
    "DELETE FROM project_reads WHERE project_id=?1",
    "DELETE FROM project_state WHERE project_id=?1",
    "DELETE FROM local_links WHERE project_id=?1",
    "DELETE FROM github_links WHERE project_id=?1",
    "DELETE FROM projects WHERE id=?1 AND scope='personal'",
];

const TOPIC: [&str; 7] = [
    "DELETE FROM result_agents WHERE reference IN
     (SELECT reference FROM discover_analyses WHERE topic=?1 AND idea_id IS NULL)",
    "DELETE FROM discover_analyses WHERE topic=?1 AND idea_id IS NULL",
    "DELETE FROM agent_runs WHERE kind='topic' AND target=?1",
    "DELETE FROM schedules WHERE kind='discover' AND target=?1",
    "DELETE FROM events WHERE target_kind='topic' AND target=?1",
    "DELETE FROM searches WHERE topic=?1",
    "DELETE FROM discover WHERE topic=?1",
];

fn erase(tx: &Transaction) -> Result<()> {
    tx.pragma_update(None, "defer_foreign_keys", true)?;
    let tables = tx
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*'")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for table in tables {
        tx.execute(&format!("DELETE FROM \"{table}\""), [])?;
    }
    Ok(())
}

impl Library {
    /// How many times everything was deleted since this library was opened. Work that began before
    /// the last time must not write.
    pub fn erased(&self) -> u64 {
        self.erased
    }

    /// The name and the numbers that the person sees before a removal, or `None` if it is not here.
    pub fn removal(&self, what: &Removal) -> Result<Option<(String, Value)>> {
        let (name, id) = match what {
            Removal::Project(id) => {
                let name = self.db.query_row(
                    "SELECT name FROM projects WHERE id=?1 AND scope='personal'",
                    [id],
                    |r| r.get::<_, String>(0),
                );
                match name.optional()? {
                    Some(name) => (name, Some(id)),
                    None => return Ok(None),
                }
            }
            Removal::Topic(topic) => {
                return Ok(self
                    .topic_counts(topic)?
                    .map(|counts| (topic.clone(), counts)));
            }
            Removal::Everything => ("All data".into(), None),
        };
        let mut counts = self.db.query_row(
            "WITH chosen AS (
                SELECT coalesce((SELECT state FROM decisions d WHERE d.idea_id=v.idea_id
                                 ORDER BY version DESC LIMIT 1), 'active') AS state
                FROM idea_versions v LEFT JOIN projects p ON p.id=v.project_id
                WHERE v.is_current AND (p.scope='personal' OR v.project_id IS NULL)
                AND (?1 IS NULL OR v.project_id=?1))
             SELECT (SELECT count(*) FROM chosen),
                    (SELECT count(*) FROM chosen WHERE state='saved'),
                    (SELECT count(*) FROM chosen WHERE state='dismissed'),
                    (SELECT count(*) FROM chosen WHERE state='implemented'),
                    (SELECT count(*) FROM local_results WHERE ?1 IS NULL OR project_id=?1),
                    (SELECT count(*) FROM agent_runs WHERE ?1 IS NULL OR project_id=?1 OR target=?1)",
            [id],
            |r| {
                Ok(json!({
                    "ideas":r.get::<_, i64>(0)?, "saved":r.get::<_, i64>(1)?,
                    "dismissed":r.get::<_, i64>(2)?, "implemented":r.get::<_, i64>(3)?,
                    "results":r.get::<_, i64>(4)?, "runs":r.get::<_, i64>(5)?
                }))
            },
        )?;
        if *what == Removal::Everything {
            let (projects, topics, analyses): (i64, i64, i64) = self.db.query_row(
                "SELECT (SELECT count(*) FROM projects WHERE scope='personal'),
                        (SELECT count(*) FROM discover), (SELECT count(*) FROM discover_analyses)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            counts["projects"] = json!(projects);
            counts["topics"] = json!(topics);
            counts["results"] = json!(counts["results"].as_i64().unwrap_or(0) + analyses);
        }
        Ok(Some((name, counts)))
    }

    fn topic_counts(&self, topic: &str) -> Result<Option<Value>> {
        let search = self.search(topic)?;
        if search.revision == 0 {
            return Ok(None);
        }
        let reports: HashSet<&str> = search
            .partial
            .iter()
            .chain(&search.complete)
            .flat_map(|collection| collection.reports())
            .map(|report| report.id.as_str())
            .collect();
        let (results, runs): (i64, i64) = self.db.query_row(
            "SELECT (SELECT count(*) FROM discover_analyses WHERE topic=?1 AND idea_id IS NULL),
                    (SELECT count(*) FROM agent_runs WHERE kind='topic' AND target=?1)",
            [topic],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(Some(json!({
            "ideas":0, "saved":0, "dismissed":0, "implemented":0,
            "reports":reports.len(), "results":results, "runs":runs
        })))
    }

    /// The open run that this removal would end.
    pub fn run_in(&self, what: &Removal) -> Result<Option<crate::packet::Run>> {
        let Some(run) = self.open_run()? else {
            return Ok(None);
        };
        let touched: bool = match what {
            Removal::Everything => true,
            Removal::Project(id) => self.db.query_row(
                "SELECT EXISTS (SELECT 1 FROM agent_runs WHERE id=?1 AND (project_id=?2 OR target=?2))",
                [&run.id, id],
                |r| r.get(0),
            )?,
            Removal::Topic(topic) => {
                run.target.kind == crate::packet::TargetKind::Topic && run.target.id == *topic
            }
        };
        Ok(touched.then_some(run))
    }

    pub fn scheduled_in(&self, what: &Removal) -> Result<bool> {
        let (kind, target) = match what {
            Removal::Project(id) => (Some("project"), Some(id)),
            Removal::Topic(topic) => (Some("discover"), Some(topic)),
            Removal::Everything => (None, None),
        };
        Ok(self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM schedules WHERE (hours IS NOT NULL OR pending IS NOT NULL)
             AND (?1 IS NULL OR (kind=?1 AND target=?2)))",
            params![kind, target],
            |r| r.get(0),
        )?)
    }

    /// Deletes in one transaction. The first VACUUM fails before anything is deleted if the disk is
    /// full, and clears what older versions left in the file. Deleted text is overwritten with zeros.
    pub fn remove(&mut self, what: &Removal) -> Result<()> {
        self.db.execute_batch("VACUUM")?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        match what {
            Removal::Project(id) => {
                for sql in PROJECT {
                    tx.execute(sql, [id])?;
                }
                ensure!(tx.changes() == 1, Refusal::NotFound);
            }
            Removal::Topic(topic) => {
                for sql in TOPIC {
                    tx.execute(sql, [topic])?;
                }
                ensure!(tx.changes() == 1, Refusal::NotFound);
            }
            Removal::Everything => erase(&tx)?,
        }
        tx.commit()?;
        if *what == Removal::Everything {
            self.erased += 1;
        }
        let _ = self.db.execute_batch("VACUUM");
        Ok(())
    }

    /// Deletes the lock files of targets that are gone. Returns how many are still held by work
    /// that has not noticed yet.
    pub fn sweep_locks(&self) -> Result<usize> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let known = tx
            .prepare(
                "SELECT 'project', id FROM projects UNION SELECT 'discover', topic FROM discover
                 UNION SELECT kind, target FROM schedules",
            )?
            .query_map([], |r| {
                let (kind, target): (String, String) = (r.get(0)?, r.get(1)?);
                Ok(schedule::lock_name(&kind, &target))
            })?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        let mut held = 0;
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let ours = name.ends_with(".lock")
                && (name.starts_with("project-") || name.starts_with("discover-"));
            if !ours || known.contains(&name) || !entry.file_type()?.is_file() {
                continue;
            }
            let file = File::open(entry.path())?;
            match file.try_lock() {
                Ok(()) => fs::remove_file(entry.path())?,
                Err(TryLockError::WouldBlock) => held += 1,
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
        Ok(held)
    }
}
