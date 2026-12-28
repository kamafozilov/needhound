use axum::extract::{Query, rejection::QueryRejection};
use needhound::LogPlace;
use serde_json::Value;

use super::{error::INVALID, *};

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/activity", get(log))
        .with_state(app.clone())
}

#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    target: String,
    #[serde(default)]
    before: String,
}

async fn log(
    State(app): State<Arc<App>>,
    part: Result<Query<Part>, QueryRejection>,
) -> ApiResult<Json<Value>> {
    let Query(Part { target, before }) = part.map_err(|_| INVALID)?;
    let before: Option<LogPlace> = match before.as_str() {
        "" => None,
        place => Some(place.parse().map_err(|_| INVALID)?),
    };
    query(&app, move |db| {
        let owner = (!target.is_empty()).then_some(target.as_str());
        Ok(db.log(owner, before)?)
    })
    .await
}
