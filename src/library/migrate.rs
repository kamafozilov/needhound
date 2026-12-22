use anyhow::{Result, ensure};
use rusqlite::{Connection, Transaction, TransactionBehavior};

use super::{activity, decisions, evidence, identity, schedule};

#[cfg(test)]
pub(super) mod tests;

const APPLICATION_ID: i32 = i32::from_be_bytes(*b"NHND");
pub(super) const VERSION: i32 = 13;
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
pub(super) const SCHEMA_V1: [&str; 3] = [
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
pub(super) const RESULTS_V3: &str = "CREATE TABLE local_results (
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
const V13: [&str; 11] = [
    "CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL CHECK (json_valid(value))
    ) STRICT",
    "CREATE TABLE project_state (
        project_id TEXT PRIMARY KEY REFERENCES projects(id),
        mark INTEGER NOT NULL UNIQUE CHECK (mark >= 0),
        state TEXT NOT NULL DEFAULT 'linked' CHECK (state IN ('linked', 'disconnected', 'not_found')),
        changed INTEGER,
        branch TEXT,
        rules TEXT CHECK (rules IS NULL OR json_type(rules)='array'),
        items TEXT CHECK (items IS NULL OR json_type(items)='array')
    ) STRICT",
    "CREATE TRIGGER project_mark AFTER INSERT ON projects WHEN new.scope='personal'
        BEGIN INSERT INTO project_state (project_id, mark)
            SELECT new.id, min(free) FROM (SELECT 0 AS free UNION SELECT mark+1 FROM project_state)
            WHERE free NOT IN (SELECT mark FROM project_state); END",
    "CREATE TABLE result_ideas (
        reference TEXT NOT NULL REFERENCES local_results(reference),
        position INTEGER NOT NULL CHECK (position BETWEEN 1 AND 3),
        idea_id TEXT NOT NULL UNIQUE REFERENCES ideas(id),
        PRIMARY KEY (reference, position)
    ) STRICT",
    "CREATE TRIGGER first_result_idea AFTER INSERT ON local_results WHEN new.idea_id IS NOT NULL
        BEGIN INSERT INTO result_ideas VALUES (new.reference, 1, new.idea_id); END",
    "CREATE TABLE result_agents (
        reference TEXT PRIMARY KEY,
        agent TEXT NOT NULL CHECK (agent IN ('claude', 'codex', 'other'))
    ) STRICT",
    "CREATE TABLE shared_items (
        project_id TEXT NOT NULL REFERENCES projects(id),
        fingerprint BLOB NOT NULL,
        shared INTEGER NOT NULL,
        PRIMARY KEY (project_id, fingerprint)
    ) STRICT",
    "CREATE TABLE agent_runs (
        id TEXT PRIMARY KEY,
        kind TEXT NOT NULL CHECK (kind IN ('project', 'topic', 'idea')),
        target TEXT NOT NULL,
        project_id TEXT REFERENCES projects(id),
        agent TEXT NOT NULL CHECK (agent IN ('claude', 'codex', 'other')),
        allow_result INTEGER NOT NULL CHECK (allow_result IN (0, 1)),
        state TEXT NOT NULL CHECK (state IN ('waiting', 'working', 'done', 'nothing', 'expired', 'stopped', 'disconnected', 'interrupted')),
        started INTEGER NOT NULL,
        expires INTEGER NOT NULL,
        read_at INTEGER,
        ended INTEGER,
        client TEXT CHECK (client IS NULL OR json_valid(client)),
        bytes INTEGER NOT NULL,
        items TEXT NOT NULL CHECK (json_type(items)='array'),
        question TEXT,
        refused TEXT,
        late INTEGER NOT NULL DEFAULT 0 CHECK (late IN (0, 1)),
        result TEXT CHECK (result IS NULL OR json_valid(result)),
        CHECK ((ended IS NULL) = (state IN ('waiting', 'working')))
    ) STRICT",
    "CREATE UNIQUE INDEX one_open_run ON agent_runs ((ended IS NULL)) WHERE ended IS NULL",
    "CREATE TABLE events (
        id INTEGER PRIMARY KEY,
        kind TEXT NOT NULL CHECK (kind IN ('read', 'search', 'check', 'schedule')),
        target_kind TEXT NOT NULL CHECK (target_kind IN ('project', 'topic')),
        target TEXT NOT NULL,
        started INTEGER NOT NULL,
        ended INTEGER,
        outcome TEXT CHECK (outcome IN ('done', 'partial', 'nothing', 'failed', 'stopped', 'interrupted')),
        text TEXT,
        out TEXT CHECK (out IS NULL OR json_valid(out)),
        CHECK ((ended IS NULL) = (outcome IS NULL))
    ) STRICT",
    "CREATE TABLE searches (
        topic TEXT PRIMARY KEY,
        state TEXT NOT NULL CHECK (state IN ('running', 'stopped')),
        github TEXT CHECK (github IN ('waiting', 'checking', 'done', 'failed')),
        ask TEXT CHECK (ask IN ('waiting', 'checking', 'done', 'failed')),
        updated INTEGER NOT NULL
    ) STRICT",
];

fn schema(version: i32) -> Vec<&'static str> {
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
        schema.push(if version >= 13 {
            identity::VERSIONS
        } else {
            identity::VERSIONS_V9
        });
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
    if version >= 13 {
        schema.extend(V13);
    }
    schema
}

pub(super) fn initialize(db: &mut Connection) -> Result<()> {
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
            version <= VERSION,
            "This library was made by a newer NeedHound. Update NeedHound, then try again. Nothing was changed."
        );
        ensure!(version > 0, "Unsupported library version: {version}");
        ensure!(app == APPLICATION_ID, "Not a NeedHound library");
        let schema = schema(version);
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
    if version < VERSION {
        upgrade(&tx, version)?;
        tx.pragma_update(None, "user_version", VERSION)?;
    }
    tx.commit()?;
    Ok(())
}

fn upgrade(tx: &Transaction, version: i32) -> Result<()> {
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
        decisions::migrate(tx)?;
    }
    if version < 8 {
        tx.execute_batch(evidence::SCHEMA)?;
    }
    if version < 9 {
        for sql in identity::SCHEMA {
            tx.execute_batch(sql)?;
        }
    } else {
        tx.execute_batch("DROP VIEW idea_versions")?;
    }
    if version < 10 {
        tx.execute_batch(activity::SCHEMA)?;
    }
    if version < 11 {
        tx.execute_batch(schedule::SCHEMA)?;
    }
    if version < 12 {
        tx.execute_batch(schedule::PROJECT_REVIEWS)?;
    }
    for sql in V13 {
        tx.execute_batch(sql)?;
    }
    tx.execute_batch(identity::VERSIONS)?;
    tx.execute_batch(
        "INSERT INTO project_state (project_id, mark)
         SELECT id, row_number() OVER (ORDER BY rowid) - 1 FROM projects WHERE scope='personal';
         INSERT INTO result_ideas (reference, position, idea_id)
         SELECT reference, 1, idea_id FROM local_results WHERE idea_id IS NOT NULL ORDER BY rowid",
    )?;
    Ok(())
}
