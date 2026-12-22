use std::{fs, path::Path, time::Duration};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{Recommendation, demo};

/// Longer than most disks stall, and short enough that a person still gets an answer.
const BUSY: Duration = Duration::from_secs(10);

mod activity;
mod decisions;
pub mod discover;
mod evidence;
mod identity;
mod migrate;
mod projects;
mod refusal;
mod removal;
mod results;
mod runs;
pub mod schedule;
mod settings;
mod text;
pub use activity::{LogPlace, ReadSource};
pub use decisions::Change;
pub use evidence::{EvidenceNote, IdeaReview, IdeaTarget};
pub use identity::{GapCheck, Placement};
pub use projects::Place;
pub use refusal::{Refusal, check_field, check_line};
pub use removal::Removal;
pub use results::{LocalResult, Outcome, Recorded};
pub use runs::{Earlier, ProjectInput, Review, Seen, Source};
pub use settings::{Counts, Settings, Theme};
pub use text::validate_text;

#[cfg(test)]
use migrate::{RESULTS_V3, SCHEMA_V1};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Personal,
    Sample,
}

impl Scope {
    fn name(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Sample => "sample",
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub scope: Scope,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Idea {
    pub id: String,
    pub project: Project,
    pub revision: i64,
    pub recommendation: Recommendation,
    pub saved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<GitHubRevision>,
}

pub struct Library {
    db: Connection,
    directory: std::path::PathBuf,
    erased: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GitHubRevision {
    pub repository_id: i64,
    pub repository: String,
    pub commit: String,
}

impl Library {
    pub fn open(data_dir: &Path) -> Result<Self> {
        ensure!(
            data_dir.is_absolute(),
            "Expected an absolute data directory"
        );
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
        dir.recursive(true).create(data_dir)?;
        let mut db = Connection::open_with_flags(
            data_dir.join("needhound.sqlite3"),
            OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.pragma_update(None, "secure_delete", true)?;
        db.pragma_update(None, "temp_store", "MEMORY")?;
        migrate::initialize(&mut db)?;
        // The schedules write through their own connection, and a slow disk can hold it for seconds.
        db.busy_timeout(BUSY)?;
        Ok(Self {
            db,
            directory: data_dir.to_path_buf(),
            erased: 0,
        })
    }

    pub fn seed_sample(&mut self) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM projects WHERE scope = 'sample')",
            [],
            |r| r.get(0),
        )?;
        if !exists {
            let snapshot = serde_json::to_string(&demo::sample()?)?;
            let project_id: String = tx.query_row(
                "INSERT INTO projects (scope, name) VALUES ('sample', 'Rivet') RETURNING id",
                [],
                |r| r.get(0),
            )?;
            tx.execute(
                "INSERT INTO ideas (project_id, revision, snapshot) VALUES (?1, 1, ?2)",
                params![project_id, snapshot],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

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

    pub fn link_review(
        &mut self,
        source: ReadSource<'_>,
        attempt: Option<i64>,
        skipped: usize,
        scope: schedule::ProjectScope,
        facts: &[String],
    ) -> Result<schedule::ReviewedProject> {
        let files = scope.files.iter().map(String::as_str).collect::<Vec<_>>();
        let (id, revision) = self.save_link(
            source,
            &files,
            Some((attempt, skipped)),
            Some((&scope, facts)),
        )?;
        Ok(schedule::ReviewedProject {
            id,
            revision,
            scope,
        })
    }

    fn save_link(
        &mut self,
        source: ReadSource<'_>,
        files: &[&str],
        read: Option<(Option<i64>, usize)>,
        review: Option<(&schedule::ProjectScope, &[String])>,
    ) -> Result<(String, i64)> {
        ensure!(!files.is_empty(), "Invalid link");
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = source.project(&tx)?;
        let id = match source {
            ReadSource::Folder(identity, root) => {
                ensure!(root.is_absolute() && !identity.is_empty(), "Invalid link");
                let name = root
                    .file_name()
                    .and_then(|s| s.to_str())
                    .context("Invalid project name")?;
                let path = root.to_str().context("Invalid project path")?;
                let id = personal_project(&tx, existing, name)?;
                tx.execute(
                    "INSERT INTO local_links (identity, project_id, root, files) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(identity) DO UPDATE SET root = excluded.root, files = excluded.files",
                    params![identity, id, path, serde_json::to_string(files)?],
                )?;
                id
            }
            ReadSource::GitHub(source) => {
                ensure!(source.repository_id > 0, "Invalid repository link");
                let id = personal_project(&tx, existing, &source.repository)?;
                tx.execute(
                    "INSERT INTO github_links (repository_id, project_id, revision, files) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(repository_id) DO UPDATE SET revision = excluded.revision, files = excluded.files",
                    params![source.repository_id, id, source.commit, serde_json::to_string(files)?],
                )?;
                id
            }
        };
        if let Some((attempt, skipped)) = read {
            activity::complete(&tx, &id, attempt, files.len(), skipped)?;
        }
        projects::linked(&tx, &id, review.map(|(scope, _)| scope))?;
        let revision = schedule::record(&tx, &id, source, review)?;
        tx.commit()?;
        Ok((id, revision))
    }

    pub fn ideas(&self, scope: Scope) -> Result<Vec<Idea>> {
        self.read(scope, None, false)
    }

    pub fn idea(&self, scope: Scope, id: &str) -> Result<Option<Idea>> {
        Ok(self.read(scope, Some(id), false)?.pop())
    }

    fn read(&self, scope: Scope, id: Option<&str>, pending: bool) -> Result<Vec<Idea>> {
        let mut query = self.db.prepare(
            "SELECT coalesce(v.idea_id, i.id), p.id, p.name, coalesce(v.revision, 0), i.snapshot,
                    coalesce((SELECT state = 'saved' FROM decisions WHERE idea_id = v.idea_id
                              ORDER BY version DESC LIMIT 1), 0), r.recorded_at, r.github
             FROM ideas i JOIN projects p ON i.project_id = p.id
             JOIN idea_versions v ON v.snapshot_id=i.id
             LEFT JOIN result_ideas n ON n.idea_id = i.id
             LEFT JOIN local_results r ON r.reference = n.reference AND p.id = r.project_id
             WHERE p.scope = ?1 AND (?2 IS NULL OR v.idea_id = ?2)
             AND CASE WHEN ?3 THEN v.idea_id IS NULL ELSE v.is_current END
             ORDER BY i.rowid DESC",
        )?;
        let mut rows = query.query(params![scope.name(), id, pending])?;
        let mut ideas = Vec::new();
        while let Some(row) = rows.next()? {
            ideas.push(Idea {
                id: row.get(0)?,
                project: Project {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    scope,
                },
                revision: row.get(3)?,
                recommendation: serde_json::from_str(&row.get::<_, String>(4)?)
                    .context("Invalid recommendation snapshot")?,
                saved: row.get(5)?,
                recorded_at: row.get(6)?,
                github: row
                    .get::<_, Option<String>>(7)?
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?,
            });
        }
        Ok(ideas)
    }
}

fn personal_project(db: &Connection, existing: Option<String>, name: &str) -> Result<String> {
    if let Some(id) = existing {
        let changed = db.execute(
            "UPDATE projects SET name = ?1 WHERE id = ?2 AND scope = 'personal'",
            params![name, id],
        )?;
        ensure!(changed == 1, "Invalid project scope");
        Ok(id)
    } else {
        Ok(db.query_row(
            "INSERT INTO projects (scope, name) VALUES ('personal', ?1) RETURNING id",
            [name],
            |row| row.get(0),
        )?)
    }
}
