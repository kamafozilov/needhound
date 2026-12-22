use super::settings::OPEN_IDEAS;
use super::*;
use rusqlite::Transaction;
use serde_json::{Value, json};
use std::path::PathBuf;

/// Where a linked project is. A folder is known by its identity, not by its path.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Folder { root: PathBuf, identity: String },
    GitHub { repository: String },
}

impl Library {
    pub fn projects(&self) -> Result<Vec<Value>> {
        let mut query = self.db.prepare(&format!(
            "SELECT p.id, p.name, s.mark, s.state, s.branch, s.rules,
                    l.root, coalesce(l.files, g.files), g.repository_id, g.revision,
                    (SELECT max(unixepoch(recorded_at)) FROM local_results r WHERE r.project_id=p.id),
                    CASE WHEN c.status='complete' THEN unixepoch(c.updated) ELSE
                        (SELECT max(ended) FROM events e WHERE e.kind='read' AND e.outcome='done'
                         AND e.target_kind='project' AND e.target=p.id) END,
                    (SELECT count(*) FROM ({OPEN_IDEAS}) o WHERE o.project_id=p.id), s.changed,
                    CASE WHEN c.status='incomplete' THEN 'NeedHound stopped before it ended.' ELSE
                        (SELECT CASE WHEN e.outcome='failed' THEN e.text END FROM events e
                         WHERE e.kind='read' AND e.target_kind='project' AND e.target=p.id
                         ORDER BY e.id DESC LIMIT 1) END
             FROM projects p JOIN project_state s ON s.project_id=p.id
             LEFT JOIN local_links l ON l.project_id=p.id
             LEFT JOIN github_links g ON g.project_id=p.id
             LEFT JOIN project_reads c ON c.project_id=p.id
             WHERE p.scope='personal' ORDER BY p.name COLLATE NOCASE, p.id"
        ))?;
        let mut rows = query.query([])?;
        let mut projects = Vec::new();
        while let Some(row) = rows.next()? {
            let list = |i: usize| -> Result<Vec<String>> {
                Ok(row
                    .get::<_, Option<String>>(i)?
                    .map(|s| serde_json::from_str(&s))
                    .transpose()?
                    .unwrap_or_default())
            };
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let github: Option<i64> = row.get(8)?;
            projects.push(json!({
                "id":id, "name":name, "mark":row.get::<_, i64>(2)?, "state":row.get::<_, String>(3)?,
                "source":if github.is_some() { "github" } else { "folder" },
                "root":row.get::<_, Option<String>>(6)?,
                "repository":github.map(|_| &name),
                "repository_id":github.map(|id| id.to_string()),
                "branch":row.get::<_, Option<String>>(4)?, "commit":row.get::<_, Option<String>>(9)?,
                "files":list(7)?, "rules":list(5)?,
                "last_result":row.get::<_, Option<i64>>(10)?, "last_read":row.get::<_, Option<i64>>(11)?,
                "ideas":row.get::<_, i64>(12)?, "changed":row.get::<_, Option<i64>>(13)?,
                "last_error":row.get::<_, Option<String>>(14)?, "schedule":self.project_schedule(&id)?
            }));
        }
        Ok(projects)
    }

    pub fn project_results(&self, id: &str, reference: Option<&str>) -> Result<Option<Vec<Value>>> {
        let known: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM projects WHERE id=?1 AND scope='personal')",
            [id],
            |r| r.get(0),
        )?;
        if !known {
            return Ok(None);
        }
        let mut query = self.db.prepare(
            "SELECT r.reference, r.recorded_at, r.reason, r.github, a.agent,
                    (SELECT json_group_array(DISTINCT v.idea_id) FILTER (WHERE v.idea_id IS NOT NULL)
                     FROM result_ideas n JOIN idea_versions v ON v.snapshot_id=n.idea_id
                     WHERE n.reference=r.reference),
                    (SELECT json_group_array(n.idea_id) FROM result_ideas n
                     JOIN idea_versions v ON v.snapshot_id=n.idea_id
                     WHERE n.reference=r.reference AND v.idea_id IS NULL)
             FROM local_results r LEFT JOIN result_agents a ON a.reference=r.reference
             WHERE r.project_id=?1 AND (?2 IS NULL OR r.reference=?2) ORDER BY r.rowid DESC",
        )?;
        let mut rows = query.query(params![id, reference])?;
        let mut results = Vec::new();
        while let Some(row) = rows.next()? {
            let list = |i: usize| -> Result<Vec<String>> {
                Ok(serde_json::from_str(&row.get::<_, String>(i)?)?)
            };
            let github = row
                .get::<_, Option<String>>(3)?
                .map(|s| serde_json::from_str::<GitHubRevision>(&s))
                .transpose()?;
            results.push(json!({
                "reference":row.get::<_, String>(0)?, "project_id":id,
                "recorded":row.get::<_, String>(1)?, "reason":row.get::<_, Option<String>>(2)?,
                "commit":github.as_ref().map(|g| &g.commit), "github":github,
                "agent":row.get::<_, Option<String>>(4)?, "ideas":list(5)?, "pending":list(6)?
            }));
        }
        Ok(Some(results))
    }

    pub fn approved_files(&self, project: &str) -> Result<(String, Vec<String>)> {
        let (name, files): (String, Option<String>) = self.db.query_row(
            "SELECT p.name, coalesce(l.files, g.files) FROM projects p
             LEFT JOIN local_links l ON l.project_id=p.id
             LEFT JOIN github_links g ON g.project_id=p.id WHERE p.id=?1",
            [project],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let files = files.map(|s| serde_json::from_str(&s)).transpose()?;
        Ok((name, files.unwrap_or_default()))
    }

    pub fn project_place(&self, project: &str) -> Result<Option<Place>> {
        Ok(self
            .db
            .query_row(
                "SELECT p.name, l.root, l.identity FROM projects p
                 LEFT JOIN local_links l ON l.project_id=p.id
                 LEFT JOIN github_links g ON g.project_id=p.id
                 WHERE p.id=?1 AND p.scope='personal'
                 AND (l.project_id IS NOT NULL OR g.project_id IS NOT NULL)",
                [project],
                |r| {
                    Ok(match (r.get::<_, Option<String>>(1)?, r.get(2)?) {
                        (Some(root), Some(identity)) => Place::Folder {
                            root: root.into(),
                            identity,
                        },
                        _ => Place::GitHub {
                            repository: r.get(0)?,
                        },
                    })
                },
            )
            .optional()?)
    }

    pub fn linked_repository(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT p.id FROM projects p JOIN github_links g ON g.project_id=p.id
                 WHERE p.name=?1 COLLATE NOCASE",
                [name],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Remembers whether the place of a project was there when NeedHound last looked.
    pub fn mark_found(&self, project: &str, found: bool) -> Result<()> {
        let (from, to) = if found {
            ("not_found", "linked")
        } else {
            ("linked", "not_found")
        };
        self.db.execute(
            "UPDATE project_state SET state=?3 WHERE project_id=?1 AND state=?2",
            [project, from, to],
        )?;
        Ok(())
    }

    /// Keeps every record, ends the schedule and drops a scheduled result that waits for review.
    /// Reviews that were opened before this no longer fit, so only a new one connects it again.
    pub fn disconnect(&self, project: &str) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE project_state SET state='disconnected', changed=unixepoch()
             WHERE project_id=?1 AND state<>'disconnected'",
            [project],
        )?;
        if changed == 1 {
            unschedule(&tx, project)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The other project that already has this folder.
    pub fn folder_owner(&self, project: &str, new: &Place) -> Result<Option<String>> {
        let Place::Folder { root, identity } = new else {
            return Ok(None);
        };
        Ok(self
            .db
            .query_row(
                "SELECT p.name FROM local_links l JOIN projects p ON p.id=l.project_id
                 WHERE l.project_id<>?1 AND (l.identity=?2 OR (l.root=?3 AND NOT EXISTS (
                     SELECT 1 FROM local_links WHERE project_id=?1 AND identity=?2)))",
                params![project, identity, root.to_str()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Gives a project its new folder. Its records stay, and it has no schedule until the next read.
    pub fn move_project(&self, project: &str, old: &Place, new: &Place) -> Result<()> {
        let Place::Folder { root, identity } = new else {
            return Err(Refusal::Stale.into());
        };
        let name = root
            .file_name()
            .and_then(|name| name.to_str())
            .context("Invalid project name")?;
        // It reads before it writes, and SQLite refuses that step at once while a schedule writes.
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        ensure!(
            self.project_place(project)?.as_ref() == Some(old)
                && self.folder_owner(project, new)?.is_none(),
            Refusal::Stale
        );
        let displaced = tx
            .prepare("SELECT project_id FROM local_links WHERE root=?1 AND project_id<>?2")?
            .query_map(params![root.to_str(), project], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for prior in displaced {
            unschedule(&tx, &prior)?;
        }
        tx.execute(
            "UPDATE local_links SET root=?2, identity=?3 WHERE project_id=?1",
            params![project, root.to_str(), identity],
        )?;
        tx.execute("UPDATE projects SET name=?2 WHERE id=?1", [project, name])?;
        tx.execute(
            "UPDATE project_state SET changed=unixepoch(),
             state=CASE state WHEN 'not_found' THEN 'linked' ELSE state END WHERE project_id=?1",
            [project],
        )?;
        unschedule(&tx, project)?;
        tx.commit()?;
        Ok(())
    }
}

fn unschedule(db: &Connection, project: &str) -> Result<()> {
    db.execute(
        "UPDATE schedules SET hours=NULL, due=NULL, scope=NULL, pending=NULL, status=NULL,
         updated=NULL, version=version+1 WHERE kind='project' AND target=?1",
        [project],
    )?;
    db.execute(
        "INSERT INTO project_reviews (project_id, revision, binding) VALUES (?1,1,'')
         ON CONFLICT(project_id) DO UPDATE SET revision=revision+1, binding=''",
        [project],
    )?;
    Ok(())
}

pub(super) fn linked(
    db: &Connection,
    id: &str,
    scope: Option<&schedule::ProjectScope>,
) -> Result<()> {
    let (branch, rules) = match scope.map(|s| &s.source) {
        Some(schedule::ProjectSource::Folder { rules, .. }) => {
            let names = rules.iter().map(|r| &r.name).collect::<Vec<_>>();
            (None, Some(serde_json::to_string(&names)?))
        }
        Some(schedule::ProjectSource::GitHub { branch, .. }) => (Some(branch), None),
        None => (None, None),
    };
    db.execute(
        "UPDATE project_state SET branch=coalesce(?2,branch), rules=coalesce(?3,rules),
         changed=CASE WHEN state='linked' THEN changed ELSE unixepoch() END, state='linked'
         WHERE project_id=?1",
        params![id, branch, rules],
    )?;
    Ok(())
}
