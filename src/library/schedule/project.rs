use super::*;
use crate::packet::{Item, ItemState};

pub const MISSING: &str = "The folder was not found";
pub const LIMITED: &str = "GitHub refused more requests for now";
pub const UNREACHABLE: &str = "GitHub could not be reached";

pub(crate) const PROJECT_REVIEWS: &str = "CREATE TABLE project_reviews (
        project_id TEXT PRIMARY KEY REFERENCES projects(id),
        revision INTEGER NOT NULL,
        binding TEXT NOT NULL,
        seen TEXT NOT NULL DEFAULT '[]' CHECK (json_type(seen)='array')
    ) STRICT";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub name: String,
    pub digest: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectSource {
    Folder {
        root: std::path::PathBuf,
        identity: String,
        rules: Vec<Rule>,
    },
    GitHub {
        repository: String,
        repository_id: i64,
        branch: String,
    },
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectScope {
    pub source: ProjectSource,
    pub files: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedProject {
    pub id: String,
    pub revision: i64,
    pub scope: ProjectScope,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectConsent {
    pub project: ReviewedProject,
    pub version: i64,
    pub hours: i64,
    pub first: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectDraft {
    pub scope: ProjectScope,
    pub started: std::time::SystemTime,
    pub commit: Option<String>,
    pub facts: Vec<String>,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub changed: Option<usize>,
}

/// One fingerprint for each item that a person could share. Its text cannot be read back.
pub fn item_marks(items: &[Item]) -> Vec<String> {
    let mut marks: Vec<_> = items
        .iter()
        .filter(|item| matches!(item.state, ItemState::New | ItemState::Shared))
        .map(|item| digest(format!("{}\0{}", item.file, item.text).as_bytes()))
        .collect();
    marks.sort();
    marks.dedup();
    marks
}

fn fingerprint(facts: &[String]) -> Result<String> {
    Ok(digest(&serde_json::to_vec(facts)?))
}

impl ProjectScope {
    fn binding(&self, id: &str) -> Result<String> {
        Ok(digest(&serde_json::to_vec(&("project-read-v1", id, self))?))
    }

    pub(super) fn matches(&self, db: &Connection, id: &str) -> Result<bool> {
        let (identity, root, repository_id, repository) = match &self.source {
            ProjectSource::Folder { root, identity, .. } => {
                (Some(identity), root.to_str(), None, None)
            }
            ProjectSource::GitHub {
                repository,
                repository_id,
                ..
            } => (None, None, Some(repository_id), Some(repository)),
        };
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_reviews r JOIN projects p ON p.id=r.project_id
             JOIN project_state s ON s.project_id=p.id AND s.state<>'disconnected'
             LEFT JOIN local_links l ON l.project_id=p.id LEFT JOIN github_links g ON g.project_id=p.id
             WHERE p.scope='personal' AND p.id=?1 AND r.binding=?2 AND
             ((l.identity=?3 AND l.root=?4 AND l.files=?5 AND g.project_id IS NULL)
              OR (g.repository_id=?6 AND p.name=?7 AND g.files=?5 AND l.project_id IS NULL)))",
            params![id,self.binding(id)?,identity,root,serde_json::to_string(&self.files)?,repository_id,repository],
            |r|r.get(0))?)
    }
}

pub(crate) fn record(
    db: &Connection,
    id: &str,
    source: ReadSource<'_>,
    review: Option<(&ProjectScope, &[String])>,
) -> Result<i64> {
    let (root, repository) = match source {
        ReadSource::Folder(_, root) => (root.to_str(), None),
        ReadSource::GitHub(github) => (None, Some(&github.repository)),
    };
    let binding = review
        .map(|(scope, _)| scope.binding(id))
        .transpose()?
        .unwrap_or_default();
    let pending: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM schedules WHERE kind='project' AND target=?1 AND pending IS NOT NULL)",
        [id], |r| r.get(0)
    )?;
    ensure!(!pending, Refusal::PendingReview);
    let displaced = db
        .prepare(
            "SELECT project_id FROM local_links WHERE root=?1 AND project_id<>?3
         UNION SELECT g.project_id FROM github_links g JOIN projects p ON g.project_id=p.id
         WHERE p.name=?2 COLLATE NOCASE AND p.id<>?3",
        )?
        .query_map(params![root, repository, id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for prior in displaced {
        db.execute(
            "UPDATE project_reviews SET revision=revision+1 WHERE project_id=?1",
            [&prior],
        )?;
        pause(db, &prior)?;
    }
    let same: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_reviews WHERE project_id=?1 AND binding=?2)",
        params![id, binding],
        |r| r.get(0),
    )?;
    if !same {
        pause(db, id)?;
    }
    let revision = db.query_row(
        "INSERT INTO project_reviews(project_id,revision,binding) VALUES(?1,1,?2)
         ON CONFLICT(project_id) DO UPDATE SET revision=revision+1,binding=excluded.binding RETURNING revision",
        params![id,binding],|r|r.get(0))?;
    if let Some((scope, facts)) = review {
        ensure!(
            scope.matches(db, id)? && scope.files.len() == facts.len(),
            "Scope mismatch"
        );
        remember(db, id, facts)?;
    }
    db.execute(
        "UPDATE project_state SET items=NULL WHERE project_id=?1",
        [id],
    )?;
    Ok(revision)
}

fn pause(db: &Connection, id: &str) -> Result<()> {
    db.execute(
        "UPDATE schedules SET hours=NULL,due=NULL,scope=NULL,version=version+1,
         updated=unixepoch(),status='Paused. What NeedHound may read here has changed'
         WHERE kind='project' AND hours IS NOT NULL AND target=?1",
        [id],
    )?;
    Ok(())
}

fn seen(db: &Connection, id: &str, list: &[String]) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_reviews,json_each(seen) WHERE project_id=?1 AND value=?2)",
        params![id, fingerprint(list)?],
        |r| r.get(0),
    )?)
}

fn remember(db: &Connection, id: &str, facts: &[String]) -> Result<()> {
    db.execute(
        "UPDATE project_reviews SET seen=json_insert(seen,'$[#]',?2) WHERE project_id=?1
        AND NOT EXISTS(SELECT 1 FROM json_each(seen) WHERE value=?2)",
        params![id, fingerprint(facts)?],
    )?;
    Ok(())
}

impl Library {
    pub fn project_schedule(&self, id: &str) -> Result<Schedule> {
        self.state("project", id).map(|(s, _)| s)
    }

    /// Keeps the fingerprints of an approved read. A schedule counts what changed since then.
    pub fn remember_items(&self, id: &str, items: &[Item]) -> Result<()> {
        self.db.execute(
            "UPDATE project_state SET items=?2 WHERE project_id=?1",
            params![id, serde_json::to_string(&item_marks(items))?],
        )?;
        Ok(())
    }

    pub fn reviewed_schedule(&self, project: &ReviewedProject) -> Result<Schedule> {
        let state = self.project_schedule(&project.id)?;
        let current: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_reviews JOIN project_reads USING(project_id)
             WHERE project_id=?1 AND revision=?2 AND status='complete')",
            params![project.id, project.revision],
            |r| r.get(0),
        )?;
        ensure!(
            current && project.scope.matches(&self.db, &project.id)?,
            Refusal::Stale
        );
        Ok(state)
    }

    pub fn review_project_schedule(
        &self,
        project: &ReviewedProject,
        hours: i64,
        now: i64,
    ) -> Result<ProjectConsent> {
        check_hours(hours)?;
        let state = self.reviewed_schedule(project)?;
        ensure!(!state.pending, Refusal::PendingReview);
        Ok(ProjectConsent {
            project: project.clone(),
            version: state.version,
            hours,
            first: now + hours * 3600,
        })
    }

    pub fn enable_project(&self, plan: &ProjectConsent, clock: impl FnOnce() -> i64) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let mut current = self.review_project_schedule(&plan.project, plan.hours, clock())?;
        ensure!(
            (0..300).contains(&(current.first - plan.first)),
            Refusal::Expired
        );
        current.first = plan.first;
        ensure!(current == *plan, Refusal::Stale);
        self.activate(
            "project",
            &plan.project.id,
            plan.hours,
            plan.first,
            &plan.project.scope,
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn stop_project(&self, id: &str, version: i64) -> Result<()> {
        self.stop("project", id, version)
    }

    pub fn manual_lock(&self, source: ReadSource<'_>) -> Result<Option<File>> {
        let Some(id) = source.project(&self.db)? else {
            return Ok(None);
        };
        let lock = self.target_lock("project", &id)?.context(Refusal::Busy)?;
        ensure!(!self.project_schedule(&id)?.pending, Refusal::PendingReview);
        Ok(Some(lock))
    }

    pub fn due_projects(&self, now: i64) -> Result<Vec<String>> {
        self.due("project", now)
    }

    pub fn claim_project(
        &self,
        id: &str,
        started: i64,
        clock: impl FnOnce() -> i64,
    ) -> Result<Option<Job>> {
        self.claim("project", id, started, clock)
    }

    pub fn finish_project(
        &self,
        job: Job,
        result: Result<(ProjectDraft, [u8; 32]), &str>,
        clock: impl FnOnce() -> Option<i64>,
    ) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let Some(now) = clock() else { return Ok(()) };
        if !self.current_job(&job, now)? {
            self.refuse_late(&job, now)?;
            tx.commit()?;
            return Ok(());
        }
        let scope = job.project.as_ref().context("Expected project")?;
        let mut pending = None;
        let (status, outcome, text) = match result {
            Err(reason) => {
                self.stop_project(&job.target, job.version)?;
                if ![LIMITED, UNREACHABLE].contains(&reason) {
                    tx.execute(
                        "UPDATE project_reviews SET revision=revision+1 WHERE project_id=?1",
                        [&job.target],
                    )?;
                }
                if reason == MISSING {
                    tx.execute(
                        "UPDATE project_state SET state='not_found', changed=?2
                         WHERE project_id=?1 AND state='linked'",
                        params![job.target, now],
                    )?;
                }
                (
                    format!("Paused. {reason}"),
                    "failed",
                    format!("{reason}. The schedule is paused"),
                )
            }
            Ok((mut draft, key)) => {
                ensure!(
                    &draft.scope == scope && draft.facts.len() == scope.files.len(),
                    "Incomplete summary"
                );
                let known: Option<String> = tx.query_row(
                    "SELECT items FROM project_state WHERE project_id=?1",
                    [&job.target],
                    |r| r.get(0),
                )?;
                if let Some(known) = known {
                    let known: Vec<String> = serde_json::from_str(&known)?;
                    let new = draft.items.iter().filter(|i| !known.contains(i));
                    draft.changed = Some(new.count());
                }
                let nothing = match draft.changed {
                    Some(0) => true,
                    Some(_) => seen(&tx, &job.target, &draft.items)?,
                    None => seen(&tx, &job.target, &draft.facts)?,
                };
                if nothing || self.recorded(&job.target, &key)?.is_some() {
                    (
                        "No new observations".into(),
                        "nothing",
                        "Nothing new".into(),
                    )
                } else {
                    pending = Some(serde_json::to_string(&draft)?);
                    let text = match draft.changed {
                        Some(1) => "1 item is new or changed. It waits for your review".into(),
                        Some(n) => {
                            format!("{n} items are new or changed. They wait for your review")
                        }
                        None => "Something changed. It waits for your review".into(),
                    };
                    ("Ready to review".into(), "done", text)
                }
            }
        };
        tx.execute(
            "UPDATE schedules SET pending=?2,status=?3,updated=?4,version=version+(?2 IS NOT NULL)
            WHERE kind='project' AND target=?1",
            params![job.target, pending, status, now],
        )?;
        self.end_entry(&job.entry(), outcome, &text, now)?;
        tx.commit()?;
        Ok(())
    }

    pub fn project_draft(&self, id: &str, version: i64) -> Result<ProjectDraft> {
        let json: String = self.db.query_row(
            "SELECT pending FROM schedules WHERE kind='project' AND target=?1 AND version=?2",
            params![id, version],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&json)?)
    }

    pub fn resolve_project(
        &self,
        id: &str,
        version: i64,
        keep: bool,
        now: i64,
    ) -> Result<ProjectDraft> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let draft = self.project_draft(id, version)?;
        ensure!(!keep || draft.scope.matches(&tx, id)?, Refusal::Stale);
        remember(&tx, id, &draft.facts)?;
        if !keep {
            remember(&tx, id, &draft.items)?;
        }
        let due = match self.project_schedule(id)?.mode {
            Mode::Manual => None,
            Mode::ReviewFirst { hours, due } => Some(next(due, hours, now)),
        };
        tx.execute(
            "UPDATE schedules SET pending=NULL,version=version+1,due=?2,status=?3,updated=?4
            WHERE kind='project' AND target=?1",
            params![
                id,
                due,
                if keep {
                    "Opened for review"
                } else {
                    "Discarded"
                },
                now
            ],
        )?;
        let text = if keep {
            "You chose to read the changed files"
        } else {
            "You discarded what the schedule found"
        };
        self.record_check((TargetKind::Project, id), text, now)?;
        tx.commit()?;
        Ok(draft)
    }
}
