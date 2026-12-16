use std::sync::{Arc, Mutex};

use anyhow::{Result, ensure};
use needhound::{GitHubRevision, Library, Outcome, Recommendation, Record, Summary};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{Approval, Context, Gate, Offer, Recipient, now};

pub struct Link {
    pub started: std::time::SystemTime,
    pub id: String,
    pub facts: Vec<String>,
    pub github: Option<GitHubRevision>,
    pub library: Arc<Mutex<Library>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnApproval {
    approval: Approval,
    evidence_ids: Vec<String>,
}

pub(super) struct Permit {
    started: std::time::SystemTime,
    pub payload: Vec<u8>,
    review_id: String,
    project: String,
    fingerprint: [u8; 32],
    evidence: Vec<Record>,
    github: Option<GitHubRevision>,
    library: Arc<Mutex<Library>>,
}

impl Context {
    pub fn inputs(&self, facts: &[String], github: bool) -> Result<(Vec<Record>, [u8; 32])> {
        let evidence = facts
            .iter()
            .filter(|fact| self.draft.lines().any(|line| line == *fact))
            .filter_map(|fact| {
                let (id, text) = fact.split_once(": ")?;
                Some(Record {
                    id: id.into(),
                    text: text.into(),
                    url: String::new(),
                })
            })
            .collect::<Vec<_>>();
        let kind = if github { "github-v1" } else { "local-v1" };
        let inputs = serde_json::to_vec(&(kind, self, &evidence))?;
        Ok((evidence, Sha256::digest(inputs).into()))
    }
}

impl Link {
    pub fn recorded(&self, draft: &str) -> Result<Option<String>> {
        let context = Context {
            project_id: self.id.clone(),
            draft: draft.into(),
        };
        let (_, key) = context.inputs(&self.facts, self.github.is_some())?;
        self.library.lock().unwrap().recorded(&self.id, &key)
    }
}

impl Offer {
    pub fn allow_return(&self, request: ReturnApproval, link: &Link) -> Result<()> {
        let mut gate = self.gate.lock().unwrap();
        ensure!(
            self.recipient == Recipient::Report
                && link.id == self.context.project_id
                && self.matches(&gate, &request.approval)
                && gate.expires.is_some_and(|end| now() < end)
                && gate.permit.is_none(),
            "No active review"
        );
        let (evidence, fingerprint) = self.context.inputs(&link.facts, link.github.is_some())?;
        ensure!(
            evidence.iter().map(|r| &r.id).eq(&request.evidence_ids),
            "Stale evidence"
        );
        let mut random = [0; 16];
        getrandom::fill(&mut random)?;
        let review_id = format!("{:032x}", u128::from_be_bytes(random));
        let payload = serde_json::to_vec(&json!({
            "project_id": self.context.project_id,
            "draft": self.context.draft,
            "review_id": review_id,
            "evidence_ids": request.evidence_ids,
        }))?;
        gate.permit = Some(Arc::new(Permit {
            started: link.started,
            payload,
            review_id,
            project: link.id.clone(),
            fingerprint,
            github: link.github.clone(),
            evidence,
            library: link.library.clone(),
        }));
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    review_id: String,
    result: Reply,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Reply {
    Recommendation {
        title: String,
        trigger: String,
        proposal: String,
        alternative: String,
        existing_capability: String,
        gap: String,
        evidence_ids: Vec<String>,
    },
    InsufficientEvidence {
        reason: String,
    },
}

fn text(value: String, limit: usize) -> Result<String> {
    needhound::validate_text(&value, limit)?;
    Ok(value)
}

impl Reply {
    fn resolve(self, evidence: &[Record]) -> Result<Outcome> {
        match self {
            Self::InsufficientEvidence { reason } => Ok(Outcome::InsufficientEvidence {
                reason: text(reason, 1024)?,
            }),
            Self::Recommendation {
                title,
                trigger,
                proposal,
                alternative,
                existing_capability,
                gap,
                evidence_ids,
            } => {
                let mut reports = Vec::new();
                for fact in evidence {
                    if evidence_ids.contains(&fact.id) {
                        reports.push(Record {
                            id: fact.id.clone(),
                            text: fact.text.clone(),
                            url: String::new(),
                        });
                    }
                }
                ensure!(
                    !reports.is_empty() && reports.len() == evidence_ids.len(),
                    "Invalid evidence"
                );
                Ok(Outcome::Recommendation {
                    recommendation: Recommendation {
                        summary: Summary {
                            title: text(title, 160)?,
                            observation: text(trigger, 1024)?,
                            proposal: text(proposal, 1024)?,
                            gap: text(gap, 1024)?,
                        },
                        reports,
                        alternative: Record {
                            id: text(alternative, 160)?,
                            text: text(existing_capability, 1024)?,
                            url: String::new(),
                        },
                    },
                })
            }
        }
    }
}

impl super::Permit for Permit {
    fn payload(&self) -> &[u8] {
        &self.payload
    }

    fn evidence_ids(&self) -> Option<Vec<String>> {
        Some(self.evidence.iter().map(|r| r.id.clone()).collect())
    }

    fn submit(&self, gate: &Mutex<Gate>, bytes: &[u8]) -> Result<()> {
        let submission: Submission = serde_json::from_slice(bytes)?;
        ensure!(submission.review_id == self.review_id, "Wrong review");
        let outcome = submission.result.resolve(&self.evidence)?;
        let authorize = || {
            let guard = gate.lock().unwrap();
            ensure!(
                guard.expires.is_some_and(|end| now() < end),
                "Inactive grant"
            );
            Ok(guard)
        };
        drop(authorize()?);
        let result = self.library.lock().unwrap().record_review_at(
            &self.project,
            &self.fingerprint,
            self.github.as_ref(),
            self.started,
            outcome,
            authorize,
        )?;
        let mut guard = gate.lock().unwrap();
        guard.conflict = result.is_none();
        if let Some(result) = result {
            guard.result = Some(result.view());
        } else {
            anyhow::bail!("Conflicting result");
        }
        Ok(())
    }
}
