use super::*;
use crate::summary::Snapshot;
use crate::web::{
    query,
    runner::{boot, now},
};
use axum::{extract::DefaultBodyLimit, routing::put};
use needhound::{
    GitHubRevision,
    schedule::{ProjectConsent, ReviewedProject},
};
use serde_json::json;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Settings {
    pub(super) reviewed: Option<ReviewedProject>,
    offer: Option<(ReviewOffer, Duration)>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewOffer {
    nonce: String,
    consent: ProjectConsent,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    version: i64,
    hours: i64,
    files: Vec<String>,
}

const STALE: StatusCode = StatusCode::CONFLICT;

pub(super) fn routes() -> Router<Arc<Project>> {
    Router::new()
        .route("/project/schedule", get(state))
        .route("/project/schedule/{version}", axum::routing::delete(stop))
        .route(
            "/project/schedule/review",
            put(review)
                .post(enable)
                .delete(cancel)
                .layer(DefaultBodyLimit::max(16384)),
        )
}

fn linked(project: &Project) -> ApiResult<(String, crate::web::Store)> {
    let link = project.link.lock().map_err(|_| FAILURE)?;
    let link = link.as_ref().ok_or(STALE)?;
    Ok((link.id.clone(), link.library.clone()))
}

async fn state(State(project): State<Arc<Project>>) -> ApiResult<Json<Value>> {
    let (_, store) = linked(&project)?;
    query(store, move |db| {
        let settings = project.schedule.lock().map_err(|_| FAILURE)?;
        let reviewed = settings.reviewed.as_ref().ok_or(STALE)?;
        let state = db.reviewed_schedule(reviewed).map_err(|_| STALE)?;
        Ok(json!({"schedule":state,"scope":reviewed.scope}))
    })
    .await
}

async fn review(
    State(project): State<Arc<Project>>,
    Json(choice): Json<Choice>,
) -> ApiResult<Json<ReviewOffer>> {
    let (_, store) = linked(&project)?;
    query(store, move |db| {
        let mut settings = project.schedule.lock().map_err(|_| FAILURE)?;
        let reviewed = settings.reviewed.as_ref().ok_or(STALE)?;
        let consent = db
            .review_project_schedule(reviewed, choice.hours, now())
            .map_err(|_| STALE)?;
        if choice.version != consent.version || choice.files != reviewed.scope.files {
            return Err(STALE);
        }
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| FAILURE)?;
        let offer = ReviewOffer {
            consent,
            nonce: format!("{:032x}", u128::from_be_bytes(bytes)),
        };
        settings.offer = Some((offer.clone(), boot()));
        Ok(offer)
    })
    .await
}

async fn cancel(
    State(project): State<Arc<Project>>,
    Json(offer): Json<ReviewOffer>,
) -> ApiResult<StatusCode> {
    let mut settings = project.schedule.lock().map_err(|_| FAILURE)?;
    if settings
        .offer
        .as_ref()
        .is_some_and(|(prior, _)| prior == &offer)
    {
        settings.offer = None
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn enable(
    State(project): State<Arc<Project>>,
    Json(offer): Json<ReviewOffer>,
) -> ApiResult<Json<()>> {
    let (_, store) = linked(&project)?;
    query(store, move |db| {
        let mut settings = project.schedule.lock().map_err(|_| FAILURE)?;
        if !settings.offer.as_ref().is_some_and(|(prior, issued)| {
            prior == &offer && boot() - *issued < Duration::from_secs(300)
        }) {
            return Err(STALE);
        }
        settings.offer = None;
        db.enable_project(&offer.consent, now).map_err(|_| STALE)
    })
    .await
}

async fn stop(
    State(project): State<Arc<Project>>,
    axum::extract::Path(version): axum::extract::Path<i64>,
) -> ApiResult<Json<()>> {
    let (id, store) = linked(&project)?;
    query(store, move |db| {
        db.stop_project(&id, version).map_err(|_| STALE)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolution {
    version: i64,
    keep: bool,
}

pub(in crate::web) fn draft(host: &str, id: &str, directory: PathBuf) -> Result<Router> {
    let db = private_library(&directory)?;
    let state = db.project_schedule(id)?;
    ensure!(
        state.pending,
        "No pending summary for this project. Check Activity."
    );
    let draft = db.project_draft(id, state.version)?;
    let (mode, github) = match &draft.scope.source {
        ProjectSource::Folder { .. } => ("folder", None),
        ProjectSource::GitHub {
            repository_id,
            repository,
            ..
        } => (
            "github",
            Some(GitHubRevision {
                repository_id: *repository_id,
                repository: repository.clone(),
                commit: draft
                    .commit
                    .ok_or_else(|| anyhow::anyhow!("Missing commit"))?,
            }),
        ),
    };
    let link = Link {
        id: id.into(),
        started: draft.started,
        facts: draft.facts.clone(),
        github,
        library: Arc::new(Mutex::new(db)),
    };
    let snapshot = Snapshot::new(draft.scope.files.clone(), draft.facts, vec![]);
    let preview = Preview {
        project_id: Some(id.into()),
        recorded: link.recorded(&snapshot.draft)?,
        snapshot,
    };
    let view = json!({"scheduled":preview,"version":state.version,"scope":draft.scope,"github":link.github,"updated":state.updated});
    let project = Project {
        review: Mutex::default(),
        directory,
        link: Mutex::default(),
        offer: Slot::default(),
        schedule: Mutex::default(),
    };
    let store = link.library.clone();
    let id = link.id.clone();
    let pending = Arc::new(Mutex::new(Some(link)));
    let actions = get(move || async move {
        query(store, move |db| {
            let current = db.project_schedule(&id).map_err(|_| FAILURE)?;
            if !current.pending || current.version != state.version {
                return Err(StatusCode::GONE);
            }
            Ok(view)
        })
        .await
    })
    .post(
        move |State(project): State<Arc<Project>>, Json(choice): Json<Resolution>| async move {
            task::spawn_blocking(move || {
                if choice.version != state.version {
                    return Err(STALE);
                }
                let link = pending.lock().map_err(|_| FAILURE)?.take().ok_or(STALE)?;
                link.library
                    .lock()
                    .map_err(|_| FAILURE)?
                    .resolve_project(&link.id, choice.version, choice.keep, now())
                    .map_err(|_| STALE)?;
                if choice.keep {
                    *project.link.lock().map_err(|_| FAILURE)? = Some(link)
                }
                Ok(Json(()))
            })
            .await
            .map_err(|_| FAILURE)?
        },
    );
    project_page(
        host,
        project,
        Router::new().route("/project", actions),
        mode,
    )
}
