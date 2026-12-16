use super::*;
use discover::{Collection, PublicScope};
use rusqlite::Transaction;
use sha2::{Digest, Sha256};
use std::fs::{File, TryLockError};

#[cfg(test)]
mod tests;

pub(super) const SCHEMA: &str = "CREATE TABLE schedules (
        kind TEXT NOT NULL,
        target TEXT NOT NULL,
        version INTEGER NOT NULL,
        hours INTEGER CHECK (hours IN (6,24,168)),
        due INTEGER,
        scope TEXT,
        updated INTEGER,
        status TEXT,
        pending TEXT CHECK (pending IS NULL OR json_valid(pending)),
        dismissed TEXT NOT NULL DEFAULT '[]' CHECK (json_type(dismissed)='array'),
        PRIMARY KEY (kind,target),
        CHECK ((hours IS NULL) = (due IS NULL) AND (hours IS NULL) = (scope IS NULL))
    ) STRICT";

#[derive(Clone, Copy, Default, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Manual,
    ReviewFirst {
        hours: i64,
        due: i64,
    },
}

#[derive(Default, Serialize)]
pub struct Schedule {
    pub version: i64,
    #[serde(flatten)]
    pub mode: Mode,
    pub updated: Option<i64>,
    pub status: Option<String>,
    pub pending: bool,
    pub scope_changed: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Consent {
    pub scope: PublicScope,
    pub revision: i64,
    pub version: i64,
    pub hours: i64,
    pub first: i64,
}

pub struct Job {
    _lock: File,
    topic: String,
    version: i64,
    revision: i64,
    started: i64,
}

fn next(due: i64, hours: i64, now: i64) -> i64 {
    let interval = hours * 3600;
    if due > now {
        due
    } else {
        now + interval - (now - due) % interval
    }
}

impl Library {
    pub fn schedule(&self, topic: &str) -> Result<Schedule> {
        let row = self
            .db
            .query_row(
                "SELECT version,hours,due,updated,status,pending IS NOT NULL,scope
             FROM schedules WHERE kind='discover' AND target=?1",
                [topic],
                |r| {
                    Ok((
                        Schedule {
                            version: r.get(0)?,
                            mode: match r.get(1)? {
                                Some(hours) => Mode::ReviewFirst {
                                    hours,
                                    due: r.get(2)?,
                                },
                                None => Mode::Manual,
                            },
                            updated: r.get(3)?,
                            status: r.get(4)?,
                            pending: r.get(5)?,
                            scope_changed: false,
                        },
                        r.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((mut state, scope)) = row else {
            return Ok(Schedule::default());
        };
        if let Some(scope) = scope {
            state.scope_changed = PublicScope::new(topic).ok().as_ref().is_none_or(|current| {
                serde_json::from_str::<PublicScope>(&scope).as_ref().ok() != Some(current)
            });
        }
        Ok(state)
    }

    pub fn review_schedule(&self, topic: &str, hours: i64, now: i64) -> Result<Consent> {
        ensure!(matches!(hours, 6 | 24 | 168), "Invalid interval");
        let scope = PublicScope::new(topic)?;
        let search = self.search(topic)?;
        ensure!(
            search.complete.is_some() && search.partial.is_none(),
            "Complete a search first"
        );
        let state = self.schedule(topic)?;
        ensure!(!state.pending, "Review scheduled reports first");
        Ok(Consent {
            scope,
            hours,
            revision: search.revision,
            version: state.version,
            first: now + hours * 3600,
        })
    }

    pub fn enable_schedule(&self, plan: &Consent, now: i64) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let topic = &plan.scope.topic;
        let mut current = self.review_schedule(topic, plan.hours, now)?;
        ensure!(
            (0..300).contains(&(current.first - plan.first)),
            "Review expired"
        );
        current.first = plan.first;
        ensure!(current == *plan, "Review changed");
        tx.execute(
            "INSERT INTO schedules(kind,target,version,hours,due,scope)
             VALUES('discover',?1,1,?2,?3,?4)
             ON CONFLICT(kind,target) DO UPDATE SET version=version+1,hours=excluded.hours,
             due=excluded.due,scope=excluded.scope,
             status=CASE WHEN status='Unfinished' THEN 'Stopped' ELSE status END",
            params![
                topic,
                plan.hours,
                plan.first,
                serde_json::to_string(&plan.scope)?
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn stop_schedule(&self, topic: &str, version: i64) -> Result<()> {
        let changed = self.db.execute(
            "UPDATE schedules SET hours=NULL,due=NULL,scope=NULL,version=version+1,
             status=CASE WHEN status='Unfinished' THEN 'Stopped' ELSE status END
             WHERE kind='discover' AND target=?1 AND version=?2 AND hours IS NOT NULL",
            params![topic, version],
        )?;
        ensure!(changed == 1, "Schedule changed");
        Ok(())
    }

    pub fn pending_collection(&self, topic: &str, version: i64) -> Result<Collection> {
        let json: String = self.db.query_row(
            "SELECT pending FROM schedules WHERE kind='discover' AND target=?1 AND version=?2",
            params![topic, version],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&json)?)
    }

    pub fn resolve_collection(
        &self,
        topic: &str,
        version: i64,
        keep: bool,
        now: i64,
    ) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let draft = self.pending_collection(topic, version)?;
        let state = self.schedule(topic)?;
        if keep {
            Self::save_search(&tx, topic, self.search(topic)?.revision, &draft)?;
        }
        let due = match state.mode {
            Mode::Manual => None,
            Mode::ReviewFirst { due, hours } => Some(next(due, hours, now)),
        };
        tx.execute(
            "UPDATE schedules SET pending=NULL,version=version+1,due=?2,status=?3,updated=?5,
             dismissed=CASE WHEN ?4 IS NULL THEN '[]' ELSE json_insert(dismissed,'$[#]',?4) END
             WHERE kind='discover' AND target=?1",
            params![
                topic,
                due,
                if keep {
                    "Kept in Discover"
                } else {
                    "Discarded"
                },
                if keep {
                    None
                } else {
                    Some(fingerprint(&draft)?)
                },
                now
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn collection_lock(&self, topic: &str) -> Result<Option<File>> {
        let hash = digest(topic.as_bytes());
        let name = format!("discover-{hash}.lock");
        let mut options = File::options();
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::OFlags;
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
        }
        let file = options
            .create(true)
            .append(true)
            .open(self.directory.join(name))?;
        ensure!(file.metadata()?.is_file(), "Invalid collection lock");
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e.into()),
        }
    }

    pub fn due_topics(&self, now: i64) -> Result<Vec<String>> {
        Ok(self.db.prepare(
            "SELECT target FROM schedules WHERE kind='discover' AND due<=?1 AND pending IS NULL ORDER BY due"
        )?.query_map([now], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn claim_topic(&self, topic: &str, runner_started: i64, now: i64) -> Result<Option<Job>> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let state = self.schedule(topic)?;
        let Mode::ReviewFirst { due, hours } = state.mode else {
            return Ok(None);
        };
        if due > now || state.pending {
            return Ok(None);
        }
        if state.scope_changed {
            self.stop_schedule(topic, state.version)?;
            tx.execute(
                "UPDATE schedules SET status='Scope changed. Review again',updated=?2
                        WHERE kind='discover' AND target=?1",
                params![topic, now],
            )?;
            tx.commit()?;
            return Ok(None);
        }
        let missed = now - due >= 30;
        if due < runner_started && !missed {
            return Ok(None);
        }
        let search = self.search(topic)?;
        let lock = self.collection_lock(topic)?;
        let skip = if missed {
            Some("Missed interval")
        } else if lock.is_none() {
            Some("Skipped busy topic")
        } else if search.partial.is_some() || search.complete.is_none() {
            Some("Finish the manual search first")
        } else {
            None
        };
        tx.execute(
            "UPDATE schedules SET due=?2,updated=?3,status=?4 WHERE kind='discover' AND target=?1",
            params![
                topic,
                next(due, hours, now),
                now,
                skip.unwrap_or("Unfinished")
            ],
        )?;
        tx.commit()?;
        if skip.is_some() {
            return Ok(None);
        }
        Ok(Some(Job {
            _lock: lock.context("Topic busy")?,
            topic: topic.into(),
            version: state.version,
            revision: search.revision,
            started: now,
        }))
    }

    pub fn current_job(&self, job: &Job, now: i64) -> Result<bool> {
        let state = self.schedule(&job.topic)?;
        Ok(state.version == job.version
            && matches!(state.mode, Mode::ReviewFirst { .. })
            && !state.scope_changed
            && state.status.as_deref() == Some("Unfinished")
            && state.updated == Some(job.started)
            && (0..180).contains(&(now - job.started)))
    }

    pub fn finish_topic(&self, job: Job, pages: Collection, now: i64) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let search = self.search(&job.topic)?;
        if !self.current_job(&job, now)? || search.revision != job.revision {
            return Ok(());
        }
        let mut failures = vec![];
        for (name, page) in [("GitHub", &pages.github), ("Ask HN", &pages.ask)] {
            if Collection::needs(page) {
                let reason = page
                    .as_ref()
                    .and_then(|p| p.error.as_deref())
                    .unwrap_or("Not checked");
                failures.push(format!("{name}: {reason}"));
            }
        }
        let mut pending = None;
        let status = if !failures.is_empty() {
            self.stop_schedule(&job.topic, job.version)?;
            format!("Paused. {}", failures.join(" · "))
        } else {
            let dismissed: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM schedules, json_each(dismissed)
                 WHERE kind='discover' AND target=?1 AND value=?2)",
                params![job.topic, fingerprint(&pages)?],
                |r| r.get(0),
            )?;
            let previous = search.complete.context("Missing previous search")?;
            if pages.reports().next().is_none() {
                "No matches".into()
            } else if previous.reports().eq(pages.reports()) || dismissed {
                "No new evidence".into()
            } else {
                pending = Some(serde_json::to_string(&pages)?);
                "Ready to review".into()
            }
        };
        tx.execute(
            "UPDATE schedules SET status=?2,updated=?3,pending=?4,version=version+(?4 IS NOT NULL)
             WHERE kind='discover' AND target=?1",
            params![job.topic, status, now, pending],
        )?;
        tx.commit()?;
        Ok(())
    }
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn fingerprint(pages: &Collection) -> Result<String> {
    Ok(digest(&serde_json::to_vec(
        &pages.reports().collect::<Vec<_>>(),
    )?))
}
