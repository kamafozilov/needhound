use super::*;
use crate::packet::TargetKind;
use serde_json::{Value, json};

pub(super) const SCHEMA: &str = "CREATE TABLE project_reads (
        project_id TEXT PRIMARY KEY REFERENCES projects(id),
        updated TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        status TEXT NOT NULL CHECK (status IN ('incomplete','failed','skipped','complete')),
        used INTEGER,
        skipped INTEGER
    ) STRICT";

#[derive(Clone, Copy)]
pub enum ReadSource<'a> {
    Folder(&'a str, &'a Path),
    GitHub(&'a GitHubRevision),
}

impl ReadSource<'_> {
    pub(super) fn project(self, db: &Connection) -> Result<Option<String>> {
        let result = match self {
            Self::Folder(identity, _) => db.query_row(
                "SELECT project_id FROM local_links WHERE identity=?1",
                [identity],
                |r| r.get(0),
            ),
            Self::GitHub(repo) => db.query_row(
                "SELECT project_id FROM github_links WHERE repository_id=?1",
                [repo.repository_id],
                |r| r.get(0),
            ),
        };
        Ok(result.optional()?)
    }
}

pub(super) fn complete(
    db: &Connection,
    project: &str,
    attempt: Option<i64>,
    used: usize,
    skipped: usize,
) -> Result<()> {
    let changed = db.execute(
        "INSERT INTO project_reads (project_id,status,used,skipped) VALUES (?1,'complete',?2,?3)
         ON CONFLICT(project_id) DO UPDATE SET updated=CURRENT_TIMESTAMP,
           status='complete',used=excluded.used,skipped=excluded.skipped
         WHERE rowid=?4 AND status='incomplete'",
        params![
            project,
            i64::try_from(used)?,
            i64::try_from(skipped)?,
            attempt
        ],
    )?;
    ensure!(changed == 1, Refusal::Stale);
    Ok(())
}

impl Library {
    pub fn begin_event(
        &self,
        kind: &str,
        target: (TargetKind, &str),
        out: Option<&Value>,
        now: i64,
    ) -> Result<i64> {
        let target_kind = match target.0 {
            TargetKind::Project => "project",
            TargetKind::Topic => "topic",
            TargetKind::Idea => anyhow::bail!("Record an idea under its project or topic"),
        };
        Ok(self.db.query_row(
            "INSERT INTO events (kind, target_kind, target, started, out)
             SELECT ?1,?2,?3,?4,?5
             WHERE ?2<>'project' OR EXISTS (SELECT 1 FROM projects WHERE id=?3) RETURNING id",
            params![kind, target_kind, target.1, now, out.map(Value::to_string)],
            |r| r.get(0),
        )?)
    }

    pub fn end_event(&self, id: i64, outcome: &str, text: &str, now: i64) -> Result<()> {
        self.db.execute(
            "UPDATE events SET outcome=?2, text=?3, ended=?4 WHERE id=?1 AND ended IS NULL",
            params![id, outcome, text, now],
        )?;
        Ok(())
    }

    pub fn begin_read(&self, source: ReadSource<'_>) -> Result<Option<i64>> {
        let Some(id) = source.project(&self.db)? else {
            return Ok(None);
        };
        Ok(Some(self.db.query_row(
            "INSERT OR REPLACE INTO project_reads (project_id,status)
             VALUES (?1,'incomplete') RETURNING rowid",
            [id],
            |r| r.get(0),
        )?))
    }

    pub fn end_without_link(&self, attempt: i64, skipped: Option<usize>) -> Result<()> {
        self.db.execute(
            "UPDATE project_reads SET updated=CURRENT_TIMESTAMP,
             status=CASE WHEN ?2 IS NULL THEN 'failed' ELSE 'skipped' END, skipped=?2
             WHERE rowid=?1 AND status='incomplete'",
            params![attempt, skipped.map(i64::try_from).transpose()?],
        )?;
        Ok(())
    }

    pub fn activity(&self) -> Result<Vec<Value>> {
        let tx = self.db.unchecked_transaction()?;
        let mut entries = Vec::new();
        let mut projects = tx.prepare(
            "SELECT p.id,p.name,g.project_id IS NOT NULL,
                    c.updated,c.status,c.used,c.skipped,r.recorded_at,r.reason IS NOT NULL,v.idea_id
             FROM projects p LEFT JOIN github_links g ON g.project_id=p.id
             LEFT JOIN project_reads c ON c.project_id=p.id
             LEFT JOIN local_results r ON r.rowid=(
                 SELECT max(rowid) FROM local_results WHERE project_id=p.id)
             LEFT JOIN idea_versions v ON v.snapshot_id=r.idea_id AND v.is_current
             WHERE p.scope='personal' AND (c.project_id IS NOT NULL OR r.project_id IS NOT NULL)",
        )?;
        let mut rows = projects.query([])?;
        while let Some(r) = rows.next()? {
            let read = r
                .get::<_, Option<String>>(3)?
                .map(|updated| -> Result<_> {
                    Ok(json!({"updated":updated, "status":r.get::<_,String>(4)?,
                    "used":r.get::<_,Option<i64>>(5)?, "skipped":r.get::<_,Option<i64>>(6)?}))
                })
                .transpose()?;
            let analysis = r.get::<_, Option<String>>(7)?.map(|received| -> Result<_> {
                Ok(json!({"received":received, "idea_id":r.get::<_,Option<String>>(9)?,
                    "kind":if r.get::<_,bool>(8)? {"insufficient_evidence"} else {"recommendation"}}))
            }).transpose()?;
            let id: String = r.get(0)?;
            entries.push(
                json!({"project_id":id, "schedule":self.project_schedule(&id)?, "name":r.get::<_,String>(1)?,
                "github":r.get::<_,bool>(2)?, "read":read, "analysis":analysis}),
            );
        }
        let mut topics = tx.prepare(
            "SELECT d.topic,json_extract(d.partial,'$.updated'),a.received,
                    json_extract(a.reply,'$.kind'),v.idea_id,a.reviewed,
                    json_extract(a.assessment,'$.kind'),a.assessed
             FROM discover d LEFT JOIN discover_analyses a ON a.rowid=(
                 SELECT max(rowid) FROM discover_analyses WHERE topic=d.topic)
             LEFT JOIN idea_versions v ON v.snapshot_id=a.idea_id AND v.is_current",
        )?;
        let mut rows = topics.query([])?;
        while let Some(r) = rows.next()? {
            let topic: String = r.get(0)?;
            let search = self.search(&topic)?;
            let analysis = r
                .get::<_, Option<String>>(2)?
                .map(|received| -> Result<_> {
                    let reviewed: discover::Reviewed = serde_json::from_str(&r.get::<_,String>(5)?)?;
                    Ok(json!({
                        "received":received, "kind":r.get::<_,String>(3)?,
                        "idea_id":r.get::<_,Option<String>>(4)?, "current":reviewed.matches(&search),
                        "assessment":r.get::<_,Option<String>>(6)?, "assessed":r.get::<_,Option<String>>(7)?
                    }))
                })
                .transpose()?;
            entries.push(
                json!({"name":topic, "schedule":self.schedule(&topic)?, "updated":r.get::<_,Option<String>>(1)?,
                "partial":search.partial.map(coverage), "complete":search.complete.map(coverage),
                "unchanged":search.unchanged, "analysis":analysis}),
            );
        }
        Ok(entries)
    }
}

fn coverage(collection: discover::Collection) -> Value {
    let source = |p: discover::Page| {
        let error = p.error.as_deref().map(|e| match e {
            "Unavailable" | "Rate limited or denied" | "Incomplete or invalid response" => e,
            _ => "Failed",
        });
        json!({"checked":p.checked, "error":error, "count":p.reports.len()})
    };
    json!({"github":collection.github.map(source), "ask":collection.ask.map(source)})
}
