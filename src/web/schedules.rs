use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::{AtomicBool, Ordering},
    thread::JoinHandle,
    time::Duration,
};

use axum::routing::post;
use needhound::{
    Refusal,
    schedule::{Consent, ProjectConsent, ProjectSource, ReviewedProject},
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    approvals::Approvals,
    error::{BUSY, DISK_FULL, LOCAL, STALE},
    runner, *,
};
use crate::summary;

pub(super) struct Schedules {
    reviewed: Mutex<Vec<ReviewedProject>>,
    offers: Approvals<Plan>,
    drafts: Approvals<Draft>,
    runner: Mutex<Option<Arc<Run>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

pub(super) struct Run {
    active: AtomicBool,
    started: i64,
    failure: Mutex<Option<&'static str>>,
}

impl Run {
    pub(super) fn new(started: i64) -> Arc<Self> {
        Arc::new(Self {
            active: AtomicBool::new(true),
            started,
            failure: Mutex::default(),
        })
    }

    pub(super) fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub(super) fn failure(&self) -> Option<&'static str> {
        *lock(&self.failure)
    }

    fn fail(&self, db: &Library, error: Option<anyhow::Error>, now: i64) {
        let full = error.is_some_and(|error| Error::from(error).code == DISK_FULL.code);
        *lock(&self.failure) = Some(if full {
            "Your disk is full. Nothing else was read. Free some space, then turn schedules on again."
        } else {
            "NeedHound could not read or write its library. Nothing else was read. Turn schedules on to try again."
        });
        self.stop();
        // With a full disk this fails too. The next start of the runner tries it again.
        let _ = db.end_entries(now);
    }
}

enum Plan {
    Topic(Consent),
    Project(ProjectConsent),
}

struct Draft {
    kind: Kind,
    target: String,
    version: i64,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Discover,
    Project,
}

impl Kind {
    fn key(self, target: &str) -> String {
        match self {
            Kind::Discover => format!("discover:{target}"),
            Kind::Project => format!("project:{target}"),
        }
    }
}

impl Schedules {
    pub(super) fn new() -> Self {
        Self {
            reviewed: Mutex::default(),
            offers: Approvals::new(),
            drafts: Approvals::new(),
            runner: Mutex::default(),
            worker: Mutex::default(),
        }
    }

    pub(super) fn reviewed(&self, project: ReviewedProject) {
        let mut reviewed = lock(&self.reviewed);
        reviewed.retain(|prior| prior.id != project.id);
        reviewed.push(project);
    }

    /// Without a project it forgets every one and stops the runner.
    pub(super) fn forget(&self, project: Option<&str>) {
        lock(&self.reviewed).retain(|one| project.is_some_and(|id| one.id != id));
        if project.is_none()
            && let Some(run) = lock(&self.runner).take()
        {
            run.stop();
        }
    }

    pub(super) fn active(&self) -> bool {
        lock(&self.runner)
            .as_ref()
            .is_some_and(|run| run.active.load(Ordering::SeqCst))
    }

    pub(super) fn current(&self, db: &Library, id: &str) -> Option<ReviewedProject> {
        lock(&self.reviewed)
            .iter()
            .find(|r| r.id == id && db.reviewed_schedule(r).is_ok())
            .cloned()
    }

    pub(super) fn status(&self) -> Value {
        let runner = lock(&self.runner);
        let Some(run) = runner.as_ref() else {
            return json!({"active":false});
        };
        json!({
            "active": run.active.load(Ordering::SeqCst),
            "started": run.started,
            "failure": *lock(&run.failure),
        })
    }
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/public/schedule", get(list))
        .route("/public/schedule/runner", put(runner))
        .route(
            "/public/schedule/review",
            put(review).post(enable).delete(cancel_review),
        )
        .route("/public/schedule/stop", post(stop))
        .route(
            "/public/schedule/pending",
            put(inspect).post(resolve).delete(cancel_draft),
        )
        .with_state(app.clone())
}

async fn list(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    query(&app.clone(), move |db| {
        let mut targets = vec![];
        let projects = db.projects()?;
        let runner = app.schedules.status();
        let reading = db.reading()?;
        for mut entry in db.activity()? {
            let id = entry["project_id"].as_str().or(entry["name"].as_str());
            let running = runner["active"] == true && reading.iter().any(|r| Some(&**r) == id);
            entry["schedule"]["running"] = json!(running);
            let schedule = &entry["schedule"];
            let pending = schedule["pending"] == true;
            targets.push(match entry["project_id"].as_str() {
                Some(id) => {
                    let reviewed = app.schedules.current(db, id);
                    let project = projects.iter().find(|p| p["id"] == id).ok_or(LOCAL)?;
                    json!({
                        "mark": project["mark"], "root": project["root"], "state": project["state"],
                        "kind": Kind::Project, "target": id, "name": entry["name"],
                        "source": if entry["github"] == true { "github" } else { "folder" },
                        "schedule": schedule,
                        "eligible": !pending && reviewed.is_some(),
                        "files": reviewed.map(|r| r.scope.files),
                    })
                }
                None => {
                    let complete = !entry["complete"].is_null() && entry["partial"].is_null();
                    json!({
                        "kind": Kind::Discover, "target": entry["name"], "name": entry["name"],
                        "source": "discover", "schedule": schedule,
                        "eligible": complete && !pending,
                    })
                }
            });
        }
        Ok(json!({"runner": runner, "targets": targets, "now": app.now()}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    active: bool,
}

async fn runner(
    State(app): State<Arc<App>>,
    Input(switch): Input<Switch>,
) -> ApiResult<Json<Value>> {
    blocking(move || {
        let mut runner = lock(&app.schedules.runner);
        if let Some(run) = runner.take() {
            run.stop();
        }
        if switch.active {
            let db = private_library(&app.directory)?;
            let run = Run::new(app.now() + 1);
            *runner = Some(run.clone());
            let mut worker = lock(&app.schedules.worker);
            let before = worker.take();
            let app = app.clone();
            let thread = std::thread::Builder::new()
                .name("needhound-schedules".into())
                .spawn(move || {
                    // The last request of an earlier start may still be on its way.
                    before.map(JoinHandle::join);
                    let work = || work(&db, &run, &*app.fetch, &*app.select, &*app.clock);
                    if catch_unwind(AssertUnwindSafe(work)).is_err() {
                        run.fail(&db, None, app.now());
                    }
                    app.live.changed();
                });
            *worker = Some(thread.map_err(|_| LOCAL)?);
        }
        drop(runner);
        app.live.changed();
        Ok(Json(app.schedules.status()))
    })
    .await
}

pub(super) fn work(db: &Library, run: &Run, fetch: &Fetch, select: &Selector, clock: &Clock) {
    let active = || run.active.load(Ordering::SeqCst);
    if let Err(error) = db.end_entries(clock()) {
        return run.fail(db, Some(error), clock());
    }
    let mut started = run.started;
    let mut slept = runner::suspended();
    while active() {
        let current = runner::suspended();
        if current.abs_diff(slept) > Duration::from_millis(100) {
            started = clock() + 1;
        }
        slept = current;
        let interrupted =
            || !active() || runner::suspended().abs_diff(slept) > Duration::from_millis(100);
        let result = runner::topic_tick(db, started, fetch, clock, interrupted)
            .and_then(|()| runner::project_tick(db, started, select, clock, interrupted));
        if let Err(error) = result {
            run.fail(db, Some(error), clock());
        }
        for _ in 0..50 {
            if !active() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    kind: Kind,
    target: String,
    version: i64,
    hours: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    kind: Kind,
    target: String,
    nonce: String,
}

async fn review(
    State(app): State<Arc<App>>,
    Input(choice): Input<Choice>,
) -> ApiResult<Json<Value>> {
    query(&app.clone(), move |db| {
        let now = app.now();
        let (version, plan, view) = match choice.kind {
            Kind::Discover => {
                let consent = db.review_schedule(&choice.target, choice.hours, now)?;
                let view = serde_json::to_value(&consent).map_err(|_| LOCAL)?;
                (consent.version, Plan::Topic(consent), view)
            }
            Kind::Project => {
                let reviewed = app
                    .schedules
                    .current(db, &choice.target)
                    .ok_or(BUSY.because("Read this project once first."))?;
                let consent = db.review_project_schedule(&reviewed, choice.hours, now)?;
                let view = serde_json::to_value(&consent).map_err(|_| LOCAL)?;
                (consent.version, Plan::Project(consent), view)
            }
        };
        if version != choice.version {
            return Err(STALE);
        }
        let nonce = app
            .schedules
            .offers
            .issue(choice.kind.key(&choice.target), plan)?;
        Ok(json!({"kind":choice.kind, "target":choice.target, "nonce":nonce, "consent":view}))
    })
    .await
}

async fn enable(State(app): State<Arc<App>>, Input(ticket): Input<Ticket>) -> ApiResult<Json<()>> {
    query(&app.clone(), move |db| {
        let plan = app.schedules.offers.take(&ticket.nonce)?;
        let now = app.now();
        match (ticket.kind, plan) {
            (Kind::Discover, Plan::Topic(consent)) if consent.scope.topic == ticket.target => {
                db.enable_schedule(&consent, now)?;
            }
            (Kind::Project, Plan::Project(consent)) if consent.project.id == ticket.target => {
                db.enable_project(&consent, || now)?;
            }
            _ => return Err(STALE),
        }
        Ok(())
    })
    .await
}

async fn cancel_review(
    State(app): State<Arc<App>>,
    Input(ticket): Input<Ticket>,
) -> ApiResult<StatusCode> {
    app.schedules.offers.take(&ticket.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    kind: Kind,
    target: String,
    version: i64,
}

async fn stop(State(app): State<Arc<App>>, Input(stop): Input<Target>) -> ApiResult<Json<()>> {
    query(&app, move |db| {
        match stop.kind {
            Kind::Discover => db.stop_schedule(&stop.target, stop.version)?,
            Kind::Project => db.stop_project(&stop.target, stop.version)?,
        }
        Ok(())
    })
    .await
}

async fn inspect(
    State(app): State<Arc<App>>,
    Input(choice): Input<Target>,
) -> ApiResult<Json<Value>> {
    query(&app.clone(), move |db| {
        let Target {
            kind,
            target,
            version,
        } = choice;
        let state = match kind {
            Kind::Discover => db.schedule(&target)?,
            Kind::Project => db.project_schedule(&target)?,
        };
        if !state.pending {
            return Err(Refusal::AlreadyReviewed.into());
        }
        if state.version != version {
            return Err(STALE);
        }
        let mut changed = None;
        let view = match kind {
            Kind::Discover => {
                let pages = db.pending_collection(&target, version)?;
                let new = db.new_reports(&target, &pages)?;
                let new: Vec<_> = new.iter().map(|report| report.id.clone()).collect();
                let mut view = super::discover::view(pages);
                view["new"] = json!(new);
                view
            }
            Kind::Project => {
                let draft = db.project_draft(&target, version)?;
                changed = draft.changed;
                let (repository, root) = match &draft.scope.source {
                    ProjectSource::GitHub { repository, .. } => (Some(repository), None),
                    ProjectSource::Folder { root, .. } => (None, Some(root)),
                };
                json!({"files":draft.scope.files, "facts":draft.facts, "commit":draft.commit,
                    "repository":repository, "root":root})
            }
        };
        let nonce = app.schedules.drafts.issue(
            kind.key(&target),
            Draft {
                kind,
                target: target.clone(),
                version,
            },
        )?;
        Ok(
            json!({"kind":kind, "target":target, "nonce":nonce, "version":version,
            "updated":state.updated, "changed":changed, "view":view}),
        )
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolution {
    kind: Kind,
    target: String,
    nonce: String,
    keep: bool,
}

async fn resolve(
    State(app): State<Arc<App>>,
    Input(choice): Input<Resolution>,
) -> ApiResult<Json<Value>> {
    query(&app.clone(), move |db| {
        let draft = app.schedules.drafts.take(&choice.nonce)?;
        if draft.kind != choice.kind || draft.target != choice.target {
            return Err(STALE);
        }
        let now = app.now();
        if draft.kind == Kind::Discover {
            db.resolve_collection(&draft.target, draft.version, choice.keep, now)?;
            return Ok(Value::Null);
        }
        let resolved = db.resolve_project(&draft.target, draft.version, choice.keep, now)?;
        if !choice.keep {
            return Ok(Value::Null);
        }
        let github = match &resolved.scope.source {
            ProjectSource::GitHub {
                repository,
                repository_id,
                ..
            } => Some(
                json!({"repository":repository, "repository_id":repository_id.to_string(),
                "commit":resolved.commit}),
            ),
            ProjectSource::Folder { .. } => None,
        };
        let key = summary::earlier_key(&draft.target, &resolved.facts, github.is_some())
            .map_err(|_| LOCAL)?;
        let recorded = db.recorded(&draft.target, &key)?;
        Ok(
            json!({"project_id":draft.target, "recorded":recorded, "github":github,
            "snapshot":{"used":resolved.scope.files, "skipped":[], "facts":resolved.facts}}),
        )
    })
    .await
}

async fn cancel_draft(
    State(app): State<Arc<App>>,
    Input(ticket): Input<Ticket>,
) -> ApiResult<StatusCode> {
    app.schedules.drafts.take(&ticket.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}
