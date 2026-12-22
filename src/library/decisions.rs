use super::*;
use rusqlite::Transaction;
use serde_json::{Value, json};

pub(super) const SCHEMA: [&str; 4] = [
    "CREATE TABLE idea_ids (id TEXT PRIMARY KEY) STRICT",
    "CREATE TRIGGER project_idea AFTER INSERT ON ideas
        BEGIN INSERT INTO idea_ids VALUES (new.id); END",
    "CREATE TRIGGER discover_idea AFTER UPDATE OF idea_id ON discover_analyses
        WHEN new.idea_id IS NOT NULL AND old.idea_id IS NULL
        BEGIN INSERT INTO idea_ids VALUES (new.idea_id); END",
    "CREATE TABLE decisions (
        idea_id TEXT NOT NULL REFERENCES idea_ids(id),
        version INTEGER NOT NULL CHECK (version > 0),
        state TEXT NOT NULL CHECK (state IN ('active', 'saved', 'dismissed', 'implemented')),
        decided_at TEXT DEFAULT CURRENT_TIMESTAMP,
        PRIMARY KEY (idea_id, version)
    ) STRICT",
];

pub(super) fn migrate(tx: &Transaction) -> Result<()> {
    tx.execute_batch("ALTER TABLE decisions RENAME TO bookmarks")?;
    for sql in SCHEMA {
        tx.execute_batch(sql)?;
    }
    tx.execute_batch(
        "INSERT INTO idea_ids SELECT id FROM ideas;
         INSERT INTO idea_ids SELECT idea_id FROM discover_analyses WHERE idea_id IS NOT NULL;
         INSERT INTO decisions (idea_id, version, state, decided_at)
         SELECT idea_id, 1, CASE saved WHEN 1 THEN 'saved' ELSE 'active' END, NULL FROM bookmarks;
         DROP TABLE bookmarks",
    )?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Save,
    Unsave,
    Dismiss,
    Implement,
    Restore,
    Undo,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    revision: i64,
    version: i64,
    action: Action,
}

#[derive(Serialize)]
struct Decision {
    version: i64,
    state: String,
    decided_at: Option<String>,
}

fn history(db: &Connection, id: &str, limit: i64) -> Result<Vec<Decision>> {
    let mut stmt = db.prepare_cached(
        "SELECT version, state, decided_at FROM decisions
         WHERE idea_id=?1 ORDER BY version DESC LIMIT ?2",
    )?;
    Ok(stmt
        .query_map(params![id, limit], |row| {
            Ok(Decision {
                version: row.get(0)?,
                state: row.get(1)?,
                decided_at: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

impl Library {
    pub fn decision(&self, id: &str) -> Result<String> {
        Ok(history(&self.db, id, 1)?
            .pop()
            .map_or_else(|| "active".into(), |d| d.state))
    }

    pub fn personal(&self) -> Result<Value> {
        let tx = self.db.unchecked_transaction()?;
        let projects = tx
            .prepare(
                "SELECT p.id, p.name, g.repository_id IS NOT NULL, s.mark
             FROM projects p JOIN project_state s ON s.project_id=p.id
             LEFT JOIN github_links g ON g.project_id=p.id
             WHERE p.scope='personal' ORDER BY p.name COLLATE NOCASE, p.id",
            )?
            .query_map([], |row| {
                Ok(
                    json!({"id":row.get::<_, String>(0)?, "name":row.get::<_, String>(1)?,
                      "github":row.get::<_, bool>(2)?, "mark":row.get::<_, i64>(3)?}),
                )
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut ideas = Vec::new();
        let mut pending = Vec::new();
        for idea in self.read(Scope::Personal, None, true)? {
            pending.push(json!({
                "snapshot":idea.id, "recorded_at":idea.recorded_at, "project_id":idea.project.id,
                "github":idea.github, "recommendation":idea.recommendation
            }));
        }
        for idea in self.ideas(Scope::Personal)? {
            ideas.push(json!({
                "id":idea.id, "revision":idea.revision, "recorded_at":idea.recorded_at,
                "project_id":idea.project.id, "github":idea.github, "recommendation":idea.recommendation,
                "history":history(&tx, &idea.id, -1)?, "notes":evidence::notes(&tx, &idea.id)?
            }));
        }
        let topics = tx
            .prepare("SELECT DISTINCT topic FROM discover_analyses WHERE idea_id IS NOT NULL")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for topic in topics {
            for analysis in self.analyses(&topic, &self.search(&topic)?)? {
                if let Some(id) = &analysis.idea_id
                    && analysis.latest
                {
                    ideas.push(json!({
                        "id":id, "revision":analysis.idea_revision, "recorded_at":analysis.assessed,
                        "analysis":analysis, "history":history(&tx, id, -1)?, "notes":evidence::notes(&tx, id)?
                    }));
                } else if analysis.idea_id.is_none()
                    && let Some(snapshot) = &analysis.snapshot_id
                {
                    pending.push(json!({
                        "snapshot":snapshot, "recorded_at":analysis.assessed, "analysis":analysis
                    }));
                }
            }
        }
        for idea in &mut ideas {
            let id = idea["id"].as_str().context("Missing idea")?;
            let checks = identity::checks(&tx, id)?;
            let (agent, linked) = (identity::agent(&tx, id)?, identity::linked(&tx, id)?);
            if idea["revision"].as_i64().is_some_and(|v| v > 1) {
                idea["updates"] = identity::updates(&tx, id)?;
            }
            idea["checks"] = Value::Array(checks);
            idea["agent"] = json!(agent);
            idea["linked"] = json!(linked);
        }
        tx.commit()?;
        ideas.sort_by(|a, b| b["recorded_at"].as_str().cmp(&a["recorded_at"].as_str()));
        pending.sort_by(|a, b| a["recorded_at"].as_str().cmp(&b["recorded_at"].as_str()));
        Ok(json!({"projects":projects, "ideas":ideas, "pending":pending}))
    }

    pub fn set_saved(&self, scope: Scope, id: &str, revision: i64, saved: bool) -> Result<()> {
        let action = if saved { Action::Save } else { Action::Unsave };
        let expected = (scope == Scope::Personal).then_some(0);
        ensure!(
            self.write_decision(scope, id, revision, expected, action)?,
            "Unknown idea or stale revision"
        );
        Ok(())
    }

    pub fn decide(&self, id: &str, change: Change) -> Result<bool> {
        let known: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM idea_ids WHERE id=?1)",
            [id],
            |r| r.get(0),
        )?;
        ensure!(known, Refusal::NotFound);
        self.write_decision(
            Scope::Personal,
            id,
            change.revision,
            Some(change.version),
            change.action,
        )
    }

    fn write_decision(
        &self,
        scope: Scope,
        id: &str,
        revision: i64,
        expected: Option<i64>,
        action: Action,
    ) -> Result<bool> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let eligible: bool = tx.query_row(
            "SELECT EXISTS (
                SELECT 1 FROM idea_versions v LEFT JOIN projects p ON p.id=v.project_id
                WHERE v.idea_id=?2 AND v.revision=?3 AND v.is_current
                AND (p.scope=?1 OR (?1='personal' AND v.project_id IS NULL))
            )",
            params![scope.name(), id, revision],
            |r| r.get(0),
        )?;
        let recent = history(&tx, id, 2)?;
        let version = recent.first().map_or(0, |d| d.version);
        if !eligible || expected.is_some_and(|v| v != version) {
            return Ok(false);
        }
        let current = recent.first().map_or("active", |d| &d.state);
        let state = match (current, action) {
            ("active" | "saved", Action::Save) => "saved",
            ("active" | "saved", Action::Unsave) => "active",
            ("active" | "saved", Action::Dismiss) => "dismissed",
            ("active" | "saved", Action::Implement) => "implemented",
            ("dismissed" | "implemented", Action::Restore) => "active",
            (_, Action::Undo) if recent.first().is_some_and(|d| d.decided_at.is_some()) => {
                recent.get(1).map_or("active", |d| &d.state)
            }
            _ => return Ok(false),
        };
        if state != current {
            tx.execute(
                "INSERT INTO decisions (idea_id, version, state) VALUES (?1,?2,?3)",
                params![id, version + 1, state],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }
}
