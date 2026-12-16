use super::*;
use crate::web::runner::{boot, now};
use axum::routing::post;
use jiff::Timestamp;
use std::time::Duration;

pub(in crate::web) fn tick(
    db: &Library,
    started: i64,
    fetch: &Fetch,
    clock: impl Fn() -> i64,
    interrupted: impl Fn() -> bool,
) -> Result<()> {
    for topic in db.due_topics(clock())? {
        if interrupted() {
            break;
        }
        let Some(job) = db.claim_topic_at(&topic, started, &clock)? else {
            continue;
        };
        let claimed = boot();
        let checked = |endpoint, path: &str| {
            if !db.current_job(&job, clock()).unwrap_or(false)
                || interrupted()
                || boot() - claimed >= Duration::from_secs(180)
            {
                return Err(public::Error::Unavailable);
            }
            fetch(endpoint, path)
        };
        let read = |github| {
            let mut page = collect(&checked, &topic, github);
            page.checked = Timestamp::from_second(clock())?.to_string();
            Ok::<_, anyhow::Error>(page)
        };
        let github = read(true)?;
        let ask = if github.error.is_none() {
            Some(read(false)?)
        } else {
            None
        };
        let pages = Collection {
            github: Some(github),
            ask,
        };
        if interrupted() {
            break;
        }
        db.finish_topic_at(job, pages, || {
            (!interrupted() && boot() - claimed < Duration::from_secs(180)).then(&clock)
        })?;
    }
    Ok(())
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offer {
    nonce: String,
    consent: Consent,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    topic: String,
    hours: i64,
    version: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Stop,
    Keep,
    Discard,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    topic: String,
    version: i64,
    action: Action,
}

pub(super) fn routes() -> Router<Arc<Discover>> {
    Router::new()
        .route("/discover/schedule/list", get(list))
        .route(
            "/discover/schedule/review",
            put(review).post(enable).delete(cancel),
        )
        .route("/discover/schedule/change", post(change))
        .route("/discover/schedule/draft/{topic}/{version}", get(draft))
}

async fn list(State(app): State<Arc<Discover>>) -> ApiResult<Json<Vec<Value>>> {
    query(app.store.clone(), |db| {
        db.topics()
            .map_err(|_| FAILURE)?
            .into_iter()
            .map(|topic| {
                let schedule = db.schedule(&topic).map_err(|_| FAILURE)?;
                let partial = db.search(&topic).map_err(|_| FAILURE)?.partial.is_some();
                Ok(json!({"topic":topic,"schedule":schedule,"partial":partial}))
            })
            .collect()
    })
    .await
}

async fn review(
    State(app): State<Arc<Discover>>,
    Json(choice): Json<Choice>,
) -> ApiResult<Json<Offer>> {
    query(app.store.clone(), move |db| {
        let consent = db
            .review_schedule(&choice.topic, choice.hours, now())
            .map_err(|_| StatusCode::CONFLICT)?;
        if consent.version != choice.version {
            return Err(StatusCode::CONFLICT);
        }
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| FAILURE)?;
        let nonce = format!("{:032x}", u128::from_be_bytes(bytes));
        let offer = Offer { nonce, consent };
        *app.schedule.lock().map_err(|_| FAILURE)? = Some((offer.clone(), boot()));
        Ok(offer)
    })
    .await
}

async fn cancel(
    State(app): State<Arc<Discover>>,
    Json(offer): Json<Offer>,
) -> ApiResult<StatusCode> {
    let mut slot = app.schedule.lock().map_err(|_| FAILURE)?;
    if slot.as_ref().is_some_and(|(prior, _)| prior == &offer) {
        slot.take();
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn enable(State(app): State<Arc<Discover>>, Json(offer): Json<Offer>) -> ApiResult<Json<()>> {
    query(app.store.clone(), move |db| {
        let mut slot = app.schedule.lock().map_err(|_| FAILURE)?;
        if !slot.as_ref().is_some_and(|(prior, issued)| {
            prior == &offer && boot() - *issued < Duration::from_secs(300)
        }) {
            return Err(StatusCode::CONFLICT);
        }
        slot.take();
        db.enable_schedule(&offer.consent, now())
            .map_err(|_| StatusCode::CONFLICT)
    })
    .await
}

async fn change(
    State(app): State<Arc<Discover>>,
    Json(change): Json<Change>,
) -> ApiResult<Json<()>> {
    query(app.store.clone(), move |db| {
        let Change {
            topic,
            version,
            action,
        } = change;
        match action {
            Action::Stop => db.stop_schedule(&topic, version),
            Action::Keep | Action::Discard => {
                db.resolve_collection(&topic, version, matches!(action, Action::Keep), now())
            }
        }
        .map_err(|_| StatusCode::CONFLICT)
    })
    .await
}

async fn draft(
    State(app): State<Arc<Discover>>,
    Path((topic, version)): Path<(String, i64)>,
) -> ApiResult<Json<Value>> {
    query(app.store.clone(), move |db| {
        db.pending_collection(&topic, version)
            .map(view)
            .map_err(|_| StatusCode::CONFLICT)
    })
    .await
}
