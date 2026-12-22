use super::*;
use serde_json::{Value, json};

pub(super) const SCHEMA: &str = "CREATE TABLE agent_notes (
        idea_id TEXT NOT NULL REFERENCES idea_ids(id),
        revision INTEGER NOT NULL CHECK (revision > 0),
        bridge_pid INTEGER NOT NULL CHECK (bridge_pid > 0),
        received TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        source TEXT NOT NULL,
        observation TEXT NOT NULL,
        UNIQUE (idea_id, revision, source, observation)
    ) STRICT";

pub(super) fn notes(db: &Connection, id: &str) -> Result<Vec<Value>> {
    Ok(db
        .prepare_cached(
            "SELECT revision, bridge_pid, received, source, observation
         FROM agent_notes WHERE idea_id=?1 ORDER BY rowid DESC",
        )?
        .query_map([id], |row| {
            Ok(json!({
                "revision":row.get::<_, i64>(0)?, "bridge_pid":row.get::<_, i32>(1)?,
                "received":row.get::<_, String>(2)?, "source":row.get::<_, String>(3)?,
                "observation":row.get::<_, String>(4)?
            }))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdeaTarget {
    pub idea_id: String,
    pub revision: i64,
    pub project_id: Option<String>,
    pub decision_version: i64,
}

#[derive(Serialize)]
pub struct EvidenceNote {
    pub source: String,
    pub observation: String,
}

pub struct IdeaReview {
    target: IdeaTarget,
    packet: Value,
    gap_version: i64,
}

impl IdeaTarget {
    pub(super) fn resolve(&self, db: &Connection) -> Result<Value> {
        let (original, recorded_at): (String, Option<String>) = match &self.project_id {
            Some(project) => db.query_row(
                "SELECT i.snapshot, r.recorded_at FROM ideas i
                 JOIN projects p ON i.project_id=p.id
                 JOIN result_ideas n ON n.idea_id=i.id
                 JOIN local_results r ON r.reference=n.reference AND r.project_id=p.id
                 JOIN idea_versions v ON v.snapshot_id=i.id
                 WHERE p.scope='personal' AND p.id=?1 AND v.idea_id=?2 AND v.revision=?3 AND v.is_current",
                params![project, self.idea_id, self.revision],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?,
            None => db.query_row(
                "SELECT reply, assessed FROM discover_analyses a JOIN idea_versions v ON v.snapshot_id=a.idea_id
                 WHERE v.idea_id=?1 AND v.revision=?2 AND v.is_current AND json_extract(assessment, '$.kind')='supported'",
                params![self.idea_id, self.revision],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?,
        };
        let (version, state) = db.query_row(
            "SELECT version, state FROM decisions WHERE idea_id=?1 ORDER BY version DESC LIMIT 1",
            [&self.idea_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        ).optional()?.unwrap_or((0, "active".into()));
        ensure!(version == self.decision_version, Refusal::Stale);
        let mut packet = json!({
            "idea_id":self.idea_id, "revision":self.revision, "decision":state,
            "decision_version":version, "recorded_at":recorded_at
        });
        if let Some(project) = &self.project_id {
            let recommendation: Recommendation = serde_json::from_str(&original)?;
            packet["project_id"] = json!(project);
            packet["recommendation"] = json!(recommendation);
        } else {
            packet["discover"] = json!(serde_json::from_str::<discover::Reply>(&original)?);
        }
        Ok(packet)
    }
}

impl IdeaReview {
    pub fn idea_id(&self) -> &str {
        &self.target.idea_id
    }

    pub fn packet(&self) -> &Value {
        &self.packet
    }

    fn check(&self, db: &Connection) -> Result<()> {
        ensure!(
            self.target.resolve(db)? == self.packet
                && self.gap_version == identity::gap_version(db, &self.target.idea_id)?,
            Refusal::Stale
        );
        Ok(())
    }

    pub fn active(&self, library: &Library) -> bool {
        self.check(&library.db).is_ok()
    }
}

impl Library {
    pub fn review_idea(&self, target: IdeaTarget) -> Result<IdeaReview> {
        let tx = self.db.unchecked_transaction()?;
        let packet = target.resolve(&tx)?;
        let gap_version = identity::gap_version(&tx, &target.idea_id)?;
        tx.commit()?;
        Ok(IdeaReview {
            target,
            packet,
            gap_version,
        })
    }

    pub fn receive_note<G>(
        &mut self,
        review: &IdeaReview,
        pid: i32,
        note: &EvidenceNote,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<bool> {
        check_field("source", &note.source, 160)?;
        check_field("observation", &note.observation, 1024)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Exclusive)?;
        review.check(&tx)?;
        let inserted = tx.execute(
            "INSERT INTO agent_notes (idea_id, revision, bridge_pid, source, observation)
             VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(idea_id, revision, source, observation) DO NOTHING",
            params![
                review.target.idea_id,
                review.target.revision,
                pid,
                note.source.trim(),
                note.observation.trim()
            ],
        )?;
        let _grant = authorize()?;
        tx.commit()?;
        Ok(inserted == 1)
    }
}
