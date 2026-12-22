use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::discover::Candidate;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Record {
    pub id: String,
    pub text: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Summary {
    pub title: String,
    pub observation: String,
    pub proposal: String,
    pub gap: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need_line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_line: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IdeaType {
    Feature,
    Improvement,
    Technology,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Recommendation {
    pub summary: Summary,
    pub reports: Vec<Record>,
    pub alternative: Record,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<IdeaType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    New,
    Shared,
    Secret,
    Unavailable,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Item {
    pub id: String,
    pub file: String,
    pub heading: Option<String>,
    pub text: String,
    pub state: ItemState,
}

impl Item {
    /// Stands for the text of a shared item, so that NeedHound recognises it later without keeping it.
    pub fn fingerprint(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        for part in ["item-v1", &self.file, "\0", &self.text] {
            hash.update(part);
        }
        hash.finalize().into()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Project,
    Topic,
    Idea,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Target {
    pub kind: TargetKind,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Claude,
    Codex,
    Other,
}

impl Agent {
    /// The name that the program gives itself. Any other program is `Other`.
    pub fn client(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("claude-code"),
            Self::Codex => Some("codex-mcp-client"),
            Self::Other => None,
        }
    }

    pub fn named(client: &str) -> Self {
        [Self::Claude, Self::Codex]
            .into_iter()
            .find(|agent| agent.client() == Some(client))
            .unwrap_or(Self::Other)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Waiting,
    Working,
    Done,
    Nothing,
    Expired,
    Stopped,
    Disconnected,
    Interrupted,
    /// Its project or topic was removed meanwhile, so no record of it is kept.
    Removed,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Client {
    pub name: String,
    pub version: Option<String>,
    pub matches: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Start {
    pub link: Option<String>,
    pub command: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Placed {
    pub id: Option<String>,
    pub snapshot: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Found {
    Ideas {
        ideas: Vec<Placed>,
    },
    InsufficientEvidence {
        reason: String,
        reference: Option<String>,
    },
    Candidate {
        topic: String,
        reference: String,
    },
    Note {
        idea_id: String,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RunResult {
    #[serde(flatten)]
    pub found: Found,
    #[serde(default)]
    pub same: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Run {
    pub id: String,
    pub target: Target,
    pub agent: Agent,
    pub allow_result: bool,
    pub state: RunState,
    pub started: i64,
    pub expires: i64,
    pub read_at: Option<i64>,
    pub ended: Option<i64>,
    pub client: Option<Client>,
    pub asking: Option<Client>,
    pub bytes: i64,
    pub items: Vec<String>,
    pub question: Option<String>,
    pub refused: Option<String>,
    pub late: bool,
    pub result: Option<RunResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<Start>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdeaReply {
    #[serde(rename = "type")]
    pub kind: IdeaType,
    pub title: String,
    pub audience: String,
    pub trigger: String,
    pub proposal: String,
    pub gap: String,
    pub existing_capability: String,
    pub alternative: String,
    #[serde(default)]
    pub alternative_url: Option<String>,
    pub evidence_ids: Vec<String>,
    #[serde(default)]
    pub need_line: Option<String>,
    #[serde(default)]
    pub gap_line: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Submission {
    Ideas { ideas: Vec<IdeaReply> },
    Candidate(Box<Candidate>),
    Note { source: String, observation: String },
    InsufficientEvidence { reason: String },
}
