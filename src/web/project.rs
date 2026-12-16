use std::{
    fs,
    io::ErrorKind,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use anyhow::ensure;
use needhound::schedule::{ProjectScope, ProjectSource};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::{
    ApiResult, Arc, FAILURE, Json, Library, Mutex, Result, Router, State, StatusCode, application,
    get, task,
};
use crate::{
    agent::{Approval, Context, Link, Offer, Recipient, ReturnApproval, Status},
    github,
    local::{Review, Snapshot},
};

mod schedule;
pub(super) use schedule::draft;

#[derive(Serialize)]
#[serde(untagged)]
enum Pending {
    Folder(Review),
    Repository(github::Target),
    GitHub(github::Review),
}

struct Project {
    review: Mutex<Option<Pending>>,
    directory: PathBuf,
    link: Mutex<Option<Link>>,
    offer: Slot<Context>,
    schedule: Mutex<schedule::Settings>,
}

type Slot<T> = Arc<Mutex<Option<Offer<T>>>>;

pub(super) fn private_library(directory: &Path) -> Result<Library> {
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
    review(host, Pending::Folder(Review::prepare(path)?), directory)
}

pub(super) fn github(host: &str, target: github::Target, directory: PathBuf) -> Result<Router> {
    review(host, Pending::Repository(target), directory)
}

fn review(host: &str, pending: Pending, directory: PathBuf) -> Result<Router> {
    let mut actions = get(scope).post(approve).delete(cancel);
    let remote = matches!(pending, Pending::Repository(_));
    if remote {
        actions = actions.put(check);
    }
    let project = Project {
        review: Mutex::new(Some(pending)),
        directory,
        link: Mutex::new(None),
        offer: Slot::default(),
        schedule: Mutex::default(),
    };
    let api = Router::new()
        .route("/project", actions)
        .merge(schedule::routes());
    project_page(host, project, api, if remote { "github" } else { "folder" })
}

fn project_page(
    host: &str,
    project: Project,
    api: Router<Arc<Project>>,
    mode: &'static str,
) -> Result<Router> {
    let slot = project.offer.clone();
    let api = api
        .route(
            "/return",
            axum::routing::put(allow_return).layer(axum::extract::DefaultBodyLimit::max(16384)),
        )
        .route(
            "/share",
            axum::routing::post(prepare).layer(axum::extract::DefaultBodyLimit::max(16384)),
        )
        .with_state(Arc::new(project));
    page(host, api, slot, mode)
}

pub(super) fn results(host: &str, id: &str, directory: PathBuf) -> Result<Router> {
    let (project, reference) = id.split_once(':').map_or((id, None), |(p, r)| (p, Some(r)));
    let valid = |s: &str| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit());
    ensure!(
        valid(project) && reference.is_none_or(valid),
        "Invalid project ID"
    );
    let library = private_library(&directory)?;
    let results = match reference {
        Some(key) => library.result_by_reference(project, key)?,
        None => library.results(project)?,
    };
    ensure!(!results.is_empty(), "No recorded results for this project");
    let results = Arc::new(
        results
            .iter()
            .map(needhound::LocalResult::view)
            .collect::<Vec<_>>(),
    );
    let slot = Slot::default();
    let allowed = results.clone();
    let store = Arc::new(Mutex::new(library));
    let api = Router::new()
        .route(
            "/project/{id}/decision",
            get(
                async move |axum::extract::Path(id): axum::extract::Path<String>| {
                    if !allowed.iter().any(|r| r["idea_id"] == id) {
                        return Err(StatusCode::NOT_FOUND);
                    }
                    super::query(store, move |db| db.decision(&id).map_err(|_| FAILURE)).await
                },
            ),
        )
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
    page(host, api, slot, "results")
}

fn page<T>(host: &str, api: Router, slot: Slot<T>, mode: &'static str) -> Result<Router>
where
    T: DeserializeOwned + Serialize + PartialEq + Send + 'static,
{
    let sharing = Router::new()
        .route(
            "/access",
            get(move |State(slot): State<Slot<T>>| async move {
                let slot = slot.lock().map_err(|_| FAILURE)?;
                let offer = slot.as_ref();
                Ok::<_, StatusCode>(Json(serde_json::json!({
                    "mode": mode,
                    "offer": offer.map(Offer::status),
                    "context": offer.map(Offer::preview),
                })))
            }),
        )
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

fn remote_error(error: github::Error) -> StatusCode {
    match error {
        github::Error::NotPublic => StatusCode::NOT_FOUND,
        github::Error::Limited => StatusCode::TOO_MANY_REQUESTS,
        github::Error::Unavailable => StatusCode::BAD_GATEWAY,
        github::Error::Invalid => StatusCode::CONFLICT,
    }
}

async fn check(State(project): State<Arc<Project>>) -> ApiResult<Json<Value>> {
    let target = {
        let mut pending = project.review.lock().map_err(|_| FAILURE)?;
        if !matches!(*pending, Some(Pending::Repository(_))) {
            return Err(StatusCode::GONE);
        }
        let Some(Pending::Repository(target)) = pending.take() else {
            unreachable!()
        };
        target
    };
    let review = task::spawn_blocking(move || target.check())
        .await
        .map_err(|_| FAILURE)?
        .map_err(remote_error)?;
    let view = serde_json::to_value(&review).map_err(|_| FAILURE)?;
    *project.review.lock().map_err(|_| FAILURE)? = Some(Pending::GitHub(review));
    Ok(Json(view))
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
    commit: Option<String>,
}

#[derive(Serialize)]
struct Preview {
    project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recorded: Option<String>,
    snapshot: Snapshot,
}

async fn approve(
    State(project): State<Arc<Project>>,
    Json(selection): Json<Selection>,
) -> ApiResult<Json<Preview>> {
    let review = {
        let mut pending = project.review.lock().map_err(|_| FAILURE)?;
        let accepted = match pending.as_ref().ok_or(StatusCode::GONE)? {
            Pending::Folder(review) => {
                selection.commit.is_none() && review.accepts(&selection.files)
            }
            Pending::GitHub(review) => {
                selection.commit.as_ref() == Some(&review.github.commit)
                    && review.accepts(&selection.files)
            }
            Pending::Repository(_) => false,
        };
        if !accepted {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        pending.take().ok_or(StatusCode::GONE)?
    };
    task::spawn_blocking(move || {
        let started = match &review {
            Pending::GitHub(remote) => remote.started,
            _ => std::time::SystemTime::now(),
        };
        let source = match &review {
            Pending::Folder(local) => needhound::ReadSource::Folder(&local.identity, &local.root),
            Pending::GitHub(remote) => needhound::ReadSource::GitHub(&remote.github),
            Pending::Repository(_) => return Err(StatusCode::CONFLICT),
        };
        let open = || private_library(&project.directory).map_err(|_| FAILURE);
        let library = project.directory.exists().then(open).transpose()?;
        let _lock = library
            .as_ref()
            .map(|db| db.manual_lock(source))
            .transpose()
            .map_err(|_| StatusCode::LOCKED)?;
        let attempt = match &library {
            Some(db) => db.begin_read(source).map_err(|_| FAILURE)?,
            None => None,
        };
        let snapshot = match &review {
            Pending::Folder(local) => local
                .read(&selection.files)
                .map_err(|_| StatusCode::CONFLICT),
            Pending::GitHub(remote) => remote.read(&selection.files).map_err(remote_error),
            Pending::Repository(_) => unreachable!(),
        };
        if let (Some(db), Some(attempt)) = (&library, attempt)
            && snapshot.as_ref().ok().is_none_or(|s| s.used.is_empty())
        {
            db.end_without_link(attempt, snapshot.as_ref().ok().map(|s| s.skipped.len()))
                .map_err(|_| FAILURE)?;
        }
        let mut preview = Preview {
            project_id: None,
            recorded: None,
            snapshot: snapshot?,
        };
        let snapshot = &preview.snapshot;
        if !snapshot.used.is_empty() {
            let mut library = match library {
                Some(library) => library,
                None => open()?,
            };
            let origin = match &review {
                Pending::Folder(folder) => ProjectSource::Folder {
                    root: folder.root.clone(),
                    identity: folder.identity.clone(),
                    rules: snapshot.rules.clone(),
                },
                Pending::GitHub(remote) => ProjectSource::GitHub {
                    repository: remote.github.repository.clone(),
                    repository_id: remote.github.repository_id,
                    branch: remote.branch.clone(),
                },
                Pending::Repository(_) => unreachable!(),
            };
            let reviewed = library
                .link_review(
                    source,
                    attempt,
                    snapshot.skipped.len(),
                    ProjectScope {
                        source: origin,
                        files: snapshot.used.clone(),
                    },
                    &snapshot.facts,
                )
                .map_err(|_| FAILURE)?;
            let github = match review {
                Pending::GitHub(remote) => Some(remote.github),
                _ => None,
            };
            let link = Link {
                started,
                id: reviewed.id.clone(),
                facts: snapshot.facts.clone(),
                github,
                library: Arc::new(Mutex::new(library)),
            };
            if link.github.is_some() {
                preview.recorded = link.recorded(&snapshot.draft).map_err(|_| FAILURE)?;
            }
            preview.project_id = Some(reviewed.id.clone());
            project.schedule.lock().map_err(|_| FAILURE)?.reviewed = Some(reviewed);
            *project.link.lock().map_err(|_| FAILURE)? = Some(link);
        }
        Ok(Json(preview))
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
        || !matches!(
            proposal.recipient,
            Recipient::Codex | Recipient::Report | Recipient::Cli
        )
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
