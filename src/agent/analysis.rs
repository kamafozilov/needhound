use super::*;
use needhound::{
    EvidenceNote, IdeaReview, Library,
    discover::{ConflictingReply, Reply, Reviewed},
};
use rustix::event::{PollFd, PollFlags, poll};
use serde_json::{Value, json};

enum Review {
    Discover(Reviewed),
    Idea(IdeaReview),
}

impl Review {
    fn active(&self, db: &Library) -> bool {
        match self {
            Self::Discover(review) => review.active(db),
            Self::Idea(review) => review.active(db),
        }
    }
}

#[derive(Clone)]
pub(super) struct Source {
    library: Arc<Mutex<Library>>,
    reviewed: Arc<Review>,
}

impl Source {
    pub(super) fn active(&self) -> bool {
        self.reviewed.active(&self.library.lock().unwrap())
    }
}

pub struct AnalysisOffer {
    source: Source,
    pub(super) offer: Offer<Value>,
}

impl AnalysisOffer {
    pub fn new(library: Arc<Mutex<Library>>, reviewed: Reviewed) -> Result<Self> {
        Self::start(
            library,
            Recipient::Discover,
            reviewed.packet(),
            Review::Discover(reviewed),
        )
    }

    pub fn idea(
        library: Arc<Mutex<Library>>,
        recipient: Recipient,
        review: IdeaReview,
    ) -> Result<Self> {
        ensure!(
            matches!(recipient, Recipient::Idea | Recipient::Evidence),
            "Wrong recipient"
        );
        ensure!(
            serde_json::to_vec(review.packet())?.len() <= MAX_FRAME - 64,
            "Idea too large"
        );
        Self::start(
            library,
            recipient,
            review.packet().clone(),
            Review::Idea(review),
        )
    }

    fn start(
        library: Arc<Mutex<Library>>,
        recipient: Recipient,
        packet: Value,
        reviewed: Review,
    ) -> Result<Self> {
        let source = Source {
            library,
            reviewed: Arc::new(reviewed),
        };
        let offer = Offer::start(recipient, packet, Some(source.clone()))?;
        Ok(Self { source, offer })
    }

    pub fn status(&self) -> Status {
        self.offer.status()
    }

    pub fn checked_status(&self, db: &Library) -> Status {
        let mut status = self.status();
        status.stale = !status.ended && !self.source.reviewed.active(db);
        status
    }

    pub fn preview(&self) -> &Value {
        &self.offer.context
    }

    pub fn approve(&self, db: &Library, approval: Approval<Value>, returning: bool) -> Result<()> {
        ensure!(self.source.reviewed.active(db), "Review changed");
        if !returning {
            ensure!(self.offer.release(approval), "Invalid release");
            return Ok(());
        }
        let mut gate = self.offer.gate.lock().unwrap();
        ensure!(
            self.offer.recipient != Recipient::Idea
                && self.offer.matches(&gate, &approval)
                && gate.expires.is_some_and(|end| now() < end)
                && gate.permit.is_none(),
            "No active review"
        );
        let mut random = [0; 16];
        getrandom::fill(&mut random)?;
        let review_id = format!("{:032x}", u128::from_be_bytes(random));
        let mut packet = self.preview().clone();
        packet["review_id"] = json!(review_id);
        gate.permit = Some(Arc::new(Return {
            source: self.source.clone(),
            pid: approval.pid,
            review_id,
            payload: serde_json::to_vec(&packet)?,
        }));
        Ok(())
    }
}

struct Return {
    source: Source,
    pid: i32,
    review_id: String,
    payload: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    review_id: String,
    result: Reply,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteSubmission {
    review_id: String,
    idea_id: String,
    revision: i64,
    source: String,
    observation: String,
}

impl Permit for Return {
    fn payload(&self) -> &[u8] {
        &self.payload
    }

    fn submit(&self, gate: &Mutex<Gate>, bytes: &[u8]) -> Result<()> {
        let authorize = || {
            let guard = gate.lock().unwrap();
            ensure!(
                guard.pid == Some(self.pid) && guard.expires.is_some_and(|end| now() < end),
                "Inactive grant"
            );
            let peer = guard
                .peer
                .upgrade()
                .ok_or_else(|| anyhow::anyhow!("Disconnected"))?;
            let mut fds = [PollFd::new(&*peer, PollFlags::RDHUP)];
            ensure!(
                poll(&mut fds, Some(&Default::default()))? == 0,
                "Disconnected"
            );
            Ok(guard)
        };
        let mut db = self.source.library.lock().unwrap();
        let result = match &*self.source.reviewed {
            Review::Discover(review) => {
                let submission: Submission = serde_json::from_slice(bytes)?;
                ensure!(submission.review_id == self.review_id, "Wrong review");
                let reference = db
                    .receive_analysis(review, submission.result, authorize)
                    .inspect_err(|error| {
                        if error.is::<ConflictingReply>() {
                            gate.lock().unwrap().conflict = true;
                        }
                    })?;
                json!({"reference":reference})
            }
            Review::Idea(review) => {
                let submission: NoteSubmission = serde_json::from_slice(bytes)?;
                ensure!(
                    submission.review_id == self.review_id
                        && submission.idea_id == review.packet()["idea_id"]
                        && submission.revision == review.packet()["revision"],
                    "Wrong idea review"
                );
                let note = EvidenceNote {
                    source: submission.source,
                    observation: submission.observation,
                };
                let submitted = json!(note);
                let inserted = db.receive_note(review, self.pid, &note, || {
                    let guard = authorize()?;
                    ensure!(
                        guard.result.as_ref().is_none_or(|r| r["note"] == submitted),
                        "Note already received"
                    );
                    Ok(guard)
                })?;
                json!({"note":submitted,"inserted":inserted})
            }
        };
        let mut guard = gate.lock().unwrap();
        guard.conflict = false;
        guard.result.get_or_insert(result);
        Ok(())
    }
}
