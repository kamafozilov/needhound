use super::*;
use needhound::{
    Library,
    discover::{Reply, Reviewed},
};
use serde_json::{Value, json};

#[derive(Clone)]
pub(super) struct Source {
    library: Arc<Mutex<Library>>,
    reviewed: Arc<Reviewed>,
}

impl Source {
    pub(super) fn active(&self) -> bool {
        self.reviewed.active(&self.library.lock().unwrap())
    }
}

pub struct AnalysisOffer {
    source: Source,
    offer: Offer<Value>,
}

impl AnalysisOffer {
    pub fn new(library: Arc<Mutex<Library>>, reviewed: Reviewed) -> Result<Self> {
        let source = Source {
            library,
            reviewed: Arc::new(reviewed),
        };
        let offer = Offer::start(
            Recipient::Discover,
            source.reviewed.packet(),
            Some(source.clone()),
        )?;
        Ok(Self { source, offer })
    }

    pub fn status(&self) -> Status {
        self.offer.status()
    }

    pub fn preview(&self) -> &Value {
        &self.offer.context
    }

    pub fn approve(&self, db: &Library, approval: Approval<Value>, returning: bool) -> Result<()> {
        ensure!(self.source.reviewed.active(db), "Search changed");
        if !returning {
            ensure!(self.offer.release(approval), "Invalid release");
            return Ok(());
        }
        let mut gate = self.offer.gate.lock().unwrap();
        ensure!(
            self.offer.matches(&gate, &approval)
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
            review_id,
            payload: serde_json::to_vec(&packet)?,
        }));
        Ok(())
    }
}

struct Return {
    source: Source,
    review_id: String,
    payload: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    review_id: String,
    result: Reply,
}

impl Permit for Return {
    fn payload(&self) -> &[u8] {
        &self.payload
    }

    fn submit(&self, gate: &Mutex<Gate>, bytes: &[u8]) -> Result<()> {
        let submission: Submission = serde_json::from_slice(bytes)?;
        ensure!(submission.review_id == self.review_id, "Wrong review");
        let reference = self.source.library.lock().unwrap().receive_analysis(
            &self.source.reviewed,
            submission.result,
            || {
                let guard = gate.lock().unwrap();
                ensure!(
                    guard.expires.is_some_and(|end| now() < end),
                    "Inactive grant"
                );
                Ok(guard)
            },
        )?;
        gate.lock().unwrap().result = Some(json!({"reference":reference}));
        Ok(())
    }
}
