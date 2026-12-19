use std::{
    env,
    net::Ipv4Addr,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, put},
};
use needhound::{Idea, Library, Scope};
use serde::Deserialize;
use tokio::{net::TcpListener, runtime::Builder, task};

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod browsing;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) mod discover;
#[cfg(target_os = "linux")]
mod project;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod read;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) mod runner;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod schedules;
#[cfg(target_os = "linux")]
mod sharing;
#[cfg(test)]
mod tests;

pub fn serve(
    path: Option<&std::path::Path>,
    github: Option<&str>,
    results: Option<&str>,
    draft: Option<&str>,
    discover: bool,
    personal: bool,
) -> Result<()> {
    let home = env::home_dir().context("Cannot find your home directory")?;
    let directory = home.join(".needhound");
    let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.set_nonblocking(true)?;
    let host = socket.local_addr()?.to_string();
    let app = match (path, github, results) {
        #[cfg(target_os = "linux")]
        _ if let Some(id) = draft => project::draft(&host, id, directory)?,
        #[cfg(not(target_os = "linux"))]
        _ if draft.is_some() => anyhow::bail!("Project reviews require Linux"),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        (None, None, None) if personal => library_router(&host, private_library(&directory)?)?,
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        (None, None, None) if personal => anyhow::bail!("Personal ideas require Linux or macOS"),
        #[cfg(target_os = "linux")]
        (None, None, None) if discover => discover::router(&host, private_library(&directory)?)?,
        #[cfg(not(target_os = "linux"))]
        (None, None, None) if discover => anyhow::bail!("Discover requires Linux"),
        #[cfg(target_os = "linux")]
        (Some(path), _, _) => project::router(&host, path, directory)?,
        #[cfg(target_os = "linux")]
        (_, Some(name), _) => project::github(&host, crate::github::Target::new(name)?, directory)?,
        #[cfg(target_os = "linux")]
        (_, _, Some(id)) => project::results(&host, id, directory)?,
        #[cfg(not(target_os = "linux"))]
        (Some(_), _, _) | (_, Some(_), _) | (_, _, Some(_)) => {
            anyhow::bail!("Project reviews require Linux")
        }
        (None, None, None) => {
            let mut library = Library::open(&directory)?;
            library.seed_sample()?;
            router(&host, library)?
        }
    };
    listen(socket, app)
}

fn listen(socket: std::net::TcpListener, app: Router) -> Result<()> {
    let host = socket.local_addr()?;
    Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let listener = TcpListener::from_std(socket)?;
            println!("Open http://{host}/ in your browser. Press Ctrl+C to stop.");
            axum::serve(listener, app).await?;
            Ok(())
        })
}

struct Session {
    host: String,
    origin: String,
    token: String,
    page: String,
}

fn router(host: &str, library: Library) -> Result<Router> {
    let api = Router::new()
        .route("/ideas", get(ideas))
        .route("/ideas/{id}/saved", put(save))
        .with_state(Arc::new(Mutex::new(library)));
    application(
        host,
        api,
        include_str!("../web/index.html"),
        include_str!("../web/app.js"),
    )
}

fn application(
    host: &str,
    api: Router,
    page: impl Into<String>,
    script: &'static str,
) -> Result<Router> {
    pages(host, api, page.into(), script, &[])
}

fn pages(
    host: &str,
    api: Router,
    page: String,
    script: &'static str,
    extra: &[(&str, &str, &'static str)],
) -> Result<Router> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    let session = Arc::new(Session {
        host: host.to_owned(),
        origin: format!("http://{host}"),
        token: format!("{:032x}", u128::from_be_bytes(bytes)),
        page: page
            .replace("{{public-nav}}", "")
            .replace("{{access}}", include_str!("../web/access.html")),
    });
    let api = api
        .layer(DefaultBodyLimit::max(1024))
        .route_layer(middleware::from_fn_with_state(
            session.clone(),
            authenticate,
        ));

    let mut app = Router::new();
    for &(path, html, js) in extra {
        let html = html
            .replace("{{session}}", &session.token)
            .replace("{{access}}", "")
            .replace("/app.js", &format!("{path}.js"));
        app = app.route(path, get(async move || Html(html))).route(
            &format!("{path}.js"),
            get(async move || ([(header::CONTENT_TYPE, "text/javascript")], js)),
        );
    }
    Ok(app
        .nest("/api", api)
        .route("/", get(index).with_state(session.clone()))
        .route(
            "/app.css",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../web/app.css"),
                )
            }),
        )
        .route(
            "/app.js",
            get(async move || ([(header::CONTENT_TYPE, "text/javascript")], script)),
        )
        .route(
            "/access.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/access.js"),
                )
            }),
        )
        .route(
            "/inter-latin.woff2",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "font/woff2")],
                    include_bytes!("../web/inter-latin.woff2").as_slice(),
                )
            }),
        )
        .route(
            "/inter-license.txt",
            get(async || include_str!("../web/inter-license.txt")),
        )
        .layer(middleware::from_fn_with_state(session, guard)))
}

async fn index(State(session): State<Arc<Session>>) -> Html<String> {
    Html(session.page.replace("{{session}}", &session.token))
}

fn exact(headers: &HeaderMap, name: &str, value: &str) -> bool {
    headers.get_all(name).iter().eq([value])
}

async fn guard(State(session): State<Arc<Session>>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    if !exact(headers, "host", &session.host)
        || request.uri().authority().is_some()
        || ((!request.method().is_safe() || headers.contains_key(header::ORIGIN))
            && !exact(headers, "origin", &session.origin))
        || (headers.contains_key("sec-fetch-site")
            && !exact(headers, "sec-fetch-site", "same-origin")
            && !exact(headers, "sec-fetch-site", "none"))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    headers.insert(
        "cross-origin-resource-policy",
        "same-origin".parse().unwrap(),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        concat!(
            "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; ",
            "connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
        )
        .parse()
        .unwrap(),
    );
    response
}

async fn authenticate(
    State(session): State<Arc<Session>>,
    request: Request,
    next: Next,
) -> Response {
    if !exact(request.headers(), "x-needhound-session", &session.token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

type Store = Arc<Mutex<Library>>;
type ApiResult<T> = Result<T, StatusCode>;
const FAILURE: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn private_directory(directory: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    anyhow::ensure!(directory.is_absolute(), "Expected an absolute library path");
    match std::fs::DirBuilder::new().mode(0o700).create(directory) {
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => (),
        result => result?,
    }
    let metadata = std::fs::symlink_metadata(directory)?;
    anyhow::ensure!(
        metadata.is_dir()
            && metadata.mode() & 0o077 == 0
            && metadata.uid() == rustix::process::geteuid().as_raw(),
        "Library directory must be private and belong to this user"
    );
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn private_library(directory: &std::path::Path) -> Result<Library> {
    use std::os::unix::fs::MetadataExt;
    private_directory(directory)?;
    match std::fs::symlink_metadata(directory.join("needhound.sqlite3")) {
        Ok(metadata) => {
            anyhow::ensure!(
                metadata.uid() == rustix::process::geteuid().as_raw(),
                "Library must belong to this user"
            );
            anyhow::ensure!(
                metadata.is_file() && metadata.nlink() == 1,
                "Library cannot be a link"
            );
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    Library::open(directory)
}

#[cfg(target_os = "macos")]
fn library_router(host: &str, library: Library) -> Result<Router> {
    application(
        host,
        library_api(Arc::new(Mutex::new(library))),
        include_str!("../web/library.html").replace("{{access}}", ""),
        include_str!("../web/library.js"),
    )
}

#[cfg(target_os = "linux")]
fn library_router(host: &str, library: Library) -> Result<Router> {
    let store = Arc::new(Mutex::new(library));
    let api = library_api(store.clone()).nest(
        "/library/agent",
        sharing::router(store, sharing::Scope::Idea),
    );
    application(
        host,
        api,
        include_str!("../web/library.html"),
        include_str!("../web/library.js"),
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn offline(host: &str, library: Library) -> Result<Router> {
    browsing::router(
        host,
        library,
        crate::github::Target::new,
        Box::new(crate::public::anonymous()),
        Box::new(browsing::folder::dialog),
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn library_api(store: Store) -> Router {
    Router::new()
        .route(
            "/library",
            get(async |State(store): State<Store>| {
                query(store, |db| db.personal().map_err(|_| FAILURE)).await
            }),
        )
        .route(
            "/library/activity",
            get(async |State(store): State<Store>| {
                query(store, |db| db.activity().map_err(|_| FAILURE)).await
            }),
        )
        .route(
            "/library/schedule/{id}/{version}",
            axum::routing::delete(
                async |State(store): State<Store>, Path((id, version)): Path<(String, i64)>| {
                    query(store, move |db| {
                        db.stop_project(&id, version)
                            .map_err(|_| StatusCode::CONFLICT)
                    })
                    .await
                },
            ),
        )
        .route(
            "/library/check-gap",
            axum::routing::post(
                async |State(store): State<Store>, Json(check): Json<needhound::GapCheck>| {
                    query(store, move |db| {
                        db.check_gap(check).map_err(|_| StatusCode::CONFLICT)
                    })
                    .await
                },
            ),
        )
        .route(
            "/library/review/{snapshot}",
            put(
                async |State(store): State<Store>,
                       Path(snapshot): Path<String>,
                       Json(choice): Json<needhound::Placement>| {
                    query(store, move |db| {
                        db.place(&snapshot, choice)
                            .map_err(|_| StatusCode::CONFLICT)
                    })
                    .await
                },
            ),
        )
        .route(
            "/library/{id}",
            put(
                async |State(store): State<Store>,
                       Path(id): Path<String>,
                       Json(change): Json<needhound::Change>| {
                    query(store, move |db| {
                        if !db.decide(&id, change).map_err(|_| FAILURE)? {
                            return Err(StatusCode::CONFLICT);
                        }
                        Ok(())
                    })
                    .await
                },
            ),
        )
        .with_state(store)
}

async fn query<T: Send + 'static>(
    store: Store,
    operation: impl FnOnce(&Library) -> ApiResult<T> + Send + 'static,
) -> ApiResult<Json<T>> {
    task::spawn_blocking(move || {
        let library = store.lock().map_err(|_| FAILURE)?;
        operation(&library).map(Json)
    })
    .await
    .map_err(|_| FAILURE)?
}

async fn ideas(State(store): State<Store>) -> ApiResult<Json<Vec<Idea>>> {
    query(store, |library| {
        library.ideas(Scope::Sample).map_err(|_| FAILURE)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    revision: i64,
    saved: bool,
}

async fn save(
    State(store): State<Store>,
    Path(id): Path<String>,
    Json(decision): Json<Decision>,
) -> ApiResult<Json<Idea>> {
    query(store, move |library| {
        let read = || {
            library
                .idea(Scope::Sample, &id)
                .map_err(|_| FAILURE)?
                .ok_or(StatusCode::NOT_FOUND)
        };
        if read()?.revision != decision.revision {
            return Err(StatusCode::CONFLICT);
        }
        library
            .set_saved(Scope::Sample, &id, decision.revision, decision.saved)
            .map_err(|_| FAILURE)?;
        read()
    })
    .await
}
