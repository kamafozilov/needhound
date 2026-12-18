use std::{fs, path::Path};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{Recommendation, demo};

mod activity;
mod decisions;
pub mod discover;
mod evidence;
mod identity;
mod results;
pub mod schedule;
mod text;
pub use activity::ReadSource;
pub use decisions::Change;
pub use evidence::{EvidenceNote, IdeaReview, IdeaTarget};
pub use identity::{GapCheck, Placement};
pub use results::{LocalResult, Outcome};
pub use text::validate_text;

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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GitHubRevision {
    pub repository_id: i64,
    pub repository: String,
    pub commit: String,
}

const APPLICATION_ID: i32 = i32::from_be_bytes(*b"NHND");
const VERSION: i32 = 12;
const ANALYSES: &str = "CREATE TABLE discover_analyses (
        reference TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
        topic TEXT NOT NULL,
        fingerprint BLOB NOT NULL,
        reviewed TEXT NOT NULL CHECK (json_valid(reviewed)),
        reply TEXT NOT NULL CHECK (json_valid(reply)),
        received TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        assessment TEXT CHECK (assessment IS NULL OR json_valid(assessment)),
        assessed TEXT,
        idea_id TEXT UNIQUE,
        UNIQUE (topic, fingerprint),
        CHECK ((assessment IS NULL) = (assessed IS NULL)),
        CHECK ((idea_id IS NOT NULL) = (coalesce(json_extract(assessment, '$.kind'), '') = 'supported'))
    ) STRICT";
const DISCOVER: &str = "CREATE TABLE discover (
        topic TEXT PRIMARY KEY,
        revision INTEGER NOT NULL,
        partial TEXT CHECK (partial IS NULL OR json_valid(partial)),
        complete TEXT CHECK (complete IS NULL OR json_valid(complete)),
        unchanged INTEGER NOT NULL CHECK (unchanged IN (0, 1)),
        CHECK (partial IS NOT NULL OR complete IS NOT NULL)
    ) STRICT";
const SCHEMA_V1: [&str; 3] = [
    "CREATE TABLE projects (
        id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
        scope TEXT NOT NULL CHECK (scope IN ('sample', 'personal')),
        name TEXT NOT NULL
    ) STRICT",
    "CREATE TABLE ideas (
        id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
        project_id TEXT NOT NULL REFERENCES projects(id),
        revision INTEGER NOT NULL CHECK (revision > 0),
        snapshot TEXT NOT NULL CHECK (json_valid(snapshot))
    ) STRICT",
    "CREATE TABLE decisions (
        idea_id TEXT PRIMARY KEY REFERENCES ideas(id),
        saved INTEGER NOT NULL CHECK (saved IN (0, 1))
    ) STRICT",
];
const LOCAL_LINKS: &str = "CREATE TABLE local_links (
        identity TEXT PRIMARY KEY,
        project_id TEXT NOT NULL UNIQUE REFERENCES projects(id),
        root TEXT NOT NULL,
        files TEXT NOT NULL CHECK (json_valid(files))
    ) STRICT";
const RESULTS_V3: &str = "CREATE TABLE local_results (
        project_id TEXT NOT NULL REFERENCES local_links(project_id),
        fingerprint BLOB NOT NULL,
        recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        idea_id TEXT UNIQUE REFERENCES ideas(id),
        reason TEXT,
        CHECK ((idea_id IS NULL) != (reason IS NULL)),
        PRIMARY KEY (project_id, fingerprint)
    ) STRICT";
const GITHUB_LINKS: &str = "CREATE TABLE github_links (
        repository_id INTEGER PRIMARY KEY,
        project_id TEXT NOT NULL UNIQUE REFERENCES projects(id),
        revision TEXT NOT NULL,
        files TEXT NOT NULL CHECK (json_valid(files))
    ) STRICT";
const LOCAL_RESULTS: &str = "CREATE TABLE local_results (
        project_id TEXT NOT NULL REFERENCES projects(id),
        fingerprint BLOB NOT NULL,
        reference TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
        recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        idea_id TEXT UNIQUE REFERENCES ideas(id),
        reason TEXT,
        github TEXT CHECK (github IS NULL OR json_valid(github)),
        CHECK ((idea_id IS NULL) != (reason IS NULL)),
        PRIMARY KEY (project_id, fingerprint)
    ) STRICT";

fn initialize(db: &mut Connection) -> Result<()> {
    db.pragma_update(None, "foreign_keys", true)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let app: i32 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
    if version == 0 && app == 0 {
        let empty: bool =
            tx.query_row("SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema)", [], |r| {
                r.get(0)
            })?;
        ensure!(empty, "Refusing to initialize a nonempty database");
        for sql in SCHEMA_V1 {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    } else {
        ensure!(
            (1..=VERSION).contains(&version),
            "Unsupported library version: {version}"
        );
        ensure!(app == APPLICATION_ID, "Not a NeedHound library");
        let mut schema = SCHEMA_V1.to_vec();
        if version >= 2 {
            schema.push(LOCAL_LINKS);
        }
        if version == 3 {
            schema.push(RESULTS_V3);
        } else if version >= 4 {
            schema.extend([GITHUB_LINKS, LOCAL_RESULTS]);
        }
        if version >= 5 {
            schema.push(DISCOVER);
        }
        if version >= 6 {
            schema.push(ANALYSES);
        }
        if version >= 7 {
            schema.remove(2);
            schema.extend(decisions::SCHEMA);
        }
        if version >= 8 {
            schema.push(evidence::SCHEMA);
        }
        if version >= 9 {
            schema.extend(identity::SCHEMA);
        }
        if version >= 10 {
            schema.push(activity::SCHEMA);
        }
        if version >= 11 {
            schema.push(schedule::SCHEMA);
        }
        if version >= 12 {
            schema.push(schedule::PROJECT_REVIEWS);
        }
        let definitions = tx
            .prepare("SELECT sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(
            definitions.len() == schema.len()
                && definitions.iter().all(|sql| schema.contains(&sql.as_str())),
            "Invalid library schema"
        );
    }
    if version < 2 {
        tx.execute_batch(LOCAL_LINKS)?;
    }
    if version < 4 {
        tx.execute_batch(GITHUB_LINKS)?;
        if version == 3 {
            tx.execute_batch("ALTER TABLE local_results RENAME TO previous_results")?;
        }
        tx.execute_batch(LOCAL_RESULTS)?;
        if version == 3 {
            tx.execute_batch(
                "INSERT INTO local_results (project_id, fingerprint, recorded_at, idea_id, reason)
                 SELECT project_id, fingerprint, recorded_at, idea_id, reason
                 FROM previous_results ORDER BY rowid;
                 DROP TABLE previous_results",
            )?;
        }
    }
    if version < 5 {
        tx.execute_batch(DISCOVER)?;
    }
    if version < 6 {
        tx.execute_batch(ANALYSES)?;
    }
    if version < 7 {
        decisions::migrate(&tx)?;
    }
    if version < 8 {
        tx.execute_batch(evidence::SCHEMA)?;
    }
    if version < 9 {
        for sql in identity::SCHEMA {
            tx.execute_batch(sql)?;
        }
    }
    if version < 10 {
        tx.execute_batch(activity::SCHEMA)?;
    }
    if version < 11 {
        tx.execute_batch(schedule::SCHEMA)?;
    }
    if version < 12 {
        tx.execute_batch(schedule::PROJECT_REVIEWS)?;
        tx.pragma_update(None, "user_version", VERSION)?;
    }
    tx.commit()?;
    Ok(())
}

impl Library {
    pub fn directory(&self) -> &Path {
        &self.directory
    }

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
        initialize(&mut db)?;
        Ok(Self {
            db,
            directory: data_dir.to_path_buf(),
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
             LEFT JOIN local_results r ON i.id = r.idea_id AND p.id = r.project_id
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
