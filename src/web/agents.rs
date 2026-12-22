use axum::routing::post;
use needhound::{Seen, packet::Agent};
use serde_json::{Value, json};

use super::{error::not_built, *};

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/agents", get(list))
        .route("/agents/check", post(not_built))
        .route("/agents/{agent}/add", post(not_built))
        .route("/agents/{agent}/remove", post(not_built))
        .with_state(app.clone())
}

async fn list(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    let program = std::env::current_exe().map_err(|_| LOCAL)?;
    let server = format!("{} mcp", program.display());
    let (claude, codex) = query(&app, |db| {
        Ok((db.seen(Agent::Claude)?, db.seen(Agent::Codex)?))
    })
    .await?
    .0;
    let unknown = |agent: &str, seen: Option<Seen>, add: &str, remove: &str| {
        json!({"agent":agent, "found":null, "version":null, "signed_in":null, "method":null,
            "added":null, "command_matches":null, "seen":seen, "checked":null,
            "commands":{"add":format!("{add} -- {server}"), "remove":remove, "server":server}})
    };
    Ok(Json(json!([
        unknown(
            "claude",
            claude,
            "claude mcp add --scope user needhound",
            "claude mcp remove --scope user needhound"
        ),
        unknown(
            "codex",
            codex,
            "codex mcp add needhound",
            "codex mcp remove needhound"
        ),
    ])))
}
