use std::{process::Stdio, time::Duration};

use tokio::{process::Command, sync::Mutex, time::timeout};

use super::*;
use crate::{
    local::{self, Refused},
    web::{
        approvals::LIFETIME,
        error::{DIALOG_OPEN, DIALOG_TIMEOUT, NO_DIALOG},
    },
};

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

#[derive(Default)]
pub(crate) struct Desk {
    busy: Arc<Mutex<()>>,
    reviews: Approvals<(Review, Version)>,
}

pub(crate) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route(
            "/folder",
            put(choose)
                .layer(DefaultBodyLimit::max(8192))
                .post(read_files)
                .delete(cancel),
        )
        .with_state(app.clone())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::web) struct Choose {
    pub(in crate::web) path: Option<String>,
}

async fn ask(picker: &Picker, limit: Duration) -> ApiResult<Option<String>> {
    let output = timeout(
        limit,
        picker()
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| DIALOG_TIMEOUT)?
    .map_err(|_| NO_DIALOG)?;
    if !output.status.success() {
        #[cfg(target_os = "linux")]
        if output.status.code() == Some(1) && output.stdout.is_empty() {
            return Ok(None);
        }
        return Err(NO_DIALOG);
    }
    if output.stdout == b"\n" {
        return Ok(None);
    }
    let path = String::from_utf8(output.stdout).map_err(|_| Refused::Unsupported)?;
    let path = path.strip_suffix('\n').ok_or(Refused::Unsupported)?;
    Ok(Some(path.to_owned()))
}

/// One folder that the person typed or chose in the system window. Its files are not read.
pub(in crate::web) async fn chosen(
    app: &Arc<App>,
    path: Option<String>,
) -> ApiResult<Option<local::Review>> {
    let busy = app
        .folders
        .busy
        .clone()
        .try_lock_owned()
        .map_err(|_| DIALOG_OPEN)?;
    let path = match path {
        Some(path) => path,
        None => match ask(&app.picker, LIFETIME).await? {
            Some(path) => path,
            None => return Ok(None),
        },
    };
    let app = app.clone();
    blocking(move || {
        let _busy = busy;
        let folder = local::Review::prepare_outside(path.as_ref(), Some(&app.directory))?;
        Ok(Some(folder))
    })
    .await
}

pub(in crate::web) fn offer(
    app: &App,
    db: &Library,
    folder: local::Review,
) -> ApiResult<Json<Value>> {
    let version = db.folder_version(&folder.identity)?;
    let mut view = serde_json::to_value(&folder).map_err(|_| LOCAL)?;
    view["project_id"] = Value::Null;
    view["files"] = json!([]);
    if let Some((id, _)) = &version {
        view["project_id"] = json!(id);
        view["files"] = json!(db.approved_files(id)?.1);
    }
    let key = folder.identity.clone();
    let offer = (Review::Folder(folder), version);
    view["nonce"] = json!(app.folders.reviews.issue(key, offer)?);
    Ok(Json(view))
}

async fn choose(
    State(app): State<Arc<App>>,
    Input(choice): Input<Choose>,
) -> ApiResult<Json<Value>> {
    let Some(folder) = chosen(&app, choice.path).await? else {
        return Ok(Json(Value::Null));
    };
    blocking(move || offer(&app, &lock(&app.store), folder)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    nonce: String,
}

async fn cancel(
    State(app): State<Arc<App>>,
    Input(choice): Input<Cancel>,
) -> ApiResult<StatusCode> {
    app.folders.reviews.take(&choice.nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Files {
    nonce: String,
    files: Vec<String>,
}

async fn read_files(
    State(app): State<Arc<App>>,
    Input(choice): Input<Files>,
) -> ApiResult<Json<Value>> {
    blocking(move || {
        let desk = &app.folders;
        let _busy = desk.busy.try_lock().map_err(|_| BUSY)?;
        let (review, version) = desk.reviews.take(&choice.nonce)?;
        read::read(&app, &review, &choice.files, &version)
    })
    .await
}

#[tokio::test]
async fn a_forgotten_folder_window_closes_and_says_so() {
    let picker: Picker = Box::new(|| {
        let mut command = Command::new("/bin/sleep");
        command.arg("60");
        command
    });
    let answer = ask(&picker, Duration::from_millis(50)).await;
    assert_eq!(answer.unwrap_err(), DIALOG_TIMEOUT);
}
