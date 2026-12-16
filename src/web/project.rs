use std::{
    fs,
    io::ErrorKind,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use anyhow::ensure;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::{
    ApiResult, Arc, FAILURE, Json, Library, Mutex, Result, Router, State, StatusCode, application,
    get, task,
};
use crate::{
    agent::{Approval, Context, Link, Offer, Recipient, ReturnApproval, Status},
    local::{Review, Snapshot},
};

struct Project {
    review: Mutex<Option<Review>>,
    directory: PathBuf,
    link: Mutex<Option<Link>>,
    offer: Slot<Context>,
}

type Slot<T> = Arc<Mutex<Option<Offer<T>>>>;

fn private_library(directory: &Path) -> Result<Library> {
    let owner = rustix::process::geteuid().as_raw();
    for path in [directory.to_owned(), directory.join("needhound.sqlite3")] {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => break,
            Err(error) => return Err(error.into()),
        };
        ensure!(metadata.uid() == owner, "Library must belong to this user");
        if path == directory {
            ensure!(
                metadata.is_dir() && metadata.mode() & 0o077 == 0,
                "Library directory must be private"
            );
        } else {
            ensure!(
                metadata.is_file() && metadata.nlink() == 1,
                "Library cannot be a link"
            );
        }
    }
    Library::open(directory)
}

pub(super) fn router(host: &str, path: &Path, directory: PathBuf) -> Result<Router> {
    ensure!(
        !directory.starts_with(path) && !path.starts_with(&directory),
        "Keep the application library outside your project"
    );
    let project = Project {
        review: Mutex::new(Some(Review::prepare(path)?)),
        directory,
        link: Mutex::new(None),
        offer: Slot::default(),
    };
    let slot = project.offer.clone();
    let api = Router::new()
        .route("/project", get(scope).post(approve).delete(cancel))
        .route(
            "/return",
            axum::routing::put(allow_return).layer(axum::extract::DefaultBodyLimit::max(16384)),
        )
        .route(
            "/share",
            axum::routing::post(prepare).layer(axum::extract::DefaultBodyLimit::max(16384)),
        )
        .with_state(Arc::new(project));
    page(host, api, slot)
}

pub(super) fn results(host: &str, id: &str, directory: PathBuf) -> Result<Router> {
    ensure!(
        id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid project ID"
    );
    let results = private_library(&directory)?.results(id)?;
    ensure!(!results.is_empty(), "No recorded results for this project");
    let results = Arc::new(
        results
            .iter()
            .map(needhound::LocalResult::view)
            .collect::<Vec<_>>(),
    );
    let slot = Slot::default();
    let api = Router::new()
        .route(
            "/project",
            get({
                let results = results.clone();
                async move || Json(serde_json::json!({"results": *results}))
            }),
        )
        .route(
            "/share",
            axum::routing::post(export).layer(axum::extract::DefaultBodyLimit::max(16384)),
        )
        .with_state((results, slot.clone()));
    page(host, api, slot)
}

fn page<T>(host: &str, api: Router, slot: Slot<T>) -> Result<Router>
where
    T: DeserializeOwned + Serialize + PartialEq + Send + 'static,
{
    let sharing = Router::new()
        .route(
            "/share",
            get(status::<T>)
                .put(release::<T>)
                .delete(revoke::<T>)
                .layer(axum::extract::DefaultBodyLimit::max(16384)),
        )
        .with_state(slot);
    application(
        host,
        api.merge(sharing),
        include_str!("../../web/project.html"),
        include_str!("../../web/project.js"),
    )
}

async fn scope(State(project): State<Arc<Project>>) -> ApiResult<Json<serde_json::Value>> {
    let review = project.review.lock().map_err(|_| FAILURE)?;
    let review = review.as_ref().ok_or(StatusCode::GONE)?;
    Ok(Json(serde_json::to_value(review).map_err(|_| FAILURE)?))
}

async fn cancel(State(project): State<Arc<Project>>) -> ApiResult<StatusCode> {
    project
        .review
        .lock()
        .map_err(|_| FAILURE)?
        .take()
        .ok_or(StatusCode::GONE)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    files: Vec<String>,
}

#[derive(Serialize)]
struct Preview {
    project_id: Option<String>,
    snapshot: Snapshot,
}

async fn approve(
    State(project): State<Arc<Project>>,
    Json(selection): Json<Selection>,
) -> ApiResult<Json<Preview>> {
    let review = {
        let mut pending = project.review.lock().map_err(|_| FAILURE)?;
        if !pending
            .as_ref()
            .ok_or(StatusCode::GONE)?
            .accepts(&selection.files)
        {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        pending.take().ok_or(StatusCode::GONE)?
    };
    task::spawn_blocking(move || {
        let snapshot = review
            .read(&selection.files)
            .map_err(|_| StatusCode::CONFLICT)?;
        let project_id = if snapshot.used.is_empty() {
            None
        } else {
            let mut library = private_library(&project.directory).map_err(|_| FAILURE)?;
            let id = library
                .link_folder(&snapshot.identity, &snapshot.root, &snapshot.used)
                .map_err(|_| FAILURE)?;
            *project.link.lock().map_err(|_| FAILURE)? = Some(Link {
                id: id.clone(),
                facts: snapshot.facts.clone(),
                library: Arc::new(Mutex::new(library)),
            });
            Some(id)
        };
        Ok(Json(Preview {
            project_id,
            snapshot,
        }))
    })
    .await
    .map_err(|_| FAILURE)?
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal<T> {
    recipient: Recipient,
    context: T,
}

async fn prepare(
    State(project): State<Arc<Project>>,
    Json(proposal): Json<Proposal<Context>>,
) -> ApiResult<Json<Status>> {
    if project
        .link
        .lock()
        .map_err(|_| FAILURE)?
        .as_ref()
        .map(|link| &link.id)
        != Some(&proposal.context.project_id)
        || proposal.recipient == Recipient::Result
        || !proposal.context.valid()
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    start(&project.offer, proposal)
}

async fn export(
    State((results, slot)): State<(Arc<Vec<Value>>, Slot<Value>)>,
    Json(proposal): Json<Proposal<Value>>,
) -> ApiResult<Json<Status>> {
    if proposal.recipient != Recipient::Result || !results.contains(&proposal.context) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    start(&slot, proposal)
}

fn start<T: Serialize + PartialEq>(
    slot: &Slot<T>,
    proposal: Proposal<T>,
) -> ApiResult<Json<Status>> {
    let mut slot = slot.lock().map_err(|_| FAILURE)?;
    if slot.is_some() {
        return Err(StatusCode::CONFLICT);
    }
    let offer = Offer::prepare(proposal.recipient, proposal.context).map_err(|_| FAILURE)?;
    let status = offer.status();
    *slot = Some(offer);
    Ok(Json(status))
}

async fn status<T: Serialize + PartialEq>(State(slot): State<Slot<T>>) -> ApiResult<Json<Status>> {
    let slot = slot.lock().map_err(|_| FAILURE)?;
    Ok(Json(slot.as_ref().ok_or(StatusCode::GONE)?.status()))
}

async fn release<T: Serialize + PartialEq>(
    State(slot): State<Slot<T>>,
    Json(approval): Json<Approval<T>>,
) -> ApiResult<Json<Status>> {
    let slot = slot.lock().map_err(|_| FAILURE)?;
    let offer = slot.as_ref().ok_or(StatusCode::GONE)?;
    if !offer.release(approval) {
        return Err(StatusCode::CONFLICT);
    }
    Ok(Json(offer.status()))
}

async fn allow_return(
    State(project): State<Arc<Project>>,
    Json(request): Json<ReturnApproval>,
) -> ApiResult<Json<Status>> {
    let link = project.link.lock().map_err(|_| FAILURE)?;
    let slot = project.offer.lock().map_err(|_| FAILURE)?;
    let offer = slot.as_ref().ok_or(StatusCode::GONE)?;
    offer
        .allow_return(request, link.as_ref().ok_or(StatusCode::GONE)?)
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(offer.status()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revocation {
    channel: String,
}

async fn revoke<T: Serialize + PartialEq>(
    State(slot): State<Slot<T>>,
    Json(request): Json<Revocation>,
) -> ApiResult<StatusCode> {
    let mut slot = slot.lock().map_err(|_| FAILURE)?;
    if slot.as_ref().ok_or(StatusCode::GONE)?.status().channel != request.channel {
        return Err(StatusCode::CONFLICT);
    }
    slot.take();
    Ok(StatusCode::NO_CONTENT)
}

#[test]
fn reject_public_directories_and_linked_libraries() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir()?;
    let directory = home.path().join(".needhound");
    fs::create_dir(&directory)?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755))?;
    assert!(private_library(&directory).is_err());
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
    drop(private_library(&directory)?);
    fs::hard_link(
        directory.join("needhound.sqlite3"),
        home.path().join("alias"),
    )?;
    assert!(private_library(&directory).is_err());
    Ok(())
}
