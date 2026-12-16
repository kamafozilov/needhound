use super::*;
use crate::{
    discover::{Fetch, collect},
    public,
};
use needhound::discover::PublicScope;
use needhound::discover::{Assessment, Collection, Page, Search};
use needhound::schedule::Consent;
use serde::Serialize;
use serde_json::{Value, json};

pub(super) mod schedule;
pub(crate) use schedule::run_schedules;

struct Discover {
    store: Store,
    review: Mutex<Option<Plan>>,
    schedule: Mutex<Option<(schedule::Offer, std::time::Duration)>>,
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
    let store = Arc::new(Mutex::new(library));
    let api = Router::new()
        .route(
            "/discover",
            get(topics).put(review).post(approve).delete(cancel),
        )
        .route("/discover/{topic}", get(open))
        .merge(schedule::routes())
        .route("/discover/{reference}/decision", get(decision))
        .route(
            "/discover/agent/check",
            put(assess).layer(DefaultBodyLimit::max(4096)),
        )
        .with_state(Arc::new(Discover {
            store: store.clone(),
            review: Mutex::default(),
            schedule: Mutex::default(),
            fetch,
        }))
        .nest(
            "/discover/agent",
            sharing::router(store, sharing::Scope::Discover),
        );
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
        let schedule = db.schedule(&topic).map_err(|_| FAILURE)?;
        Ok(json!({
            "schedule":schedule,
            "topic": topic, "revision":search.revision, "unchanged": search.unchanged, "analyses":analyses,
            "partial": search.partial.map(view), "complete": search.complete.map(view)
        }))
    })
    .await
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
    let scope = PublicScope::new(&topic).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    query(app.store.clone(), move |db| {
        if db.schedule(&topic).map_err(|_| FAILURE)?.pending {
            return Err(StatusCode::CONFLICT);
        }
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
            query: Collection::needs(&pages.github).then_some(scope.query),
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
        let _lock = store()?
            .collection_lock(&plan.topic)
            .map_err(|_| FAILURE)?
            .ok_or(StatusCode::CONFLICT)?;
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
        if plan.query.is_some() {
            pages.github = None;
        }
        if plan.ask {
            pages.ask = None;
        }
        store()?
            .checkpoint(&plan.topic, revision, &pages)
            .map_err(|_| StatusCode::CONFLICT)?;
        revision += 1;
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
