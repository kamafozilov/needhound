use axum::{
    extract::Path,
    http::header::CONTENT_TYPE,
    response::{IntoResponse, Response},
};

use super::{Error, error::NOT_FOUND};

pub(super) const SHELL: &str = include_str!("../../web/index.html");

macro_rules! assets {
    ($($path:literal)*) => {
        &[$(($path, include_bytes!(concat!("../../web/", $path)))),*]
    };
}

pub(super) const FILES: &[(&str, &[u8])] = assets![
    "css/activity.css"
    "css/add.css"
    "css/agents.css"
    "css/base.css"
    "css/discover.css"
    "css/gates.css"
    "css/home.css"
    "css/idea.css"
    "css/library.css"
    "css/map.css"
    "css/projects.css"
    "css/run.css"
    "css/schedule.css"
    "css/search.css"
    "css/settings.css"
    "css/updates.css"
    "css/welcome.css"
    "fonts/atkinson-mono-OFL.txt"
    "fonts/atkinson-mono.woff2"
    "fonts/jetbrains-mono-OFL.txt"
    "fonts/jetbrains-mono-cyrillic.woff2"
    "fonts/national-park-OFL.txt"
    "fonts/national-park.woff2"
    "fonts/onest-OFL.txt"
    "fonts/onest-cyrillic.woff2"
    "icons/deep-across.svg"
    "icons/deep.svg"
    "icons/hound.svg"
    "icons/river-across.svg"
    "icons/river.svg"
    "js/api.js"
    "js/decide.js"
    "js/draft.js"
    "js/format.js"
    "js/gates.js"
    "js/icons.js"
    "js/main.js"
    "js/model.js"
    "js/reading.js"
    "js/removal.js"
    "js/router.js"
    "js/rows.js"
    "js/state.js"
    "js/ui.js"
    "js/views/activity.js"
    "js/views/add.js"
    "js/views/agents.js"
    "js/views/check.js"
    "js/views/discover.js"
    "js/views/example.js"
    "js/views/home.js"
    "js/views/idea.js"
    "js/views/library.js"
    "js/views/manage.js"
    "js/views/project.js"
    "js/views/projects.js"
    "js/views/run.js"
    "js/views/schedule.js"
    "js/views/search.js"
    "js/views/settings.js"
    "js/views/updates.js"
    "js/views/welcome.js"
];

fn kind(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, end)| end) {
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        _ => "text/plain; charset=utf-8",
    }
}

pub(super) async fn file(Path(path): Path<String>) -> Result<Response, Error> {
    let (name, bytes) = FILES
        .iter()
        .find(|(name, _)| *name == path)
        .ok_or(NOT_FOUND)?;
    Ok(([(CONTENT_TYPE, kind(name))], *bytes).into_response())
}
