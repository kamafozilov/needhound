use std::time::Duration;

use needhound::Removal;
use serde_json::{Value, json};

use super::{
    approvals::Approvals,
    error::{INVALID, STALE, invalid},
    *,
};

struct Desk {
    app: Arc<App>,
    reviews: Approvals<Plan>,
}

/// What the person saw before the approval.
struct Plan {
    what: Removal,
    seen: Seen,
}

struct Seen {
    name: String,
    counts: Value,
    stops: Vec<&'static str>,
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/removal", put(review).post(approve).delete(cancel))
        .with_state(Arc::new(Desk {
            app: app.clone(),
            reviews: Approvals::new(),
        }))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Project,
    Topic,
    Everything,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    kind: Kind,
    target: Option<String>,
}

fn look(app: &App, db: &Library, what: &Removal) -> ApiResult<Seen> {
    let (name, counts) = db.removal(what)?.ok_or(NOT_FOUND)?;
    let reading = match what {
        Removal::Project(id) => app.live.reads(Some(id)),
        Removal::Topic(_) => false,
        Removal::Everything => app.live.reads(None),
    };
    let searching = match what {
        Removal::Project(_) => false,
        Removal::Topic(topic) => app.live.collecting().contains(topic),
        Removal::Everything => !app.live.collecting().is_empty(),
    };
    let stops = [
        (db.run_in(what)?.is_some(), "run"),
        (reading, "read"),
        (searching, "search"),
        (db.scheduled_in(what)?, "schedule"),
        (
            *what == Removal::Everything && app.schedules.active(),
            "runner",
        ),
    ];
    Ok(Seen {
        name,
        counts,
        stops: stops
            .into_iter()
            .filter_map(|(stops, name)| stops.then_some(name))
            .collect(),
    })
}

async fn review(
    State(desk): State<Arc<Desk>>,
    Input(choice): Input<Choice>,
) -> ApiResult<Json<Value>> {
    let (what, key) = match (choice.kind, choice.target) {
        (Kind::Project, Some(id)) => (Removal::Project(id.clone()), format!("project:{id}")),
        (Kind::Topic, Some(topic)) => (Removal::Topic(topic.clone()), format!("topic:{topic}")),
        (Kind::Everything, None) => (Removal::Everything, "everything".into()),
        _ => return Err(INVALID),
    };
    query(&desk.app.clone(), move |db| {
        let seen = look(&desk.app, db, &what)?;
        let mut view = json!({"name":seen.name, "counts":seen.counts, "stops":seen.stops});
        view["nonce"] = json!(desk.reviews.issue(key, Plan { what, seen })?);
        Ok(view)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    nonce: String,
    confirm: Option<String>,
}

async fn approve(
    State(desk): State<Arc<Desk>>,
    Input(approval): Input<Approval>,
) -> ApiResult<StatusCode> {
    blocking(move || {
        let app = &desk.app;
        let unsure = || {
            invalid(
                "confirm",
                "Type the word delete, in small letters. Nothing was deleted.",
            )
        };
        if approval
            .confirm
            .as_ref()
            .is_some_and(|word| word != "delete")
        {
            return Err(unsure());
        }
        let Plan { what, seen } = desk.reviews.take(&approval.nonce)?;
        if (what == Removal::Everything) != approval.confirm.is_some() {
            return Err(unsure());
        }
        let mut db = lock(&app.store);
        let now = look(app, &db, &what)?;
        if now.counts != seen.counts || now.stops.iter().any(|stop| !seen.stops.contains(stop)) {
            return Err(STALE);
        }
        if let Some(run) = db.run_in(&what)? {
            runs::stop_where(app, &db, |open| open.id == run.id);
        }
        for topic in app.live.collecting() {
            if what == Removal::Everything || what == Removal::Topic(topic.clone()) {
                discover::halt(app, &db, &topic)?;
            }
        }
        db.remove(&what)?;
        match &what {
            Removal::Project(id) => {
                app.reads.forget(id);
                app.schedules.forget(Some(id));
            }
            Removal::Topic(topic) => app.live.forget(Some(topic)),
            Removal::Everything => {
                app.live.forget(None);
                app.reads.clear();
                app.schedules.forget(None);
            }
        }
        app.live.changed();
        if db.sweep_locks().unwrap_or(1) > 0 {
            let app = app.clone();
            std::thread::spawn(move || sweep(&app));
        }
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

/// A request that was on its way holds its lock file until it ends.
fn sweep(app: &App) {
    for _ in 0..600 {
        std::thread::sleep(Duration::from_secs(1));
        if lock(&app.store).sweep_locks().is_ok_and(|held| held == 0) {
            break;
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    nonce: String,
}

async fn cancel(
    State(desk): State<Arc<Desk>>,
    Input(ticket): Input<Cancel>,
) -> ApiResult<StatusCode> {
    desk.reviews.take(&ticket.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}
