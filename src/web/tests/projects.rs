use std::{path::Path, sync::atomic::Ordering};

use tokio::process::Command;

use super::{fixture::*, *};

fn service(data: &Path) -> Result<Fixture> {
    let picker = Box::new(|| panic!("unexpected folder dialog"));
    Fixture::with(Library::open(data)?, "complete", picker, |_| {
        panic!("unexpected request")
    })
}

fn listed(app: &Fixture, id: &str) -> Value {
    let projects = app.get("/api/projects");
    let all = projects.as_array().unwrap();
    all.iter().find(|p| p["id"] == id).unwrap().clone()
}

fn act(app: &Fixture, id: &str, action: &str) -> Value {
    let method = if action == "disconnect" {
        "POST"
    } else {
        "PUT"
    };
    let status = if action == "disconnect" {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::OK
    };
    let path = format!("/api/projects/{id}/{action}");
    app.call(method, &path, json!({}), status)
}

fn locate(app: &Fixture, id: &str, root: &Path) -> Value {
    let path = format!("/api/projects/{id}/locate");
    app.call("PUT", &path, json!({"path":root}), StatusCode::OK)
}

fn idea(data: &Path, id: &str) -> Result<()> {
    let recommendation = Box::new(recommendation()?);
    let outcome = Outcome::Recommendation { recommendation };
    Library::open(data)?.record_result(id, &[1; 32], outcome, || Ok(()))?;
    Ok(())
}

fn files(offer: &Value) -> Value {
    json!({"nonce":offer["nonce"], "files":["README.md"]})
}

#[test]
fn reading_again_offers_the_known_folder_and_opens_no_file() -> Result<()> {
    let dir = private()?;
    let data = private()?;
    let root = tide(dir.path())?;
    let app = service(data.path())?;
    let id = app.folder(&root, &["README.md"]);
    #[cfg(target_os = "linux")]
    let watch = {
        use rustix::fs::inotify;
        let watch = inotify::init(inotify::CreateFlags::NONBLOCK)?;
        inotify::add_watch(&watch, &root, inotify::WatchFlags::ACCESS)?;
        watch
    };
    let offer = act(&app, &id, "read");
    assert_eq!(
        (&offer["project_id"], &offer["files"], &offer["root"]),
        (&json!(id), &json!(["README.md"]), &json!(root))
    );
    let sources = offer["sources"].as_array().unwrap();
    let usable: Vec<_> = sources
        .iter()
        .map(|s| (&s["name"], &s["unavailable"]))
        .collect();
    let missing = json!("Not in this folder");
    assert_eq!(
        usable,
        [
            (&json!("README.md"), &json!(false)),
            (&json!("Cargo.toml"), &missing),
            (&json!("package.json"), &json!(false)),
            (&json!("pyproject.toml"), &missing)
        ]
    );
    #[cfg(target_os = "linux")]
    {
        let mut buf = [std::mem::MaybeUninit::uninit(); 1024];
        let mut events = rustix::fs::inotify::Reader::new(&watch, &mut buf);
        assert!(matches!(events.next(), Err(rustix::io::Errno::WOULDBLOCK)));
    }
    let read = app.call("POST", "/api/folder", files(&offer), StatusCode::OK);
    assert_eq!(read["project_id"], json!(id));

    let moved = dir.path().join("moved");
    fs::rename(&root, &moved)?;
    let path = format!("/api/projects/{id}/read");
    app.refuse("PUT", &path, json!({}), "folder_not_found");
    assert_eq!(listed(&app, &id)["state"], "not_found");
    tide(dir.path())?;
    let error = app.refuse("PUT", &path, json!({}), "folder_not_found");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("Another folder")
    );
    fs::remove_dir_all(&root)?;
    fs::rename(&moved, &root)?;
    act(&app, &id, "read");
    assert_eq!(listed(&app, &id)["state"], "linked");
    app.refuse("PUT", "/api/projects/other/read", json!({}), "not_found");
    app.refuse("PUT", &path, json!({"path":root}), "invalid");
    Ok(())
}

#[test]
fn a_repository_that_is_gone_is_marked_until_it_is_read_again() -> Result<()> {
    use crate::public::Error;
    let data = private()?;
    let id = Fixture::new(Library::open(data.path())?)?.read();
    let gone = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let missing = gone.clone();
    let outside = Outside {
        select: Box::new(move |_| {
            let missing = missing.clone();
            Ok(crate::github::tests::failing(move || {
                missing.load(Ordering::SeqCst).then_some(Error::NotPublic)
            }))
        }),
        fetch: Box::new(|_, _| panic!("unexpected search")),
        picker: Box::new(|| panic!("unexpected folder dialog")),
        clock: Box::new(|| START),
    };
    let router = open(PORT, Library::open(data.path())?, outside)?.0;
    let mut app = Fixture::new(Library::open(data.path())?)?;
    app.session = token(&router);
    app.app = router;
    let offer = act(&app, &id, "read");
    assert_eq!(offer["repository"], "example/tide");
    assert_eq!(listed(&app, &id)["state"], "linked");
    app.refuse("POST", "/api/public/github", offer, "repository_not_public");
    let project = listed(&app, &id);
    assert_eq!(project["state"], "not_found");
    assert!(project["last_error"].as_str().unwrap().contains("public"));
    let path = format!("/api/projects/{id}/locate");
    app.refuse("PUT", &path, json!({"path":"/tmp"}), "invalid");
    gone.store(false, Ordering::SeqCst);
    assert_eq!(app.read(), id);
    let project = listed(&app, &id);
    assert_eq!(
        (&project["state"], &project["last_error"]),
        (&json!("linked"), &Value::Null)
    );
    Ok(())
}

#[test]
fn a_moved_folder_keeps_every_record_and_loses_its_schedule() -> Result<()> {
    let dir = private()?;
    let data = private()?;
    let root = tide(dir.path())?;
    let app = service(data.path())?;
    let id = app.folder(&root, &["README.md"]);
    idea(data.path(), &id)?;
    app.enable(&app.offer("project", &id, 0));
    let results = app.get(&format!("/api/projects/{id}/results"));
    let path = format!("/api/projects/{id}/locate");

    let moved = dir.path().canonicalize()?.join("oʻquv-markazi");
    fs::rename(&root, &moved)?;
    let old = locate(&app, &id, &moved);
    assert_eq!(
        (
            &old["old"],
            &old["new"],
            &old["same"],
            &old["other_project"]
        ),
        (&json!(root), &json!(moved), &json!(true), &Value::Null)
    );
    let ticket = json!({"nonce":old["nonce"]});
    app.call("DELETE", &path, ticket.clone(), StatusCode::NO_CONTENT);
    app.refuse("POST", &path, ticket, "used");
    assert_eq!(listed(&app, &id)["root"], json!(root));
    let pending = app.choose(&moved);
    let first = locate(&app, &id, &moved);
    let offer = locate(&app, &id, &moved);
    app.refuse("POST", &path, json!({"nonce":first["nonce"]}), "stale");
    app.call(
        "POST",
        &path,
        json!({"nonce":offer["nonce"]}),
        StatusCode::NO_CONTENT,
    );
    let project = listed(&app, &id);
    assert_eq!(
        (&project["root"], &project["name"], &project["state"]),
        (&json!(moved), &json!("oʻquv-markazi"), &json!("linked"))
    );
    assert_eq!(project["schedule"]["mode"], "manual");
    assert_eq!(project["ideas"], 1);
    assert_eq!(app.get(&format!("/api/projects/{id}/results")), results);
    app.refuse("POST", "/api/folder", files(&pending), "stale");

    let other = tide(dir.path())?;
    let offer = locate(&app, &id, &other);
    assert_eq!(
        (&offer["same"], &offer["other_project"]),
        (&json!(false), &Value::Null)
    );
    let owner = app.folder(&other, &["README.md"]);
    app.refuse("POST", &path, json!({"nonce":offer["nonce"]}), "stale");
    let offer = locate(&app, &id, &other);
    assert_eq!(offer["other_project"], "tide");
    app.refuse("POST", &path, json!({"nonce":offer["nonce"]}), "stale");
    let offer = locate(&app, &owner, &moved);
    let ticket = json!({"nonce":offer["nonce"]});
    app.refuse("POST", &path, ticket, "stale");
    let changed = dir.path().canonicalize()?.join("new");
    fs::create_dir(&changed)?;
    let offer = locate(&app, &id, &changed);
    fs::remove_dir(&changed)?;
    fs::create_dir(&changed)?;
    fs::write(changed.join("keep"), "")?;
    fs::rename(&changed, dir.path().join("away"))?;
    app.refuse("POST", &path, json!({"nonce":offer["nonce"]}), "stale");
    fs::create_dir(&changed)?;
    let offer = locate(&app, &id, &changed);
    fs::rename(&changed, dir.path().join("replaced"))?;
    fs::create_dir(&changed)?;
    app.refuse("POST", &path, json!({"nonce":offer["nonce"]}), "stale");
    app.refuse(
        "PUT",
        &path,
        json!({"path":"relative"}),
        "folder_not_absolute",
    );
    app.refuse("PUT", &path, json!({"path":data.path()}), "folder_library");
    app.refuse(
        "PUT",
        "/api/projects/other/locate",
        json!({"path":moved}),
        "not_found",
    );
    assert_eq!(listed(&app, &id)["root"], json!(moved));
    Ok(())
}

#[test]
fn the_folder_window_can_find_a_project_too() -> Result<()> {
    let dir = private()?;
    let data = private()?;
    let root = tide(dir.path())?;
    let (from, to) = (root.clone(), dir.path().canonicalize()?.join("found"));
    let chosen = to.clone();
    let app = Fixture::with(
        Library::open(data.path())?,
        "complete",
        Box::new(move || {
            let mut picker = Command::new("/usr/bin/printf");
            picker.arg("%s\n").arg(if chosen.exists() {
                chosen.as_os_str()
            } else {
                "".as_ref()
            });
            picker
        }),
        |_| panic!("unexpected request"),
    )?;
    let id = app.folder(&root, &["README.md"]);
    assert_eq!(act(&app, &id, "locate"), Value::Null);
    fs::rename(from, &to)?;
    let offer = act(&app, &id, "locate");
    assert_eq!((&offer["new"], &offer["same"]), (&json!(to), &json!(true)));
    Ok(())
}

#[test]
fn a_disconnected_project_is_not_read_until_a_new_approval() -> Result<()> {
    let dir = private()?;
    let data = private()?;
    let root = tide(dir.path())?;
    let app = service(data.path())?;
    let id = app.folder(&root, &["README.md"]);
    idea(data.path(), &id)?;
    let offer = app.offer("project", &id, 0);
    app.enable(&offer);
    let old = app.choose(&root);
    act(&app, &id, "disconnect");
    act(&app, &id, "disconnect");
    let project = listed(&app, &id);
    assert_eq!(
        (&project["state"], &project["eligible"], &project["ideas"]),
        (&json!("disconnected"), &json!(false), &json!(1))
    );
    assert_eq!(project["schedule"]["mode"], "manual");
    let version = project["schedule"]["version"].as_i64().unwrap();
    app.no_offer("project", &id, version, "busy");
    app.refuse("POST", "/api/folder", files(&old), "stale");
    let db = Library::open(data.path())?;
    assert!(db.due_projects(START + 10 * SLOT)?.is_empty());
    crate::web::runner::project_tick(&db, START, |_| panic!(), || START + SLOT, || false)?;
    assert_eq!(
        app.get("/api/library")["ideas"].as_array().unwrap().len(),
        1
    );

    let again = act(&app, &id, "read");
    assert_eq!(listed(&app, &id)["state"], "disconnected");
    app.call("POST", "/api/folder", files(&again), StatusCode::OK);
    let project = listed(&app, &id);
    assert_eq!(
        (&project["state"], &project["eligible"]),
        (&json!("linked"), &json!(true))
    );
    app.refuse(
        "POST",
        "/api/projects/other/disconnect",
        json!({}),
        "not_found",
    );
    Ok(())
}
