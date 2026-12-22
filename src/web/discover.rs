use needhound::{
    discover::{Assessment, Collection, Page, PublicScope, Search},
    packet::{Placed, TargetKind},
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    approvals::Approvals,
    error::{BUSY, PENDING_REVIEW, STALE, not_built},
    state::{Collecting, Stage, Stages},
    *,
};
use crate::discover::collect;

struct Discover {
    app: Arc<App>,
    reviews: Approvals<Plan>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    topic: String,
    #[serde(default)]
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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    nonce: String,
    plan: Plan,
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route(
            "/public/discover",
            get(topics).put(review).post(approve).delete(cancel),
        )
        .route("/public/discover/{topic}", get(open))
        .route(
            "/public/discover/{topic}/stop",
            axum::routing::post(not_built),
        )
        .route(
            "/public/discover/{topic}/{reference}/check",
            put(assess).layer(DefaultBodyLimit::max(4096)),
        )
        .with_state(Arc::new(Discover {
            app: app.clone(),
            reviews: Approvals::new(),
        }))
}

async fn topics(State(desk): State<Arc<Discover>>) -> ApiResult<Json<Vec<Value>>> {
    query(&desk.app, |db| Ok(db.topic_list()?)).await
}

pub(super) fn view(collection: Collection) -> Value {
    let status =
        |p: &Page| json!({"checked": p.checked, "error": p.error, "count": p.reports.len()});
    json!({
        "ask": collection.ask.as_ref().map(status),
        "github": collection.github.as_ref().map(status),
        "leads": collection.leads()
    })
}

async fn open(
    State(desk): State<Arc<Discover>>,
    Path(topic): Path<String>,
) -> ApiResult<Json<Value>> {
    let stage = desk.app.live.stages(&topic);
    query(&desk.app, move |db| {
        let search = db.search(&topic)?;
        if search.revision == 0 {
            return Err(NOT_FOUND.because("This topic is not in your library."));
        }
        let analyses = db.analyses(&topic, &search)?;
        let schedule = db.schedule(&topic)?;
        Ok(json!({
            "topic": topic, "revision": search.revision, "unchanged": search.unchanged,
            "schedule": schedule, "analyses": analyses, "stage": stage,
            "stopped": null, "interrupted": null,
            "partial": search.partial.map(view), "complete": search.complete.map(view)
        }))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    revision: i64,
    assessment: Assessment,
}

async fn assess(
    State(desk): State<Arc<Discover>>,
    Path((topic, reference)): Path<(String, String)>,
    Input(check): Input<Check>,
) -> ApiResult<Json<Placed>> {
    let now = desk.app.now();
    query(&desk.app, move |db| {
        let text = match &check.assessment {
            Assessment::Supported { .. } => "You confirmed the gap. It became an idea",
            Assessment::Solved { .. } => "You found that this is already solved",
            Assessment::InsufficientEvidence { .. } => "You found too little evidence",
        };
        let placed = db.assess(&topic, check.revision, &reference, check.assessment)?;
        let event = db.begin_event("check", (TargetKind::Topic, &topic), None, now)?;
        db.end_event(event, "done", text, now)?;
        Ok(placed)
    })
    .await
}

async fn review(
    State(desk): State<Arc<Discover>>,
    Input(Request { topic, retry }): Input<Request>,
) -> ApiResult<Json<Ticket>> {
    let scope = PublicScope::new(&topic)?;
    query(&desk.app.clone(), move |db| {
        if db.schedule(&topic)?.pending {
            return Err(PENDING_REVIEW);
        }
        let Search {
            revision, partial, ..
        } = db.search(&topic)?;
        let pages = if retry {
            partial.ok_or(STALE)?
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
        let nonce = desk.reviews.issue(plan.topic.clone(), plan.clone())?;
        Ok(Ticket { nonce, plan })
    })
    .await
}

async fn cancel(
    State(desk): State<Arc<Discover>>,
    Input(ticket): Input<Ticket>,
) -> ApiResult<StatusCode> {
    desk.reviews.take(&ticket.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn approve(
    State(desk): State<Arc<Discover>>,
    Input(ticket): Input<Ticket>,
) -> ApiResult<StatusCode> {
    blocking(move || {
        let plan = desk.reviews.take(&ticket.nonce)?;
        if plan != ticket.plan {
            return Err(STALE);
        }
        let app = &desk.app;
        let mut db = lock(&app.store);
        let _lock = db.collection_lock(&plan.topic)?.ok_or(BUSY)?;
        let search = db.search(&plan.topic)?;
        if search.revision != plan.revision {
            return Err(STALE);
        }
        let pages = if plan.retry {
            search.partial.ok_or(STALE)?
        } else {
            Collection::default()
        };
        let out = plan
            .query
            .is_some()
            .then(|| json!({"left":"GitHub", "what":format!("The words “{}”", plan.topic)}));
        let target = (TargetKind::Topic, plan.topic.as_str());
        let pages = kept(&plan, pages);
        db.checkpoint(&plan.topic, plan.revision, &pages)?;
        let event = db.begin_event("search", target, out.as_ref(), app.now())?;
        let progress = progress(app, &plan);
        drop(db);
        let result = gather(app, &plan, pages, &progress);
        let (outcome, text) = match &result {
            Ok(pages) => summary(pages),
            Err(error) => ("failed", error.message().to_owned()),
        };
        let db = lock(&app.store);
        if db.search(&plan.topic)?.revision > 0 {
            db.end_event(event, outcome, &text, app.now())?;
        }
        result.map(|_| StatusCode::NO_CONTENT)
    })
    .await
}

fn progress(app: &App, plan: &Plan) -> Collecting {
    let stage = |needed| if needed { Stage::Waiting } else { Stage::Done };
    app.live.collect(
        &plan.topic,
        Stages {
            github: stage(plan.query.is_some()),
            ask: stage(plan.ask),
        },
    )
}

fn kept(plan: &Plan, mut pages: Collection) -> Collection {
    if plan.query.is_some() {
        pages.github = None;
    }
    if plan.ask {
        pages.ask = None;
    }
    pages
}

fn gather(
    app: &App,
    plan: &Plan,
    mut pages: Collection,
    progress: &Collecting,
) -> ApiResult<Collection> {
    let mut revision = plan.revision;
    for github in [true, false] {
        let page = if github {
            &mut pages.github
        } else {
            &mut pages.ask
        };
        if !Collection::needs(page) {
            continue;
        }
        let set = |to| {
            progress.stage(|s| *(if github { &mut s.github } else { &mut s.ask }) = to);
        };
        set(Stage::Checking);
        let saved = revision + 1;
        let here = || {
            lock(&app.store)
                .search(&plan.topic)
                .is_ok_and(|s| s.revision == saved)
        };
        let fetch = |endpoint, path: &str| match here() {
            true => (app.fetch)(endpoint, path),
            false => Err(public::Error::Unavailable),
        };
        let found = collect(&fetch, &plan.topic, github);
        if !here() {
            return Err(NOT_FOUND.because(
                "This topic was removed or changed during the search. Nothing was saved.",
            ));
        }
        let failed = found.error.is_some();
        *page = Some(found);
        revision += 1;
        lock(&app.store).checkpoint(&plan.topic, revision, &pages)?;
        set(if failed { Stage::Failed } else { Stage::Done });
    }
    Ok(pages)
}

fn summary(pages: &Collection) -> (&'static str, String) {
    let part = |page: &Option<Page>, one: &str, many: &str, name: &str| match page {
        Some(Page {
            error: None,
            reports,
            ..
        }) => Ok(match reports.len() {
            1 => format!("1 {one}"),
            n => format!("{n} {many}"),
        }),
        _ => Err(format!("{name} could not be checked")),
    };
    let github = part(&pages.github, "GitHub issue", "GitHub issues", "GitHub");
    let ask = part(&pages.ask, "Ask HN post", "Ask HN posts", "Ask HN");
    match (github, ask) {
        (Ok(github), Ok(ask)) => ("done", format!("{github} and {ask} matched")),
        (Ok(found), Err(failed)) | (Err(failed), Ok(found)) => {
            ("partial", format!("{found} matched. {failed}"))
        }
        (Err(_), Err(_)) => ("failed", "GitHub and Ask HN could not be checked".into()),
    }
}
