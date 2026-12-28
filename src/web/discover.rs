use needhound::{
    discover::{ASK_HOST, Assessment, Collection, Page, PublicScope, Search, Unfinished, sent},
    packet::{Placed, TargetKind},
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    approvals::Approvals,
    error::{BUSY, PENDING_REVIEW, STALE},
    state::{Progress, Stage, Stages},
    *,
};
use crate::{
    discover::collect,
    public::{self, Endpoint},
};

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
    ask: Option<String>,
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
        .route("/public/discover/{topic}/stop", axum::routing::post(stop))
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
    query(&desk.app.clone(), move |db| {
        let live = &desk.app.live;
        let (stage, unsaved) = (live.stages(&topic), live.unsaved(&topic));
        let search = db.search(&topic)?;
        if search.revision == 0 {
            return Err(NOT_FOUND.because("This topic is not in your library."));
        }
        let analyses = db.analyses(&topic, &search)?;
        let proposals = search.proposals(&topic, &analyses)?;
        let schedule = db.schedule(&topic)?;
        let ended = match stage.is_none() && unsaved.is_none() {
            true => db.unfinished_search(&topic, &search)?,
            false => None,
        };
        let finished = |state| (ended == Some(state)).then(|| search.finished());
        let (stopped, interrupted) = (
            finished(Unfinished::Stopped),
            finished(Unfinished::Interrupted),
        );
        Ok(json!({
            "topic": topic, "revision": search.revision, "unchanged": search.unchanged,
            "schedule": schedule, "analyses": analyses, "proposals": proposals,
            "changed": if search.unchanged || search.partial.is_some() { &[] } else { search.changed.as_slice() }, "stage": stage,
            "stopped": stopped, "interrupted": interrupted, "unsaved": unsaved,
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
        // The check is saved. A missing line in Activity must not say otherwise.
        let _ = db
            .begin_event("check", (TargetKind::Topic, &topic), None, now)
            .and_then(|event| db.end_event(event, "done", text, now));
        Ok(placed)
    })
    .await
}

async fn review(
    State(desk): State<Arc<Discover>>,
    Input(Request { topic, retry }): Input<Request>,
) -> ApiResult<Json<Ticket>> {
    let topic = topic
        .split(' ')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    PublicScope::new(&topic)?;
    query(&desk.app.clone(), move |db| {
        // Both services ignore case, so "CI cache" and "ci cache" are one topic.
        let known = db.topics()?;
        let topic = known
            .into_iter()
            .find(|name| name.eq_ignore_ascii_case(&topic))
            .unwrap_or(topic);
        let scope = PublicScope::new(&topic)?;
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
            ask: Collection::needs(&pages.ask).then_some(scope.words),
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
        let (progress, pages) = begin(app, &plan)?;
        let result = gather(app, &plan, &progress, pages);
        let (outcome, text) = match &result {
            Ok(None) => return Ok(StatusCode::NO_CONTENT),
            Ok(Some(pages)) => summary(pages),
            Err(error) => {
                app.live.not_saved(&plan.topic, error.message());
                ("failed", error.message().to_owned())
            }
        };
        let _ = lock(&app.store).end_event(progress.event(), outcome, &text, app.now());
        result.map(|_| StatusCode::NO_CONTENT)
    })
    .await
}

fn begin(app: &App, plan: &Plan) -> ApiResult<(Progress, Collection)> {
    let db = lock(&app.store);
    let claim = db.collection_lock(&plan.topic)?.ok_or(BUSY)?;
    let search = db.search(&plan.topic)?;
    let mut pages = if plan.retry {
        search.partial.ok_or(STALE)?
    } else {
        Collection::default()
    };
    if plan.query.is_some() {
        pages.github = None;
    }
    if plan.ask.is_some() {
        pages.ask = None;
    }
    let first = match plan.query {
        Some(_) => "GitHub",
        None => ASK_HOST,
    };
    let out = sent(&plan.topic, &[first]);
    let event = db.begin_search(&plan.topic, plan.revision, &pages, Some(&out), app.now())?;
    let stage = |needed| if needed { Stage::Waiting } else { Stage::Done };
    let stages = Stages {
        github: stage(plan.query.is_some()),
        ask: stage(plan.ask.is_some()),
    };
    Ok((app.live.collect(&plan.topic, stages, event, claim), pages))
}

/// The answer is `None` when the person stopped the search. Then nothing more is sent or saved.
fn gather(
    app: &App,
    plan: &Plan,
    progress: &Progress,
    mut pages: Collection,
) -> ApiResult<Option<Collection>> {
    let fetch = |endpoint, path: &str| {
        let db = lock(&app.store);
        if progress.stopped() {
            return Err(public::Error::Unavailable);
        }
        if matches!(endpoint, Endpoint::Ask) && plan.query.is_some() {
            db.add_service(progress.event(), &sent(&plan.topic, &["GitHub", ASK_HOST]))
                .map_err(|_| public::Error::Unavailable)?;
        }
        drop(db);
        (app.fetch)(endpoint, path)
    };
    let mut revision = plan.revision + 1;
    for github in [true, false] {
        let page = if github {
            &mut pages.github
        } else {
            &mut pages.ask
        };
        if page.is_some() {
            continue;
        }
        let set = |to| {
            progress.stage(|s| *(if github { &mut s.github } else { &mut s.ask }) = to);
        };
        set(Stage::Checking);
        let found = collect(&fetch, &plan.topic, github);
        let failed = found.error.is_some();
        *page = Some(found);
        let mut db = lock(&app.store);
        if progress.stopped() {
            return Ok(None);
        }
        db.checkpoint(&plan.topic, revision, &pages)?;
        revision += 1;
        set(if failed { Stage::Failed } else { Stage::Done });
    }
    Ok(Some(pages))
}

async fn stop(
    State(desk): State<Arc<Discover>>,
    Path(topic): Path<String>,
    Input(Empty {}): Input<Empty>,
) -> ApiResult<StatusCode> {
    let _ = query(&desk.app.clone(), move |db| halt(&desk.app, db, &topic)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Stops the search for one topic, if there is one. Holding the library keeps late answers out.
pub(super) fn halt(app: &App, db: &Library, topic: &str) -> ApiResult<()> {
    let Some(search) = app.live.stop(topic) else {
        return Ok(());
    };
    db.stop_search(topic, search.event, app.now())
        .map_err(|error| {
            let error = Error::from(error);
            app.live.not_saved(topic, error.message());
            error
        })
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
