use std::time::SystemTime;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rusqlite::Row;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use super::*;
use crate::packet::{Agent, Found, Item, Placed, Run, RunResult, RunState, Target, TargetKind};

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

/// An earlier result for the same input, so that the person does not share the same text twice.
#[derive(Debug, PartialEq, Serialize)]
pub struct Earlier {
    pub reference: String,
    pub link: String,
    pub recorded: String,
}

/// The program that connected last under one agent name.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Seen {
    pub at: i64,
    pub name: String,
    pub version: Option<String>,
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
        if self.update_run(run)? {
            return Ok(());
        }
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
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)"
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

    /// False if the run is gone, because its project or topic was removed. It is never written again.
    pub fn update_run(&self, run: &Run) -> Result<bool> {
        let changed = self.db.execute(
            "UPDATE agent_runs SET allow_result=?2, state=?3, expires=?4, read_at=?5, ended=?6,
             client=?7, refused=?8, late=?9, result=?10 WHERE id=?1",
            params![
                run.id,
                run.allow_result,
                word(&run.state)?,
                run.expires,
                run.read_at,
                run.ended,
                run.client.as_ref().map(serde_json::to_string).transpose()?,
                run.refused,
                run.late,
                run.result.as_ref().map(serde_json::to_string).transpose()?,
            ],
        )?;
        Ok(changed == 1)
    }

    /// Records that a program is about to read the text. False if the run is gone.
    pub fn read_run(&self, run: &Run, source: &Source) -> Result<bool> {
        let tx = self.db.unchecked_transaction()?;
        if !self.update_run(run)? {
            return Ok(false);
        }
        if let (Source::Project(input), Some(now)) = (source, run.read_at) {
            evidence::remember_shared(&tx, &input.id, &input.items, now)?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// Whether the records behind a review are still the ones that the person saw.
    pub fn holds(&self, source: &Source) -> Result<bool> {
        Ok(match source {
            Source::Project(input) => self
                .db
                .query_row(
                    "SELECT state!='disconnected' FROM project_state WHERE project_id=?1",
                    [&input.id],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(false),
            Source::Discover(reviewed) => reviewed.active(self),
            Source::Idea(idea) => idea.active(self),
        })
    }

    pub fn earlier(&self, review: &Review) -> Result<Option<Earlier>> {
        let (reference, page, recorded) = match &review.source {
            Source::Project(input) => (
                self.recorded(&input.id, &input.fingerprint(review.question.as_deref())?)?,
                format!("/projects/{}/results", input.id),
                "SELECT recorded_at FROM local_results WHERE reference=?1",
            ),
            Source::Discover(reviewed) => (
                self.previous_analysis(reviewed)?,
                format!(
                    "/discover/{}",
                    utf8_percent_encode(reviewed.topic(), NON_ALPHANUMERIC)
                ),
                "SELECT received FROM discover_analyses WHERE reference=?1",
            ),
            Source::Idea(_) => return Ok(None),
        };
        reference
            .map(|reference| {
                Ok(Earlier {
                    recorded: self.db.query_row(recorded, [&reference], |r| r.get(0))?,
                    link: format!("{page}/{reference}"),
                    reference,
                })
            })
            .transpose()
    }

    /// What an earlier run already returned for the same input.
    pub fn found(&self, review: &Review) -> Result<Option<Found>> {
        let Some(earlier) = self.earlier(review)? else {
            return Ok(None);
        };
        Ok(Some(match &review.source {
            Source::Discover(reviewed) => {
                self.found_analysis(reviewed.topic(), &earlier.reference)?
            }
            _ => self.found_result(&earlier.reference)?,
        }))
    }

    fn found_result(&self, reference: &str) -> Result<Found> {
        let reason: Option<String> = self.db.query_row(
            "SELECT reason FROM local_results WHERE reference=?1",
            [reference],
            |r| r.get(0),
        )?;
        Ok(match reason {
            Some(reason) => Found::InsufficientEvidence {
                reason,
                reference: Some(reference.into()),
            },
            None => Found::Ideas {
                ideas: results::placed(&self.db, reference)?,
            },
        })
    }

    fn found_analysis(&self, topic: &str, reference: &str) -> Result<Found> {
        let reason: Option<String> = self.db.query_row(
            "SELECT json_extract(reply,'$.reason') FROM discover_analyses WHERE reference=?1",
            [reference],
            |r| r.get(0),
        )?;
        Ok(match reason {
            Some(reason) => Found::InsufficientEvidence {
                reason,
                reference: Some(reference.into()),
            },
            None => Found::Candidate {
                topic: topic.into(),
                reference: reference.into(),
            },
        })
    }

    pub fn see(&self, agent: Agent, seen: &Seen) -> Result<()> {
        self.set_setting(&format!("seen_{}", word(&agent)?), seen)
    }

    pub fn seen(&self, agent: Agent) -> Result<Option<Seen>> {
        self.setting(&format!("seen_{}", word(&agent)?))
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
        rows.next()?.map(|row| self.run_from(row)).transpose()
    }

    fn run_from(&self, row: &Row<'_>) -> Result<Run> {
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
            result: self.placed_since(parse(row.get(16)?)?)?,
            start: None,
        })
    }

    /// A result that waited for a comparison when the run ended may be an idea by now. It keeps its own ID
    /// only if the person joined it to an idea that they already had.
    fn placed_since(&self, mut result: Option<RunResult>) -> Result<Option<RunResult>> {
        if let Some(RunResult {
            found: Found::Ideas { ideas },
            ..
        }) = &mut result
        {
            for one in ideas {
                let Some(snapshot) = &one.snapshot else {
                    continue;
                };
                let id: Option<String> = self
                    .db
                    .query_row(
                        "SELECT idea_id FROM idea_versions WHERE snapshot_id=?1",
                        [snapshot],
                        |r| r.get(0),
                    )
                    .optional()?
                    .flatten();
                if id.is_some() {
                    let joined = id.as_ref() != Some(snapshot);
                    *one = Placed {
                        snapshot: one.snapshot.take().filter(|_| joined),
                        id,
                    };
                }
            }
        }
        Ok(result)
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
        if let Some(mut run) = self.open_run()? {
            let found = self.returned(&run)?;
            run.ended = Some(now);
            run.state = match &found {
                None => RunState::Interrupted,
                Some(Found::InsufficientEvidence { .. }) => RunState::Nothing,
                Some(_) => RunState::Done,
            };
            run.result = found.map(|found| RunResult { found, same: false });
            self.update_run(&run)?;
        }
        tx.execute(
            "UPDATE events SET outcome='interrupted', ended=?1,
             text='NeedHound stopped before this finished' WHERE ended IS NULL",
            [now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// A result is saved just before its run. If NeedHound stops between the two, the result still names the run:
    /// only one run is open at a time, and nothing else returns results. Times are whole seconds, so a result from
    /// the second of the reading may be from the run before.
    fn returned(&self, run: &Run) -> Result<Option<Found>> {
        let Some(read) = run.read_at.filter(|_| run.allow_result) else {
            return Ok(None);
        };
        let latest = |sql: &str| -> Result<Option<String>> {
            Ok(self
                .db
                .query_row(sql, params![run.target.id, read], |r| r.get(0))
                .optional()?)
        };
        Ok(match run.target.kind {
            TargetKind::Project => latest(
                "SELECT reference FROM local_results WHERE project_id=?1
                 AND unixepoch(recorded_at)>?2 ORDER BY rowid DESC LIMIT 1",
            )?
            .map(|reference| self.found_result(&reference))
            .transpose()?,
            TargetKind::Topic => latest(
                "SELECT reference FROM discover_analyses WHERE topic=?1 AND reference NOT LIKE 'local-%'
                 AND unixepoch(received)>?2 ORDER BY rowid DESC LIMIT 1",
            )?
            .map(|reference| self.found_analysis(&run.target.id, &reference))
            .transpose()?,
            TargetKind::Idea => latest(
                "SELECT idea_id FROM agent_notes WHERE idea_id=?1
                 AND unixepoch(received)>?2 LIMIT 1",
            )?
            .map(|idea_id| Found::Note { idea_id }),
        })
    }
}
