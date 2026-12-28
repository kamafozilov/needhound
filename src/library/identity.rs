use super::*;
use rusqlite::Transaction;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

pub(super) const SCHEMA: [&str; 3] = [
    "CREATE TABLE gap_checks (
        idea_id TEXT NOT NULL REFERENCES idea_ids(id),
        version INTEGER NOT NULL CHECK (version > 0),
        revision INTEGER NOT NULL CHECK (revision > 0),
        checked TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        source TEXT,
        PRIMARY KEY (idea_id, version)
    ) STRICT",
    "CREATE TABLE project_observations (
        snapshot_id TEXT PRIMARY KEY REFERENCES ideas(id),
        started INTEGER NOT NULL
    ) STRICT",
    "CREATE TABLE idea_links (
        snapshot_id TEXT PRIMARY KEY REFERENCES idea_ids(id),
        idea_id TEXT REFERENCES idea_ids(id),
        revision INTEGER CHECK (revision IS NULL OR (revision > 1 AND idea_id IS NOT NULL)),
        UNIQUE (idea_id, revision),
        CHECK (snapshot_id != idea_id)
    ) STRICT",
];

pub(super) const VERSIONS_V9: &str = "CREATE VIEW idea_versions AS
        SELECT s.id AS snapshot_id,
            CASE WHEN l.snapshot_id IS NULL THEN s.id ELSE l.idea_id END AS idea_id,
            CASE WHEN l.snapshot_id IS NULL THEN coalesce(i.revision, 1) ELSE l.revision END AS revision,
            (l.snapshot_id IS NULL OR l.revision IS NOT NULL) AND NOT EXISTS (
                SELECT 1 FROM idea_links newer WHERE newer.idea_id=coalesce(l.idea_id,s.id)
                AND newer.revision > coalesce(l.revision,0)
            ) AS is_current,
            i.project_id, coalesce(i.rowid, a.rowid) AS sequence,
            coalesce(r.recorded_at, a.assessed) AS recorded_at
        FROM idea_ids s
        LEFT JOIN idea_links l ON l.snapshot_id=s.id
        LEFT JOIN ideas i ON i.id=s.id
        LEFT JOIN local_results r ON r.idea_id=i.id AND r.project_id=i.project_id
        LEFT JOIN discover_analyses a ON a.idea_id=s.id";

pub(super) const VERSIONS: &str = "CREATE VIEW idea_versions AS
        SELECT s.id AS snapshot_id,
            CASE WHEN l.snapshot_id IS NULL THEN s.id ELSE l.idea_id END AS idea_id,
            CASE WHEN l.snapshot_id IS NULL THEN coalesce(i.revision, 1) ELSE l.revision END AS revision,
            (l.snapshot_id IS NULL OR l.revision IS NOT NULL) AND NOT EXISTS (
                SELECT 1 FROM idea_links newer WHERE newer.idea_id=coalesce(l.idea_id,s.id)
                AND newer.revision > coalesce(l.revision,0)
            ) AS is_current,
            i.project_id, coalesce(i.rowid, a.rowid) AS sequence,
            coalesce(r.recorded_at, a.assessed) AS recorded_at
        FROM idea_ids s
        LEFT JOIN idea_links l ON l.snapshot_id=s.id
        LEFT JOIN ideas i ON i.id=s.id
        LEFT JOIN result_ideas n ON n.idea_id=i.id
        LEFT JOIN local_results r ON r.reference=n.reference AND r.project_id=i.project_id
        LEFT JOIN discover_analyses a ON a.idea_id=s.id";

pub(super) fn queue(tx: &Transaction, snapshots: &[&str], project: Option<&str>) -> Result<()> {
    let known: bool = tx.query_row(
        "SELECT EXISTS (
            SELECT 1 FROM idea_versions WHERE project_id IS ?1
            AND snapshot_id NOT IN (SELECT value FROM json_each(?2))
            AND recorded_at IS NOT NULL AND is_current
         )",
        params![project, serde_json::to_string(snapshots)?],
        |r| r.get(0),
    )?;
    if known {
        for snapshot in snapshots {
            tx.execute(
                "INSERT INTO idea_links (snapshot_id) VALUES (?1)",
                [snapshot],
            )?;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    Separate,
    Compare {
        target: IdeaTarget,
        gap_version: i64,
    },
    Same {
        target: IdeaTarget,
        gap_version: i64,
        advance: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GapCheck {
    target: IdeaTarget,
    version: i64,
    source: Option<String>,
}

pub(super) fn gap_version(db: &Connection, id: &str) -> Result<i64> {
    Ok(db.query_row(
        "SELECT coalesce(max(version),0) FROM gap_checks WHERE idea_id=?1",
        [id],
        |r| r.get(0),
    )?)
}

pub(super) fn checks(db: &Connection, id: &str) -> Result<Vec<Value>> {
    let mut stmt = db.prepare_cached(
        "SELECT version, revision, checked, source FROM gap_checks
         WHERE idea_id=?1 ORDER BY version DESC",
    )?;
    Ok(stmt
        .query_map([id], |r| {
            Ok(json!({
                "version": r.get::<_, i64>(0)?, "revision": r.get::<_, i64>(1)?,
                "checked": r.get::<_, String>(2)?, "source": r.get::<_, Option<String>>(3)?
            }))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

pub(super) fn linked(db: &Connection, id: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare_cached("SELECT snapshot_id FROM idea_links WHERE idea_id=?1 ORDER BY rowid")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

pub(super) fn agent(db: &Connection, id: &str) -> Result<Option<String>> {
    Ok(db
        .prepare_cached(
            "SELECT g.agent FROM idea_versions v
             LEFT JOIN result_ideas n ON n.idea_id=v.snapshot_id
             LEFT JOIN discover_analyses a ON a.idea_id=v.snapshot_id
             JOIN result_agents g ON g.reference=coalesce(n.reference, a.reference)
             WHERE v.idea_id=?1 AND v.is_current",
        )?
        .query_row([id], |r| r.get(0))
        .optional()?)
}

struct Snapshot {
    id: String,
    revision: i64,
    sequence: i64,
    date: String,
    texts: [(&'static str, String); 3],
    facts: BTreeMap<String, Fact>,
    checked: Vec<Option<i64>>,
}

struct Fact {
    text: String,
    digest: Option<String>,
}

impl Fact {
    fn matches(&self, other: &Self) -> bool {
        self.text.eq_ignore_ascii_case(&other.text)
            || (self.digest.is_some() && self.digest == other.digest)
    }
}

fn editions(db: &Connection, id: &str, pending: Option<&str>) -> Result<Vec<Snapshot>> {
    let mut stmt = db.prepare_cached(
        "SELECT v.snapshot_id, v.revision, v.sequence, v.recorded_at, i.snapshot, a.reviewed, a.reply,
                coalesce(o.started, unixepoch(v.recorded_at)*1000000),
                cast(unixepoch(json_extract(a.reviewed, '$.ask_checked'), 'subsec')*1000 AS INTEGER),
                cast(unixepoch(json_extract(a.reviewed, '$.github_checked'), 'subsec')*1000 AS INTEGER)
         FROM idea_versions v
         LEFT JOIN ideas i ON i.id=v.snapshot_id
         LEFT JOIN project_observations o ON o.snapshot_id=i.id
         LEFT JOIN discover_analyses a ON a.idea_id=v.snapshot_id
         WHERE (v.idea_id=?1 AND v.revision IS NOT NULL)
         OR (v.snapshot_id=?2 AND v.idea_id IS NULL AND v.project_id IS
             (SELECT project_id FROM idea_versions WHERE snapshot_id=?1))
         ORDER BY v.revision IS NULL, v.revision",
    )?;
    let mut rows = stmt.query(params![id, pending])?;
    let mut snapshots = Vec::new();
    while let Some(row) = rows.next()? {
        let (title, proposal, gap, facts, checked) =
            if let Some(data) = row.get::<_, Option<String>>(4)? {
                let Recommendation {
                    summary, reports, ..
                } = serde_json::from_str(&data)?;
                let facts = reports
                    .into_iter()
                    .map(|r| {
                        (
                            r.id,
                            Fact {
                                text: r.text,
                                digest: None,
                            },
                        )
                    })
                    .collect();
                (
                    summary.title,
                    summary.proposal,
                    summary.gap,
                    facts,
                    vec![row.get(7)?],
                )
            } else {
                let candidate = discover::Candidate::read(&row.get::<_, String>(6)?)?;
                let facts = serde_json::from_str::<discover::Reviewed>(&row.get::<_, String>(5)?)?
                    .cited(&candidate)
                    .into_iter()
                    .map(|r| {
                        let text = if r.excerpt.is_empty() {
                            r.title
                        } else {
                            r.excerpt
                        };
                        (
                            r.id,
                            Fact {
                                text,
                                digest: Some(r.digest),
                            },
                        )
                    })
                    .collect();
                (
                    candidate.title,
                    candidate.proposal,
                    candidate.gap,
                    facts,
                    vec![row.get(8)?, row.get(9)?],
                )
            };
        snapshots.push(Snapshot {
            id: row.get(0)?,
            revision: row.get::<_, Option<i64>>(1)?.unwrap_or_default(),
            sequence: row.get(2)?,
            date: row.get(3)?,
            texts: [("Title", title), ("Proposal", proposal), ("Gap", gap)],
            facts,
            checked,
        });
    }
    Ok(snapshots)
}

#[derive(Serialize)]
struct Difference {
    revision: i64,
    date: String,
    changes: Vec<Value>,
    can_advance: bool,
}

fn difference(previous: &[Snapshot], next: &Snapshot) -> Difference {
    let last = previous.last().unwrap();
    let mut changes = Vec::new();
    let mut novel = false;
    for (id, fact) in &next.facts {
        let before = last.facts.get(id);
        if before.is_some_and(|old| old.matches(fact)) {
            continue;
        }
        let repeated = previous
            .iter()
            .any(|s| s.facts.values().any(|v| v.matches(fact)));
        novel |= !repeated;
        changes.push(json!({"id":id, "before":before.map(|v| &v.text), "after":fact.text, "repeated":repeated}));
    }
    for (id, fact) in &last.facts {
        if !next.facts.contains_key(id) {
            changes.push(json!({"id":id, "before":fact.text}));
        }
    }
    for ((name, before), (_, after)) in last.texts.iter().zip(&next.texts) {
        if before != after {
            changes.push(json!({"id":name, "before":before, "after":after, "repeated":false}));
        }
    }
    let fresh = next
        .checked
        .iter()
        .zip(&last.checked)
        .all(|(new, old)| matches!((new,old), (Some(n), Some(o)) if n >= o));
    Difference {
        revision: next.revision,
        date: next.date.clone(),
        changes,
        can_advance: novel && fresh && next.sequence > last.sequence && next.date >= last.date,
    }
}

pub(super) fn updates(db: &Connection, id: &str) -> Result<Value> {
    let versions = editions(db, id, None)?;
    Ok(json!(
        (1..versions.len())
            .rev()
            .map(|i| difference(&versions[..i], &versions[i]))
            .collect::<Vec<_>>()
    ))
}

impl Library {
    pub fn check_gap(&self, check: GapCheck) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        check.target.resolve(&tx)?;
        let id = &check.target.idea_id;
        let version = gap_version(&tx, id)?;
        ensure!(check.version == version, Refusal::Stale);
        let source = check.source.as_deref().map(str::trim);
        if let Some(label) = source {
            check_field("source", label, 160)?;
        }
        let closed: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM gap_checks WHERE idea_id=?1 AND version=?2 AND source IS NOT NULL)",
            params![id, version],
            |r| r.get(0),
        )?;
        ensure!(closed != source.is_some(), Refusal::Stale);
        tx.execute(
            "INSERT INTO gap_checks(idea_id,version,revision,source) VALUES (?1,?2,?3,?4)",
            params![id, version + 1, check.target.revision, source],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn place(&self, snapshot: &str, choice: Placement) -> Result<Value> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let (target, observed_gap) = match &choice {
            Placement::Separate => {
                let changed = tx.execute(
                    "DELETE FROM idea_links WHERE snapshot_id=?1 AND idea_id IS NULL",
                    [snapshot],
                )?;
                ensure!(changed == 1, Refusal::AlreadyReviewed);
                tx.commit()?;
                return Ok(json!({"id":snapshot}));
            }
            Placement::Compare {
                target,
                gap_version,
            }
            | Placement::Same {
                target,
                gap_version,
                ..
            } => (target, gap_version),
        };
        target.resolve(&tx)?;
        ensure!(
            gap_version(&tx, &target.idea_id)? == *observed_gap,
            Refusal::Stale
        );
        let waiting: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM idea_links WHERE snapshot_id=?1 AND idea_id IS NULL)",
            [snapshot],
            |r| r.get(0),
        )?;
        ensure!(waiting, Refusal::AlreadyReviewed);
        let mut versions = editions(&tx, &target.idea_id, Some(snapshot))?;
        let next = versions.pop().context(Refusal::Stale)?;
        ensure!(
            next.id == snapshot && next.revision == 0 && !versions.is_empty(),
            Refusal::invalid("target", "Choose an idea from the same project.")
        );
        let delta = difference(&versions, &next);
        let Placement::Same { advance, .. } = choice else {
            return Ok(json!(delta));
        };
        ensure!(!advance || delta.can_advance, Refusal::NothingNew);
        let revision = advance.then_some(target.revision + 1);
        let changed = tx.execute(
            "UPDATE idea_links SET idea_id=?2, revision=?3
             WHERE snapshot_id=?1 AND idea_id IS NULL",
            params![snapshot, target.idea_id, revision],
        )?;
        ensure!(changed == 1, Refusal::AlreadyReviewed);
        tx.commit()?;
        Ok(json!({"id":target.idea_id}))
    }
}
