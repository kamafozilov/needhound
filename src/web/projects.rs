use axum::routing::post;
use serde_json::{Value, json};

use super::{error::not_built, *};

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/projects", get(list))
        .route("/projects/{id}/results", get(results))
        .route("/projects/{id}/results/{reference}", get(recorded))
        .route("/projects/{id}/read", put(not_built))
        .route(
            "/projects/{id}/locate",
            put(not_built).post(not_built).delete(not_built),
        )
        .route("/projects/{id}/disconnect", post(not_built))
        .with_state(app.clone())
}

async fn list(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<Value>>> {
    query(&app.clone(), move |db| {
        let mut projects = db.projects()?;
        for project in &mut projects {
            let id = project["id"].as_str().ok_or(LOCAL)?;
            let ready = project["schedule"]["pending"] == false
                && project["state"] != "disconnected"
                && app.schedules.current(db, id).is_some();
            project["eligible"] = json!(ready);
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
