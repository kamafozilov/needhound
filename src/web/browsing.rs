use axum::routing::post;
use serde_json::{Value, json};

use super::{
    approvals::Approvals,
    error::{BUSY, STALE, invalid},
    read::{self, Review, Version},
    *,
};
use crate::github;

pub(super) mod folder;

struct Repositories {
    app: Arc<App>,
    reviews: Approvals<Step>,
    busy: Mutex<()>,
}

enum Step {
    Metadata(github::Target),
    Files(Review, Version),
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route(
            "/public/github",
            put(select_repository).post(check).delete(cancel),
        )
        .route("/public/github/files", post(files))
        .with_state(Arc::new(Repositories {
            app: app.clone(),
            reviews: Approvals::new(),
            busy: Mutex::default(),
        }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    repository: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    repository: String,
    nonce: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    repository: String,
    nonce: String,
    commit: String,
    files: Vec<String>,
}

async fn select_repository(
    State(desk): State<Arc<Repositories>>,
    Input(choice): Input<Choice>,
) -> ApiResult<Json<Value>> {
    let target = (desk.app.select)(&choice.repository).map_err(|_| {
        invalid(
            "repository",
            "Use owner/repo or a link such as https://github.com/owner/repo.",
        )
    })?;
    let repository = target.repository.clone();
    let _busy = desk.busy.try_lock().map_err(|_| BUSY)?;
    let nonce = desk
        .reviews
        .issue(repository.to_ascii_lowercase(), Step::Metadata(target))?;
    Ok(Json(json!({"repository":repository, "nonce":nonce})))
}

async fn cancel(
    State(desk): State<Arc<Repositories>>,
    Input(choice): Input<Approval>,
) -> ApiResult<StatusCode> {
    desk.reviews.take(&choice.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn check(
    State(desk): State<Arc<Repositories>>,
    Input(choice): Input<Approval>,
) -> ApiResult<Json<Value>> {
    blocking(move || {
        let _busy = desk.busy.try_lock().map_err(|_| BUSY)?;
        let Step::Metadata(target) = desk.reviews.take(&choice.nonce)? else {
            return Err(STALE);
        };
        if target.repository != choice.repository {
            return Err(STALE);
        }
        let began = desk.app.now();
        let remote = match target.check() {
            Ok(remote) => remote,
            Err(error) => {
                let error = error.into();
                read::record_failure(&desk.app, &choice.repository, &error, began)?;
                return Err(error);
            }
        };
        let db = lock(&desk.app.store);
        let version = db.github_version(remote.github.repository_id)?;
        let mut view = serde_json::to_value(&remote).map_err(|_| LOCAL)?;
        let name = remote.github.repository.clone();
        view["github"]["repository_id"] = json!(remote.github.repository_id.to_string());
        view["project_id"] = Value::Null;
        view["files"] = json!([]);
        view["renamed"] = Value::Null;
        if let Some((id, _)) = &version {
            let (known, files) = db.approved_files(id)?;
            view["project_id"] = json!(id);
            view["files"] = json!(files);
            view["renamed"] = json!((known != name).then_some(known));
        }
        let step = Step::Files(Review::GitHub(remote), version);
        view["nonce"] = json!(desk.reviews.issue(name.to_ascii_lowercase(), step)?);
        Ok(Json(view))
    })
    .await
}

async fn files(
    State(desk): State<Arc<Repositories>>,
    Input(choice): Input<Selection>,
) -> ApiResult<Json<Value>> {
    blocking(move || {
        let _busy = desk.busy.try_lock().map_err(|_| BUSY)?;
        let Step::Files(review, version) = desk.reviews.take(&choice.nonce)? else {
            return Err(STALE);
        };
        let Review::GitHub(remote) = &review else {
            return Err(STALE);
        };
        if choice.repository != remote.github.repository || choice.commit != remote.github.commit {
            return Err(STALE);
        }
        read::read(&desk.app, &review, &choice.files, &version)
    })
    .await
}
