use super::{browsing::Reviews, runner, *};
use crate::{discover::Fetch, github, summary::Snapshot};
use axum::routing::post;
use needhound::schedule::{Consent, ProjectConsent, ProjectSource, ReviewedProject};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub(super) type Selector = dyn Fn(&str) -> Result<github::Target> + Send + Sync;
pub(super) type Clock = dyn Fn() -> i64 + Send + Sync;

const STALE: StatusCode = StatusCode::CONFLICT;
const SOURCES: &[&str] = &["git_hub"];

pub(super) struct Schedules {
    store: Store,
    fetch: Arc<Fetch>,
    select: Arc<Selector>,
    clock: Arc<Clock>,
    reviewed: Mutex<Vec<ReviewedProject>>,
    offers: Reviews<Plan>,
    drafts: Reviews<Draft>,
    runner: Mutex<Option<Arc<Run>>>,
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
    pub(super) fn new(
        store: Store,
        fetch: Arc<Fetch>,
        select: Arc<Selector>,
        clock: Arc<Clock>,
    ) -> Self {
        Self {
            store,
            fetch,
            select,
            clock,
            reviewed: Mutex::default(),
            offers: Reviews::new(),
            drafts: Reviews::new(),
            runner: Mutex::default(),
        }
    }

    pub(super) fn reviewed(&self, project: ReviewedProject) -> ApiResult<()> {
        let mut reviewed = self.reviewed.lock().map_err(|_| FAILURE)?;
        reviewed.retain(|prior| prior.id != project.id);
        reviewed.push(project);
        Ok(())
    }

    fn current(&self, db: &Library, id: &str) -> ApiResult<Option<ReviewedProject>> {
        let reviewed = self.reviewed.lock().map_err(|_| FAILURE)?;
        Ok(reviewed
            .iter()
            .find(|r| r.id == id && db.reviewed_schedule(r).is_ok())
            .cloned())
    }

    fn status(&self) -> ApiResult<Value> {
        let runner = self.runner.lock().map_err(|_| FAILURE)?;
        let Some(run) = runner.as_ref() else {
            return Ok(json!({"active":false}));
        };
        Ok(json!({
            "active": run.active.load(Ordering::SeqCst),
            "started": run.started,
            "failure": *run.failure.lock().map_err(|_| FAILURE)?,
        }))
    }
}

pub(super) fn routes(schedules: Arc<Schedules>) -> Router {
    Router::new()
        .route("/schedule", get(list))
        .route("/schedule/runner", put(runner))
        .route(
            "/schedule/review",
            put(review).post(enable).delete(cancel_review),
        )
        .route("/schedule/stop", post(stop))
        .route(
            "/schedule/pending",
            put(inspect).post(resolve).delete(cancel_draft),
        )
        .with_state(schedules)
}

async fn blocking<T: Send + 'static>(
    app: Arc<Schedules>,
    operation: impl FnOnce(&Schedules, &Library) -> ApiResult<T> + Send + 'static,
) -> ApiResult<Json<T>> {
    task::spawn_blocking(move || {
        let db = app.store.lock().map_err(|_| FAILURE)?;
        operation(&app, &db).map(Json)
    })
    .await
    .map_err(|_| FAILURE)?
}

async fn list(State(app): State<Arc<Schedules>>) -> ApiResult<Json<Value>> {
    blocking(app, |app, db| {
        let mut targets = vec![];
        for entry in db.activity().map_err(|_| FAILURE)? {
            let schedule = &entry["schedule"];
            let pending = schedule["pending"] == true;
            targets.push(match entry["project_id"].as_str() {
                Some(id) => {
                    let github = entry["github"] == true;
                    let reviewed = app.current(db, id)?;
                    json!({
                        "kind": Kind::Project, "target": id, "name": entry["name"],
                        "source": if github { "github" } else { "folder" },
                        "schedule": schedule, "runs": github,
                        "eligible": github && !pending && reviewed.is_some(),
                        "files": reviewed.map(|r| r.scope.files),
                    })
                }
                None => {
                    let complete = !entry["complete"].is_null() && entry["partial"].is_null();
                    json!({
                        "kind": Kind::Discover, "target": entry["name"], "name": entry["name"],
                        "source": "discover", "schedule": schedule, "runs": true,
                        "eligible": complete && !pending,
                    })
                }
            });
        }
        Ok(json!({"runner": app.status()?, "targets": targets, "now": (app.clock)()}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    active: bool,
}

async fn runner(
    State(app): State<Arc<Schedules>>,
    Json(switch): Json<Switch>,
) -> ApiResult<Json<Value>> {
    task::spawn_blocking(move || {
        let directory = app
            .store
            .lock()
            .map_err(|_| FAILURE)?
            .directory()
            .to_owned();
        let mut runner = app.runner.lock().map_err(|_| FAILURE)?;
        if let Some(run) = runner.take() {
            run.stop();
        }
        if switch.active {
            let db = private_library(&directory).map_err(|_| FAILURE)?;
            let run = Run::new((app.clock)() + 1);
            *runner = Some(run.clone());
            let (fetch, select, clock) = (app.fetch.clone(), app.select.clone(), app.clock.clone());
            std::thread::Builder::new()
                .name("needhound-schedules".into())
                .spawn(move || work(&db, &run, &*fetch, &*select, &*clock))
                .map_err(|_| FAILURE)?;
        }
        drop(runner);
        app.status().map(Json)
    })
    .await
    .map_err(|_| FAILURE)?
}

pub(super) fn work(db: &Library, run: &Run, fetch: &Fetch, select: &Selector, clock: &Clock) {
    let active = || run.active.load(Ordering::SeqCst);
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
        let result = runner::topic_tick(db, started, fetch, clock, interrupted).and_then(|()| {
            runner::sources_tick(db, Some(SOURCES), started, select, clock, interrupted)
        });
        if result.is_err() {
            if let Ok(mut failure) = run.failure.lock() {
                *failure = Some("Stopped after a local error. Check Activity, then start again.");
            }
            run.stop();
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
    State(app): State<Arc<Schedules>>,
    Json(choice): Json<Choice>,
) -> ApiResult<Json<Value>> {
    blocking(app, move |app, db| {
        let now = (app.clock)();
        let (version, plan, view) = match choice.kind {
            Kind::Discover => {
                let consent = db
                    .review_schedule(&choice.target, choice.hours, now)
                    .map_err(|_| STALE)?;
                let view = serde_json::to_value(&consent).map_err(|_| FAILURE)?;
                (consent.version, Plan::Topic(consent), view)
            }
            Kind::Project => {
                let reviewed = app.current(db, &choice.target)?.ok_or(STALE)?;
                if !matches!(reviewed.scope.source, ProjectSource::GitHub { .. }) {
                    return Err(STALE);
                }
                let consent = db
                    .review_project_schedule(&reviewed, choice.hours, now)
                    .map_err(|_| STALE)?;
                let view = serde_json::to_value(&consent).map_err(|_| FAILURE)?;
                (consent.version, Plan::Project(consent), view)
            }
        };
        if version != choice.version {
            return Err(STALE);
        }
        let nonce = app.offers.issue(choice.kind.key(&choice.target), plan)?;
        Ok(json!({"kind":choice.kind, "target":choice.target, "nonce":nonce, "consent":view}))
    })
    .await
}

async fn enable(
    State(app): State<Arc<Schedules>>,
    Json(ticket): Json<Ticket>,
) -> ApiResult<Json<()>> {
    blocking(app, move |app, db| {
        let plan = app.offers.take(&ticket.nonce)?;
        let now = (app.clock)();
        match (ticket.kind, plan) {
            (Kind::Discover, Plan::Topic(consent)) if consent.scope.topic == ticket.target => {
                db.enable_schedule(&consent, now)
            }
            (Kind::Project, Plan::Project(consent)) if consent.project.id == ticket.target => {
                db.enable_project(&consent, || now)
            }
            _ => return Err(STALE),
        }
        .map_err(|_| STALE)
    })
    .await
}

async fn cancel_review(
    State(app): State<Arc<Schedules>>,
    Json(ticket): Json<Ticket>,
) -> ApiResult<StatusCode> {
    app.offers.take(&ticket.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    kind: Kind,
    target: String,
    version: i64,
}

async fn stop(State(app): State<Arc<Schedules>>, Json(stop): Json<Target>) -> ApiResult<Json<()>> {
    blocking(app, move |_, db| {
        match stop.kind {
            Kind::Discover => db.stop_schedule(&stop.target, stop.version),
            Kind::Project => db.stop_project(&stop.target, stop.version),
        }
        .map_err(|_| STALE)
    })
    .await
}

async fn inspect(
    State(app): State<Arc<Schedules>>,
    Json(choice): Json<Target>,
) -> ApiResult<Json<Value>> {
    blocking(app, move |app, db| {
        let Target {
            kind,
            target,
            version,
        } = choice;
        let state = match kind {
            Kind::Discover => db.schedule(&target),
            Kind::Project => db.project_schedule(&target),
        }
        .map_err(|_| FAILURE)?;
        if !state.pending || state.version != version {
            return Err(STALE);
        }
        let view = match kind {
            Kind::Discover => {
                super::discover::view(db.pending_collection(&target, version).map_err(|_| STALE)?)
            }
            Kind::Project => {
                let draft = db.project_draft(&target, version).map_err(|_| STALE)?;
                let repository = match &draft.scope.source {
                    ProjectSource::GitHub { repository, .. } => Some(repository.clone()),
                    ProjectSource::Folder { .. } => None,
                };
                json!({"files":draft.scope.files, "facts":draft.facts, "commit":draft.commit, "repository":repository})
            }
        };
        let nonce = app.drafts.issue(
            kind.key(&target),
            Draft {
                kind,
                target: target.clone(),
                version,
            },
        )?;
        Ok(json!({"kind":kind, "target":target, "nonce":nonce, "version":version,
            "updated":state.updated, "view":view}))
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
    State(app): State<Arc<Schedules>>,
    Json(choice): Json<Resolution>,
) -> ApiResult<Json<Value>> {
    blocking(app, move |app, db| {
        let draft = app.drafts.take(&choice.nonce)?;
        if draft.kind != choice.kind || draft.target != choice.target {
            return Err(STALE);
        }
        let now = (app.clock)();
        if draft.kind == Kind::Discover {
            db.resolve_collection(&draft.target, draft.version, choice.keep, now)
                .map_err(|_| STALE)?;
            return Ok(Value::Null);
        }
        let resolved = db
            .resolve_project(&draft.target, draft.version, choice.keep, now)
            .map_err(|_| STALE)?;
        if !choice.keep {
            return Ok(Value::Null);
        }
        let github = match &resolved.scope.source {
            ProjectSource::GitHub {
                repository,
                repository_id,
                ..
            } => Some(json!({"repository":repository, "repository_id":repository_id.to_string(),
                "commit":resolved.commit})),
            ProjectSource::Folder { .. } => None,
        };
        let snapshot = Snapshot::new(resolved.scope.files, resolved.facts, vec![]);
        let context = crate::summary::Context {
            project_id: draft.target.clone(),
            draft: snapshot.draft.clone(),
        };
        let (_, key) = context
            .inputs(&snapshot.facts, github.is_some())
            .map_err(|_| FAILURE)?;
        let recorded = db.recorded(&draft.target, &key).map_err(|_| FAILURE)?;
        Ok(json!({"project_id":draft.target, "recorded":recorded, "snapshot":snapshot, "github":github}))
    })
    .await
}

async fn cancel_draft(
    State(app): State<Arc<Schedules>>,
    Json(ticket): Json<Ticket>,
) -> ApiResult<StatusCode> {
    app.drafts.take(&ticket.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}
