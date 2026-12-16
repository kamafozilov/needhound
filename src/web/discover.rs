use super::*;
use crate::{
    discover::{Fetch, collect, query as github_query},
    public,
};
use needhound::discover::{Collection, Page, Search};
use serde::Serialize;
use serde_json::{Value, json};

struct Discover {
    store: Store,
    review: Mutex<Option<Plan>>,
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
        .with_state(Arc::new(Discover {
            store: Arc::new(Mutex::new(library)),
            review: Mutex::default(),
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
        Ok(json!({
            "topic": topic, "unchanged": search.unchanged,
            "partial": search.partial.map(view), "complete": search.complete.map(view)
        }))
    })
    .await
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
