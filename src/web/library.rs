use axum::routing::post;
use needhound::{Change, GapCheck, Placement};
use serde_json::Value;

use super::{error::STALE, *};

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/library", get(library))
        .route("/library/check-gap", post(check_gap))
        .route("/library/review/{snapshot}", put(place))
        .route("/library/{id}", put(decide))
        .with_state(app.clone())
}

async fn library(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    query(&app, |db| Ok(db.personal()?)).await
}

async fn check_gap(
    State(app): State<Arc<App>>,
    Input(check): Input<GapCheck>,
) -> ApiResult<Json<()>> {
    query(&app, move |db| Ok(db.check_gap(check)?)).await
}

async fn place(
    State(app): State<Arc<App>>,
    Path(snapshot): Path<String>,
    Input(choice): Input<Placement>,
) -> ApiResult<Json<Value>> {
    query(&app, move |db| Ok(db.place(&snapshot, choice)?)).await
}

async fn decide(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Input(change): Input<Change>,
) -> ApiResult<Json<()>> {
    query(&app, move |db| {
        db.decide(&id, change)?.then_some(()).ok_or(STALE)
    })
    .await
}
