use super::*;
use discover::{Collection, PublicScope};
use rusqlite::Transaction;
use sha2::{Digest, Sha256};
use std::fs::{File, TryLockError};

mod project;
pub(crate) use project::{PROJECT_REVIEWS, record};
pub use project::{
    ProjectConsent, ProjectDraft, ProjectScope, ProjectSource, ReviewedProject, Rule,
};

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
    target: String,
    kind: &'static str,
    version: i64,
    revision: i64,
    started: i64,
    pub project: Option<ProjectScope>,
}

fn check_hours(hours: i64) -> Result<()> {
    ensure!(
        matches!(hours, 6 | 24 | 168),
        Refusal::invalid("hours", "Choose 6 hours, 24 hours or 7 days.")
    );
    Ok(())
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
    pub fn directory(&self) -> &std::path::Path {
        &self.directory
    }

    pub fn schedule(&self, topic: &str) -> Result<Schedule> {
        self.state("discover", topic).map(|(s, _)| s)
    }

    fn state(&self, kind: &str, target: &str) -> Result<(Schedule, Option<ProjectScope>)> {
        let row = self
            .db
            .query_row(
                "SELECT version,hours,due,updated,status,pending IS NOT NULL,scope
             FROM schedules WHERE kind=?1 AND target=?2",
                [kind, target],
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
            return Ok((Schedule::default(), None));
        };
        let mut project: Option<ProjectScope> = None;
        if let Some(scope) = scope {
            if kind == "project" {
                project = serde_json::from_str(&scope).ok();
                state.scope_changed = match &project {
                    Some(scope) => !scope.matches(&self.db, target)?,
                    None => true,
                };
            } else {
                state.scope_changed =
                    PublicScope::new(target)
                        .ok()
                        .as_ref()
                        .is_none_or(|current| {
                            serde_json::from_str::<PublicScope>(&scope).as_ref().ok()
                                != Some(current)
                        });
            }
        }
        Ok((state, project))
    }

    pub fn review_schedule(&self, topic: &str, hours: i64, now: i64) -> Result<Consent> {
        check_hours(hours)?;
        let scope = PublicScope::new(topic)?;
        let search = self.search(topic)?;
        ensure!(
            search.complete.is_some() && search.partial.is_none(),
            Refusal::NotReady("Finish one search for this topic first.")
        );
        let state = self.schedule(topic)?;
        ensure!(!state.pending, Refusal::PendingReview);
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
            Refusal::Expired
        );
        current.first = plan.first;
        ensure!(current == *plan, Refusal::Stale);
        self.activate("discover", topic, plan.hours, plan.first, &plan.scope)?;
        tx.commit()?;
        Ok(())
    }

    fn activate(
        &self,
        kind: &str,
        target: &str,
        hours: i64,
        first: i64,
        scope: &impl Serialize,
    ) -> Result<()> {
        self.db.execute(
            "INSERT INTO schedules(kind,target,version,hours,due,scope)
             VALUES(?5,?1,1,?2,?3,?4)
             ON CONFLICT(kind,target) DO UPDATE SET version=version+1,hours=excluded.hours,
             due=excluded.due,scope=excluded.scope,
             updated=CASE WHEN status LIKE 'Paused%' OR status LIKE 'Scope changed%'
                          THEN NULL ELSE updated END,
             status=CASE WHEN status='Unfinished' THEN 'Stopped'
                         WHEN status LIKE 'Paused%' OR status LIKE 'Scope changed%'
                         THEN NULL ELSE status END",
            params![target, hours, first, serde_json::to_string(scope)?, kind],
        )?;
        Ok(())
    }

    pub fn stop_schedule(&self, topic: &str, version: i64) -> Result<()> {
        self.stop("discover", topic, version)
    }

    fn stop(&self, kind: &str, target: &str, version: i64) -> Result<()> {
        let changed = self.db.execute(
            "UPDATE schedules SET hours=NULL,due=NULL,scope=NULL,version=version+1,
             status=CASE WHEN status='Unfinished' THEN 'Stopped' ELSE status END
             WHERE kind=?3 AND target=?1 AND version=?2 AND hours IS NOT NULL",
            params![target, version, kind],
        )?;
        ensure!(changed == 1, Refusal::Stale);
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
        self.target_lock("discover", topic)
    }

    fn target_lock(&self, kind: &str, target: &str) -> Result<Option<File>> {
        let name = lock_name(kind, target);
        let mut options = File::options();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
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
        self.due("discover", now)
    }

    fn due(&self, kind: &str, now: i64) -> Result<Vec<String>> {
        Ok(self.db.prepare(
            "SELECT target FROM schedules WHERE kind=?2 AND due<=?1 AND pending IS NULL ORDER BY due"
        )?.query_map(params![now,kind], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn claim_topic(&self, topic: &str, runner_started: i64, now: i64) -> Result<Option<Job>> {
        self.claim_topic_at(topic, runner_started, || now)
    }

    pub fn claim_topic_at(
        &self,
        topic: &str,
        runner_started: i64,
        clock: impl FnOnce() -> i64,
    ) -> Result<Option<Job>> {
        self.claim("discover", topic, runner_started, clock)
    }

    fn claim(
        &self,
        kind: &'static str,
        target: &str,
        runner_started: i64,
        clock: impl FnOnce() -> i64,
    ) -> Result<Option<Job>> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let (state, project) = self.state(kind, target)?;
        let Mode::ReviewFirst { due, hours } = state.mode else {
            return Ok(None);
        };
        let search = (kind == "discover")
            .then(|| self.search(target))
            .transpose()?;
        let lock = self.target_lock(kind, target)?;
        let now = clock();
        if due > now || state.pending {
            return Ok(None);
        }
        if state.scope_changed {
            self.stop(kind, target, state.version)?;
            tx.execute(
                "UPDATE schedules SET status='Scope changed. Review again',updated=?2
                        WHERE kind=?3 AND target=?1",
                params![target, now, kind],
            )?;
            tx.commit()?;
            return Ok(None);
        }
        let missed = now - due >= 30;
        if due < runner_started && !missed {
            return Ok(None);
        }
        let skip = if missed {
            Some("Missed interval")
        } else if lock.is_none() {
            Some("Skipped busy target")
        } else if search
            .as_ref()
            .is_some_and(|s| s.partial.is_some() || s.complete.is_none())
        {
            Some("Finish the manual search first")
        } else {
            None
        };
        tx.execute(
            "UPDATE schedules SET due=?2,updated=?3,status=?4 WHERE kind=?5 AND target=?1",
            params![
                target,
                next(due, hours, now),
                now,
                skip.unwrap_or("Unfinished"),
                kind
            ],
        )?;
        tx.commit()?;
        if skip.is_some() {
            return Ok(None);
        }
        Ok(Some(Job {
            _lock: lock.context("Target busy")?,
            kind,
            target: target.into(),
            project,
            version: state.version,
            revision: search.map_or(0, |s| s.revision),
            started: now,
        }))
    }

    pub fn current_job(&self, job: &Job, now: i64) -> Result<bool> {
        let (state, project) = self.state(job.kind, &job.target)?;
        Ok(state.version == job.version
            && job.project == project
            && matches!(state.mode, Mode::ReviewFirst { .. })
            && !state.scope_changed
            && state.status.as_deref() == Some("Unfinished")
            && state.updated == Some(job.started)
            && (0..180).contains(&(now - job.started)))
    }

    pub fn finish_topic(&self, job: Job, pages: Collection, now: i64) -> Result<()> {
        self.finish_topic_at(job, pages, || Some(now))
    }

    pub fn finish_topic_at(
        &self,
        job: Job,
        pages: Collection,
        clock: impl FnOnce() -> Option<i64>,
    ) -> Result<()> {
        ensure!(job.kind == "discover", "Expected topic");
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let Some(now) = clock() else { return Ok(()) };
        let search = self.search(&job.target)?;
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
            self.stop_schedule(&job.target, job.version)?;
            format!("Paused. {}", failures.join(" · "))
        } else {
            let dismissed: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM schedules, json_each(dismissed)
                 WHERE kind='discover' AND target=?1 AND value=?2)",
                params![job.target, fingerprint(&pages)?],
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
            params![job.target, status, now, pending],
        )?;
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn lock_name(kind: &str, target: &str) -> String {
    format!("{kind}-{}.lock", digest(target.as_bytes()))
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
