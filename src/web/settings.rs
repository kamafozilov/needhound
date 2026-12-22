use std::time::Duration;

use axum::routing::post;
use needhound::{Settings, Theme};
use serde_json::Value;

use super::{
    error::{INVALID, RUN_OPEN},
    *,
};

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/settings", put(change))
        .route("/quit", post(quit))
        .route("/data", get(data))
        .with_state(app.clone())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    theme: Option<Theme>,
    sharing_blocked: Option<bool>,
    welcome: Option<bool>,
}

async fn change(
    State(app): State<Arc<App>>,
    Input(change): Input<Change>,
) -> ApiResult<Json<Settings>> {
    query(&app, move |db| {
        match change {
            Change {
                theme: Some(theme),
                sharing_blocked: None,
                welcome: None,
            } => db.set_setting("theme", &theme)?,
            Change {
                theme: None,
                sharing_blocked: Some(blocked),
                welcome: None,
            } => {
                if blocked && db.open_run()?.is_some() {
                    return Err(RUN_OPEN);
                }
                db.set_setting("sharing_blocked", &blocked)?;
            }
            Change {
                theme: None,
                sharing_blocked: None,
                welcome: Some(false),
            } => db.set_setting("welcome", &false)?,
            _ => return Err(INVALID),
        }
        Ok(db.settings()?)
    })
    .await
}

async fn data(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    query(&app, |db| Ok(db.data()?)).await
}

async fn quit(State(app): State<Arc<App>>, Input(_): Input<Empty>) -> StatusCode {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        app.live.quit.notify_one();
    });
    StatusCode::ACCEPTED
}
