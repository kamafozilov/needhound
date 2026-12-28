use super::*;
use std::collections::HashMap;

use crate::packet::{Agent, Found, Run, RunState, TargetKind};
use rusqlite::Row;
use serde_json::{Value, json};

pub(super) const SCHEMA: &str = "CREATE TABLE project_reads (
        project_id TEXT PRIMARY KEY REFERENCES projects(id),
        updated TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        status TEXT NOT NULL CHECK (status IN ('incomplete','failed','skipped','complete')),
        used INTEGER,
        skipped INTEGER
    ) STRICT";

const PAGE: usize = 30;

/// Events and agent runs as one list. `owner` is the project or topic that a line belongs to.
const LOG: &str = "SELECT 1 AS source, id AS line, kind, target_kind, target, target AS owner,
            started, ended, outcome, text, out
     FROM events
     UNION ALL
     SELECT 2, a.rowid, 'run', a.kind, a.target,
            CASE a.kind WHEN 'idea' THEN coalesce(a.project_id,
                (SELECT d.topic FROM idea_versions v JOIN discover_analyses d ON d.idea_id=v.snapshot_id
                 WHERE v.idea_id=a.target)) ELSE a.target END,
            a.started, a.ended, a.state, a.id, NULL
     FROM agent_runs a";

struct Line {
    source: i64,
    line: i64,
    kind: String,
    target_kind: TargetKind,
    target: String,
    owner: Option<String>,
    started: i64,
    ended: Option<i64>,
    outcome: Option<String>,
    text: Option<String>,
    out: Option<String>,
}

impl Line {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            source: row.get("source")?,
            line: row.get("line")?,
            kind: row.get("kind")?,
            target_kind: match row.get_ref("target_kind")?.as_str()? {
                "project" => TargetKind::Project,
                "topic" => TargetKind::Topic,
                _ => TargetKind::Idea,
            },
            target: row.get("target")?,
            owner: row.get("owner")?,
            started: row.get("started")?,
            ended: row.get("ended")?,
            outcome: row.get("outcome")?,
            text: row.get("text")?,
            out: row.get("out")?,
        })
    }
}

/// The place after which the next part of the list starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogPlace(i64, i64, i64);

impl std::str::FromStr for LogPlace {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let parts = text.split('.').map(str::parse);
        match parts.collect::<Result<Vec<_>, _>>()?[..] {
            [started, source, line] => Ok(Self(started, source, line)),
            _ => anyhow::bail!("Expected a place in the list"),
        }
    }
}

/// The time and the words of one line for each project or topic.
type Newest = HashMap<String, (i64, String)>;

fn agent(run: &Run) -> &str {
    let client = run.client.as_ref().map(|client| client.name.as_str());
    match (client, run.agent) {
        (Some("claude-code"), _) | (None, Agent::Claude) => "Claude Code",
        (Some("codex-mcp-client"), _) | (None, Agent::Codex) => "Codex",
        (Some(name), _) => name,
        (None, Agent::Other) => "Your agent",
    }
}

fn ending(run: &Run) -> String {
    let read = run.read_at.is_some();
    match (run.state, run.result.as_ref().map(|result| &result.found)) {
        (RunState::Waiting, _) => format!("Waiting for {}", agent(run)),
        (RunState::Working, _) => format!("{} is working", agent(run)),
        (RunState::Done, Some(Found::Ideas { ideas })) if ideas.len() == 1 => {
            "1 idea returned".into()
        }
        (RunState::Done, Some(Found::Ideas { ideas })) => format!("{} ideas returned", ideas.len()),
        (RunState::Done, Some(Found::Candidate { .. })) => "1 candidate returned".into(),
        (RunState::Done, Some(Found::Note { .. })) => "1 note returned".into(),
        (RunState::Nothing, _) | (RunState::Done, Some(Found::InsufficientEvidence { .. })) => {
            "Not enough evidence".into()
        }
        (RunState::Done, None) => "The agent finished".into(),
        (RunState::Expired, _) if read => "The time ended before a result came".into(),
        (RunState::Expired, _) => "The time ended. Nothing was read".into(),
        (RunState::Stopped, _) if read => "You stopped it after the text was read".into(),
        (RunState::Stopped, _) => "You stopped it. Nothing was read".into(),
        (RunState::Disconnected, _) => "The agent closed before it returned a result".into(),
        (RunState::Interrupted, _) if read => "NeedHound restarted after the text was read".into(),
        (RunState::Interrupted, _) => "NeedHound restarted. Nothing was read".into(),
        (RunState::Removed, _) => "Its project or topic was removed".into(),
    }
}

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

    /// Names another service before a request to it leaves.
    pub fn add_service(&self, id: i64, out: &Value) -> Result<()> {
        self.db.execute(
            "UPDATE events SET out=?2 WHERE id=?1 AND ended IS NULL",
            params![id, out.to_string()],
        )?;
        Ok(())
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

    /// The newest lines first, with the last attempt and the last complete result of each target.
    pub fn log(&self, owner: Option<&str>, before: Option<LogPlace>) -> Result<Value> {
        let tx = self.db.unchecked_transaction()?;
        let from = before.unwrap_or(LogPlace(i64::MAX, 0, 0));
        let mut lines = tx
            .prepare(&format!(
                "SELECT * FROM ({LOG}) WHERE (?1 IS NULL OR owner=?1)
                 AND (started, source, line) < (?2, ?3, ?4)
                 ORDER BY started DESC, source DESC, line DESC LIMIT ?5"
            ))?
            .query_map(
                params![owner, from.0, from.1, from.2, PAGE as i64 + 1],
                Line::read,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let more = lines.len() > PAGE;
        lines.truncate(PAGE);
        let more = lines
            .last()
            .filter(|_| more)
            .map(|last| format!("{}.{}.{}", last.started, last.source, last.line));
        let marks = tx
            .prepare("SELECT project_id, mark FROM project_state")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<HashMap<String, i64>>>()?;
        let events = lines
            .iter()
            .map(|line| self.event(line, &marks))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"targets":self.log_targets(&marks)?, "events":events, "more":more}))
    }

    fn event(&self, line: &Line, marks: &HashMap<String, i64>) -> Result<Value> {
        let (text, out, link) = self.told(line)?;
        Ok(json!({
            "id":format!("{}.{}", line.source, line.line), "kind":line.kind,
            "target":{"kind":line.target_kind, "id":line.target,
                "name":self.target_name(line.target_kind, &line.target)?},
            "mark":line.owner.as_ref().and_then(|owner| marks.get(owner)),
            "started":line.started, "ended":line.ended, "outcome":line.outcome,
            "text":text, "left_computer":!out.is_null(), "out":out, "link":link
        }))
    }

    fn told(&self, line: &Line) -> Result<(String, Value, String)> {
        if line.kind == "run" {
            let id = line.text.as_deref().context("Expected a run")?;
            let run = self.run(id)?.context("Expected a run")?;
            let out = match run.read_at {
                Some(_) => json!({"left":agent(&run), "bytes":run.bytes}),
                None => Value::Null,
            };
            return Ok((ending(&run), out, format!("/runs/{id}")));
        }
        let text = line.text.clone().unwrap_or_else(|| {
            match (line.kind.as_str(), line.target_kind) {
                ("schedule", TargetKind::Project) => "Reading the files you approved",
                ("read", _) => "Reading the files you chose",
                _ => "Checking GitHub and Ask HN",
            }
            .into()
        });
        let out = line.out.as_deref().map(serde_json::from_str).transpose()?;
        let kind = match line.target_kind {
            TargetKind::Topic => "discover",
            _ => "project",
        };
        let waits = line.kind == "schedule"
            && self.db.query_row(
                "SELECT EXISTS (SELECT 1 FROM schedules WHERE kind=?2 AND target=?1 AND pending IS NOT NULL)
                 AND ?3=(SELECT max(id) FROM events WHERE kind='schedule' AND target=?1)",
                params![line.target, kind, line.line],
                |r| r.get(0),
            )?;
        let link = match line.target_kind {
            _ if waits => format!("/schedule/{kind}/{}", line.target),
            TargetKind::Topic => format!("/discover/{}", line.target),
            _ => format!("/projects/{}", line.target),
        }
        .replace(' ', "%20");
        Ok((text, out.unwrap_or_default(), link))
    }

    fn newest(&self, filter: &str) -> Result<Newest> {
        let lines = self
            .db
            .prepare(&format!(
                "SELECT * FROM (SELECT *, row_number() OVER (PARTITION BY owner
                    ORDER BY started DESC, source DESC, line DESC) AS place
                 FROM ({LOG}) WHERE owner IS NOT NULL AND kind<>'check' AND {filter}) WHERE place=1"
            ))?
            .query_map([], Line::read)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut newest = HashMap::new();
        for line in lines {
            let text = self.told(&line)?.0;
            let at = line.ended.unwrap_or(line.started);
            newest.insert(line.owner.unwrap_or_default(), (at, text));
        }
        Ok(newest)
    }

    /// Reads, searches and results from before NeedHound kept a list of events.
    fn recorded_before(&self, complete: bool) -> Result<Newest> {
        let mut found: Newest = HashMap::new();
        let mut query = self.db.prepare(
            "SELECT project_id, unixepoch(updated), CASE status
                    WHEN 'complete' THEN used||iif(used=1,' file was read',' files were read')
                    WHEN 'incomplete' THEN 'A read started and has not finished'
                    WHEN 'skipped' THEN 'No usable text was found' ELSE 'The read failed' END
             FROM project_reads WHERE status='complete' OR NOT ?1
             UNION ALL
             SELECT project_id, unixepoch(recorded_at),
                    iif(reason IS NULL, 'A result was returned', 'Not enough evidence')
             FROM local_results
             UNION ALL
             SELECT topic, unixepoch(json_extract(complete,'$.github.checked')), 'The search finished'
             FROM discover WHERE complete IS NOT NULL
             UNION ALL
             SELECT topic, unixepoch(json_extract(partial,'$.updated')), 'The search is not complete'
             FROM discover WHERE partial IS NOT NULL AND NOT ?1
             UNION ALL
             SELECT topic, unixepoch(received), 'A result was returned' FROM discover_analyses",
        )?;
        let mut rows = query.query([complete])?;
        while let Some(row) = rows.next()? {
            let (Some(at), text) = (row.get::<_, Option<i64>>(1)?, row.get(2)?) else {
                continue;
            };
            let id = row.get(0)?;
            if found.get(&id).is_none_or(|(last, _)| *last < at) {
                found.insert(id, (at, text));
            }
        }
        Ok(found)
    }

    fn log_targets(&self, marks: &HashMap<String, i64>) -> Result<Vec<Value>> {
        let (attempt, complete) = (
            (self.newest("1")?, self.recorded_before(false)?),
            (
                self.newest("outcome IN ('done','nothing')")?,
                self.recorded_before(true)?,
            ),
        );
        let last = |(log, before): &(Newest, Newest), id: &str| {
            let (line, old) = (log.get(id), before.get(id));
            let newer = match (line, old) {
                (Some(line), Some(old)) if old.0 > line.0 => Some(old),
                (line, old) => line.or(old),
            };
            newer.map(|(at, text)| json!({"at":at, "text":text}))
        };
        let mut targets = self
            .db
            .prepare(
                "SELECT id, name FROM projects WHERE scope='personal' ORDER BY name COLLATE NOCASE, id",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()?
            .into_iter()
            .map(|(id, name)| (TargetKind::Project, id, name))
            .collect::<Vec<_>>();
        for topic in self.topics()? {
            targets.push((TargetKind::Topic, topic.clone(), topic));
        }
        Ok(targets
            .into_iter()
            .map(|(kind, id, name)| {
                json!({"kind":kind, "mark":marks.get(&id), "name":name,
                    "attempt":last(&attempt, &id), "complete":last(&complete, &id), "id":id})
            })
            .collect())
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
