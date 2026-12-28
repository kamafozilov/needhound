use serde_json::{Value, json};

use super::*;

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/example", get(example))
        .with_state(app.clone())
}

/// It comes from the program itself. The library never holds it, so it is in no list, count or search.
async fn example() -> ApiResult<Json<Value>> {
    let recommendation = needhound::demo::sample()?;
    Ok(Json(json!({
        "id":"example", "example":true, "revision":1, "recorded_at":null, "project_id":null, "github":null,
        "agent":null, "history":[], "checks":[], "notes":[], "recommendation":recommendation
    })))
}
