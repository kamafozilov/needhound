use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use anyhow::{Context, Result};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, put},
};
use needhound::Library;
use serde::Deserialize;
use tokio::task;

use crate::{discover::Fetch, github, public};

mod activity;
mod agents;
mod approvals;
mod assets;
mod browsing;
mod discover;
mod error;
mod example;
mod library;
mod projects;
mod read;
mod removal;
mod runner;
mod runs;
mod schedules;
mod settings;
mod state;
#[cfg(test)]
mod tests;

use error::{Error, Input, LOCAL, NOT_FOUND, SESSION};
pub(crate) use state::Live;

type ApiResult<T> = Result<T, Error>;
type Selector = dyn Fn(&str) -> Result<github::Target> + Send + Sync;
type Clock = dyn Fn() -> i64 + Send + Sync;

pub(crate) struct Outside {
    select: Box<Selector>,
    fetch: Box<Fetch>,
    picker: browsing::folder::Picker,
    clock: Box<Clock>,
}

impl Outside {
    pub(crate) fn real() -> Self {
        Self {
            select: Box::new(github::Target::new),
            fetch: Box::new(public::anonymous()),
            picker: Box::new(browsing::folder::dialog),
            clock: Box::new(runner::now),
        }
    }
}

struct App {
    port: u16,
    session: String,
    directory: PathBuf,
    store: Mutex<Library>,
    live: Arc<Live>,
    reads: read::Reads,
    runs: runs::Runs,
    schedules: schedules::Schedules,
    folders: browsing::folder::Desk,
    repositories: browsing::Desk,
    select: Box<Selector>,
    fetch: Box<Fetch>,
    picker: browsing::folder::Picker,
    clock: Box<Clock>,
}

impl App {
    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }
}

const PAGES: [&str; 33] = [
    "/",
    "/welcome",
    "/example",
    "/ideas",
    "/ideas/{id}",
    "/ideas/{id}/changes",
    "/ideas/{id}/history",
    "/updates",
    "/updates/{snapshot}",
    "/library/saved",
    "/library/dismissed",
    "/library/implemented",
    "/library/resolved",
    "/projects",
    "/projects/{id}",
    "/projects/{id}/results/{reference}",
    "/projects/{id}/manage",
    "/add",
    "/add/folder",
    "/add/github",
    "/discover",
    "/discover/{topic}",
    "/discover/{topic}/{reference}",
    "/schedule",
    "/schedule/{kind}/{target}",
    "/runs/new",
    "/runs/{id}",
    "/activity",
    "/settings",
    "/settings/agents",
    "/settings/sharing",
    "/settings/data",
    "/settings/about",
];

fn start(port: u16, library: Library, outside: Outside) -> Result<Arc<App>> {
    let app = Arc::new(App {
        port,
        session: approvals::random().map_err(|_| anyhow::anyhow!("No random numbers"))?,
        directory: library.directory().canonicalize()?,
        store: Mutex::new(library),
        live: Arc::default(),
        reads: read::Reads::default(),
        runs: runs::Runs::new(),
        schedules: schedules::Schedules::new(),
        folders: browsing::folder::Desk::default(),
        repositories: browsing::Desk::default(),
        select: outside.select,
        fetch: outside.fetch,
        picker: outside.picker,
        clock: outside.clock,
    });
    {
        let db = lock(&app.store);
        db.recover(app.now())?;
        db.sweep_locks()?;
    }
    runs::start(&app)?;
    Ok(app)
}

pub(crate) fn open(port: u16, library: Library, outside: Outside) -> Result<(Router, Arc<Live>)> {
    let app = start(port, library, outside)?;
    Ok((router(&app), app.live.clone()))
}

fn router(app: &Arc<App>) -> Router {
    let api = [
        activity::routes,
        agents::routes,
        browsing::routes,
        browsing::folder::routes,
        discover::routes,
        example::routes,
        library::routes,
        projects::routes,
        removal::routes,
        runs::routes,
        schedules::routes,
        settings::routes,
        state::routes,
    ]
    .iter()
    .fold(Router::new(), |api, routes| api.merge(routes(app)))
    .fallback(error::not_found)
    .method_not_allowed_fallback(error::no_method)
    .layer(DefaultBodyLimit::max(1024))
    .layer(middleware::from_fn_with_state(app.clone(), authenticate));
    let pages = PAGES
        .iter()
        .fold(Router::new(), |pages, path| pages.route(path, get(shell)))
        .route("/github", get(async || Redirect::to("/add/github")))
        .route("/folder", get(async || Redirect::to("/add/folder")))
        .route("/library", get(async || Redirect::to("/library/saved")))
        .route("/assets/{*path}", get(assets::file))
        .fallback(async |app| (StatusCode::NOT_FOUND, shell(app).await))
        .with_state(app.clone());
    pages
        .nest("/api", api)
        .layer(middleware::from_fn_with_state(app.clone(), guard))
}

async fn shell(State(app): State<Arc<App>>) -> Html<String> {
    let session = app.session.clone();
    let theme = blocking(move || Ok(lock(&app.store).settings()?.theme))
        .await
        .unwrap_or_default();
    Html(
        assets::SHELL
            .replace("{{session}}", &session)
            .replace("{{theme}}", theme.name()),
    )
}

fn exact(headers: &HeaderMap, name: &str, value: &str) -> bool {
    headers.get_all(name).iter().eq([value])
}

async fn guard(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let host = app.host();
    let origin = format!("http://{host}");
    let allowed = exact(headers, "host", &host)
        && request.uri().authority().is_none()
        && ((request.method().is_safe() && !headers.contains_key(header::ORIGIN))
            || exact(headers, "origin", &origin))
        && (!headers.contains_key("sec-fetch-site")
            || exact(headers, "sec-fetch-site", "same-origin")
            || exact(headers, "sec-fetch-site", "none"));
    let mut response = if allowed {
        next.run(request).await
    } else {
        SESSION.into_response()
    };
    for (name, value) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("cross-origin-resource-policy", "same-origin"),
        (
            "content-security-policy",
            "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; \
             img-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; \
             form-action 'none'",
        ),
    ] {
        response
            .headers_mut()
            .insert(name, header::HeaderValue::from_static(value));
    }
    response
}

async fn authenticate(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    if !exact(request.headers(), "x-needhound-session", &app.session) {
        return SESSION.into_response();
    }
    next.run(request).await
}

pub(crate) fn private_directory(directory: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    anyhow::ensure!(directory.is_absolute(), "Expected an absolute library path");
    match std::fs::DirBuilder::new().mode(0o700).create(directory) {
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => (),
        result => result.context("cannot create ~/.needhound")?,
    }
    let metadata = std::fs::symlink_metadata(directory)?;
    anyhow::ensure!(
        !metadata.is_symlink(),
        "~/.needhound is a link. NeedHound uses only a real folder. Nothing was read."
    );
    anyhow::ensure!(
        metadata.is_dir(),
        "~/.needhound is not a folder. Move it away, then try again. Nothing was read."
    );
    anyhow::ensure!(
        metadata.uid() == rustix::process::geteuid().as_raw(),
        "~/.needhound belongs to another user. Nothing was read."
    );
    anyhow::ensure!(
        metadata.mode() & 0o077 == 0,
        "Other users can open ~/.needhound. Run chmod 700 ~/.needhound, then try again. Nothing was read."
    );
    Ok(())
}

pub(crate) fn private_library(directory: &std::path::Path) -> Result<Library> {
    use std::os::unix::fs::MetadataExt;
    private_directory(directory)?;
    match std::fs::symlink_metadata(directory.join("needhound.sqlite3")) {
        Ok(metadata) => {
            anyhow::ensure!(
                metadata.uid() == rustix::process::geteuid().as_raw(),
                "~/.needhound/needhound.sqlite3 belongs to another user. Nothing was read."
            );
            anyhow::ensure!(
                metadata.is_file() && metadata.nlink() == 1,
                "~/.needhound/needhound.sqlite3 is a link. NeedHound uses only a real file. Nothing was read."
            );
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    Library::open(directory)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn blocking<T: Send + 'static>(
    operation: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    task::spawn_blocking(operation).await.map_err(|_| LOCAL)?
}

async fn query<T: Send + 'static>(
    app: &Arc<App>,
    operation: impl FnOnce(&mut Library) -> ApiResult<T> + Send + 'static,
) -> ApiResult<Json<T>> {
    let app = app.clone();
    blocking(move || operation(&mut lock(&app.store)).map(Json)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
