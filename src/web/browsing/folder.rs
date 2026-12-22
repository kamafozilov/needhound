use std::{path::PathBuf, process::Stdio};

use tokio::{process::Command, sync::Mutex, time::timeout};

use super::*;
use crate::local::Review;

pub(crate) type Picker = Box<dyn Fn() -> Command + Send + Sync>;

pub(crate) fn dialog() -> Command {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/usr/bin/osascript");
        command.args([
            "-e",
            r#"use framework "AppKit"
use scripting additions
set picker to current application's NSApplication's sharedApplication()
picker's setActivationPolicy:1
picker's finishLaunching()
picker's activateIgnoringOtherApps:true
try
    return POSIX path of (choose folder with prompt "Choose a project to review in NeedHound")
on error number -128
    return ""
end try"#,
        ]);
        command
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = Command::new("/usr/bin/zenity");
        command.args([
            "--file-selection",
            "--directory",
            "--title=Choose a project to review in NeedHound",
        ]);
        command
    };
    command.current_dir("/");
    command
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn system_picker_script_compiles_without_opening_a_dialog() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let picker = dialog();
    let picker = picker.as_std();
    assert_eq!(picker.get_program(), "/usr/bin/osascript");
    let status = std::process::Command::new("/usr/bin/osacompile")
        .arg("-o")
        .arg(dir.path().join("picker.scpt"))
        .args(picker.get_args())
        .status()?;
    assert!(status.success());
    Ok(())
}

struct Folders {
    store: Store,
    directory: PathBuf,
    picker: Picker,
    busy: Arc<Mutex<()>>,
    reviews: Reviews<(Review, Option<(String, i64)>)>,
    schedules: Arc<Schedules>,
}

pub(super) fn routes(
    store: Store,
    directory: PathBuf,
    picker: Picker,
    schedules: Arc<Schedules>,
) -> Router {
    Router::new()
        .route("/folder", put(choose).post(read_files).delete(cancel))
        .with_state(Arc::new(Folders {
            store,
            directory,
            picker,
            busy: Arc::default(),
            reviews: Reviews::new(),
            schedules,
        }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choose {}

async fn choose(State(app): State<Arc<Folders>>, Json(_): Json<Choose>) -> ApiResult<Json<Value>> {
    let busy = app
        .busy
        .clone()
        .try_lock_owned()
        .map_err(|_| StatusCode::LOCKED)?;
    let output = timeout(
        LIFETIME,
        (app.picker)()
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if !output.status.success() {
        #[cfg(target_os = "linux")]
        if output.status.code() == Some(1) && output.stdout.is_empty() {
            return Ok(Json(Value::Null));
        }
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    if output.stdout == b"\n" {
        return Ok(Json(Value::Null));
    }
    let path = String::from_utf8(output.stdout).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    task::spawn_blocking(move || {
        let _busy = busy;
        let path = path
            .strip_suffix('\n')
            .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
        let review = Review::prepare_outside(path.as_ref(), Some(&app.directory))
            .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
        let version = app
            .store
            .lock()
            .map_err(|_| FAILURE)?
            .folder_version(&review.identity)
            .map_err(|_| FAILURE)?;
        let mut view = serde_json::to_value(&review).map_err(|_| FAILURE)?;
        let nonce = app
            .reviews
            .issue(review.identity.clone(), (review, version))?;
        view["nonce"] = json!(nonce);
        Ok(Json(view))
    })
    .await
    .map_err(|_| FAILURE)?
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    nonce: String,
}

async fn cancel(
    State(app): State<Arc<Folders>>,
    Json(choice): Json<Cancel>,
) -> ApiResult<StatusCode> {
    app.reviews.take(&choice.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Files {
    nonce: String,
    files: Vec<String>,
}

async fn read_files(
    State(app): State<Arc<Folders>>,
    Json(choice): Json<Files>,
) -> ApiResult<Json<Preview>> {
    task::spawn_blocking(move || {
        let _busy = app.busy.try_lock().map_err(|_| StatusCode::LOCKED)?;
        let (review, version) = app.reviews.take(&choice.nonce)?;
        if !review.accepts(&choice.files) {
            return Err(STALE);
        }
        let (preview, linked) = read::read(
            Pending::Folder(review),
            &choice.files,
            Destination::Personal(&app.store, version),
        )?;
        if let Some((_, reviewed)) = linked {
            app.schedules.reviewed(reviewed)?;
        }
        Ok(Json(preview))
    })
    .await
    .map_err(|_| FAILURE)?
}
