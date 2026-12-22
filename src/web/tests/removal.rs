use std::{
    path::Path,
    sync::{
        atomic::Ordering,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use super::{fixture::*, runs::*, *};
use crate::agent::Link;

const API: &str = "/api/removal";
const WAIT: Duration = Duration::from_secs(20);

/// Holds one outside request on its way, so a removal can happen in the middle of the work.
struct Gate {
    at: Arc<Mutex<Option<&'static str>>>,
    reached: Receiver<()>,
    go: Sender<()>,
}

impl Gate {
    fn close(&self, at: &'static str) {
        *self.at.lock().unwrap() = Some(at);
    }

    fn wait(&self) {
        self.reached.recv_timeout(WAIT).unwrap();
    }

    fn open(&self) {
        self.go.send(()).unwrap();
    }
}

fn gated(data: &Path) -> Result<(Fixture, Gate)> {
    let at = Arc::new(Mutex::new(None::<&str>));
    let (reached, arrived) = mpsc::channel();
    let (go, wait) = mpsc::channel();
    let (closed, wait) = (at.clone(), Arc::new(Mutex::new(wait)));
    let app = Fixture::with(
        Library::open(data)?,
        "complete",
        Box::new(|| panic!("unexpected folder dialog")),
        move |path| {
            let held = closed.lock().unwrap().take_if(|at| path.contains(*at));
            if held.is_some() {
                reached.send(()).unwrap();
                wait.lock().unwrap().recv_timeout(WAIT).unwrap();
            }
        },
    )?;
    let gate = Gate {
        at,
        reached: arrived,
        go,
    };
    Ok((app, gate))
}

fn review(app: &Fixture, kind: &str, target: Option<&str>) -> Value {
    let body = json!({"kind":kind, "target":target});
    app.call("PUT", API, body, StatusCode::OK)
}

fn remove(app: &Fixture, kind: &str, target: Option<&str>) -> Value {
    let seen = review(app, kind, target);
    let mut body = json!({"nonce":seen["nonce"]});
    if kind == "everything" {
        body["confirm"] = json!("delete");
    }
    app.call("POST", API, body, StatusCode::NO_CONTENT);
    seen
}

/// Every word that is in a raw file of the library, journals and lock files included.
fn left(data: &Path, words: &[&str]) -> Vec<String> {
    let mut found = vec![];
    for entry in fs::read_dir(data).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue; // The socket for agents.
        }
        let bytes = fs::read(&path).unwrap();
        for word in words {
            if bytes
                .windows(word.len())
                .any(|part| part == word.as_bytes())
            {
                found.push(format!("{word} in {}", path.display()));
            }
        }
    }
    found
}

fn rows(data: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(data.join("needhound.sqlite3")).unwrap();
    let mut tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*'")
        .unwrap();
    let names = tables.query_map([], |r| r.get::<_, String>(0)).unwrap();
    names
        .map(Result::unwrap)
        .filter(|name| {
            db.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {name})"), [], |r| {
                r.get::<_, bool>(0)
            })
            .unwrap()
        })
        .collect()
}

fn locks(data: &Path) -> usize {
    let entries = fs::read_dir(data).unwrap();
    entries
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "lock")
        })
        .count()
}

fn until(what: &str, check: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_removal_needs_a_fresh_review_and_the_word_for_everything() -> Result<()> {
    let dir = private()?;
    let data = private()?;
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let id = app.folder(&root, &["README.md"]);
    app.search();
    for body in [
        json!({"kind":"project"}),
        json!({"kind":"topic"}),
        json!({"kind":"everything", "target":id}),
        json!({"kind":"idea", "target":id}),
        json!({}),
    ] {
        app.refuse("PUT", API, body, "invalid");
    }
    for kind in ["project", "topic"] {
        app.refuse(
            "PUT",
            API,
            json!({"kind":kind, "target":"other"}),
            "not_found",
        );
    }
    let seen = review(&app, "project", Some(&id));
    assert_eq!(seen["name"], "tide");
    assert_eq!(
        seen["counts"],
        json!({"ideas":0, "saved":0, "dismissed":0, "implemented":0, "results":0, "runs":0})
    );
    assert_eq!(seen["stops"], json!([]));
    let replaced = json!({"nonce":seen["nonce"]});
    let seen = review(&app, "project", Some(&id));
    app.refuse("POST", API, replaced, "stale");
    let ticket = json!({"nonce":seen["nonce"]});
    app.call("DELETE", API, ticket.clone(), StatusCode::NO_CONTENT);
    app.refuse("POST", API, ticket, "used");

    let seen = review(&app, "project", Some(&id));
    app.enable(&app.offer("project", &id, 0));
    app.refuse("POST", API, json!({"nonce":seen["nonce"]}), "stale");
    let seen = review(&app, "project", Some(&id));
    assert_eq!(seen["stops"], json!(["schedule"]));
    let recommendation = Box::new(recommendation()?);
    let outcome = Outcome::Recommendation { recommendation };
    Library::open(data.path())?.record_result(&id, &[1; 32], outcome, || Ok(()))?;
    app.refuse("POST", API, json!({"nonce":seen["nonce"]}), "stale");

    let seen = review(&app, "topic", Some(TOPIC));
    assert_eq!(seen["counts"]["reports"], 7);
    let seen = review(&app, "everything", None);
    assert_eq!(
        (
            &seen["counts"]["projects"],
            &seen["counts"]["topics"],
            &seen["counts"]["ideas"]
        ),
        (&json!(1), &json!(1), &json!(1))
    );
    for word in ["Delete", "delete ", ""] {
        let body = json!({"nonce":seen["nonce"], "confirm":word});
        let error = app.refuse("POST", API, body, "invalid");
        assert_eq!(error["field"], "confirm");
    }
    app.refuse("POST", API, json!({"nonce":seen["nonce"]}), "invalid");
    let seen = review(&app, "project", Some(&id));
    let body = json!({"nonce":seen["nonce"], "confirm":"delete"});
    app.refuse("POST", API, body, "invalid");
    assert_eq!(app.get("/api/projects").as_array().unwrap().len(), 1);
    assert_eq!(app.get("/api/state")["counts"]["home"], 1);

    remove(&app, "project", Some(&id));
    let words = [
        id.as_str(),
        root.to_str().unwrap(),
        "tide",
        "private-marker",
    ];
    assert_eq!(left(data.path(), &words), Vec::<String>::new());
    assert_eq!(app.get("/api/projects"), json!([]));
    assert!(root.join("README.md").exists());
    remove(&app, "topic", Some(TOPIC));
    assert_eq!(left(data.path(), &["webhook"]), Vec::<String>::new());
    assert_eq!(app.get("/api/public/discover"), json!([]));
    assert_eq!(locks(data.path()), 0);
    Ok(())
}

#[test]
fn a_read_that_loses_its_project_saves_nothing_and_opens_no_more_files() -> Result<()> {
    let data = private()?;
    let (app, gate) = gated(data.path())?;
    let id = app.read();
    let other = app.get("/api/state")["counts"]["projects"].clone();
    assert_eq!(other, 1);
    let mut plan = app.plan();
    plan["files"] = json!(["Cargo.toml", "README.md"]);
    let before = app.calls();
    gate.close("/git/blobs/");
    std::thread::scope(|scope| {
        let read =
            scope.spawn(|| app.refuse("POST", "/api/public/github/files", plan, "not_found"));
        gate.wait();
        assert_eq!(app.get("/api/projects")[0]["reading"], true);
        app.refuse(
            "POST",
            &format!("/api/projects/{id}/disconnect"),
            json!({}),
            "busy",
        );
        let seen = remove(&app, "project", Some(&id));
        assert_eq!(seen["stops"], json!(["read"]));
        assert_eq!(left(data.path(), &["tide", &id]), Vec::<String>::new());
        gate.open();
        read.join().unwrap();
    });
    assert_eq!(app.calls(), before + 1);
    assert_eq!(rows(data.path()), Vec::<String>::new());
    assert_eq!(left(data.path(), &["tide", &id]), Vec::<String>::new());
    assert_ne!(app.read(), id);
    Ok(())
}

#[test]
fn the_text_in_memory_goes_with_its_project() -> Result<()> {
    for action in ["project", "everything", "disconnect", "locate"] {
        let (dir, data, away) = (private()?, private()?, private()?);
        let app = Fixture::new(Library::open(data.path())?)?;
        let read = |root: &Path| {
            let body = json!({"nonce":app.choose(root)["nonce"], "files":["README.md"]});
            app.call("POST", "/api/folder", body, StatusCode::OK)
        };
        let preview = read(&tide(dir.path())?);
        let other = read(&tide(away.path())?);
        let known = |preview: &Value| {
            let handle = preview["read"].as_str().unwrap();
            app.service.reads.get(handle).is_ok()
        };
        assert!(known(&preview) && known(&other));
        let id = preview["project_id"].as_str().unwrap();
        let path = format!("/api/projects/{id}/{action}");
        match action {
            "project" => _ = remove(&app, action, Some(id)),
            "everything" => _ = remove(&app, action, None),
            "disconnect" => _ = app.call("POST", &path, json!({}), StatusCode::NO_CONTENT),
            _ => {
                let moved = dir.path().canonicalize()?.join("moved");
                fs::create_dir(&moved)?;
                let offer = app.call("PUT", &path, json!({"path":moved}), StatusCode::OK);
                let body = json!({"nonce":offer["nonce"]});
                app.call("POST", &path, body, StatusCode::NO_CONTENT);
            }
        }
        assert!(!known(&preview), "{action}");
        assert_eq!(known(&other), action != "everything");
    }
    Ok(())
}

#[test]
fn deleting_everything_during_a_first_read_leaves_no_project() -> Result<()> {
    let data = private()?;
    let (app, gate) = gated(data.path())?;
    let plan = app.plan();
    gate.close("/git/blobs/");
    std::thread::scope(|scope| {
        let read =
            scope.spawn(|| app.refuse("POST", "/api/public/github/files", plan, "not_found"));
        gate.wait();
        assert_eq!(remove(&app, "everything", None)["stops"], json!(["read"]));
        gate.open();
        read.join().unwrap();
    });
    assert_eq!(rows(data.path()), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_search_that_loses_its_topic_asks_no_more_and_saves_nothing() -> Result<()> {
    for (kind, target) in [("topic", Some(TOPIC)), ("everything", None)] {
        let data = private()?;
        let (app, gate) = gated(data.path())?;
        let ticket = app.review_search();
        gate.close("/v0/item/6.json");
        std::thread::scope(|scope| {
            let search = scope.spawn(|| {
                let path = "/api/public/discover";
                app.call("POST", path, ticket, StatusCode::NO_CONTENT)
            });
            gate.wait();
            assert_eq!(app.get("/api/state")["collecting"], json!([TOPIC]));
            assert_eq!(remove(&app, kind, target)["stops"], json!(["search"]));
            assert_eq!(left(data.path(), &["webhook"]), Vec::<String>::new());
            gate.open();
            search.join().unwrap();
        });
        assert_eq!(app.calls(), 4);
        assert_eq!(rows(data.path()), Vec::<String>::new());
        assert_eq!(app.get("/api/state")["collecting"], json!([]));
        until("the lock file to go", || locks(data.path()) == 0);
    }
    Ok(())
}

#[test]
fn a_scheduled_job_that_loses_its_target_ends_without_a_trace() {
    std::thread::scope(|scope| {
        for (removed, at) in [
            ("project", "/git/blobs/"),
            ("topic", "/v0/item/6.json"),
            ("everything", "/git/blobs/"),
            ("everything", "/v0/item/6.json"),
        ] {
            scope.spawn(move || scheduled_job(removed, at).unwrap());
        }
    });
}

fn scheduled_job(removed: &str, at: &'static str) -> Result<()> {
    let data = private()?;
    let (app, gate) = gated(data.path())?;
    let topic = at.starts_with("/v0");
    let id = if topic {
        app.search();
        app.enable(&app.offer("discover", TOPIC, 0));
        TOPIC.to_owned()
    } else {
        let id = app.read();
        app.enable(&app.offer("project", &id, 0));
        id
    };
    app.updated.store(true, Ordering::SeqCst);
    app.remote.store(true, Ordering::SeqCst);
    app.runner(true);
    let before = app.calls();
    gate.close(at);
    app.clock.store(START + SLOT, Ordering::SeqCst);
    gate.wait();
    if !topic {
        assert_eq!(app.get("/api/projects")[0]["reading"], true);
    }
    let all = removed == "everything";
    let seen = remove(&app, removed, (!all).then_some(id.as_str()));
    let stops = seen["stops"].as_array().unwrap();
    assert!(stops.contains(&json!("schedule")) && stops.contains(&json!("runner")) == all);
    let held = app.calls();
    gate.open();
    until("the job to end", || locks(data.path()) == 0);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(app.calls(), held, "{removed} at {at}");
    assert!(held > before);
    assert_eq!(rows(data.path()), Vec::<String>::new(), "{removed} at {at}");
    assert_eq!(app.state()["runner"]["active"], !all);
    if all && topic {
        // The old runner must not take up a schedule that is approved after everything was deleted.
        app.search();
        app.enable(&app.offer("discover", TOPIC, 0));
        app.clock.fetch_add(SLOT, Ordering::SeqCst);
        let held = app.calls();
        std::thread::sleep(Duration::from_secs(6));
        assert_eq!(app.calls(), held);
    }
    app.runner(false);
    Ok(())
}

/// The agent reads nothing and returns nothing after its run lost its records.
fn shut_out(app: &Fixture, link: &Link, run: &Value, review: Option<&Value>, state: &str) {
    if let Some(review) = review {
        no(&send_result(link, review, nothing()), NOT_OPEN);
    }
    no(&read(link), NOT_OPEN);
    assert_eq!(app.open_run(), Value::Null);
    assert_eq!(app.run(run)["state"], state);
}

#[test]
fn a_run_ends_when_its_project_is_removed_or_disconnected() -> Result<()> {
    for (action, working) in [
        ("project", false),
        ("project", true),
        ("everything", false),
        ("everything", true),
        ("disconnect", false),
        ("disconnect", true),
    ] {
        let scene = scene()?;
        let (app, data) = (&scene.app, &scene.app.directory);
        let id = scene.preview["project_id"].as_str().unwrap();
        let away = private()?;
        let other = app.folder(&tide(away.path())?, &["README.md"]);

        let run = scene.share("claude", true);
        let link = joined(app, CLAUDE);
        let review = working.then(|| packet(&read(&link)));
        assert_eq!(remove(app, "project", Some(&other))["stops"], json!([]));
        assert_eq!(app.open_run()["id"], run["id"]);

        if action == "disconnect" {
            let path = format!("/api/projects/{id}/disconnect");
            app.call("POST", &path, json!({}), StatusCode::NO_CONTENT);
            shut_out(app, &link, &run, review.as_ref(), "stopped");
            let ended = &app.get("/api/state")["last_run"];
            assert_eq!(
                (&ended["id"], &ended["refused"]),
                (&run["id"], &Value::Null)
            );
            let results = app.get(&format!("/api/projects/{id}/results"));
            assert_eq!(results, json!([]));
            continue;
        }
        let all = action == "everything";
        let seen = remove(app, action, (!all).then_some(id));
        assert_eq!(seen["stops"], json!(["run"]));
        assert_eq!(seen["counts"]["runs"], 1);
        shut_out(app, &link, &run, review.as_ref(), "removed");
        assert_eq!(app.get("/api/state")["last_run"], Value::Null);
        // Only the name of the agent that connected stays, until everything is deleted.
        let kept: &[&str] = if all { &[] } else { &["settings"] };
        assert_eq!(rows(data), kept);
        let text = scene.preview["items"][0]["text"].as_str().unwrap();
        let words = [text, "tide", id, run["id"].as_str().unwrap()];
        assert_eq!(left(data, &words), Vec::<String>::new());
    }
    Ok(())
}

#[test]
fn a_run_about_an_idea_or_a_topic_ends_with_it() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    scene.share("claude", true);
    let link = joined(app, CLAUDE);
    let review = packet(&read(&link));
    assert!(send_result(&link, &review, scene.ideas(&["One"])).ok);
    let project = scene.preview["project_id"].as_str().unwrap();
    let idea = &app.get("/api/library")["ideas"][0]["id"];
    let target = json!({"kind":"idea", "idea_id":idea, "revision":1, "project_id":project,
        "decision_version":0});
    let offer = app.call("PUT", "/api/runs", json!({"target":target}), StatusCode::OK);
    let run = app.share(&offer, "claude", true);
    let review = packet(&read(&link));
    let seen = remove(app, "project", Some(project));
    assert_eq!(seen["stops"], json!(["run"]));
    shut_out(app, &link, &run, Some(&review), "removed");
    assert_eq!(rows(&app.directory), ["settings"]);

    let data = private()?;
    let (app, target) = searched(data.path())?;
    let offer = app.call("PUT", "/api/runs", json!({"target":target}), StatusCode::OK);
    let run = app.share(&offer, "claude", true);
    let link = joined(&app, CLAUDE);
    let review = packet(&read(&link));
    let seen = remove(&app, "topic", Some(TOPIC));
    assert_eq!(seen["stops"], json!(["run"]));
    shut_out(&app, &link, &run, Some(&review), "removed");
    assert_eq!(rows(data.path()), ["settings"]);
    assert_eq!(left(data.path(), &["webhook"]), Vec::<String>::new());
    Ok(())
}

#[test]
fn everything_returns_to_the_first_run_without_a_restart() -> Result<()> {
    let dir = private()?;
    let data = private()?;
    let root = tide(dir.path())?;
    let app = Fixture::new(Library::open(data.path())?)?;
    let id = app.folder(&root, &["README.md"]);
    app.search();
    app.call(
        "PUT",
        "/api/settings",
        json!({"theme":"dark"}),
        StatusCode::OK,
    );
    app.enable(&app.offer("project", &id, 0));
    let old = app.choose(&root);
    let search = app.review_search();
    app.runner(true);
    let before = app.get("/api/state")["version"].as_u64();
    let seen = remove(&app, "everything", None);
    assert_eq!(seen["stops"], json!(["schedule", "runner"]));
    let state = app.get("/api/state");
    assert!(state["version"].as_u64() > before);
    assert_eq!(
        (
            &state["welcome"],
            &state["runner"]["active"],
            &state["settings"]["theme"]
        ),
        (&json!(true), &json!(false), &json!("system"))
    );
    app.refuse(
        "POST",
        "/api/folder",
        json!({"nonce":old["nonce"], "files":["README.md"]}),
        "stale",
    );
    app.refuse("POST", "/api/public/discover", search, "stale");
    let words = [root.to_str().unwrap(), "webhook", "dark"];
    assert_eq!(left(data.path(), &words), Vec::<String>::new());
    assert_ne!(app.folder(&root, &["README.md"]), id);
    assert_eq!(app.get("/api/projects")[0]["mark"], 0);
    Ok(())
}

#[test]
fn a_removal_that_fails_deletes_nothing_and_says_so() -> Result<()> {
    let data = private()?;
    let app = Fixture::new({
        let mut db = Library::open(data.path())?;
        let id = db.link_folder("one", &data.path().join("one"), &["README.md"])?;
        let recommendation = Box::new(recommendation()?);
        db.record_result(
            &id,
            &[1; 32],
            Outcome::Recommendation { recommendation },
            || Ok(()),
        )?;
        db
    })?;
    let id = app.get("/api/projects")[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let seen = review(&app, "project", Some(&id));
    let block = rusqlite::Connection::open(data.path().join("needhound.sqlite3"))?;
    block.execute_batch(
        "CREATE TRIGGER fails BEFORE DELETE ON projects BEGIN SELECT RAISE(ABORT, 'no'); END",
    )?;
    app.refuse("POST", API, json!({"nonce":seen["nonce"]}), "local");
    block.execute_batch("DROP TRIGGER fails")?;
    assert_eq!(app.get("/api/projects")[0]["ideas"], 1);
    Ok(())
}
