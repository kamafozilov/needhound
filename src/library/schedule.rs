use super::*;
use crate::packet::TargetKind;
use discover::{Collection, PublicScope, Report};
use rusqlite::Transaction;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs::{File, TryLockError};

mod project;
pub use project::{
    LIMITED, MISSING, ProjectConsent, ProjectDraft, ProjectScope, ProjectSource, ReviewedProject,
    Rule, UNREACHABLE, item_marks,
};
pub(crate) use project::{PROJECT_REVIEWS, record};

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
    event: i64,
    pub project: Option<ProjectScope>,
}

/// The line in Activity that belongs to one job. It outlives the job.
#[derive(Clone)]
pub struct Entry {
    id: i64,
    target: String,
    started: i64,
}

impl Job {
    pub fn entry(&self) -> Entry {
        Entry {
            id: self.event,
            target: self.target.clone(),
            started: self.started,
        }
    }
}

const LONGEST: i64 = 180;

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
        let mut dismissed = vec![];
        if keep {
            Self::save_search(&tx, topic, self.search(topic)?.revision, &draft)?;
        } else {
            dismissed = self.dismissed(topic)?;
            for report in self.new_reports(topic, &draft)? {
                dismissed.push(mark(report)?);
            }
        }
        let due = match state.mode {
            Mode::Manual => None,
            Mode::ReviewFirst { due, hours } => Some(next(due, hours, now)),
        };
        tx.execute(
            "UPDATE schedules SET pending=NULL,version=version+1,due=?2,status=?3,updated=?5,
             dismissed=?4
             WHERE kind='discover' AND target=?1",
            params![
                topic,
                due,
                if keep {
                    "Kept in Discover"
                } else {
                    "Discarded"
                },
                serde_json::to_string(&dismissed)?,
                now
            ],
        )?;
        let text = if keep {
            "You kept the new reports in Discover"
        } else {
            "You discarded the new reports"
        };
        self.record_check((TargetKind::Topic, topic), text, now)?;
        tx.commit()?;
        Ok(())
    }

    fn record_check(&self, target: (TargetKind, &str), text: &str, now: i64) -> Result<()> {
        let event = self.begin_event("check", target, None, now)?;
        self.end_event(event, "done", text, now)
    }

    fn dismissed(&self, topic: &str) -> Result<Vec<String>> {
        let list: String = self.db.query_row(
            "SELECT dismissed FROM schedules WHERE kind='discover' AND target=?1",
            [topic],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&list)?)
    }

    /// The reports that are neither in the last complete search nor discarded before.
    pub fn new_reports<'a>(&self, topic: &str, pages: &'a Collection) -> Result<Vec<&'a Report>> {
        let known = self.search(topic)?.complete.unwrap_or_default();
        let dismissed = self.dismissed(topic)?;
        let mut found = vec![];
        for report in pages.reports() {
            if !known.reports().any(|old| old == report) && !dismissed.contains(&mark(report)?) {
                found.push(report);
            }
        }
        Ok(found)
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
        if skip.is_some() {
            tx.commit()?;
            return Ok(None);
        }
        let (on, out) = match project.as_ref().map(|p| &p.source) {
            Some(ProjectSource::Folder { .. }) => (TargetKind::Project, None),
            Some(ProjectSource::GitHub { .. }) => (
                TargetKind::Project,
                Some(json!({"left":"GitHub", "what":"The repository name"})),
            ),
            None => (TargetKind::Topic, Some(discover::sent(target, &["GitHub"]))),
        };
        let event = self.begin_event("schedule", (on, target), out.as_ref(), now)?;
        tx.commit()?;
        Ok(Some(Job {
            _lock: lock.context("Target busy")?,
            kind,
            target: target.into(),
            project,
            version: state.version,
            revision: search.map_or(0, |s| s.revision),
            started: now,
            event,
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
            && (0..LONGEST).contains(&(now - job.started)))
    }

    /// Ends the line in Activity of a job that left no result. It changes nothing after a normal end.
    pub fn end_entry(&self, entry: &Entry, outcome: &str, text: &str, now: i64) -> Result<()> {
        self.db.execute(
            "UPDATE events SET outcome=?4, text=?5, ended=?6
             WHERE id=?1 AND kind='schedule' AND target=?2 AND started=?3 AND ended IS NULL",
            params![entry.id, entry.target, entry.started, outcome, text, now],
        )?;
        Ok(())
    }

    /// Ends every scheduled read that no runner works on any more.
    pub fn end_entries(&self, now: i64) -> Result<()> {
        self.db.execute(
            "UPDATE events SET outcome='failed', ended=?1,
             text='NeedHound could not write to its library. Nothing was kept'
             WHERE kind='schedule' AND ended IS NULL",
            [now],
        )?;
        Ok(())
    }

    /// Names the search of Ask HN before the words of a topic go there.
    pub fn add_topic_service(&self, job: &Job) -> Result<()> {
        let services = ["GitHub", discover::ASK_HOST];
        self.add_service(job.event, &discover::sent(&job.target, &services))
    }

    /// The projects and topics that a schedule reads at this moment.
    pub fn reading(&self) -> Result<Vec<String>> {
        Ok(self
            .db
            .prepare("SELECT target FROM events WHERE kind='schedule' AND ended IS NULL")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn refuse_late(&self, job: &Job, now: i64) -> Result<()> {
        let (outcome, text) = if now - job.started >= LONGEST {
            (
                "failed",
                "It took longer than three minutes. Nothing was kept",
            )
        } else {
            (
                "stopped",
                "The schedule changed before this finished. Nothing was kept",
            )
        };
        self.end_entry(&job.entry(), outcome, text, now)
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
        if !self.current_job(&job, now)? || self.search(&job.target)?.revision != job.revision {
            self.refuse_late(&job, now)?;
            tx.commit()?;
            return Ok(());
        }
        let failed = [("GitHub", &pages.github), ("Ask HN", &pages.ask)]
            .into_iter()
            .find(|(_, page)| Collection::needs(page));
        let mut pending = None;
        let (status, outcome, text) = if let Some((name, page)) = failed {
            self.stop_schedule(&job.target, job.version)?;
            let reason = match page.as_ref().and_then(|p| p.error.as_deref()) {
                Some("Rate limited or denied") => "refused more requests for now",
                Some("Incomplete or invalid response") => {
                    "gave an answer that NeedHound cannot use"
                }
                _ => "could not be reached",
            };
            (
                format!("Paused. {name} {reason}"),
                "failed",
                format!("{name} {reason}. The schedule is paused"),
            )
        } else {
            match self.new_reports(&job.target, &pages)?.len() {
                _ if pages.reports().next().is_none() => {
                    ("No matches".into(), "nothing", "No matching reports".into())
                }
                0 => ("No new evidence".into(), "nothing", "Nothing new".into()),
                new => {
                    pending = Some(serde_json::to_string(&pages)?);
                    let text = if new == 1 {
                        "1 new report waits for your review".into()
                    } else {
                        format!("{new} new reports wait for your review")
                    };
                    ("Ready to review".into(), "done", text)
                }
            }
        };
        tx.execute(
            "UPDATE schedules SET status=?2,updated=?3,pending=?4,version=version+(?4 IS NOT NULL)
             WHERE kind='discover' AND target=?1",
            params![job.target, status, now, pending],
        )?;
        self.end_entry(&job.entry(), outcome, &text, now)?;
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

fn mark(report: &Report) -> Result<String> {
    Ok(digest(&serde_json::to_vec(report)?))
}
