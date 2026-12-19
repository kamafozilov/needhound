use super::*;
#[cfg(target_os = "linux")]
use crate::local;
use crate::{
    discover::{Fetch, collect},
    github, public,
};
use jiff::Timestamp;
use needhound::{
    discover::Collection,
    schedule::{ProjectDraft, ProjectScope, ProjectSource},
};
use std::time::{Duration, SystemTime};

#[cfg(target_os = "linux")]
fn clock(id: rustix::time::ClockId) -> Duration {
    rustix::time::clock_gettime(id).try_into().unwrap()
}

#[cfg(target_os = "linux")]
pub(super) fn boot() -> Duration {
    clock(rustix::time::ClockId::Boottime)
}

#[cfg(target_os = "linux")]
fn awake() -> Duration {
    clock(rustix::time::ClockId::Monotonic)
}

#[cfg(target_os = "macos")]
fn clock(id: libc::clockid_t) -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(unsafe { libc::clock_gettime(id, &mut time) }, 0);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

#[cfg(target_os = "macos")]
pub(super) fn boot() -> Duration {
    clock(libc::CLOCK_MONOTONIC_RAW)
}

#[cfg(target_os = "macos")]
fn awake() -> Duration {
    clock(libc::CLOCK_UPTIME_RAW)
}

pub(super) fn suspended() -> Duration {
    boot().saturating_sub(awake())
}

pub(super) fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

#[cfg(target_os = "linux")]
pub(crate) fn run(projects: bool) -> Result<()> {
    let home = env::home_dir().context("Cannot find your home directory")?;
    let db = private_library(&home.join(".needhound"))?;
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
            topic_tick(&db, started, &fetch, now, interrupted)?;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

pub(super) fn topic_tick(
    db: &Library,
    started: i64,
    fetch: &Fetch,
    clock: impl Fn() -> i64,
    interrupted: impl Fn() -> bool,
) -> Result<()> {
    for topic in db.due_topics(clock())? {
        if interrupted() {
            break;
        }
        let Some(job) = db.claim_topic_at(&topic, started, &clock)? else {
            continue;
        };
        let claimed = boot();
        let checked = |endpoint, path: &str| {
            if !db.current_job(&job, clock()).unwrap_or(false)
                || interrupted()
                || boot() - claimed >= Duration::from_secs(180)
            {
                return Err(public::Error::Unavailable);
            }
            fetch(endpoint, path)
        };
        let read = |github| {
            let mut page = collect(&checked, &topic, github);
            page.checked = Timestamp::from_second(clock())?.to_string();
            Ok::<_, anyhow::Error>(page)
        };
        let github = read(true)?;
        let ask = if github.error.is_none() {
            Some(read(false)?)
        } else {
            None
        };
        let pages = Collection {
            github: Some(github),
            ask,
        };
        if interrupted() {
            break;
        }
        db.finish_topic_at(job, pages, || {
            (!interrupted() && boot() - claimed < Duration::from_secs(180)).then(&clock)
        })?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn project_tick(
    db: &Library,
    started: i64,
    target: impl Fn(&str) -> Result<github::Target>,
    clock: impl Fn() -> i64,
    interrupted: impl Fn() -> bool,
) -> Result<()> {
    sources_tick(db, None, started, target, clock, interrupted)
}

pub(super) fn sources_tick(
    db: &Library,
    kinds: Option<&[&str]>,
    started: i64,
    target: impl Fn(&str) -> Result<github::Target>,
    clock: impl Fn() -> i64,
    interrupted: impl Fn() -> bool,
) -> Result<()> {
    let due = match kinds {
        Some(kinds) => db.due_projects_from(clock(), kinds)?,
        None => db.due_projects(clock())?,
    };
    for id in due {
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
        #[cfg(target_os = "linux")]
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
        #[cfg(not(target_os = "linux"))]
        ProjectSource::Folder { .. } => return Err("Folder schedules need the Linux runner"),
    };
    if snapshot.used != scope.files {
        return Err("Selected files are ignored or invalid");
    }
    let context = crate::summary::Context {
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
