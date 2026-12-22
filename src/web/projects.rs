use axum::routing::post;
use needhound::{Place, Refusal, Removal};
use serde_json::{Value, json};

use super::{
    approvals::Approvals,
    browsing::{self, folder},
    error::{BUSY, STALE},
    *,
};
use crate::local::{self, Refused};

struct Desk {
    app: Arc<App>,
    moves: Approvals<Move>,
}

struct Move {
    project: String,
    old: Place,
    new: local::Review,
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/projects", get(list))
        .route("/projects/{id}/results", get(results))
        .route("/projects/{id}/results/{reference}", get(recorded))
        .route("/projects/{id}/read", put(read_again))
        .route("/projects/{id}/disconnect", post(disconnect))
        .with_state(app.clone())
        .merge(
            Router::new()
                .route(
                    "/projects/{id}/locate",
                    put(locate)
                        .layer(DefaultBodyLimit::max(8192))
                        .post(relocate)
                        .delete(stay),
                )
                .with_state(Arc::new(Desk {
                    app: app.clone(),
                    moves: Approvals::new(),
                })),
        )
}

async fn list(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<Value>>> {
    query(&app.clone(), move |db| {
        let mut projects = db.projects()?;
        for project in &mut projects {
            let id = project["id"].as_str().ok_or(LOCAL)?;
            let ready = project["schedule"]["pending"] == false
                && project["state"] != "disconnected"
                && app.schedules.current(db, id).is_some();
            let reading = app.live.reads(Some(id))
                || (app.schedules.active() && project["schedule"]["status"] == "Unfinished");
            if reading {
                project["last_error"] = Value::Null;
            }
            project["eligible"] = json!(ready);
            project["reading"] = json!(reading);
        }
        Ok(projects)
    })
    .await
}

async fn results(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    query(&app, move |db| {
        db.project_results(&id, None)?.ok_or(NOT_FOUND)
    })
    .await
}

async fn recorded(
    State(app): State<Arc<App>>,
    Path((id, reference)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    query(&app, move |db| {
        db.project_results(&id, Some(&reference))?
            .and_then(|mut results| results.pop())
            .ok_or(NOT_FOUND)
    })
    .await
}

fn missing(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Refused>() == Some(&Refused::NotFound)
}

fn known(db: &Library, id: &str) -> ApiResult<Place> {
    db.project_place(id)?
        .ok_or(NOT_FOUND.because("This project is not in your library."))
}

/// The first step of another read. It looks at the folder or names the repository and reads nothing.
async fn read_again(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Input(_): Input<Empty>,
) -> ApiResult<Json<Value>> {
    blocking(move || {
        let place = {
            let db = lock(&app.store);
            let place = known(&db, &id)?;
            if db.project_schedule(&id)?.pending {
                return Err(Refusal::PendingReview.into());
            }
            place
        };
        let (root, identity) = match &place {
            Place::GitHub { repository } => return browsing::offer(&app, repository),
            Place::Folder { root, identity } => (root, identity),
        };
        let found = local::Review::prepare_outside(root, Some(&app.directory));
        let db = lock(&app.store);
        if known(&db, &id)? != place {
            return Err(STALE);
        }
        match found {
            Ok(folder) if folder.identity == *identity => {
                db.mark_found(&id, true)?;
                folder::offer(&app, &db, folder)
            }
            Ok(_) => {
                db.mark_found(&id, false)?;
                Err(Error::from(Refused::NotFound).because(
                    "Another folder is at this path now. Show NeedHound where the project is.",
                ))
            }
            Err(error) => {
                if missing(&error) {
                    db.mark_found(&id, false)?;
                }
                Err(error.into())
            }
        }
    })
    .await
}

async fn locate(
    State(desk): State<Arc<Desk>>,
    Path(id): Path<String>,
    Input(choice): Input<folder::Choose>,
) -> ApiResult<Json<Value>> {
    let app = desk.app.clone();
    let project = id.clone();
    let old = blocking(move || known(&lock(&app.store), &project)).await?;
    let Place::Folder { root, identity } = old.clone() else {
        return Err(error::invalid(
            "path",
            "A repository has no folder. Add it again under its new name.",
        ));
    };
    let Some(new) = folder::chosen(&desk.app, choice.path).await? else {
        return Ok(Json(Value::Null));
    };
    blocking(move || {
        let db = lock(&desk.app.store);
        let owner = db.folder_owner(&id, &place(&new))?;
        let mut view = json!({"old":root, "new":new.root, "same":new.identity == identity,
            "other_project":owner});
        let offer = Move {
            project: id.clone(),
            old,
            new,
        };
        view["nonce"] = json!(desk.moves.issue(id, offer)?);
        Ok(Json(view))
    })
    .await
}

fn place(folder: &local::Review) -> Place {
    Place::Folder {
        root: folder.root.clone(),
        identity: folder.identity.clone(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    nonce: String,
}

async fn relocate(
    State(desk): State<Arc<Desk>>,
    Path(id): Path<String>,
    Input(ticket): Input<Ticket>,
) -> ApiResult<StatusCode> {
    blocking(move || {
        let offer = desk.moves.take(&ticket.nonce)?;
        let again = local::Review::prepare_outside(&offer.new.root, Some(&desk.app.directory));
        if offer.project != id || !again.is_ok_and(|now| place(&now) == place(&offer.new)) {
            return Err(STALE);
        }
        let app = &desk.app;
        let db = lock(&app.store);
        if app.live.reads(Some(&id)) {
            return Err(BUSY);
        }
        db.move_project(&id, &offer.old, &place(&offer.new))?;
        app.reads.forget(&id);
        app.schedules.forget(Some(&id));
        app.live.changed();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn stay(
    State(desk): State<Arc<Desk>>,
    Input(ticket): Input<Ticket>,
) -> ApiResult<StatusCode> {
    desk.moves.take(&ticket.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn disconnect(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Input(_): Input<Empty>,
) -> ApiResult<StatusCode> {
    blocking(move || {
        let db = lock(&app.store);
        known(&db, &id)?;
        if app.live.reads(Some(&id)) {
            return Err(BUSY);
        }
        if let Some(run) = db.run_in(&Removal::Project(id.clone()))? {
            runs::end(&app, &db, run)?;
        }
        db.disconnect(&id)?;
        app.reads.forget(&id);
        app.schedules.forget(Some(&id));
        app.live.changed();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}
