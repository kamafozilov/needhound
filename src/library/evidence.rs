use std::collections::{BTreeSet, HashSet};

use super::*;
use crate::packet::{Item, ItemState};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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

impl Item {
    /// The same text under the same heading of the same file, wherever it moved. Never made from a text
    /// that looks like a secret.
    pub fn fingerprint(&self) -> Option<[u8; 32]> {
        matches!(self.state, ItemState::New | ItemState::Shared).then(|| {
            let mut hash = Sha256::new();
            for part in [
                "item-v1",
                &self.file,
                self.heading.as_deref().unwrap_or_default(),
                &self.text,
            ] {
                hash.update((part.len() as u64).to_be_bytes());
                hash.update(part);
            }
            hash.finalize().into()
        })
    }
}

/// When a project first had these items, and their fingerprints.
type Known = (i64, BTreeSet<String>);

fn names(items: &[Item]) -> BTreeSet<String> {
    let prints = items.iter().filter_map(Item::fingerprint);
    prints
        .map(|print| print.iter().map(|b| format!("{b:02x}")).collect())
        .collect()
}

pub(super) fn remember_shared(
    db: &Connection,
    project: &str,
    items: &[Item],
    now: i64,
) -> Result<()> {
    for print in items.iter().filter_map(Item::fingerprint) {
        db.execute(
            "INSERT INTO shared_items VALUES (?1,?2,?3)
             ON CONFLICT DO UPDATE SET shared=excluded.shared",
            params![project, print, now],
        )?;
    }
    Ok(())
}

impl Library {
    /// Call this when an agent has read the items. It keeps fingerprints, never the text.
    pub fn remember_shared(&self, project: &str, items: &[Item], now: i64) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        remember_shared(&tx, project, items, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Marks the items that an agent read before and that did not change since.
    pub fn mark_shared(&self, project: &str, items: &mut [Item]) -> Result<()> {
        let known = self
            .db
            .prepare_cached("SELECT fingerprint FROM shared_items WHERE project_id=?1")?
            .query_map([project], |r| r.get(0))?
            .collect::<rusqlite::Result<HashSet<[u8; 32]>>>()?;
        for item in items {
            if item
                .fingerprint()
                .is_some_and(|print| known.contains(&print))
            {
                item.state = ItemState::Shared;
            }
        }
        Ok(())
    }

    fn known_items(&self, project: &str) -> Result<Known> {
        let known: Option<String> = self.db.query_row(
            "SELECT items FROM project_state WHERE project_id=?1",
            [project],
            |r| r.get(0),
        )?;
        Ok(known
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default())
    }

    /// Keeps the fingerprints of an approved read, so that a later read can count what is new.
    /// Returns the newest result that came after these exact items were first read.
    pub fn remember_items(&self, project: &str, items: &[Item]) -> Result<Option<String>> {
        let (mut since, known) = self.known_items(project)?;
        let items = names(items);
        if known != items || since == 0 {
            since = self.db.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
            self.db.execute(
                "UPDATE project_state SET items=?2 WHERE project_id=?1",
                params![project, serde_json::to_string(&(since, items))?],
            )?;
        }
        // A run that started before the change may have returned a result for the older text.
        Ok(self
            .db
            .query_row(
                "SELECT reference FROM local_results
                 WHERE project_id=?1 AND unixepoch(recorded_at)>=?2 AND NOT EXISTS (
                     SELECT 1 FROM agent_runs WHERE project_id=?1 AND started<?2
                         AND ended>=unixepoch(recorded_at))
                 ORDER BY rowid DESC LIMIT 1",
                params![project, since],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// How many items are new or different since the last approved read. Everything is new before the first.
    pub fn changed_items(&self, project: &str, items: &[Item]) -> Result<usize> {
        let (_, known) = self.known_items(project)?;
        Ok(names(items).difference(&known).count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::{Agent, Submission};

    fn item(id: &str, text: &str, state: ItemState) -> Item {
        Item {
            id: id.into(),
            file: "README.md".into(),
            heading: Some("CI".into()),
            text: text.into(),
            state,
        }
    }

    #[test]
    fn shared_items_are_known_again_by_their_text_and_only_as_a_fingerprint() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Library::open(dir.path())?;
        let project = db.link_folder("a", Path::new("/a/tide"), &["README.md"])?;
        let other = db.link_folder("b", Path::new("/b/tide"), &["README.md"])?;
        let first = [
            item("README.md#1", "Run 8421 missed the cache.", ItemState::New),
            item("README.md#2", "Run 8422 did not.", ItemState::New),
            item("README.md#3", "", ItemState::Secret),
        ];
        assert_eq!(db.changed_items(&project, &first)?, 2);
        db.remember_items(&project, &first)?;
        db.remember_shared(&project, &first[..1], 100)?;
        db.remember_shared(&project, &first[..1], 200)?;
        let mut next = [
            item("README.md#1", "A new first line.", ItemState::New),
            item("README.md#2", "Run 8421 missed the cache.", ItemState::New),
            item("README.md#3", "Run 8422 did not!", ItemState::New),
            item("README.md#4", "", ItemState::Secret),
        ];
        assert_eq!(db.changed_items(&project, &next)?, 2);
        db.mark_shared(&other, &mut next)?;
        assert!(next.iter().all(|one| one.state != ItemState::Shared));
        db.mark_shared(&project, &mut next)?;
        let states = next.each_ref().map(|one| one.state);
        use ItemState::*;
        assert_eq!(states, [New, Shared, New, Secret]);
        // A result counts only for the items that were read before it, and until they change.
        let review = |items: &[Item]| ProjectInput {
            id: project.clone(),
            started: std::time::SystemTime::now(),
            github: None,
            items: items.to_vec(),
        };
        db.record_run(
            &Review {
                source: Source::Project(review(&first[..1])),
                question: None,
            },
            Agent::Claude,
            1,
            Submission::InsufficientEvidence {
                reason: "No problem is named.".into(),
            },
            || Ok(()),
        )?;
        let result = db.remember_items(&project, &first)?;
        assert!(result.is_some());
        let moved = [first[1].clone(), first[0].clone()];
        assert_eq!(db.remember_items(&project, &moved)?, result);
        db.db.execute(
            "UPDATE local_results SET recorded_at=datetime('now','-1 minute')",
            [],
        )?;
        assert_eq!(db.remember_items(&project, &next)?, None);
        assert_eq!(db.remember_items(&project, &first)?, None);
        // An agent that started before the change returns its result after it. The next result counts again.
        db.db.execute_batch(
            "UPDATE local_results SET recorded_at=datetime('now');
             INSERT INTO agent_runs (id,kind,target,project_id,agent,allow_result,state,started,expires,ended,bytes,items)
             SELECT 'old','project',project_id,project_id,'claude',1,'done',unixepoch()-60,unixepoch(),unixepoch()+1,1,'[]'
             FROM local_results",
        )?;
        assert_eq!(db.remember_items(&project, &first)?, None);
        db.db.execute(
            "UPDATE local_results SET recorded_at=datetime('now','+5 seconds')",
            [],
        )?;
        assert_eq!(db.remember_items(&project, &first)?, result);
        drop(db);
        let file = fs::read(dir.path().join("needhound.sqlite3"))?;
        assert!(!file.windows(8).any(|part| part == b"Run 8421"));
        Ok(())
    }
}
