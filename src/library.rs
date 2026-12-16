use std::{fs, path::Path};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use serde::Serialize;

use crate::{Recommendation, demo};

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
}

pub struct Library {
    db: Connection,
}

const APPLICATION_ID: i32 = i32::from_be_bytes(*b"NHND");
const VERSION: i32 = 1;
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
        tx.pragma_update(None, "user_version", VERSION)?;
    } else {
        ensure!(version == VERSION, "Unsupported library version: {version}");
        ensure!(app == APPLICATION_ID, "Not a NeedHound library");
        let definitions = tx
            .prepare("SELECT sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(
            definitions.len() == SCHEMA_V1.len()
                && definitions
                    .iter()
                    .all(|sql| SCHEMA_V1.contains(&sql.as_str())),
            "Invalid library schema"
        );
    }
    tx.commit()?;
    Ok(())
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
        initialize(&mut db)?;
        Ok(Self { db })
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

    pub fn ideas(&self, scope: Scope) -> Result<Vec<Idea>> {
        self.read(scope, None)
    }

    pub fn idea(&self, scope: Scope, id: &str) -> Result<Option<Idea>> {
        Ok(self.read(scope, Some(id))?.pop())
    }

    fn read(&self, scope: Scope, id: Option<&str>) -> Result<Vec<Idea>> {
        let mut query = self.db.prepare(
            "SELECT i.id, p.id, p.name, i.revision, i.snapshot, coalesce(d.saved, 0)
             FROM ideas i JOIN projects p ON i.project_id = p.id
             LEFT JOIN decisions d ON i.id = d.idea_id
             WHERE p.scope = ?1 AND (?2 IS NULL OR i.id = ?2)
             ORDER BY i.rowid DESC",
        )?;
        let mut rows = query.query(params![scope.name(), id])?;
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
            });
        }
        Ok(ideas)
    }

    pub fn set_saved(&self, scope: Scope, id: &str, revision: i64, saved: bool) -> Result<()> {
        let updated = self.db.execute(
            "INSERT INTO decisions (idea_id, saved)
             SELECT i.id, ?4 FROM ideas i JOIN projects p ON i.project_id = p.id
             WHERE p.scope = ?1 AND i.id = ?2 AND i.revision = ?3
             ON CONFLICT(idea_id) DO UPDATE SET saved = excluded.saved",
            params![scope.name(), id, revision, saved],
        )?;
        ensure!(updated == 1, "Unknown idea or stale revision");
        Ok(())
    }
}
