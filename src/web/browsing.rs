use super::{
    read::{self, Destination, Pending, Preview},
    *,
};
use crate::github;
use axum::routing::post;
use serde_json::{Value, json};
use std::time::{Duration, Instant, SystemTime};

pub(super) mod folder;

const STALE: StatusCode = StatusCode::CONFLICT;
const LIFETIME: Duration = Duration::from_secs(300);

struct Offer<T> {
    key: String,
    nonce: String,
    created: SystemTime,
    started: Instant,
    scope: T,
}

impl<T> Offer<T> {
    fn current(&self) -> bool {
        self.started.elapsed() < LIFETIME && self.created.elapsed().is_ok_and(|age| age < LIFETIME)
    }
}

pub(super) struct Reviews<T>(Mutex<Vec<Offer<T>>>);

impl<T> Reviews<T> {
    pub(super) fn new() -> Self {
        Self(Mutex::default())
    }

    pub(super) fn issue(&self, key: String, scope: T) -> ApiResult<String> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| FAILURE)?;
        let nonce = format!("{:032x}", u128::from_be_bytes(bytes));
        let mut offers = self.0.lock().map_err(|_| FAILURE)?;
        offers.retain(|offer| offer.key != key && offer.current());
        if offers.len() == 32 {
            offers.remove(0);
        }
        offers.push(Offer {
            key,
            nonce: nonce.clone(),
            scope,
            created: SystemTime::now(),
            started: Instant::now(),
        });
        Ok(nonce)
    }

    pub(super) fn take(&self, nonce: &str) -> ApiResult<T> {
        let mut offers = self.0.lock().map_err(|_| FAILURE)?;
        let index = offers.iter().position(|o| o.nonce == nonce).ok_or(STALE)?;
        let offer = offers.remove(index);
        offer.current().then_some(offer.scope).ok_or(STALE)
    }
}

type Selector = dyn Fn(&str) -> Result<github::Target> + Send + Sync;

struct Repositories {
    store: Store,
    select: Box<Selector>,
    reviews: Reviews<Step>,
    busy: Mutex<()>,
}

enum Step {
    Metadata(github::Target),
    Files(github::Review, Option<(String, i64)>),
}

pub(super) fn router(
    host: &str,
    library: Library,
    select: impl Fn(&str) -> Result<github::Target> + Send + Sync + 'static,
    fetch: Box<crate::discover::Fetch>,
    picker: folder::Picker,
) -> Result<Router> {
    let directory = library.directory().canonicalize()?;
    let store = Arc::new(Mutex::new(library));
    let public = Router::new()
        .route(
            "/github",
            get(history)
                .put(select_repository)
                .post(check)
                .delete(cancel),
        )
        .route("/github/files", post(files))
        .route("/github/{id}/results", get(results))
        .route("/github/{id}/results/{reference}", get(recorded))
        .with_state(Arc::new(Repositories {
            store: store.clone(),
            select: Box::new(select),
            reviews: Reviews::new(),
            busy: Mutex::default(),
        }))
        .merge(discover::manual(store.clone(), fetch));
    let api = library_api(store.clone())
        .nest("/public", public)
        .merge(folder::routes(store, directory, picker));
    let nav = include_str!("../../web/public-nav.html");
    let home = include_str!("../../web/library.html")
        .replace("{{access}}", "")
        .replace("{{public-nav}}", nav);
    let project = include_str!("../../web/project.html").replace("{{public-nav}}", nav);
    let discover = include_str!("../../web/discover.html").replace("{{public-nav}}", nav);
    pages(
        host,
        api,
        home,
        include_str!("../../web/library.js"),
        &[
            ("/folder", &project, include_str!("../../web/project.js")),
            ("/github", &project, include_str!("../../web/project.js")),
            (
                "/discover",
                &discover,
                include_str!("../../web/discover.js"),
            ),
        ],
    )
}

#[test]
fn expired_scope_cannot_be_approved_or_replace_another_target() {
    let reviews = Reviews::new();
    let first = reviews.issue("example/tide".into(), 1).unwrap();
    let second = reviews.issue("example/snow".into(), 2).unwrap();
    reviews.0.lock().unwrap()[0].created -= LIFETIME;
    assert_eq!(reviews.take(&first), Err(STALE));
    assert_eq!(reviews.take(&second), Ok(2));
    assert_eq!(reviews.take(&second), Err(STALE));
}

async fn history(State(app): State<Arc<Repositories>>) -> ApiResult<Json<Vec<Value>>> {
    query(app.store.clone(), |db| {
        db.github_history().map_err(|_| FAILURE)
    })
    .await
}

async fn results(
    State(app): State<Arc<Repositories>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    archive(app, id, None).await
}

async fn recorded(
    State(app): State<Arc<Repositories>>,
    Path((id, reference)): Path<(String, String)>,
) -> ApiResult<Json<Vec<Value>>> {
    archive(app, id, Some(reference)).await
}

async fn archive(
    app: Arc<Repositories>,
    id: String,
    reference: Option<String>,
) -> ApiResult<Json<Vec<Value>>> {
    query(app.store.clone(), move |db| {
        let records = match reference {
            Some(key) => db.result_by_reference(&id, &key),
            None => db.results(&id),
        }
        .map_err(|_| FAILURE)?;
        if records.is_empty() || records.iter().any(|r| r.github.is_none()) {
            return Err(StatusCode::NOT_FOUND);
        }
        Ok(records.iter().map(needhound::LocalResult::view).collect())
    })
    .await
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
    State(app): State<Arc<Repositories>>,
    Json(choice): Json<Choice>,
) -> ApiResult<Json<Value>> {
    let target = (app.select)(&choice.repository).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let repository = target.repository.clone();
    let _busy = app.busy.try_lock().map_err(|_| StatusCode::LOCKED)?;
    let nonce = app
        .reviews
        .issue(repository.to_ascii_lowercase(), Step::Metadata(target))?;
    Ok(Json(json!({ "repository": repository, "nonce":nonce })))
}

async fn cancel(
    State(app): State<Arc<Repositories>>,
    Json(choice): Json<Approval>,
) -> ApiResult<StatusCode> {
    app.reviews.take(&choice.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn check(
    State(app): State<Arc<Repositories>>,
    Json(choice): Json<Approval>,
) -> ApiResult<Json<Value>> {
    task::spawn_blocking(move || {
        let _busy = app.busy.try_lock().map_err(|_| StatusCode::LOCKED)?;
        let Step::Metadata(target) = app.reviews.take(&choice.nonce)? else {
            return Err(STALE);
        };
        if target.repository != choice.repository {
            return Err(STALE);
        }
        let review = target.check().map_err(read::remote_error)?;
        let version = app
            .store
            .lock()
            .map_err(|_| FAILURE)?
            .github_version(review.github.repository_id)
            .map_err(|_| FAILURE)?;
        let mut view = serde_json::to_value(&review).map_err(|_| FAILURE)?;
        view["github"]["repository_id"] = json!(review.github.repository_id.to_string());
        let nonce = app.reviews.issue(
            review.github.repository.to_ascii_lowercase(),
            Step::Files(review, version),
        )?;
        view["nonce"] = json!(nonce);
        Ok(Json(view))
    })
    .await
    .map_err(|_| FAILURE)?
}

async fn files(
    State(app): State<Arc<Repositories>>,
    Json(choice): Json<Selection>,
) -> ApiResult<Json<Preview>> {
    task::spawn_blocking(move || {
        let _busy = app.busy.try_lock().map_err(|_| StatusCode::LOCKED)?;
        let Step::Files(review, version) = app.reviews.take(&choice.nonce)? else {
            return Err(STALE);
        };
        if choice.repository != review.github.repository
            || choice.commit != review.github.commit
            || !review.accepts(&choice.files)
        {
            return Err(STALE);
        }
        let (preview, _) = read::read(
            Pending::GitHub(review),
            &choice.files,
            Destination::Personal(&app.store, version),
        )?;
        Ok(Json(preview))
    })
    .await
    .map_err(|_| FAILURE)?
}
