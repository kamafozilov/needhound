//! What an agent can read and return, and when. These tests are the consent rules of the bridge.

use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

use needhound::packet::Agent;
use rusqlite::Connection;

use super::{fixture::*, *};
use crate::agent::{Answer, Ask, Caller, Link};

pub(super) const CLAUDE: &str = "claude-code";
const CODEX: &str = "codex-mcp-client";
pub(super) const NOT_OPEN: &str = "No review is open. Ask the person to start one in NeedHound.";

pub(super) struct Scene {
    pub(super) app: Fixture,
    root: PathBuf,
    pub(super) preview: Value,
    _dir: tempfile::TempDir,
}

/// One folder that was read in this launch. Nothing was shared.
pub(super) fn scene() -> Result<Scene> {
    let dir = private()?;
    let root = tide(dir.path())?;
    let data = dir.path().join("library");
    let app = Fixture::new(Library::open(&data)?)?;
    let preview = app.preview(&root, &["README.md", "package.json"]);
    Ok(Scene {
        app,
        root,
        preview,
        _dir: dir,
    })
}

pub(super) fn joined(app: &Fixture, name: &str) -> Link {
    let caller = Caller {
        name: name.into(),
        version: Some("1.0".into()),
    };
    Link::open(&app.directory, caller).ok().unwrap()
}

fn soon(what: &str, check: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < end, "This did not happen: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn read(link: &Link) -> Answer {
    link.ask(&Ask::Read).unwrap()
}

pub(super) fn packet(answer: &Answer) -> Value {
    assert!(answer.ok, "{}", answer.text);
    serde_json::from_str(&answer.text).unwrap()
}

pub(super) fn send_result(link: &Link, review: &Value, result: Value) -> Answer {
    let review_id = review["review_id"].as_str().unwrap().to_owned();
    link.ask(&Ask::Submit { review_id, result }).unwrap()
}

pub(super) fn no(answer: &Answer, words: &str) {
    assert!(!answer.ok && answer.text.contains(words), "{answer:?}");
}

pub(super) fn nothing() -> Value {
    json!({"kind":"insufficient_evidence", "reason":"One short README"})
}

impl Scene {
    fn wanted(&self) -> Value {
        let items = self.preview["items"].as_array().unwrap();
        let ids: Vec<_> = items.iter().map(|item| &item["id"]).collect();
        json!({"kind":"project", "read":self.preview["read"], "items":ids})
    }

    fn prepare(&self, question: Option<&str>) -> Value {
        self.app.call(
            "PUT",
            "/api/runs",
            json!({"target":self.wanted(), "question":question}),
            StatusCode::OK,
        )
    }

    pub(super) fn share(&self, agent: &str, allow: bool) -> Value {
        let offer = self.prepare(None);
        self.app.share(&offer, agent, allow)
    }

    fn working(&self) -> (Link, Value, Value) {
        let run = self.share("claude", true);
        let link = joined(&self.app, CLAUDE);
        let review = packet(&read(&link));
        (link, review, run)
    }

    pub(super) fn ideas(&self, titles: &[&str]) -> Value {
        let id = &self.preview["items"][0]["id"];
        let ideas: Vec<_> = titles
            .iter()
            .map(|title| {
                json!({"type":"improvement", "title":title, "audience":"New users",
                "trigger":"The README is short", "proposal":"Give a first command",
                "alternative":"Help command", "existing_capability":"Shows options",
                "gap":"No example", "evidence_ids":[id]})
            })
            .collect();
        json!({"kind":"ideas", "ideas":ideas})
    }

    fn results(&self) -> usize {
        let project = self.preview["project_id"].as_str().unwrap();
        Library::open(&self.app.directory)
            .unwrap()
            .results(project)
            .unwrap()
            .len()
    }

    /// Another connection to the library, as a second process or a later part of the app would have.
    fn beside(&self) -> Connection {
        Connection::open(self.app.directory.join("needhound.sqlite3")).unwrap()
    }
}

impl Fixture {
    pub(super) fn share(&self, offer: &Value, agent: &str, allow: bool) -> Value {
        self.call(
            "POST",
            "/api/runs",
            json!({"nonce":offer["nonce"], "agent":agent, "allow_result":allow}),
            StatusCode::CREATED,
        )
    }

    pub(super) fn run(&self, run: &Value) -> Value {
        self.get(&path(run))
    }

    fn change(&self, run: &Value, body: Value) -> Value {
        self.call("PUT", &path(run), body, StatusCode::OK)
    }

    fn judge(&self, run: &Value, verdict: &str, name: &str) -> Value {
        self.change(run, json!({"client":verdict, "name":name}))
    }

    fn stop(&self, run: &Value) -> Value {
        let path = format!("{}/stop", path(run));
        self.call("POST", &path, json!({}), StatusCode::OK)
    }

    pub(super) fn open_run(&self) -> Value {
        self.get("/api/state")["run"].clone()
    }

    fn ends(&self, run: &Value, state: &str) -> Value {
        soon(state, || self.run(run)["state"] == state);
        assert_eq!(self.open_run(), Value::Null);
        let run = self.run(run);
        assert_eq!(run["text"], Value::Null, "The text outlived its run");
        run
    }
}

fn path(run: &Value) -> String {
    format!("/api/runs/{}", run["id"].as_str().unwrap())
}

#[test]
fn the_agent_reads_exactly_the_text_that_the_person_saw_and_returns_one_result() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let early = joined(app, CLAUDE);
    no(&read(&early), NOT_OPEN);

    let offer = scene.prepare(Some("  Why is it short?\r\nReally? "));
    let text = offer["text"].as_str().unwrap();
    assert_eq!(offer["bytes"], text.len());
    assert_eq!(offer["previous"], Value::Null);
    let shown: Value = serde_json::from_str(text)?;
    assert_eq!(shown["question"], "Why is it short?\nReally?");
    assert_eq!(shown["kind"], "project");
    assert_eq!(
        shown["evidence"][0]["text"],
        scene.preview["items"][0]["text"]
    );
    // Preparing shares nothing, also with a program that is already connected.
    no(&read(&early), NOT_OPEN);
    assert_eq!(app.open_run(), Value::Null);

    let run = app.share(&offer, "claude", true);
    assert_eq!(run["state"], "waiting");
    assert_eq!(run["expires"], START + 600);
    assert_eq!(run["read_at"], Value::Null);
    assert_eq!(run["items"], offer["items"]);
    assert_eq!(run["client"]["name"], CLAUDE);
    let start = &run["start"];
    let command = start["command"].as_str().unwrap();
    let prompt = command
        .strip_prefix("claude '")
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap();
    assert!(!prompt.contains('\''));
    let link = start["link"].as_str().unwrap();
    let encoded = link.strip_prefix("claude-cli://open?q=").unwrap();
    assert_eq!(
        percent_encoding::percent_decode_str(encoded).decode_utf8()?,
        prompt
    );
    // The person can read the text again while the run is open.
    let mut shown = app.run(&run);
    assert_eq!(shown["text"].take(), offer["text"]);
    let mut open = app.open_run();
    open["text"] = Value::Null;
    assert_eq!(open, shown);

    app.clock.store(START + 60, Ordering::SeqCst);
    let first = read(&early);
    let review = packet(&first);
    assert_eq!(review["result_allowed"], true);
    assert_eq!(review["seconds_left"], 900);
    let (before, body) = first.text.split_once("\"seconds_left\": 900,").unwrap();
    assert_eq!(format!("{{{body}"), text);
    assert_eq!(before.lines().count(), 4);
    let now = app.run(&run);
    assert_eq!(now["state"], "working");
    assert_eq!(now["read_at"], START + 60);
    assert_eq!(now["expires"], START + 960);
    assert_eq!(
        now["client"],
        json!({"name":CLAUDE, "version":"1.0", "matches":true})
    );
    assert!(now.get("start").is_none());
    assert_eq!(now["text"], text);

    app.clock.store(START + 160, Ordering::SeqCst);
    let again = read(&early);
    assert_eq!(packet(&again)["review_id"], review["review_id"]);
    // Only the agent knows this ID. The page never gets it.
    let secret = review["review_id"].as_str().unwrap();
    for page in [app.run(&run), app.get("/api/state")] {
        assert!(!page.to_string().contains(secret));
    }
    assert_eq!(packet(&again)["seconds_left"], 800);
    assert!(again.text.ends_with(body));
    assert_eq!(app.run(&run)["read_at"], START + 60);

    let result = scene.ideas(&["One", "Two", "Three"]);
    let accepted = Answer::yes("{\"accepted\":true}");
    assert_eq!(send_result(&early, &review, result.clone()), accepted);
    let done = app.run(&run);
    assert_eq!(done["state"], "done");
    assert_eq!(done["ended"], START + 160);
    assert_eq!(done["result"]["same"], false);
    assert!(done.get("text").is_none());
    assert_eq!(done["result"]["ideas"].as_array().unwrap().len(), 3);
    assert_eq!(app.open_run(), Value::Null);
    assert_eq!(app.get("/api/state")["last_run"], done);
    let library = app.get("/api/library");
    assert_eq!(library["ideas"].as_array().unwrap().len(), 3);
    assert_eq!(library["ideas"][0]["agent"], "claude");

    // The same result again is the same answer. A different one is refused and noted.
    assert_eq!(send_result(&early, &review, result), accepted);
    assert_eq!(app.run(&run)["late"], false);
    no(
        &send_result(&early, &review, scene.ideas(&["Four"])),
        "A different result was already accepted",
    );
    assert_eq!(app.run(&run)["late"], true);
    assert_eq!(app.get("/api/library"), library);
    no(&read(&early), NOT_OPEN);

    let seen = Library::open(&app.directory)?.seen(Agent::Claude)?.unwrap();
    assert_eq!((seen.name.as_str(), seen.at), (CLAUDE, START));
    let agents = app.get("/api/agents");
    assert_eq!(agents[0]["seen"]["name"], CLAUDE);
    assert_eq!(agents[1]["seen"], Value::Null);
    let repeated = scene.prepare(Some("Why is it short?\nReally?"));
    let link = repeated["previous"]["link"].as_str().unwrap();
    app.get(&format!("/api{link}"));
    assert_eq!(scene.prepare(None)["previous"], Value::Null);
    assert_eq!(app.calls(), 0);
    Ok(())
}

#[test]
fn a_program_that_the_person_did_not_choose_waits_for_them() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let run = scene.share("claude", true);
    let other = joined(app, CODEX);
    let ask = |link: Link| {
        thread::spawn(move || {
            let answer = read(&link);
            (link, answer)
        })
    };
    let asking = |name: &str| {
        soon(name, || app.run(&run)["asking"]["name"] == name);
    };
    let waits = ask(other);
    asking(CODEX);
    let now = app.run(&run);
    assert_eq!(now["state"], "waiting");
    assert_eq!(now["read_at"], Value::Null);
    assert_eq!(now["asking"]["matches"], false);
    assert_eq!(app.open_run()["asking"], now["asking"]);
    no(
        &read(&joined(app, "third")),
        "deciding about another program",
    );

    // An answer counts only for the program that the person saw.
    for body in [
        json!({"client":"allow", "name":"third"}),
        json!({"client":"allow", "name":CLAUDE}),
    ] {
        app.refuse("PUT", &path(&run), body, "stale");
    }
    for body in [
        json!({"client":"allow"}),
        json!({"client":"allow", "name":CODEX, "allow_result":true}),
        json!({"allow_result":false}),
        json!({}),
    ] {
        app.refuse("PUT", &path(&run), body, "invalid");
    }
    asking(CODEX);
    assert_eq!(app.judge(&run, "refuse", CODEX)["asking"], Value::Null);
    let (other, answer) = waits.join().unwrap();
    no(&answer, "did not allow this program");
    no(&read(&other), "did not allow this program");
    no(&read(&joined(app, CODEX)), "did not allow this program");
    app.refuse(
        "PUT",
        &path(&run),
        json!({"client":"allow", "name":CODEX}),
        "stale",
    );
    assert_eq!(app.run(&run)["read_at"], Value::Null);

    let waits = ask(joined(app, "my-agent"));
    asking("my-agent");
    app.judge(&run, "allow", "my-agent");
    let (mine, answer) = waits.join().unwrap();
    let review = packet(&answer);
    let now = app.run(&run);
    assert_eq!(now["state"], "working");
    assert_eq!(
        now["client"],
        json!({"name":"my-agent", "version":"1.0", "matches":false})
    );
    // The chosen program comes too late. One program reads one review.
    no(&read(&joined(app, CLAUDE)), "Another program already reads");
    no(
        &read(&joined(app, "my-agent")),
        "Another program already reads",
    );
    no(
        &send_result(&joined(app, CLAUDE), &review, nothing()),
        "Another program already reads",
    );
    assert!(send_result(&mine, &review, nothing()).ok);
    assert_eq!(app.ends(&run, "nothing")["client"]["name"], "my-agent");
    Ok(())
}

#[test]
fn a_stop_answers_a_program_that_still_waits_for_the_person() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let run = scene.share("claude", true);
    let link = joined(app, CODEX);
    let waits = thread::spawn(move || {
        let answer = read(&link);
        (link, answer)
    });
    soon("asking", || app.run(&run)["asking"]["name"] == CODEX);
    app.stop(&run);
    let (link, answer) = waits.join().unwrap();
    no(&answer, NOT_OPEN);
    let late = json!({"client":"allow", "name":CODEX});
    app.refuse("PUT", &path(&run), late, "stale");
    no(&read(&link), NOT_OPEN);
    assert_eq!(app.ends(&run, "stopped")["read_at"], Value::Null);
    Ok(())
}

#[test]
fn no_name_claims_a_review_for_another_agent() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    for name in [CLAUDE, "Claude-Code", "other", "", "claude-code\u{200b}"] {
        let run = scene.share("other", false);
        assert_eq!(run["start"]["link"], Value::Null);
        let link = joined(app, name);
        assert_eq!(app.run(&run)["client"], Value::Null);
        let waits = thread::spawn(move || read(&link));
        soon(name, || app.run(&run)["asking"] != Value::Null);
        let shown = app.run(&run)["asking"]["name"].clone();
        assert!(shown.as_str().unwrap().is_ascii() && shown != "", "{shown}");
        assert_eq!(shown == CLAUDE, name == CLAUDE);
        assert_eq!(app.run(&run)["read_at"], Value::Null);
        app.stop(&run);
        no(&waits.join().unwrap(), NOT_OPEN);
    }
    // A program that leaves while the person decides takes its question along.
    let run = scene.share("codex", false);
    let link = joined(app, CLAUDE);
    let socket = link.twin();
    let waits = thread::spawn(move || link.ask(&Ask::Read).is_err());
    soon("asking", || app.run(&run)["asking"]["name"] == CLAUDE);
    socket.shutdown(std::net::Shutdown::Both)?;
    assert!(waits.join().unwrap());
    soon("left", || app.run(&run)["asking"] == Value::Null);
    app.refuse(
        "PUT",
        &path(&run),
        json!({"client":"allow", "name":CLAUDE}),
        "stale",
    );
    let link = joined(app, "next");
    let waits = thread::spawn(move || read(&link));
    soon("next", || app.run(&run)["asking"]["name"] == "next");
    app.judge(&run, "refuse", "next");
    no(&waits.join().unwrap(), "did not allow this program");
    Ok(())
}

#[test]
fn a_result_needs_its_own_permission_and_the_right_shape() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let run = scene.share("claude", false);
    let link = joined(app, CLAUDE);
    let early = json!({"review_id":"0"});
    no(
        &send_result(&link, &early, nothing()),
        "Call read_context first",
    );
    let review = packet(&read(&link));
    assert_eq!(review["result_allowed"], false);
    no(
        &send_result(&link, &review, nothing()),
        "did not allow a result",
    );
    assert_eq!(scene.results(), 0);

    assert_eq!(
        app.change(&run, json!({"allow_result":true}))["allow_result"],
        true
    );
    assert_eq!(packet(&read(&link))["result_allowed"], true);
    no(&send_result(&link, &early, nothing()), "use its review_id");
    let mut long = scene.ideas(&["One"]);
    long["ideas"][0]["audience"] = json!("x".repeat(161));
    let mut foreign = scene.ideas(&["One"]);
    foreign["ideas"][0]["evidence_ids"] = json!(["Cargo.toml#1"]);
    let mut extra = scene.ideas(&["One"]);
    extra["ideas"][0]["status"] = json!("saved");
    let mut missing = scene.ideas(&["One"]);
    missing["ideas"][0].as_object_mut().unwrap().remove("gap");
    for (wrong, words) in [
        (
            long,
            "The field audience is wrong. Shorten this to 160 bytes.",
        ),
        (foreign, "Cargo.toml#1 is not in this review."),
        (extra, "unknown field `status`"),
        (missing, "missing field `gap`"),
        (scene.ideas(&[]), "Return one to three ideas."),
        (
            json!({"kind":"note", "source":"Log", "observation":"Seen"}),
            "does not fit",
        ),
        (json!({"kind":"saved"}), "The kind must be"),
        (
            json!({"kind":"insufficient_evidence", "reason":" "}),
            "The field reason",
        ),
        (json!("ideas"), "The kind must be"),
        (Value::Null, "The kind must be"),
    ] {
        let answer = send_result(&link, &review, wrong);
        no(&answer, words);
        no(&answer, "Nothing was saved.");
        let refused = app.run(&run)["refused"].as_str().unwrap().to_owned();
        assert!(answer.text.starts_with(&refused) && refused.contains(words));
        assert_eq!(app.run(&run)["state"], "working");
    }
    assert_eq!(scene.results(), 0);
    assert!(send_result(&link, &review, nothing()).ok);
    let done = app.run(&run);
    assert_eq!(done["state"], "nothing");
    assert_eq!(done["refused"], Value::Null);
    assert_eq!(done["result"]["reason"], "One short README");
    app.refuse("PUT", &path(&run), json!({"allow_result":true}), "stale");

    // The same evidence again: the same result is known, a different one is kept out.
    let run = scene.share("claude", true);
    let review = packet(&read(&link));
    assert!(send_result(&link, &review, nothing()).ok);
    assert_eq!(app.run(&run)["result"]["same"], true);
    let run = scene.share("claude", true);
    let review = packet(&read(&link));
    no(
        &send_result(&link, &review, scene.ideas(&["One"])),
        "different result was already accepted",
    );
    let done = app.run(&run);
    assert_eq!(done["state"], "nothing");
    assert_eq!(
        (&done["late"], &done["result"]["same"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(scene.results(), 1);
    Ok(())
}

#[test]
fn nothing_is_read_or_saved_after_the_time_a_stop_or_a_disconnect() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let clock = |at: i64| app.clock.store(at, Ordering::SeqCst);

    let run = scene.share("claude", true);
    let link = joined(app, CLAUDE);
    clock(START + 599);
    assert_eq!(app.run(&run)["state"], "waiting");
    clock(START + 600);
    no(&read(&link), NOT_OPEN);
    let ended = app.ends(&run, "expired");
    assert_eq!(
        (&ended["read_at"], &ended["ended"]),
        (&Value::Null, &json!(START + 600))
    );
    clock(START);
    no(&read(&link), NOT_OPEN);

    // Nobody asks and no page is open. The time still ends the run.
    let run = scene.share("claude", true);
    clock(START + 600);
    let beside = Library::open(&app.directory)?;
    soon("expired", || beside.open_run().unwrap().is_none());
    assert_eq!(app.run(&run)["state"], "expired");
    clock(START);

    let run = scene.share("claude", true);
    assert_eq!(app.stop(&run)["state"], "stopped");
    no(&read(&link), NOT_OPEN);
    let ended = app.ends(&run, "stopped");
    assert_eq!(
        (&ended["read_at"], &ended["refused"]),
        (&Value::Null, &Value::Null)
    );
    app.refuse("POST", &format!("{}/stop", path(&run)), json!({}), "stale");

    let (link, review, run) = scene.working();
    clock(START + 899);
    assert!(read(&link).ok);
    clock(START + 900);
    no(&send_result(&link, &review, nothing()), NOT_OPEN);
    assert_eq!(app.ends(&run, "expired")["read_at"], START);
    clock(START);

    let (link, review, run) = scene.working();
    app.stop(&run);
    no(&read(&link), NOT_OPEN);
    no(&send_result(&link, &review, nothing()), NOT_OPEN);
    assert_eq!(app.ends(&run, "stopped")["read_at"], START);

    let (link, review, run) = scene.working();
    drop(link);
    assert_eq!(app.ends(&run, "disconnected")["read_at"], START);
    no(
        &send_result(&joined(app, CLAUDE), &review, nothing()),
        NOT_OPEN,
    );
    assert_eq!(scene.results(), 0);
    Ok(())
}

#[test]
fn a_result_on_its_way_is_checked_again_just_before_it_is_saved() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    // Another writer holds the library, so the result waits at the last step.
    let held =
        |during: &dyn Fn(&std::os::unix::net::UnixStream)| -> Result<(Value, Option<Answer>)> {
            let (link, review, run) = scene.working();
            let socket = link.twin();
            let hold = scene.beside();
            hold.execute_batch("BEGIN IMMEDIATE")?;
            let sent = thread::spawn(move || {
                let review_id = review["review_id"].as_str().unwrap().to_owned();
                let result = nothing();
                link.ask(&Ask::Submit { review_id, result }).ok()
            });
            thread::sleep(Duration::from_millis(400));
            during(&socket);
            hold.execute_batch("ROLLBACK")?;
            Ok((run, sent.join().unwrap()))
        };
    let (run, answer) = held(&|socket| socket.shutdown(std::net::Shutdown::Both).unwrap())?;
    assert_eq!(answer, None);
    app.ends(&run, "disconnected");
    assert_eq!(scene.results(), 0);

    let (run, answer) = held(&|_| app.clock.store(START + 900, Ordering::SeqCst))?;
    no(&answer.unwrap(), "Nothing was saved");
    app.ends(&run, "expired");
    assert_eq!(scene.results(), 0);
    app.clock.store(START, Ordering::SeqCst);

    let (run, answer) = held(&|_| ())?;
    assert!(answer.unwrap().ok);
    app.ends(&run, "nothing");
    assert_eq!(scene.results(), 1);
    Ok(())
}

#[test]
fn text_leaves_only_after_the_library_recorded_it() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let run = scene.share("claude", true);
    let link = joined(app, CLAUDE);
    let hold = scene.beside();
    hold.execute_batch("BEGIN IMMEDIATE")?;
    no(
        &read(&link),
        "could not record this reading, so it did not send the text",
    );
    hold.execute_batch("ROLLBACK")?;
    assert_eq!(app.run(&run)["state"], "waiting");
    assert_eq!(app.run(&run)["read_at"], Value::Null);
    assert!(read(&link).ok);

    let marker = scene.preview["items"][0]["text"].as_str().unwrap();
    let texts: i64 = hold.query_row(
        "SELECT count(*) FROM agent_runs WHERE instr(items || coalesce(question,'') || coalesce(result,''), ?1)",
        [marker],
        |r| r.get(0),
    )?;
    let shared: i64 = hold.query_row("SELECT count(*) FROM shared_items", [], |r| r.get(0))?;
    let count = scene.preview["items"].as_array().unwrap().len();
    assert_eq!((texts, shared), (0, count as i64));
    let again = app.preview(&scene.root, &["README.md", "package.json"]);
    assert_eq!(again["items"][0]["state"], "shared");
    Ok(())
}

#[test]
fn a_run_ends_when_its_records_change() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let project = scene.preview["project_id"].as_str().unwrap();
    let (link, review, run) = scene.working();
    let db = scene.beside();
    db.execute(
        "UPDATE project_state SET state='disconnected' WHERE project_id=?1",
        [project],
    )?;
    no(&send_result(&link, &review, nothing()), "review");
    let ended = app.ends(&run, "stopped");
    assert_eq!(ended["refused"], "The project was removed or disconnected.");
    assert_eq!(scene.results(), 0);
    app.refuse(
        "PUT",
        "/api/runs",
        json!({"target":scene.wanted()}),
        "disconnected",
    );
    db.execute("UPDATE project_state SET state='linked'", [])?;

    // Nobody asks. The run still ends when its records change.
    let run = scene.share("claude", true);
    db.execute("UPDATE project_state SET state='disconnected'", [])?;
    let ended = app.ends(&run, "stopped");
    assert_eq!(ended["read_at"], Value::Null);
    db.execute("UPDATE project_state SET state='linked'", [])?;
    for _ in 0..5 {
        let run = scene.share("claude", true);
        let link = joined(app, CLAUDE);
        db.execute("UPDATE project_state SET state='disconnected'", [])?;
        no(&read(&link), NOT_OPEN);
        assert_eq!(app.ends(&run, "stopped")["read_at"], Value::Null);
        db.execute("UPDATE project_state SET state='linked'", [])?;
    }

    // An offer that the person already saw stops too.
    let offer = scene.prepare(None);
    db.execute("UPDATE project_state SET state='disconnected'", [])?;
    let body = json!({"nonce":offer["nonce"], "agent":"claude", "allow_result":true});
    app.refuse("POST", "/api/runs", body, "stale");
    db.execute("UPDATE project_state SET state='linked'", [])?;

    let run = scene.share("claude", true);
    let link = joined(app, CLAUDE);
    let review = packet(&read(&link));
    db.pragma_update(None, "foreign_keys", false)?;
    db.execute_batch(&format!(
        "BEGIN; DELETE FROM agent_runs; DELETE FROM project_state WHERE project_id='{project}';
         DELETE FROM shared_items; COMMIT"
    ))?;
    no(&send_result(&link, &review, nothing()), "review");
    let ended = app.ends(&run, "removed");
    assert_eq!(ended["target"]["name"], "tide");
    assert_eq!(ended["result"], Value::Null);
    let rows: i64 = db.query_row(
        "SELECT (SELECT count(*) FROM agent_runs) + (SELECT count(*) FROM shared_items)",
        [],
        |r| r.get(0),
    )?;
    assert_eq!((rows, scene.results()), (0, 0));
    Ok(())
}

#[test]
fn one_review_at_a_time_and_only_what_was_read_in_this_launch() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let put = |target: Value| json!({"target":target});
    let mut wrong = scene.wanted();
    wrong["read"] = json!("unknown");
    app.refuse("PUT", "/api/runs", put(wrong), "expired");
    for items in [
        json!([]),
        json!(["elsewhere#1"]),
        json!([scene.preview["items"][0]["id"], "elsewhere#1"]),
        json!([
            scene.preview["items"][0]["id"],
            scene.preview["items"][0]["id"]
        ]),
    ] {
        let mut wrong = scene.wanted();
        wrong["items"] = items;
        let error = app.refuse("PUT", "/api/runs", put(wrong), "invalid");
        assert_eq!(error["field"], "items");
    }
    let ask = |question: String| json!({"target":scene.wanted(), "question":question});
    let error = app.refuse("PUT", "/api/runs", ask("x".repeat(1001)), "too_large");
    assert_eq!(error["field"], "question");
    app.refuse("PUT", "/api/runs", ask("x".repeat(9000)), "too_large");
    let error = app.refuse("PUT", "/api/runs", ask("a\u{202e}b".into()), "invalid");
    assert_eq!(error["field"], "question");
    let question = "Нега бу шунчалик қисқа? O‘zbekcha 👋";
    assert_eq!(
        serde_json::from_str::<Value>(scene.prepare(Some(question))["text"].as_str().unwrap())?["question"],
        question
    );

    let approve =
        |offer: &Value| json!({"nonce":offer["nonce"], "agent":"claude", "allow_result":true});
    let (replaced, cancelled) = (scene.prepare(None), scene.prepare(None));
    app.refuse("POST", "/api/runs", approve(&replaced), "stale");
    let cancel = json!({"nonce":cancelled["nonce"]});
    app.call("DELETE", "/api/runs", cancel, StatusCode::NO_CONTENT);
    app.refuse("POST", "/api/runs", approve(&cancelled), "used");
    let mut silent = approve(&scene.prepare(None));
    silent.as_object_mut().unwrap().remove("allow_result");
    app.refuse("POST", "/api/runs", silent, "invalid");

    let before = scene.prepare(None);
    app.preview(&scene.root, &["README.md"]);
    app.refuse("POST", "/api/runs", approve(&before), "stale");
    app.refuse("PUT", "/api/runs", put(scene.wanted()), "expired");
    Ok(())
}

#[test]
fn a_review_has_a_size_limit() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let paragraphs: Vec<_> = (0..12)
        .map(|n| format!("{n} {}", "word ".repeat(300)))
        .collect();
    std::fs::write(scene.root.join("README.md"), paragraphs.join("\n\n"))?;
    let preview = app.preview(&scene.root, &["README.md"]);
    let items = preview["items"].as_array().unwrap();
    let ids: Vec<_> = items.iter().map(|item| &item["id"]).collect();
    let ask =
        |ids: &[&Value]| json!({"target":{"kind":"project", "read":preview["read"], "items":ids}});
    assert_eq!(ids.len(), 12);
    let error = app.refuse("PUT", "/api/runs", ask(&ids), "too_large");
    assert!(error["message"].as_str().unwrap().contains("16 KB"));
    assert_eq!(app.open_run(), Value::Null);
    app.call("PUT", "/api/runs", ask(&ids[..10]), StatusCode::OK);
    Ok(())
}

#[test]
fn only_one_run_is_open_and_sharing_can_be_blocked() -> Result<()> {
    let scene = scene()?;
    let app = &scene.app;
    let approve =
        |offer: &Value| json!({"nonce":offer["nonce"], "agent":"claude", "allow_result":true});
    let settings = |blocked: bool| json!({"sharing_blocked":blocked});
    let offer = scene.prepare(None);
    app.call("PUT", "/api/settings", settings(true), StatusCode::OK);
    app.refuse("POST", "/api/runs", approve(&offer), "sharing_blocked");
    let target = json!({"target":scene.wanted()});
    app.refuse("PUT", "/api/runs", target, "sharing_blocked");
    app.call("PUT", "/api/settings", settings(false), StatusCode::OK);

    let run = app.share(&offer, "codex", false);
    assert!(
        run["start"]["command"]
            .as_str()
            .unwrap()
            .starts_with("codex '")
    );
    let second = scene.prepare(None);
    app.refuse("POST", "/api/runs", approve(&second), "run_open");
    app.refuse("PUT", "/api/settings", settings(true), "run_open");
    app.stop(&run);
    let run = app.share(&second, "claude", true);
    app.refuse(
        "PUT",
        "/api/runs/other",
        json!({"allow_result":true}),
        "stale",
    );
    app.refuse("POST", "/api/runs/other/stop", json!({}), "stale");
    app.refuse("GET", "/api/runs/other", Value::Null, "not_found");
    assert_eq!(app.open_run()["id"], run["id"]);
    Ok(())
}

#[test]
fn a_restart_ends_the_run_and_keeps_when_it_was_read() -> Result<()> {
    let scene = scene()?;
    let (link, review, run) = scene.working();
    let Scene {
        app,
        preview,
        _dir: dir,
        ..
    } = scene;
    let directory = app.directory.clone();
    drop(app);
    soon("closed", || link.ask(&Ask::Read).is_err());
    let next = Fixture::new(Library::open(&directory)?)?;
    let ended = next.run(&run);
    assert_eq!(ended["state"], "interrupted");
    assert_eq!(ended["read_at"], START);
    let link = joined(&next, CLAUDE);
    no(&read(&link), NOT_OPEN);
    no(&send_result(&link, &review, nothing()), NOT_OPEN);
    let target = json!({"kind":"project", "read":preview["read"], "items":["README.md"]});
    next.refuse("PUT", "/api/runs", json!({"target":target}), "expired");
    drop(dir);
    Ok(())
}

pub(super) fn searched(path: &Path) -> Result<(Fixture, Value)> {
    let app = Fixture::new(Library::open(path)?)?;
    app.search();
    let topic = app.get("/api/public/discover/webhook%20retries");
    let leads = topic["complete"]["leads"].as_array().unwrap();
    let ids: Vec<_> = leads
        .iter()
        .take(3)
        .map(|lead| lead[0]["id"].clone())
        .collect();
    let target = json!({"kind":"discover", "topic":TOPIC, "revision":topic["revision"], "ids":ids});
    Ok((app, target))
}

fn candidate(review: &Value) -> Value {
    let reports = review["reports"].as_array().unwrap();
    let quote = |report: &Value, words: std::ops::Range<usize>| {
        let text = report["excerpt"].as_str().unwrap();
        let split: Vec<_> = text.split(' ').collect();
        json!({"id":report["id"], "quote":split[words].join(" ")})
    };
    json!({"kind":"candidate", "title":"Preview a retry", "need":"Teams cannot see the next attempt",
        "proposal":"Show it first", "reports":[quote(&reports[0], 0..5), quote(&reports[1], 0..5)],
        "alternative":"Relay", "comparison":quote(&reports[1], 5..9),
        "existing_capability":"It sends events again", "gap":"No preview"})
}

#[test]
fn a_topic_and_an_idea_go_through_the_same_steps() -> Result<()> {
    let dir = private()?;
    let (app, target) = searched(dir.path())?;
    let body = json!({"target":target, "question":"Is there a tool for this?"});
    let offer = app.call("PUT", "/api/runs", body.clone(), StatusCode::OK);
    let run = app.share(&offer, "codex", true);
    assert_eq!(
        run["target"],
        json!({"kind":"topic", "id":TOPIC, "name":TOPIC})
    );
    let link = joined(&app, CODEX);
    let answer = read(&link);
    let review = packet(&answer);
    assert!(
        answer
            .text
            .ends_with(offer["text"].as_str().unwrap().strip_prefix('{').unwrap())
    );
    assert_eq!(review["kind"], "discover");
    // No link, author or internal digest.
    for report in review["reports"].as_array().unwrap() {
        let fields: Vec<_> = report.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["excerpt", "id", "published", "title"]);
    }
    let mut wrong = candidate(&review);
    wrong["reports"][1]["quote"] = json!("words that nobody wrote");
    no(
        &send_result(&link, &review, wrong),
        "Quote the exact words of the report.",
    );
    assert!(send_result(&link, &review, candidate(&review)).ok);
    let done = app.run(&run);
    let reference = done["result"]["reference"].as_str().unwrap();
    assert_eq!(done["result"]["kind"], "candidate");
    let topic = app.get("/api/public/discover/webhook%20retries");
    assert_eq!(topic["analyses"][0]["reference"], reference);
    assert_eq!(topic["analyses"][0]["agent"], "codex");
    // A candidate is not an idea before the person checked it.
    assert_eq!(app.get("/api/library")["ideas"], json!([]));

    let known = app.call("PUT", "/api/runs", body.clone(), StatusCode::OK);
    assert_eq!(
        known["previous"]["link"],
        format!("/discover/webhook%20retries/{reference}")
    );
    let mut other = body.clone();
    other["question"] = json!("Who needs it?");
    let offer = app.call("PUT", "/api/runs", other, StatusCode::OK);
    assert_eq!(offer["previous"], Value::Null);
    let run = app.share(&offer, "codex", true);
    let review = packet(&read(&link));
    assert!(send_result(&link, &review, nothing()).ok);
    assert_eq!(app.run(&run)["state"], "nothing");

    let check = json!({"revision":target["revision"], "assessment":{"kind":"supported",
        "independent":true, "same_need":true, "gap_confirmed":true, "source":"Relay 4",
        "observation":"The release notes list no preview"}});
    let checked = format!("/api/public/discover/webhook%20retries/{reference}/check");
    let placed = app.call("PUT", &checked, check, StatusCode::OK);
    let idea = json!({"kind":"idea", "idea_id":placed["id"], "revision":1, "project_id":null,
        "decision_version":0});
    let mut stale = idea.clone();
    stale["decision_version"] = json!(4);
    app.refuse("PUT", "/api/runs", json!({"target":stale}), "stale");
    let offer = app.call("PUT", "/api/runs", json!({"target":idea}), StatusCode::OK);
    let run = app.share(&offer, "claude", true);
    assert_eq!(run["target"]["name"], "Preview a retry");
    let claude = joined(&app, CLAUDE);
    let review = packet(&read(&claude));
    assert_eq!(review["idea"]["idea_id"], placed["id"]);
    let note = json!({"kind":"note", "source":"Relay 4", "observation":"It shows headers only"});
    assert!(send_result(&claude, &review, note).ok);
    assert_eq!(app.run(&run)["result"]["idea_id"], placed["id"]);
    let library = app.get("/api/library");
    assert_eq!(
        library["ideas"][0]["notes"][0]["observation"],
        "It shows headers only"
    );

    // A decision while the agent works ends the run, and its note stays out.
    let offer = app.call("PUT", "/api/runs", json!({"target":idea}), StatusCode::OK);
    let run = app.share(&offer, "claude", true);
    let review = packet(&read(&claude));
    let id = placed["id"].as_str().unwrap();
    let dismiss = json!({"revision":1, "version":0, "action":"dismiss"});
    app.call(
        "PUT",
        &format!("/api/library/{id}"),
        dismiss,
        StatusCode::OK,
    );
    let late = json!({"kind":"note", "source":"Relay 4", "observation":"Too late"});
    no(&send_result(&claude, &review, late), "review");
    let ended = app.ends(&run, "stopped");
    assert_eq!(
        ended["refused"],
        "The idea or your decision about it changed."
    );
    assert_eq!(
        app.get("/api/library")["ideas"][0]["notes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    Ok(())
}

#[test]
fn a_new_search_ends_a_run_about_the_old_one() -> Result<()> {
    let dir = private()?;
    let (app, target) = searched(dir.path())?;
    let offer = app.call("PUT", "/api/runs", json!({"target":target}), StatusCode::OK);
    let run = app.share(&offer, "claude", true);
    let link = joined(&app, CLAUDE);
    let review = packet(&read(&link));
    app.updated.store(true, Ordering::SeqCst);
    app.search();
    no(&send_result(&link, &review, nothing()), "review");
    let ended = app.ends(&run, "stopped");
    assert_eq!(ended["refused"], "The topic was searched again.");
    app.refuse("PUT", "/api/runs", json!({"target":target}), "stale");
    Ok(())
}

#[test]
fn a_refused_result_leaves_no_shared_text_in_the_library() -> Result<()> {
    let scene = scene()?;
    let (link, review, run) = scene.working();
    let shared = "Private words 7731 from the README";
    let mut cited = scene.ideas(&["One"]);
    cited["ideas"][0]["evidence_ids"] = json!([shared]);
    let mut shape = scene.ideas(&["One"]);
    shape["ideas"][0]["evidence_ids"] = json!(shared);
    let mut field = scene.ideas(&["One"]);
    field["ideas"][0][shared] = json!("x");
    let saved = || -> Result<String> {
        Ok(scene.beside().query_row(
            "SELECT refused FROM agent_runs ORDER BY rowid DESC LIMIT 1",
            [],
            |row| row.get(0),
        )?)
    };
    for (wrong, kept) in [
        (cited, "The field evidence_ids is wrong."),
        (shape, "The result has the wrong shape."),
        (field, "The result has the wrong shape."),
    ] {
        no(&send_result(&link, &review, wrong), shared);
        assert!(
            scene.app.run(&run)["refused"]
                .as_str()
                .unwrap()
                .contains(shared)
        );
        assert_eq!(saved()?, kept);
    }
    scene.app.call(
        "POST",
        &format!("{}/stop", path(&run)),
        json!({}),
        StatusCode::OK,
    );
    assert!(!scene.app.run(&run).to_string().contains(shared));
    Ok(())
}
