use super::*;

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
    ensure!(!pending, "Review the pending summary first");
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
    Ok(revision)
}

fn pause(db: &Connection, id: &str) -> Result<()> {
    db.execute(
        "UPDATE schedules SET hours=NULL,due=NULL,scope=NULL,version=version+1,
         updated=unixepoch(),status='Paused. Project or read scope changed'
         WHERE kind='project' AND hours IS NOT NULL AND target=?1",
        [id],
    )?;
    Ok(())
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
            "Review changed"
        );
        Ok(state)
    }

    pub fn review_project_schedule(
        &self,
        project: &ReviewedProject,
        hours: i64,
        now: i64,
    ) -> Result<ProjectConsent> {
        ensure!(matches!(hours, 6 | 24 | 168), "Invalid interval");
        let state = self.reviewed_schedule(project)?;
        ensure!(!state.pending, "Review pending summary first");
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
            "Review expired"
        );
        current.first = plan.first;
        ensure!(current == *plan, "Review changed");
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
        let lock = self.target_lock("project", &id)?.context("Project busy")?;
        ensure!(
            !self.project_schedule(&id)?.pending,
            "Review the pending summary first"
        );
        Ok(Some(lock))
    }

    pub fn due_projects(&self, now: i64) -> Result<Vec<String>> {
        self.due("project", now)
    }

    pub fn due_projects_from(&self, now: i64, kinds: &[&str]) -> Result<Vec<String>> {
        Ok(self
            .db
            .prepare(
                "SELECT target FROM schedules WHERE kind='project' AND due<=?1 AND pending IS NULL
                 AND json_extract(scope,'$.source.kind') IN (SELECT value FROM json_each(?2))
                 ORDER BY due",
            )?
            .query_map(params![now, serde_json::to_string(kinds)?], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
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
            return Ok(());
        }
        let scope = job.project.as_ref().context("Expected project")?;
        let mut pending = None;
        let status = match result {
            Err(reason) => {
                self.stop_project(&job.target, job.version)?;
                format!("Paused. {reason}")
            }
            Ok((draft, key)) => {
                ensure!(
                    &draft.scope == scope && draft.facts.len() == scope.files.len(),
                    "Incomplete summary"
                );
                let seen: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM project_reviews,json_each(seen) WHERE project_id=?1 AND value=?2)",
                    params![job.target,fingerprint(&draft.facts)?], |r| r.get(0)
                )?;
                if seen || self.recorded(&job.target, &key)?.is_some() {
                    "No new observations".to_owned()
                } else {
                    pending = Some(serde_json::to_string(&draft)?);
                    "Ready to review".to_owned()
                }
            }
        };
        tx.execute(
            "UPDATE schedules SET pending=?2,status=?3,updated=?4,version=version+(?2 IS NOT NULL)
            WHERE kind='project' AND target=?1",
            params![job.target, pending, status, now],
        )?;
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
        ensure!(!keep || draft.scope.matches(&tx, id)?, "Project changed");
        remember(&tx, id, &draft.facts)?;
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
        tx.commit()?;
        Ok(draft)
    }
}
