use axum::routing::post;
use needhound::packet::Run;

use super::{error::not_built, *};

pub(super) fn current(_app: &App, db: &Library) -> ApiResult<Option<Run>> {
    Ok(db.open_run()?)
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/runs", put(not_built).post(not_built).delete(not_built))
        .route("/runs/{id}", get(open).put(not_built))
        .route("/runs/{id}/stop", post(not_built))
        .with_state(app.clone())
}

async fn open(State(app): State<Arc<App>>, Path(id): Path<String>) -> ApiResult<Json<Run>> {
    query(&app.clone(), move |db| {
        if let Some(run) = current(&app, db)?.filter(|run| run.id == id) {
            return Ok(run);
        }
        db.run(&id)?.ok_or(NOT_FOUND)
    })
    .await
}
