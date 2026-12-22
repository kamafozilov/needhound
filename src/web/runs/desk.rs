//! Who may read the open review and return a result. Every rule about access is in this file.
//!
//! The library is always locked before the gate. Text leaves only through `Runs::read`, and only after
//! the library recorded that it was read.

use std::{
    os::fd::OwnedFd,
    sync::{Condvar, OnceLock},
    thread,
    time::{Duration, Instant},
};

use needhound::{
    Recorded, Seen,
    packet::{Client, Found, RunResult, Submission},
};
use serde_json::Value;

use super::*;
use crate::{
    agent::{self, Answer, Ask, Caller, Desk, Door},
    web::approvals::uptime,
};

/// How long a program may wait for the person's answer in one call. Codex gives up on longer ones.
const HOLD: Duration = Duration::from_secs(20);
const TICK: Duration = Duration::from_millis(250);
const VISITORS: usize = 64;

const NOT_OPEN: &str = "No review is open. Ask the person to start one in NeedHound.";
const TAKEN: &str = "Another program already reads this review. Only one program can. Ask the person to start a new review for this one.";
const NOT_ALLOWED: &str =
    "The person did not allow this program to read the review. Do not ask again.";
const UNDECIDED: &str = "This is not the program that the person chose, so they must allow it first. Ask them to choose Let it read in NeedHound, then call read_context again.";
const OTHER_ASKS: &str =
    "The person is deciding about another program. Call read_context again later.";
const READ_FIRST: &str = "Call read_context first, and use its review_id. Nothing was saved.";
const NO_RESULT: &str = "The person did not allow a result for this review. Give your answer to them here. If they allow a result in NeedHound, call submit_result again.";
const ENDED: &str = "This review ended before the result was saved. Nothing was saved.";
const KEPT: &str = "A different result was already accepted for this review. It stays, and this one was not saved. Do not try again.";
const NO_LIBRARY: &str = "NeedHound could not read its library. Try again.";
const NO_SAVE: &str = "Nothing was saved.";
const ACCEPTED: &str = r#"{"accepted":true}"#;

pub(in crate::web) struct Runs {
    pub(super) offers: Approvals<Offer>,
    gate: Mutex<Gate>,
    moved: Condvar,
    door: OnceLock<Door>,
}

#[derive(Default)]
pub(super) struct Gate {
    entered: u64,
    visitors: Vec<Visitor>,
    pub(super) open: Option<Open>,
    last: Option<Run>,
    closed: Option<Closed>,
}

/// One connection of one program. A program that connects again is a new visitor.
struct Visitor {
    id: u64,
    caller: Caller,
    pid: i32,
    socket: OwnedFd,
}

/// The one open review. After `run.ended` is set, nobody can use it. It stays only until it is saved.
pub(super) struct Open {
    pub(super) run: Run,
    review: Arc<Review>,
    text: Arc<str>,
    review_id: String,
    until: Duration,
    reader: Option<u64>,
    invited: Option<u64>,
    asking: Option<u64>,
    refused: Vec<String>,
    /// Why the last result was refused, in full. It can repeat shared text, so it is never saved.
    fault: Option<String>,
}

/// The accepted result, so that an agent that missed the answer can send the same one again.
struct Closed {
    review_id: String,
    reader: u64,
    until: Duration,
    result: Value,
}

/// A run with its exact text, which NeedHound holds only while the run is open.
#[derive(Serialize)]
pub(super) struct Opened {
    #[serde(flatten)]
    run: Run,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

enum Step {
    Give(Answer),
    Hold,
    Gone,
}

fn after(seconds: i64) -> Duration {
    uptime() + Duration::from_secs(seconds as u64)
}

/// The first of two clocks ends a run. One counts sleep and nobody can set it back. The other is on the screen.
fn over(app: &App, run: &Run, until: Duration) -> bool {
    past((uptime(), app.now()), (until, run.expires))
}

fn past(now: (Duration, i64), end: (Duration, i64)) -> bool {
    now.0 >= end.0 || now.1 >= end.1
}

#[test]
fn either_clock_ends_the_time() {
    let end = (Duration::from_secs(600), 1_800_000_600);
    let past = |up, wall| past((Duration::from_secs(up), wall), end);
    assert!(!past(599, 1_800_000_599));
    assert!(
        past(600, 1_700_000_000),
        "Setting the clock back gave more time"
    );
    assert!(past(0, 1_800_000_600));
}

impl Open {
    pub(super) fn new(run: Run, review: Arc<Review>, text: Arc<str>) -> ApiResult<Self> {
        Ok(Self {
            run,
            review,
            text,
            review_id: random()?,
            until: after(WAITING),
            reader: None,
            invited: None,
            asking: None,
            refused: vec![],
            fault: None,
        })
    }

    fn end(&mut self, state: RunState, now: i64) {
        self.run.state = state;
        self.run.ended = Some(now);
        self.run.start = None;
    }

    fn give(&self, now: i64) -> Answer {
        let left = (self.run.expires - now).max(0);
        Answer::yes(text::packet(
            &self.text,
            &self.review_id,
            self.run.allow_result,
            left,
        ))
    }

    fn changed(&self) -> &'static str {
        match self.review.source {
            Source::Project(_) => "The project was removed or disconnected.",
            Source::Discover(_) => "The topic was searched again.",
            Source::Idea(_) => "The idea or your decision about it changed.",
        }
    }
}

impl Gate {
    fn active(&mut self) -> Option<&mut Open> {
        self.open.as_mut().filter(|open| open.run.ended.is_none())
    }

    fn caller(&self, id: Option<u64>) -> Option<&Visitor> {
        self.visitors.iter().find(|visitor| Some(visitor.id) == id)
    }

    /// The run with the facts that live only in memory.
    fn view(&self) -> Option<Run> {
        let open = self.open.as_ref()?;
        let mut run = open.run.clone();
        if run.ended.is_some() {
            return Some(run);
        }
        let client = |visitor: &Visitor, matches| Client {
            name: visitor.caller.name.clone(),
            version: visitor.caller.version.clone(),
            matches,
        };
        run.refused = open.fault.clone().or(run.refused);
        run.asking = self.caller(open.asking).map(|one| client(one, false));
        if run.state == RunState::Waiting {
            let chosen = run.agent.client();
            run.client = self
                .caller(open.invited)
                .map(|one| client(one, false))
                .or_else(|| {
                    self.visitors
                        .iter()
                        .find(|one| chosen == Some(one.caller.name.as_str()))
                        .map(|one| client(one, true))
                });
        }
        Some(run)
    }
}

/// The open run, if there is one.
pub(in crate::web) fn current(app: &App, _db: &Library) -> ApiResult<Option<Run>> {
    Ok(app.runs.known_open(app).filter(|run| run.ended.is_none()))
}

/// Ends the open run if the test is true for it. Removal and disconnection use this before they write.
pub(in crate::web) fn stop_where(
    app: &App,
    db: &Library,
    concerned: impl Fn(&Run) -> bool,
) -> Option<Run> {
    let mut gate = app.runs.settled(app, db);
    let open = gate.active().filter(|open| concerned(&open.run))?;
    open.run.refused = None;
    open.end(RunState::Stopped, app.now());
    let run = open.run.clone();
    app.runs.save(app, db, &mut gate);
    Some(run)
}

/// Opens the door for agents. Nothing is shared until a person starts a run.
pub(in crate::web) fn start(app: &Arc<App>) -> Result<()> {
    let door = agent::bind(&app.directory)?.serve(Arc::downgrade(app))?;
    let _ = app.runs.door.set(door);
    Ok(())
}

/// Ends a run when its time is over or its records changed, also when no page and no agent asks.
pub(super) fn watch(app: &Arc<App>, run: &Run) -> ApiResult<()> {
    let (app, id) = (Arc::downgrade(app), run.id.clone());
    thread::Builder::new()
        .name("agent run".into())
        .spawn(move || {
            let mut seen = None;
            while app
                .upgrade()
                .is_some_and(|app| app.runs.check(&app, &id, &mut seen))
            {
                thread::sleep(TICK);
            }
        })
        .map_err(|_| LOCAL)?;
    Ok(())
}

impl Runs {
    pub(in crate::web) fn new() -> Self {
        Self {
            offers: Approvals::new(),
            gate: Mutex::default(),
            moved: Condvar::new(),
            door: OnceLock::new(),
        }
    }

    /// The gate, after time has ended what it must end.
    pub(super) fn settled(&self, app: &App, db: &Library) -> MutexGuard<'_, Gate> {
        let mut gate = self.timed(app);
        if gate
            .open
            .as_ref()
            .is_some_and(|open| open.run.ended.is_some())
        {
            self.save(app, db, &mut gate);
        }
        gate
    }

    fn timed(&self, app: &App) -> MutexGuard<'_, Gate> {
        let mut gate = lock(&self.gate);
        if let Some(open) = gate.active()
            && over(app, &open.run, open.until)
        {
            open.end(RunState::Expired, app.now());
            self.tell(app);
        }
        gate
    }

    fn tell(&self, app: &App) {
        app.live.changed();
        self.moved.notify_all();
    }

    /// Access is already closed here. A full disk only delays the record, and the watch tries again.
    fn save(&self, app: &App, db: &Library, gate: &mut Gate) {
        if let Some(open) = &gate.open
            && open.run.ended.is_some()
            && db.update_run(&open.run).is_ok()
        {
            gate.last = gate.open.take().map(|open| open.run);
        }
        self.tell(app);
    }

    fn check(&self, app: &App, id: &str, seen: &mut Option<u64>) -> bool {
        let db = lock(&app.store);
        let mut gate = self.settled(app, &db);
        let version = db.version().ok();
        if version.is_none() || version != *seen {
            *seen = version;
            if let Some(open) = gate.active()
                && let Ok(false) = db.holds(&open.review.source)
            {
                self.lose(app, &db, &mut gate);
            }
        }
        gate.open.as_ref().is_some_and(|open| open.run.id == id)
    }

    /// The records behind the review changed, so what the person approved no longer exists.
    fn lose(&self, app: &App, db: &Library, gate: &mut Gate) {
        if let Some(open) = gate.active() {
            open.run.refused = Some(open.changed().into());
            open.end(RunState::Stopped, app.now());
        }
        self.save(app, db, gate);
    }

    fn known_open(&self, app: &App) -> Option<Run> {
        self.timed(app).view()
    }

    pub(super) fn find(&self, app: &App, db: &Library, id: &str) -> ApiResult<Opened> {
        let gate = self.timed(app);
        if let Some(run) = gate.view().filter(|run| run.id == id) {
            let text = gate.open.as_ref().filter(|_| run.ended.is_none());
            return Ok(Opened {
                text: text.map(|open| open.text.to_string()),
                run,
            });
        }
        let last = gate.last.clone();
        drop(gate);
        let removed = || {
            let run = last.filter(|run| run.id == id && run.state == RunState::Stopped)?;
            Some(Run {
                state: RunState::Removed,
                refused: None,
                ..run
            })
        };
        let run = db.run(id)?.or_else(removed).ok_or(NOT_FOUND)?;
        Ok(Opened { run, text: None })
    }

    pub(super) fn begin(&self, app: &App, gate: &mut Gate, open: Open) -> Run {
        gate.closed = None;
        gate.open = Some(open);
        self.tell(app);
        gate.view().expect("The run was just opened")
    }

    pub(super) fn allow_result(&self, app: &App, db: &Library, id: &str) -> ApiResult<Run> {
        let mut gate = self.settled(app, db);
        let open = gate
            .active()
            .filter(|open| open.run.id == id)
            .ok_or(STALE)?;
        let allowed = Run {
            allow_result: true,
            ..open.run.clone()
        };
        if !db.update_run(&allowed)? {
            return Err(STALE);
        }
        open.run = allowed;
        gate.view().ok_or(STALE)
    }

    /// The person's answer about the program that asks. It counts only for the name that they saw.
    pub(super) fn judge(
        &self,
        app: &App,
        db: &Library,
        id: &str,
        name: &str,
        allowed: bool,
    ) -> ApiResult<Run> {
        let mut gate = self.settled(app, db);
        let asking = gate.open.as_ref().and_then(|open| open.asking);
        let seen = gate
            .caller(asking)
            .is_some_and(|visitor| visitor.caller.name == name);
        let open = gate
            .active()
            .filter(|open| seen && open.run.id == id && open.reader.is_none())
            .ok_or(STALE)?;
        open.asking = None;
        if allowed {
            open.invited = asking;
        } else {
            open.refused.push(name.into());
        }
        self.tell(app);
        gate.view().ok_or(STALE)
    }

    fn read(&self, app: &App, visitor: u64) -> Option<Answer> {
        let patience = Instant::now() + HOLD;
        loop {
            {
                let db = lock(&app.store);
                let mut gate = self.settled(app, &db);
                match self.step(app, &db, &mut gate, visitor) {
                    Step::Give(answer) => return Some(answer),
                    Step::Gone => return None,
                    Step::Hold => (),
                }
            }
            if Instant::now() >= patience {
                return Some(Answer::no(UNDECIDED));
            }
            let gate = lock(&self.gate);
            drop(self.moved.wait_timeout(gate, TICK));
        }
    }

    fn step(&self, app: &App, db: &Library, gate: &mut Gate, id: u64) -> Step {
        let refuse = |text: &str| Step::Give(Answer::no(text));
        let Some(visitor) = gate.visitors.iter().find(|one| one.id == id) else {
            return Step::Gone;
        };
        if !agent::connected(&visitor.socket) {
            return Step::Gone;
        }
        let caller = visitor.caller.clone();
        let Some(open) = gate.active() else {
            return refuse(NOT_OPEN);
        };
        let matches = open.run.agent.client() == Some(caller.name.as_str());
        match open.reader {
            Some(reader) if reader != id => return refuse(TAKEN),
            Some(_) => (),
            None if matches || open.invited == Some(id) => (),
            None if open.refused.contains(&caller.name) => return refuse(NOT_ALLOWED),
            None => {
                return match open.asking {
                    Some(asking) if asking != id => refuse(OTHER_ASKS),
                    Some(_) => Step::Hold,
                    None => {
                        open.asking = Some(id);
                        self.tell(app);
                        Step::Hold
                    }
                };
            }
        }
        match db.holds(&open.review.source) {
            Ok(true) => (),
            Ok(false) => {
                self.lose(app, db, gate);
                return refuse(NOT_OPEN);
            }
            Err(_) => return refuse(NO_LIBRARY),
        }
        let now = app.now();
        if open.reader.is_none() {
            let run = Run {
                state: RunState::Working,
                read_at: Some(now),
                expires: now + WORKING,
                client: Some(Client {
                    name: caller.name,
                    version: caller.version,
                    matches,
                }),
                start: None,
                ..open.run.clone()
            };
            match db.read_run(&run, &open.review.source) {
                Ok(true) => (),
                Ok(false) => {
                    self.lose(app, db, gate);
                    return refuse(NOT_OPEN);
                }
                Err(error) => {
                    let reason = Error::from(error);
                    return refuse(&format!(
                        "NeedHound could not record this reading, so it did not send the text. {}",
                        reason.message()
                    ));
                }
            }
            open.run = run;
            open.until = after(WORKING);
            open.reader = Some(id);
            open.asking = None;
            open.invited = None;
            self.tell(app);
        }
        Step::Give(open.give(now))
    }

    fn submit(&self, app: &App, visitor: u64, review_id: &str, result: Value) -> Answer {
        let mut db = lock(&app.store);
        let (review, by, pid) = {
            let mut gate = self.settled(app, &db);
            if let Some(answer) = self.repeated(app, &db, &mut gate, visitor, review_id, &result) {
                return answer;
            }
            let Some((name, pid)) = gate
                .caller(Some(visitor))
                .map(|one| (one.caller.name.clone(), one.pid))
            else {
                return Answer::no(ENDED);
            };
            let Some(open) = gate.active() else {
                return Answer::no(NOT_OPEN);
            };
            match open.reader {
                Some(reader) if reader != visitor => return Answer::no(TAKEN),
                Some(_) if open.review_id == review_id => (),
                _ => return Answer::no(READ_FIRST),
            }
            if !open.run.allow_result {
                return Answer::no(NO_RESULT);
            }
            (open.review.clone(), Agent::named(&name), pid)
        };
        let submission = match submission(&result) {
            Ok(submission) => submission,
            Err(reason) => return self.refuse(app, &db, "The result has the wrong shape.", reason),
        };
        // This guard stays until the result is saved, so a stop or the end of time cannot fall in between.
        let authorize = || {
            let mut gate = self.timed(app);
            let still = gate
                .caller(Some(visitor))
                .is_some_and(|one| agent::connected(&one.socket))
                && gate.active().is_some_and(|open| {
                    open.reader == Some(visitor)
                        && open.review_id == review_id
                        && open.run.allow_result
                });
            anyhow::ensure!(still, Refusal::Expired);
            Ok(gate)
        };
        let recorded = db.record_run(&review, by, pid, submission, authorize);
        let (found, same, late) = match recorded {
            Ok(Recorded::New(found)) => (found, false, false),
            Ok(Recorded::Same(found)) => (found, true, false),
            Err(_) if matches!(db.holds(&review.source), Ok(false)) => {
                let mut gate = self.settled(app, &db);
                self.lose(app, &db, &mut gate);
                return Answer::no(ENDED);
            }
            Err(error) => match error.downcast_ref::<Refusal>() {
                Some(Refusal::Conflict) => match db.found(&review) {
                    Ok(Some(found)) => (found, true, true),
                    _ => return Answer::no(KEPT),
                },
                Some(Refusal::Expired) => return Answer::no(ENDED),
                Some(Refusal::Invalid { field, message }) => {
                    let kept = format!("The field {field} is wrong.");
                    let reason = format!("{kept} {message}");
                    return self.refuse(app, &db, &kept, reason);
                }
                _ => {
                    let reason = Error::from(error).message().to_owned();
                    return self.refuse(app, &db, &reason, reason.clone());
                }
            },
        };
        let mut gate = lock(&self.gate);
        if let Some(open) = &mut gate.open {
            open.run.result = Some(RunResult {
                same,
                found: found.clone(),
            });
            open.run.late = late;
            open.run.refused = None;
            let state = match found {
                Found::InsufficientEvidence { .. } => RunState::Nothing,
                _ => RunState::Done,
            };
            open.end(state, app.now());
            let closed = Closed {
                review_id: review_id.into(),
                reader: visitor,
                until: open.until,
                result: if late { Value::Null } else { result },
            };
            gate.closed = Some(closed);
        }
        self.save(app, &db, &mut gate);
        if late {
            Answer::no(KEPT)
        } else {
            Answer::yes(ACCEPTED)
        }
    }

    /// After a result was accepted, the same one is accepted again and a different one is only noted.
    fn repeated(
        &self,
        app: &App,
        db: &Library,
        gate: &mut Gate,
        visitor: u64,
        review_id: &str,
        result: &Value,
    ) -> Option<Answer> {
        let closed = gate
            .closed
            .as_ref()
            .filter(|closed| closed.reader == visitor && closed.review_id == review_id)?;
        let run = match &mut gate.open {
            Some(open) => &mut open.run,
            None => gate.last.as_mut()?,
        };
        if over(app, run, closed.until) {
            return Some(Answer::no(ENDED));
        }
        if closed.result == *result {
            return Some(Answer::yes(ACCEPTED));
        }
        if !run.late {
            run.late = true;
            let _ = db.update_run(run);
            self.tell(app);
        }
        Some(Answer::no(KEPT))
    }

    /// The library keeps only `kept`, which holds no word from the agent.
    fn refuse(&self, app: &App, db: &Library, kept: &str, reason: String) -> Answer {
        let mut gate = self.settled(app, db);
        let Some(open) = gate.active() else {
            return Answer::no(ENDED);
        };
        open.run.refused = Some(kept.into());
        open.fault = Some(reason.clone());
        let _ = db.update_run(&open.run);
        self.tell(app);
        let saved = reason.strip_suffix(NO_SAVE).unwrap_or(&reason).trim_end();
        Answer::no(format!(
            "{saved} {NO_SAVE} Correct the result and call submit_result again."
        ))
    }
}

/// The message of a wrong shape can repeat what the agent sent, so it is cut and made visible.
fn submission(result: &Value) -> Result<Submission, String> {
    let kind = result["kind"].as_str().unwrap_or_default();
    if !["ideas", "candidate", "note", "insufficient_evidence"].contains(&kind) {
        return Err("The kind must be ideas, candidate, note or insufficient_evidence.".into());
    }
    Submission::deserialize(result).map_err(|error| {
        let shown: String = error.to_string().escape_default().take(200).collect();
        format!("The result has the wrong shape: {shown}.")
    })
}

impl Desk for App {
    fn enter(&self, caller: Caller, pid: i32, socket: OwnedFd) -> Option<u64> {
        let db = lock(&self.store);
        let mut gate = lock(&self.runs.gate);
        if gate.visitors.len() >= VISITORS {
            return None;
        }
        gate.entered += 1;
        let id = gate.entered;
        let seen = Seen {
            at: self.now(),
            name: caller.name.clone(),
            version: caller.version.clone(),
        };
        let _ = db.see(Agent::named(&caller.name), &seen);
        gate.visitors.push(Visitor {
            id,
            caller,
            pid,
            socket,
        });
        self.runs.tell(self);
        Some(id)
    }

    fn answer(&self, visitor: u64, ask: Ask) -> Option<Answer> {
        match ask {
            Ask::Read => self.runs.read(self, visitor),
            Ask::Submit { review_id, result } => {
                Some(self.runs.submit(self, visitor, &review_id, result))
            }
        }
    }

    fn leave(&self, visitor: u64) {
        let db = lock(&self.store);
        let mut gate = self.runs.settled(self, &db);
        gate.visitors.retain(|one| one.id != visitor);
        if gate
            .closed
            .as_ref()
            .is_some_and(|one| one.reader == visitor)
        {
            gate.closed = None;
        }
        let now = self.now();
        if let Some(open) = gate.active() {
            if open.asking == Some(visitor) {
                open.asking = None;
            }
            if open.invited == Some(visitor) {
                open.invited = None;
            }
            if open.reader == Some(visitor) {
                open.end(RunState::Disconnected, now);
            }
        }
        self.runs.save(self, &db, &mut gate);
    }
}
