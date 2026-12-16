use std::sync::{Arc, Mutex};

use anyhow::{Result, ensure};
use needhound::{GitHubRevision, Library, Outcome, Recommendation, Record, Summary};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use unicode_general_category::{GeneralCategory, get_general_category};

use super::{Approval, Context, Gate, Offer, Recipient, now};

pub struct Link {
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
    pub payload: Vec<u8>,
    review_id: String,
    project: String,
    fingerprint: [u8; 32],
    evidence: Vec<Record>,
    github: Option<GitHubRevision>,
    library: Arc<Mutex<Library>>,
}

impl Link {
    fn inputs(&self, context: &Context) -> Result<(Vec<Record>, [u8; 32])> {
        let evidence = self
            .facts
            .iter()
            .filter(|fact| context.draft.lines().any(|line| line == *fact))
            .filter_map(|fact| {
                let (id, text) = fact.split_once(": ")?;
                Some(Record {
                    id: id.into(),
                    text: text.into(),
                    url: String::new(),
                })
            })
            .collect::<Vec<_>>();
        let kind = if self.github.is_some() {
            "github-v1"
        } else {
            "local-v1"
        };
        let inputs = serde_json::to_vec(&(kind, context, &evidence))?;
        Ok((evidence, Sha256::digest(inputs).into()))
    }

    pub fn recorded(&self, draft: &str) -> Result<Option<String>> {
        let context = Context {
            project_id: self.id.clone(),
            draft: draft.into(),
        };
        let (_, key) = self.inputs(&context)?;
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
        let (evidence, fingerprint) = link.inputs(&self.context)?;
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

fn visible_content(c: char) -> bool {
    use GeneralCategory::*;
    let filler = matches!(
        c,
        '\u{115f}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}'
    );
    !filler
        && matches!(
            get_general_category(c),
            UppercaseLetter
                | LowercaseLetter
                | TitlecaseLetter
                | ModifierLetter
                | OtherLetter
                | DecimalNumber
                | LetterNumber
                | OtherNumber
                | OtherSymbol
                | MathSymbol
        )
}

fn text(value: String, limit: usize) -> Result<String> {
    ensure!(
        value.len() <= limit
            && value.chars().any(visible_content)
            && !value
                .chars()
                .any(|c| matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}'))
            && !value.chars().any(|c| matches!(
                get_general_category(c),
                GeneralCategory::Control
                    | GeneralCategory::Format
                    | GeneralCategory::LineSeparator
                    | GeneralCategory::ParagraphSeparator
            )),
        "Expected bounded plain text"
    );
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

impl Permit {
    pub fn submit(&self, gate: &Mutex<Gate>, bytes: &[u8]) -> Result<()> {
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
        let result = self.library.lock().unwrap().record_review(
            &self.project,
            &self.fingerprint,
            self.github.as_ref(),
            outcome,
            authorize,
        )?;
        let mut guard = gate.lock().unwrap();
        guard.conflict = result.is_none();
        if let Some(result) = result {
            guard.result = Some(result);
        } else {
            anyhow::bail!("Conflicting result");
        }
        Ok(())
    }
}
