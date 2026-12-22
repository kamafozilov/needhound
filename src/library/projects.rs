use super::settings::OPEN_IDEAS;
use super::*;
use serde_json::{Value, json};

impl Library {
    pub fn projects(&self) -> Result<Vec<Value>> {
        let mut query = self.db.prepare(&format!(
            "SELECT p.id, p.name, s.mark, s.state, s.branch, s.rules,
                    l.root, coalesce(l.files, g.files), g.repository_id, g.revision,
                    (SELECT max(unixepoch(recorded_at)) FROM local_results r WHERE r.project_id=p.id),
                    CASE WHEN c.status='complete' THEN unixepoch(c.updated) ELSE
                        (SELECT max(ended) FROM events e WHERE e.kind='read' AND e.outcome='done'
                         AND e.target_kind='project' AND e.target=p.id) END,
                    (SELECT count(*) FROM ({OPEN_IDEAS}) o WHERE o.project_id=p.id)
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
                "ideas":row.get::<_, i64>(12)?, "schedule":self.project_schedule(&id)?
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
