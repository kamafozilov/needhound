use super::*;
use crate::{github, local, public};
use needhound::schedule::{ProjectDraft, ProjectScope, ProjectSource};
use rustix::time::{ClockId, clock_gettime};
use std::time::{Duration, SystemTime};

pub(super) fn boot() -> Duration {
    clock_gettime(ClockId::Boottime).try_into().unwrap()
}

fn suspended() -> Duration {
    boot().saturating_sub(clock_gettime(ClockId::Monotonic).try_into().unwrap())
}

pub(super) fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

pub(crate) fn run(projects: bool) -> Result<()> {
    let home = env::home_dir().context("Cannot find your home directory")?;
    let db = project::private_library(&home.join(".needhound"))?;
    let mut started = now() + 1;
    let mut slept = suspended();
    let fetch = public::anonymous();
    let kind = if projects {
        "folder and public GitHub project"
    } else {
        "Discover"
    };
    println!(
        "Checking approved {kind} schedules only. Ctrl+C stops this runner, not saved schedules."
    );
    loop {
        let current = suspended();
        if current.abs_diff(slept) > Duration::from_millis(100) {
            started = now() + 1;
        }
        slept = current;
        let interrupted = || suspended().abs_diff(slept) > Duration::from_millis(100);
        if projects {
            project_tick(&db, started, github::Target::new, now, interrupted)?;
        } else {
            discover::schedule::tick(&db, started, &fetch, now, interrupted)?;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

pub(super) fn project_tick(
    db: &Library,
    started: i64,
    target: impl Fn(&str) -> Result<github::Target>,
    clock: impl Fn() -> i64,
    interrupted: impl Fn() -> bool,
) -> Result<()> {
    for id in db.due_projects(clock())? {
        if interrupted() {
            break;
        }
        let Some(job) = db.claim_project(&id, started, &clock)? else {
            continue;
        };
        let claimed = boot();
        let active = || !interrupted() && boot() - claimed < Duration::from_secs(180);
        let allowed = || db.current_job(&job, clock()).unwrap_or(false) && active();
        if !allowed() {
            continue;
        }
        let result = read(
            &id,
            job.project.as_ref().context("Missing project scope")?,
            &target,
            allowed,
        );
        db.finish_project(job, result, || active().then(&clock))?;
    }
    Ok(())
}

fn read(
    id: &str,
    scope: &ProjectScope,
    target: &impl Fn(&str) -> Result<github::Target>,
    allowed: impl Fn() -> bool,
) -> Result<(ProjectDraft, [u8; 32]), &'static str> {
    let started = SystemTime::now();
    let (snapshot, commit) = match &scope.source {
        ProjectSource::Folder {
            root,
            identity,
            rules,
        } => {
            let changed = "Check the folder, selected files and project ignore rules";
            let review = local::Review::prepare(root).map_err(|_| changed)?;
            if &review.identity != identity {
                return Err("Folder identity changed");
            }
            let snapshot = review
                .read_checked(&scope.files, Some(rules), allowed)
                .map_err(|_| changed)?;
            (snapshot, None)
        }
        ProjectSource::GitHub {
            repository,
            repository_id,
            branch,
        } => {
            let remote = target(repository).map_err(|_| "Invalid repository")?;
            let review = remote
                .check_with(Some((*repository_id, branch)), &allowed)
                .map_err(failure)?;
            let snapshot = review
                .read_checked(&scope.files, allowed)
                .map_err(failure)?;
            (snapshot, Some(review.github.commit))
        }
    };
    if snapshot.used != scope.files {
        return Err("Selected files are ignored or invalid");
    }
    let context = crate::agent::Context {
        project_id: id.into(),
        draft: snapshot.draft,
    };
    let (_, key) = context
        .inputs(&snapshot.facts, commit.is_some())
        .map_err(|_| "Invalid observations")?;
    Ok((
        ProjectDraft {
            scope: scope.clone(),
            started,
            commit,
            facts: snapshot.facts,
        },
        key,
    ))
}

fn failure(error: github::Error) -> &'static str {
    match error {
        github::Error::NotPublic => "Public repository or object unavailable",
        github::Error::Limited => "GitHub rate limited or denied the read",
        github::Error::Unavailable => "GitHub unavailable",
        github::Error::Invalid => "Check repository identity, branch and files",
    }
}
