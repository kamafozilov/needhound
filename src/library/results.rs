use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::time::SystemTime;

use super::{
    GitHubRevision, Library, Recommendation, Refusal, check_field, check_line,
    discover::Reply,
    evidence::EvidenceNote,
    runs::{ProjectInput, Review, Source},
};
use crate::packet::{Agent, Found, IdeaReply, ItemState, Placed, Record, Submission, Summary};

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Recommendation { recommendation: Recommendation },
    InsufficientEvidence { reason: String },
}

#[derive(Debug, PartialEq)]
pub struct LocalResult {
    pub project_id: String,
    pub recorded_at: String,
    pub idea_id: Option<String>,
    pub github: Option<GitHubRevision>,
    pub outcome: Outcome,
}

impl LocalResult {
    pub fn view(&self) -> Value {
        let mut view = json!({
            "project_id": self.project_id,
            "recorded_at": self.recorded_at,
            "idea_id": self.idea_id,
        });
        if let Some(source) = &self.github {
            view["github"] = json!(source);
        }
        match &self.outcome {
            Outcome::InsufficientEvidence { reason } => {
                view["kind"] = json!("insufficient_evidence");
                view["agent_claims"] = json!({"reason":reason});
            }
            Outcome::Recommendation { recommendation } => {
                view["kind"] = json!("recommendation");
                view["reviewed_observations"] = Value::Array(
                    recommendation
                        .reports
                        .iter()
                        .map(|r| json!({"id":r.id, "text":r.text}))
                        .collect(),
                );
                view["agent_claims"] = json!({
                    "title": recommendation.summary.title,
                    "trigger": recommendation.summary.observation,
                    "proposal": recommendation.summary.proposal,
                    "alternative": recommendation.alternative.id,
                    "existing_capability": recommendation.alternative.text,
                    "gap": recommendation.summary.gap,
                });
            }
        }
        view
    }
}

fn read(
    db: &Connection,
    project: &str,
    key: Option<&[u8]>,
    reference: Option<&str>,
) -> Result<Vec<LocalResult>> {
    let mut query = db.prepare(
        "SELECT r.recorded_at, v.idea_id, r.reason, i.snapshot, r.github
         FROM local_results r JOIN projects p ON p.id = r.project_id
         LEFT JOIN ideas i ON i.id = r.idea_id AND i.project_id = p.id
         LEFT JOIN idea_versions v ON v.snapshot_id=r.idea_id
         WHERE p.scope = 'personal' AND p.id = ?1 AND (?2 IS NULL OR r.fingerprint = ?2)
           AND (?3 IS NULL OR r.reference = ?3)
         ORDER BY r.rowid DESC",
    )?;
    let mut rows = query.query(params![project, key, reference])?;
    let mut results = Vec::new();
    while let Some(row) = rows.next()? {
        let outcome = match row.get(2)? {
            Some(reason) => Outcome::InsufficientEvidence { reason },
            None => Outcome::Recommendation {
                recommendation: serde_json::from_str(&row.get::<_, String>(3)?)?,
            },
        };
        results.push(LocalResult {
            project_id: project.to_owned(),
            recorded_at: row.get(0)?,
            idea_id: row.get(1)?,
            github: row
                .get::<_, Option<String>>(4)?
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?,
            outcome,
        });
    }
    Ok(results)
}

impl Library {
    pub fn github_history(&self) -> Result<Vec<Value>> {
        let mut query = self.db.prepare(
            "SELECT p.id, p.name, g.revision, g.files, g.repository_id,
                    (SELECT count(*) FROM local_results r WHERE r.project_id=p.id AND r.github IS NOT NULL)
             FROM projects p JOIN github_links g ON g.project_id=p.id
             WHERE p.scope='personal' ORDER BY p.name COLLATE NOCASE",
        )?;
        let mut rows = query.query([])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            entries.push(json!({
                "project_id":id, "repository":row.get::<_,String>(1)?,
                "commit":row.get::<_,String>(2)?,
                "files":serde_json::from_str::<Vec<String>>(&row.get::<_,String>(3)?)?,
                "repository_id":row.get::<_,i64>(4)?.to_string(),
                "count":row.get::<_,i64>(5)?, "pending":self.project_schedule(&id)?.pending
            }));
        }
        Ok(entries)
    }

    pub fn folder_version(&self, identity: &str) -> Result<Option<(String, i64)>> {
        Ok(self
            .db
            .query_row(
                "SELECT l.project_id, coalesce(r.revision,0)
             FROM local_links l LEFT JOIN project_reviews r USING(project_id)
             WHERE l.identity=?1",
                [identity],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn github_version(&self, repository_id: i64) -> Result<Option<(String, i64)>> {
        Ok(self
            .db
            .query_row(
                "SELECT g.project_id, coalesce(r.revision,0)
             FROM github_links g LEFT JOIN project_reviews r USING(project_id)
             WHERE g.repository_id=?1",
                [repository_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn results(&self, project: &str) -> Result<Vec<LocalResult>> {
        read(&self.db, project, None, None)
    }

    pub fn result_by_reference(&self, project: &str, reference: &str) -> Result<Vec<LocalResult>> {
        read(&self.db, project, None, Some(reference))
    }

    pub fn recorded(&self, project: &str, fingerprint: &[u8; 32]) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT reference FROM local_results WHERE project_id = ?1 AND fingerprint = ?2",
                params![project, fingerprint],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn record_result<G>(
        &mut self,
        project: &str,
        fingerprint: &[u8; 32],
        outcome: Outcome,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Option<LocalResult>> {
        self.record_review(project, fingerprint, None, outcome, authorize)
    }

    pub fn record_review<G>(
        &mut self,
        project: &str,
        fingerprint: &[u8; 32],
        github: Option<&GitHubRevision>,
        outcome: Outcome,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Option<LocalResult>> {
        self.record_review_at(
            project,
            fingerprint,
            github,
            SystemTime::now(),
            outcome,
            authorize,
        )
    }

    pub fn record_review_at<G>(
        &mut self,
        project: &str,
        fingerprint: &[u8; 32],
        github: Option<&GitHubRevision>,
        started: SystemTime,
        outcome: Outcome,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Option<LocalResult>> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Exclusive)?;
        let linked: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM projects p
             LEFT JOIN local_links l ON l.project_id = p.id
             LEFT JOIN github_links g ON g.project_id = p.id
             WHERE p.id = ?1 AND p.scope = 'personal'
             AND ((?2 IS NULL AND l.project_id IS NOT NULL) OR g.repository_id = ?2))",
            params![project, github.map(|g| g.repository_id)],
            |row| row.get(0),
        )?;
        ensure!(linked, "Not a linked project");
        let result = if let Some(existing) = read(&tx, project, Some(fingerprint), None)?.pop() {
            (existing.outcome == outcome).then_some(existing)
        } else {
            let (idea, reason) = match outcome {
                Outcome::Recommendation { recommendation } => {
                    let id: String = tx.query_row(
                        "INSERT INTO ideas (project_id, revision, snapshot) VALUES (?1, 1, ?2) RETURNING id",
                        params![project, serde_json::to_string(&recommendation)?],
                        |row| row.get(0),
                    )?;
                    (Some(id), None)
                }
                Outcome::InsufficientEvidence { reason } => (None, Some(reason)),
            };
            tx.execute(
                "INSERT INTO local_results (project_id, fingerprint, idea_id, reason, github) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![project, fingerprint, idea, reason, github.map(serde_json::to_string).transpose()?],
            )?;
            if let Some(id) = &idea {
                let micros =
                    i64::try_from(started.duration_since(SystemTime::UNIX_EPOCH)?.as_micros())?;
                tx.execute(
                    "INSERT INTO project_observations (snapshot_id, started) VALUES (?1, ?2)",
                    params![id, micros],
                )?;
                super::identity::queue(&tx, &[id], Some(project))?;
            }
            read(&tx, project, Some(fingerprint), None)?.pop()
        };
        let _grant = authorize()?;
        tx.commit()?;
        Ok(result)
    }
}

#[derive(Debug, PartialEq)]
pub enum Recorded {
    New(Found),
    Same(Found),
}

fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        Agent::Other => "other",
    }
}

fn recommend(reply: IdeaReply, input: &ProjectInput) -> Result<Recommendation> {
    for (field, value, limit) in [
        ("title", &reply.title, 160),
        ("audience", &reply.audience, 160),
        ("trigger", &reply.trigger, 1024),
        ("proposal", &reply.proposal, 1024),
        ("gap", &reply.gap, 1024),
        ("existing_capability", &reply.existing_capability, 1024),
        ("alternative", &reply.alternative, 160),
    ] {
        check_field(field, value, limit)?;
    }
    check_line("need_line", reply.need_line.as_deref(), 60)?;
    check_line("gap_line", reply.gap_line.as_deref(), 48)?;
    if let Some(url) = &reply.alternative_url {
        check_field("alternative_url", url, 300)?;
        ensure!(
            url.strip_prefix("https://")
                .is_some_and(|rest| !rest.is_empty() && !rest.contains(char::is_whitespace)),
            Refusal::invalid(
                "alternative_url",
                "Use an address that starts with https://."
            )
        );
    }
    let ids = &reply.evidence_ids;
    ensure!(
        (1..=4).contains(&ids.len())
            && ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id)),
        Refusal::invalid("evidence_ids", "Cite one to four different items.")
    );
    let mut reports = Vec::new();
    for id in ids {
        let item = input
            .items
            .iter()
            .find(|item| &item.id == id)
            .ok_or_else(|| {
                Refusal::invalid("evidence_ids", format!("{id} is not in this review."))
            })?;
        reports.push(Record {
            id: item.id.clone(),
            text: item.text.clone(),
            url: input.github.as_ref().map_or_else(String::new, |g| {
                format!(
                    "https://github.com/{}/blob/{}/{}",
                    g.repository, g.commit, item.file
                )
            }),
            heading: item.heading.clone(),
        });
    }
    Ok(Recommendation {
        summary: Summary {
            title: reply.title,
            observation: reply.trigger,
            proposal: reply.proposal,
            gap: reply.gap,
            need_line: reply.need_line,
            gap_line: reply.gap_line,
        },
        reports,
        alternative: Record {
            id: reply.alternative,
            text: reply.existing_capability,
            url: reply.alternative_url.unwrap_or_default(),
            heading: None,
        },
        kind: Some(reply.kind),
        audience: Some(reply.audience),
    })
}

fn placed(db: &Connection, reference: &str) -> Result<Vec<Placed>> {
    Ok(db
        .prepare(
            "SELECT v.idea_id, CASE WHEN v.idea_id IS NULL THEN v.snapshot_id END
             FROM result_ideas n JOIN idea_versions v ON v.snapshot_id=n.idea_id
             WHERE n.reference=?1 ORDER BY n.position",
        )?
        .query_map([reference], |r| {
            Ok(Placed {
                id: r.get(0)?,
                snapshot: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

impl Library {
    pub fn record_run<G>(
        &mut self,
        review: &Review,
        agent: Agent,
        pid: i32,
        submission: Submission,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Recorded> {
        let unfit =
            || Refusal::invalid("kind", "This kind of result does not fit the open review.");
        match (&review.source, submission) {
            (Source::Project(input), Submission::Ideas { ideas }) => {
                ensure!(
                    (1..=3).contains(&ideas.len()),
                    Refusal::invalid("ideas", "Return one to three ideas.")
                );
                let ideas = ideas
                    .into_iter()
                    .map(|idea| recommend(idea, input))
                    .collect::<Result<Vec<_>>>()?;
                self.record_ideas(review, input, agent, Ok(ideas), authorize)
            }
            (Source::Project(input), Submission::InsufficientEvidence { reason }) => {
                check_field("reason", &reason, 1024)?;
                self.record_ideas(review, input, agent, Err(reason), authorize)
            }
            (Source::Discover(reviewed), submission) => {
                let (reply, reason) = match submission {
                    Submission::Candidate(candidate) => (Reply::Candidate(candidate), None),
                    Submission::InsufficientEvidence { reason } => (
                        Reply::InsufficientEvidence {
                            reason: reason.clone(),
                        },
                        Some(reason),
                    ),
                    _ => return Err(unfit().into()),
                };
                let known = self.previous_analysis(reviewed)?.is_some();
                let reference =
                    self.save_analysis(reviewed, reply, Some(agent_name(agent)), authorize)?;
                let found = match reason {
                    Some(reason) => Found::InsufficientEvidence {
                        reason,
                        reference: Some(reference),
                    },
                    None => Found::Candidate {
                        topic: reviewed.topic().into(),
                        reference,
                    },
                };
                Ok(if known {
                    Recorded::Same(found)
                } else {
                    Recorded::New(found)
                })
            }
            (
                Source::Idea(idea),
                Submission::Note {
                    source,
                    observation,
                },
            ) => {
                let note = EvidenceNote {
                    source,
                    observation,
                };
                let new = self.receive_note(idea, pid, &note, authorize)?;
                let found = Found::Note {
                    idea_id: idea.idea_id().into(),
                };
                Ok(if new {
                    Recorded::New(found)
                } else {
                    Recorded::Same(found)
                })
            }
            (Source::Idea(idea), Submission::InsufficientEvidence { reason }) => {
                check_field("reason", &reason, 1024)?;
                ensure!(idea.active(self), Refusal::Stale);
                let _grant = authorize()?;
                Ok(Recorded::New(Found::InsufficientEvidence {
                    reason,
                    reference: None,
                }))
            }
            _ => Err(unfit().into()),
        }
    }

    fn record_ideas<G>(
        &mut self,
        review: &Review,
        input: &ProjectInput,
        agent: Agent,
        result: Result<Vec<Recommendation>, String>,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Recorded> {
        ensure!(
            !input.items.is_empty()
                && input
                    .items
                    .iter()
                    .all(|i| matches!(i.state, ItemState::New | ItemState::Shared)),
            Refusal::invalid("items", "Choose at least one item that can be shared.")
        );
        let key = input.fingerprint(review.question.as_deref())?;
        let snapshots = match &result {
            Ok(ideas) => ideas
                .iter()
                .map(serde_json::to_string)
                .collect::<Result<Vec<_>, _>>()?,
            Err(_) => vec![],
        };
        let reason = result.err();
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Exclusive)?;
        let linked: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM projects p JOIN project_state s ON s.project_id=p.id
             LEFT JOIN local_links l ON l.project_id=p.id
             LEFT JOIN github_links g ON g.project_id=p.id
             WHERE p.id=?1 AND s.state!='disconnected'
             AND ((?2 IS NULL AND l.project_id IS NOT NULL) OR g.repository_id=?2))",
            params![input.id, input.github.as_ref().map(|g| g.repository_id)],
            |r| r.get(0),
        )?;
        ensure!(linked, Refusal::NotFound);
        let known: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT reference, reason FROM local_results WHERE project_id=?1 AND fingerprint=?2",
                params![input.id, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let new = known.is_none();
        let reference = if let Some((reference, old)) = known {
            let stored = tx
                .prepare(
                    "SELECT i.snapshot FROM result_ideas n JOIN ideas i ON i.id=n.idea_id
                     WHERE n.reference=?1 ORDER BY n.position",
                )?
                .query_map([&reference], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            ensure!(old == reason && stored == snapshots, Refusal::Conflict);
            reference
        } else {
            let mut ids = Vec::new();
            for snapshot in &snapshots {
                ids.push(tx.query_row(
                    "INSERT INTO ideas (project_id, revision, snapshot) VALUES (?1,1,?2) RETURNING id",
                    params![input.id, snapshot],
                    |r| r.get::<_, String>(0),
                )?);
            }
            let reference: String = tx.query_row(
                "INSERT INTO local_results (project_id, fingerprint, idea_id, reason, github)
                 VALUES (?1,?2,?3,?4,?5) RETURNING reference",
                params![
                    input.id,
                    key,
                    ids.first(),
                    reason,
                    input
                        .github
                        .as_ref()
                        .map(serde_json::to_string)
                        .transpose()?
                ],
                |r| r.get(0),
            )?;
            let since = input.started.duration_since(SystemTime::UNIX_EPOCH)?;
            let started = i64::try_from(since.as_micros())?;
            for (position, id) in ids.iter().enumerate() {
                tx.execute(
                    "INSERT INTO result_ideas VALUES (?1,?2,?3) ON CONFLICT DO NOTHING",
                    params![reference, i64::try_from(position + 1)?, id],
                )?;
                tx.execute(
                    "INSERT INTO project_observations (snapshot_id, started) VALUES (?1,?2)",
                    params![id, started],
                )?;
            }
            tx.execute(
                "INSERT INTO result_agents VALUES (?1,?2)",
                [reference.as_str(), agent_name(agent)],
            )?;
            let ids = ids.iter().map(String::as_str).collect::<Vec<_>>();
            super::identity::queue(&tx, &ids, Some(&input.id))?;
            reference
        };
        let found = match reason {
            Some(reason) => Found::InsufficientEvidence {
                reason,
                reference: Some(reference),
            },
            None => Found::Ideas {
                ideas: placed(&tx, &reference)?,
            },
        };
        let _grant = authorize()?;
        tx.commit()?;
        Ok(if new {
            Recorded::New(found)
        } else {
            Recorded::Same(found)
        })
    }
}
