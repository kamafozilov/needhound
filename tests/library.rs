use std::{fs, process::Command};

use anyhow::Result;
use needhound::{Library, Scope};

#[test]
fn sample_and_decisions_survive_reopen() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let data = dir.path().join("app");
    let mut library = Library::open(&data)?;
    assert!(library.ideas(Scope::Personal)?.is_empty());
    assert!(library.ideas(Scope::Sample)?.is_empty());
    library.seed_sample()?;
    library.seed_sample()?;
    let mut ideas = library.ideas(Scope::Sample)?;
    assert_eq!(ideas.len(), 1);
    let mut idea = ideas.pop().unwrap();
    assert_eq!(idea.project.scope, Scope::Sample);
    assert_eq!(idea.project.name, "Rivet");
    assert!(!idea.id.is_empty() && !idea.project.id.is_empty());
    assert_eq!(idea.revision, 1);
    assert!(!idea.saved);
    let recommendation = &idea.recommendation;
    assert_eq!(recommendation.reports.len(), 2);
    assert_eq!(recommendation.reports[0].id, "orchard/site#17");
    assert_eq!(recommendation.reports[1].id, "harbor/worker#42");
    assert_eq!(
        recommendation.alternative.url,
        "https://keywatch.example/docs/inspect"
    );
    assert!(recommendation.summary.gap.contains("cannot compare"));
    for _ in 0..2 {
        library.set_saved(Scope::Sample, &idea.id, idea.revision, true)?;
    }
    drop(library);

    let mut library = Library::open(&data)?;
    idea.saved = true;
    let reopened = library.idea(Scope::Sample, &idea.id)?.unwrap();
    assert_eq!(reopened, idea);
    library.seed_sample()?;
    assert_eq!(library.ideas(Scope::Sample)?, [reopened]);
    for _ in 0..2 {
        library.set_saved(Scope::Sample, &idea.id, idea.revision, false)?;
    }
    drop(library);

    let library = Library::open(&data)?;
    idea.saved = false;
    assert_eq!(library.idea(Scope::Sample, &idea.id)?, Some(idea));
    assert!(library.ideas(Scope::Personal)?.is_empty());
    Ok(())
}

#[test]
fn working_directory_demo_is_not_an_application_library() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for args in [&["init", "--demo"][..], &["scan"]] {
        assert!(
            Command::new(env!("CARGO_BIN_EXE_needhound"))
                .current_dir(dir.path())
                .args(args)
                .output()?
                .status
                .success()
        );
    }
    let demo = dir.path().join(".needhound-demo/library.sqlite3");
    let original = fs::read(&demo)?;
    let mut library = Library::open(dir.path())?;
    assert!(library.ideas(Scope::Personal)?.is_empty());
    assert!(library.ideas(Scope::Sample)?.is_empty());
    library.seed_sample()?;
    assert_eq!(fs::read(&demo)?, original);

    let data = dir.path().join("copied");
    fs::create_dir(&data)?;
    let db = data.join("needhound.sqlite3");
    fs::copy(&demo, &db)?;
    assert!(Library::open(&data).is_err());
    assert_eq!(fs::read(db)?, original);
    Ok(())
}
