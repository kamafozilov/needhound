use super::*;
use crate::{
    agent::{AnalysisOffer, Approval, Status},
    discover::{Fetch, collect, query as github_query},
    public,
};
use needhound::discover::{Assessment, Collection, Page, Search, Selection};
use serde::Serialize;
use serde_json::{Value, json};

struct Discover {
    store: Store,
    review: Mutex<Option<Plan>>,
    offer: Mutex<Option<AnalysisOffer>>,
    fetch: Box<Fetch>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    topic: String,
    retry: bool,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Plan {
    topic: String,
    revision: i64,
    retry: bool,
    ask: bool,
    query: Option<String>,
}

pub(super) fn router(host: &str, library: Library) -> Result<Router> {
    with_sources(host, library, Box::new(public::anonymous()))
}

pub(super) fn with_sources(host: &str, library: Library, fetch: Box<Fetch>) -> Result<Router> {
    let api = Router::new()
        .route(
            "/discover",
            get(topics).put(review).post(approve).delete(cancel),
        )
        .route("/discover/{topic}", get(open))
        .route("/discover/{reference}/decision", get(decision))
        .route(
            "/discover/agent/share",
            get(status)
                .post(prepare)
                .put(release)
                .delete(revoke)
                .layer(DefaultBodyLimit::max(16384)),
        )
        .route(
            "/discover/agent/return",
            put(allow_return).layer(DefaultBodyLimit::max(16384)),
        )
        .route(
            "/discover/agent/check",
            put(assess).layer(DefaultBodyLimit::max(4096)),
        )
        .with_state(Arc::new(Discover {
            store: Arc::new(Mutex::new(library)),
            review: Mutex::default(),
            offer: Mutex::default(),
            fetch,
        }));
    application(
        host,
        api,
        include_str!("../../web/discover.html"),
        include_str!("../../web/discover.js"),
    )
}

async fn topics(State(app): State<Arc<Discover>>) -> ApiResult<Json<Vec<String>>> {
    query(app.store.clone(), |db| db.topics().map_err(|_| FAILURE)).await
}

async fn decision(
    State(app): State<Arc<Discover>>,
    Path(reference): Path<String>,
) -> ApiResult<Json<String>> {
    query(app.store.clone(), move |db| {
        db.discover_decision(&reference)
            .map_err(|_| FAILURE)?
            .ok_or(StatusCode::NOT_FOUND)
    })
    .await
}

fn view(collection: Collection) -> Value {
    let status =
        |p: &Page| json!({"checked": p.checked, "error": p.error, "count": p.reports.len()});
    json!({
        "ask": collection.ask.as_ref().map(status),
        "github": collection.github.as_ref().map(status),
        "leads": collection.leads()
    })
}

async fn open(
    State(app): State<Arc<Discover>>,
    Path(topic): Path<String>,
) -> ApiResult<Json<Value>> {
    query(app.store.clone(), move |db| {
        let search = db.search(&topic).map_err(|_| FAILURE)?;
        if search.revision == 0 {
            return Err(StatusCode::NOT_FOUND);
        }
        let analyses = db.analyses(&topic, &search).map_err(|_| FAILURE)?;
        Ok(json!({
            "topic": topic, "revision":search.revision, "unchanged": search.unchanged, "analyses":analyses,
            "partial": search.partial.map(view), "complete": search.complete.map(view)
        }))
    })
    .await
}

async fn status(State(app): State<Arc<Discover>>) -> ApiResult<Json<Option<Status>>> {
    Ok(Json(
        app.offer
            .lock()
            .map_err(|_| FAILURE)?
            .as_ref()
            .map(AnalysisOffer::status),
    ))
}

async fn prepare(
    State(app): State<Arc<Discover>>,
    Json(selection): Json<Selection>,
) -> ApiResult<Json<Value>> {
    query(app.store.clone(), move |db| {
        let reviewed = db
            .review_reports(selection)
            .map_err(|_| StatusCode::CONFLICT)?;
        if let Some(reference) = db.previous_analysis(&reviewed).map_err(|_| FAILURE)? {
            return Ok(json!({"reference":reference}));
        }
        let mut slot = app.offer.lock().map_err(|_| FAILURE)?;
        if slot.is_some() {
            return Err(StatusCode::CONFLICT);
        }
        let offer = AnalysisOffer::new(app.store.clone(), reviewed).map_err(|_| FAILURE)?;
        let preview = json!({"offer":offer.status(),"context":offer.preview()});
        *slot = Some(offer);
        Ok(preview)
    })
    .await
}

async fn release(
    State(app): State<Arc<Discover>>,
    Json(approval): Json<Approval<Value>>,
) -> ApiResult<Json<Status>> {
    grant(app, approval, false).await
}

async fn allow_return(
    State(app): State<Arc<Discover>>,
    Json(approval): Json<Approval<Value>>,
) -> ApiResult<Json<Status>> {
    grant(app, approval, true).await
}

async fn grant(
    app: Arc<Discover>,
    approval: Approval<Value>,
    returning: bool,
) -> ApiResult<Json<Status>> {
    query(app.store.clone(), move |db| {
        let slot = app.offer.lock().map_err(|_| FAILURE)?;
        let offer = slot.as_ref().ok_or(StatusCode::GONE)?;
        offer
            .approve(db, approval, returning)
            .map_err(|_| StatusCode::CONFLICT)?;
        Ok(offer.status())
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revocation {
    channel: String,
}

async fn revoke(
    State(app): State<Arc<Discover>>,
    Json(request): Json<Revocation>,
) -> ApiResult<StatusCode> {
    let mut slot = app.offer.lock().map_err(|_| FAILURE)?;
    if slot.as_ref().ok_or(StatusCode::GONE)?.status().channel != request.channel {
        return Err(StatusCode::CONFLICT);
    }
    slot.take();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    topic: String,
    revision: i64,
    reference: String,
    assessment: Assessment,
}

async fn assess(
    State(app): State<Arc<Discover>>,
    Json(check): Json<Check>,
) -> ApiResult<StatusCode> {
    task::spawn_blocking(move || {
        app.store
            .lock()
            .map_err(|_| FAILURE)?
            .assess(
                &check.topic,
                check.revision,
                &check.reference,
                check.assessment,
            )
            .map_err(|_| StatusCode::CONFLICT)?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
    .map_err(|_| FAILURE)?
}

async fn review(
    State(app): State<Arc<Discover>>,
    Json(request): Json<Request>,
) -> ApiResult<Json<Plan>> {
    let Request { topic, retry } = request;
    if topic.len() > 64
        || !topic.bytes().any(|b| b.is_ascii_alphanumeric())
        || !topic
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" -".contains(&b))
        || topic.trim() != topic
        || topic.contains("  ")
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    query(app.store.clone(), move |db| {
        let Search {
            revision, partial, ..
        } = db.search(&topic).map_err(|_| FAILURE)?;
        let pages = if retry {
            partial.ok_or(StatusCode::CONFLICT)?
        } else {
            Collection::default()
        };
        let plan = Plan {
            ask: Collection::needs(&pages.ask),
            query: Collection::needs(&pages.github).then(|| github_query(&topic)),
            topic,
            revision,
            retry,
        };
        *app.review.try_lock().map_err(|_| StatusCode::CONFLICT)? = Some(plan.clone());
        Ok(plan)
    })
    .await
}

async fn cancel(State(app): State<Arc<Discover>>, Json(plan): Json<Plan>) -> ApiResult<StatusCode> {
    let mut pending = app.review.try_lock().map_err(|_| StatusCode::CONFLICT)?;
    if pending.as_ref() == Some(&plan) {
        pending.take();
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn approve(
    State(app): State<Arc<Discover>>,
    Json(plan): Json<Plan>,
) -> ApiResult<StatusCode> {
    task::spawn_blocking(move || {
        let mut review = app.review.try_lock().map_err(|_| StatusCode::CONFLICT)?;
        if review.take().as_ref() != Some(&plan) {
            return Err(StatusCode::CONFLICT);
        }
        let store = || app.store.lock().map_err(|_| FAILURE);
        let search = store()?.search(&plan.topic).map_err(|_| FAILURE)?;
        if search.revision != plan.revision {
            return Err(StatusCode::CONFLICT);
        }
        let mut pages = if plan.retry {
            search.partial.ok_or(StatusCode::CONFLICT)?
        } else {
            Collection::default()
        };
        let mut revision = plan.revision;
        for github in [true, false] {
            let page = if github {
                &mut pages.github
            } else {
                &mut pages.ask
            };
            if Collection::needs(page) {
                *page = Some(collect(&app.fetch, &plan.topic, github));
                store()?
                    .checkpoint(&plan.topic, revision, &pages)
                    .map_err(|_| FAILURE)?;
                revision += 1;
            }
        }
        Ok(StatusCode::NO_CONTENT)
    })
    .await
    .map_err(|_| FAILURE)?
}
