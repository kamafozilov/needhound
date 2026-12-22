use serde_json::{Value, json};

use super::*;
use crate::packet::{Agent, Found, ItemState, RunResult, Submission};

fn item(id: &str, text: &str) -> Item {
    Item {
        id: id.into(),
        file: id.split('#').next().unwrap().into(),
        heading: Some("CI notes".into()),
        text: text.into(),
        state: ItemState::New,
    }
}

fn project(db: &mut Library, question: Option<&str>) -> Result<Review> {
    let github = GitHubRevision {
        repository_id: 42,
        repository: "example/tide".into(),
        commit: "c".repeat(40),
    };
    Ok(Review {
        source: Source::Project(ProjectInput {
            id: db.link_github(&github, &["README.md"])?,
            started: SystemTime::now(),
            github: Some(github),
            items: vec![
                item("README.md#1", "Run 8421 missed the cache."),
                item("README.md#2", "Run 8422 missed it too."),
            ],
        }),
        question: question.map(Into::into),
    })
}

fn idea(title: &str) -> Value {
    json!({"type":"improvement", "title":title, "audience":"Maintainers", "trigger":"Two misses",
        "proposal":"Compare keys", "gap":"No comparison", "existing_capability":"Shows a key",
        "alternative":"Cache log", "evidence_ids":["README.md#1"], "gap_line":"No comparison"})
}

fn ideas(ideas: &[Value]) -> Submission {
    serde_json::from_value(json!({"kind":"ideas", "ideas":ideas})).unwrap()
}

fn refusal(result: Result<Recorded>) -> Refusal {
    result
        .unwrap_err()
        .downcast_ref::<Refusal>()
        .unwrap()
        .clone()
}

#[test]
fn one_run_gives_separate_ideas_and_accepts_only_the_same_result_again() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let review = project(&mut db, Some("Why does it miss?"))?;
    let three = ["One", "Two", "Three"].map(idea);
    let Recorded::New(Found::Ideas { ideas: found }) =
        db.record_run(&review, Agent::Claude, 14, ideas(&three), || Ok(()))?
    else {
        panic!("Expected ideas");
    };
    let ids: Vec<_> = found.iter().map(|p| p.id.clone().unwrap()).collect();
    assert!(ids.len() == 3 && found.iter().all(|p| p.snapshot.is_none()));

    let feed = db.personal()?;
    assert_eq!(feed["ideas"].as_array().unwrap().len(), 3);
    assert!(feed["pending"].as_array().unwrap().is_empty());
    let first = feed["ideas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == ids[0])
        .unwrap();
    assert_eq!(first["agent"], "claude");
    let recommendation = &first["recommendation"];
    assert_eq!(recommendation["type"], "improvement");
    assert_eq!(recommendation["audience"], "Maintainers");
    assert_eq!(recommendation["summary"]["gap_line"], "No comparison");
    assert!(recommendation["summary"].get("need_line").is_none());
    assert_eq!(recommendation["reports"][0]["heading"], "CI notes");
    assert_eq!(
        recommendation["reports"][0]["url"],
        format!(
            "https://github.com/example/tide/blob/{}/README.md",
            "c".repeat(40)
        )
    );
    let change = json!({"revision":1, "version":0, "action":"dismiss"});
    assert!(db.decide(&ids[1], serde_json::from_value(change)?)?);
    assert_eq!(db.decision(&ids[0])?, "active");
    assert_eq!(db.counts()?.home, 2);

    let feed = db.personal()?;
    assert!(matches!(
        db.record_run(&review, Agent::Claude, 14, ideas(&three), || Ok(()))?,
        Recorded::Same(Found::Ideas { .. })
    ));
    let other = db.record_run(&review, Agent::Claude, 14, ideas(&three[..1]), || Ok(()));
    assert_eq!(refusal(other), Refusal::Conflict);
    assert_eq!(db.personal()?, feed);

    let again = project(&mut db, None)?;
    assert!(
        db.record_run(&again, Agent::Codex, 14, ideas(&three), || -> Result<()> {
            anyhow::bail!("stopped")
        })
        .is_err()
    );
    assert_eq!(db.personal()?, feed);
    let Recorded::New(Found::Ideas { ideas: found }) =
        db.record_run(&again, Agent::Codex, 14, ideas(&three[..2]), || Ok(()))?
    else {
        panic!("Expected ideas");
    };
    assert!(found.iter().all(|p| p.id.is_none() && p.snapshot.is_some()));
    assert_eq!(db.counts()?.updates, 2);
    Ok(())
}

#[test]
fn a_refused_result_names_the_field_and_saves_nothing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let review = project(&mut db, None)?;
    let before = db.version()?;
    for (field, value) in [
        ("title", json!("x".repeat(161))),
        ("audience", json!(" ")),
        ("trigger", json!("a\u{202e}b")),
        ("evidence_ids", json!([])),
        ("evidence_ids", json!(["README.md#9"])),
        ("evidence_ids", json!(["README.md#1", "README.md#1"])),
        ("alternative_url", json!("http://example.invalid")),
        ("alternative_url", json!("javascript:alert(1)")),
        ("need_line", json!("x".repeat(61))),
        ("gap_line", json!("x".repeat(49))),
    ] {
        let mut wrong = idea("One");
        wrong[field] = value;
        let result = db.record_run(&review, Agent::Claude, 14, ideas(&[wrong]), || Ok(()));
        let Refusal::Invalid { field: named, .. } = refusal(result) else {
            panic!("Expected a field");
        };
        assert_eq!(named, field);
    }
    for wrong in [
        ideas(&[]),
        ideas(&["1", "2", "3", "4"].map(idea)),
        Submission::Note {
            source: "Log".into(),
            observation: "Seen".into(),
        },
    ] {
        let result = db.record_run(&review, Agent::Claude, 14, wrong, || Ok(()));
        assert!(matches!(refusal(result), Refusal::Invalid { .. }));
    }
    assert_eq!(db.version()?, before);
    Ok(())
}

#[test]
fn only_one_run_is_open_and_a_restart_interrupts_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let Source::Project(input) = project(&mut db, None)?.source else {
        unreachable!()
    };
    let mut run = Run {
        id: "r1".into(),
        target: Target {
            kind: TargetKind::Project,
            id: input.id,
            name: "example/tide".into(),
        },
        agent: Agent::Claude,
        allow_result: false,
        state: RunState::Waiting,
        started: 100,
        expires: 700,
        read_at: None,
        ended: None,
        client: None,
        asking: None,
        bytes: 12,
        items: vec!["README.md#1".into()],
        question: None,
        refused: None,
        late: false,
        result: None,
        start: None,
    };
    db.save_run(&run)?;
    assert_eq!(db.open_run()?.as_ref(), Some(&run));
    let second = Run {
        id: "r2".into(),
        ..run.clone()
    };
    assert!(db.save_run(&second).is_err());
    run.state = RunState::Working;
    run.read_at = Some(150);
    db.save_run(&run)?;
    drop(db);

    let db = Library::open(dir.path())?;
    let read = db.begin_event("read", (TargetKind::Project, &run.target.id), None, 100)?;
    assert!(db.open_run()?.is_some());
    db.recover(200)?;
    run.state = RunState::Interrupted;
    run.ended = Some(200);
    assert_eq!(db.open_run()?, None);
    assert_eq!(db.last_run()?.as_ref(), Some(&run));
    db.end_event(read, "done", "Late", 300)?;
    let outcome: String = db
        .db
        .query_row("SELECT outcome FROM events", [], |r| r.get(0))?;
    assert_eq!(outcome, "interrupted");

    db.save_run(&Run {
        state: RunState::Done,
        ended: Some(400),
        result: Some(RunResult {
            found: Found::Ideas { ideas: vec![] },
            same: true,
        }),
        ..second
    })?;
    let last = serde_json::to_value(db.last_run()?.unwrap())?;
    assert_eq!(
        last["result"],
        json!({"kind":"ideas", "ideas":[], "same":true})
    );
    assert!(last.get("start").is_none());
    Ok(())
}

#[test]
fn settings_persist_and_every_write_changes_the_version() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Library::open(dir.path())?;
    let other = Library::open(dir.path())?;
    assert_eq!(db.settings()?, Settings::default());
    assert!(db.welcome()?);
    let mut seen = db.version()?;
    let mut moved = |db: &Library| {
        let version = db.version().unwrap();
        assert!(version > seen);
        seen = version;
    };
    db.set_setting("theme", &Theme::Dark)?;
    moved(&db);
    other.set_setting("sharing_blocked", &true)?;
    moved(&db);
    db.set_setting("welcome", &false)?;
    moved(&db);
    assert!(!db.welcome()?);
    let project = project(&mut db, None)?;
    moved(&db);
    drop(project);
    drop(db);
    let db = Library::open(dir.path())?;
    assert_eq!(
        db.settings()?,
        Settings {
            theme: Theme::Dark,
            sharing_blocked: true
        }
    );
    assert_eq!(db.version()?, db.version()?);
    assert_eq!(db.data()?["counts"]["projects"], 1);
    Ok(())
}
