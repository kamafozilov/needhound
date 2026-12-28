use super::*;
use crate::{discover::collect, github, local, public, summary};
use anyhow::Context;
use jiff::Timestamp;
use needhound::{
    discover::Collection,
    packet::Item,
    schedule::{
        Entry, LIMITED, MISSING, ProjectDraft, ProjectScope, ProjectSource, UNREACHABLE, item_marks,
    },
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

const LONGEST: Duration = Duration::from_secs(180);

/// What Activity says about a job that ended early. A job that already has its result keeps it.
fn end_early(
    db: &Library,
    entry: &Entry,
    (claimed, slept): (Duration, Duration),
    interrupted: bool,
    now: i64,
) -> Result<()> {
    let (outcome, text) = if suspended().abs_diff(slept) > Duration::from_millis(100) {
        (
            "interrupted",
            "The computer went to sleep. Nothing was kept",
        )
    } else if boot() - claimed >= LONGEST {
        (
            "failed",
            "It took longer than three minutes. Nothing was kept",
        )
    } else if interrupted {
        (
            "stopped",
            "You turned schedules off before this finished. Nothing was kept",
        )
    } else {
        (
            "stopped",
            "The schedule changed before this finished. Nothing was kept",
        )
    };
    db.end_entry(entry, outcome, text, now)
}

pub(super) fn now() -> i64 {
    jiff::Timestamp::now().as_second()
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
        let (claimed, slept, entry) = (boot(), suspended(), job.entry());
        let checked = |endpoint, path: &str| {
            if !db.current_job(&job, clock()).unwrap_or(false)
                || interrupted()
                || boot() - claimed >= LONGEST
            {
                return Err(public::Error::Unavailable);
            }
            if matches!(endpoint, public::Endpoint::Ask) {
                db.add_topic_service(&job)
                    .map_err(|_| public::Error::Unavailable)?;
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
        db.finish_topic_at(job, pages, || {
            (!interrupted() && boot() - claimed < LONGEST).then(&clock)
        })?;
        end_early(db, &entry, (claimed, slept), interrupted(), clock())?;
    }
    Ok(())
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
        let (claimed, slept, entry) = (boot(), suspended(), job.entry());
        let active = || !interrupted() && boot() - claimed < LONGEST;
        let allowed = || db.current_job(&job, clock()).unwrap_or(false) && active();
        let end = || end_early(db, &entry, (claimed, slept), interrupted(), clock());
        if !allowed() {
            end()?;
            continue;
        }
        let result = read(
            &id,
            job.project.as_ref().context("Missing project scope")?,
            &target,
            allowed,
            |items| db.changed_since(&id, items),
        );
        db.finish_project(job, result, || active().then(&clock))?;
        end()?;
    }
    Ok(())
}

fn read(
    id: &str,
    scope: &ProjectScope,
    target: &impl Fn(&str) -> Result<github::Target>,
    allowed: impl Fn() -> bool,
    changed: impl Fn(&[Item]) -> Result<Option<usize>>,
) -> Result<(ProjectDraft, [u8; 32]), &'static str> {
    let started = SystemTime::now();
    let (snapshot, commit) = match &scope.source {
        ProjectSource::Folder {
            root,
            identity,
            rules,
        } => {
            let changed = "The folder, approved files or ignore rules changed";
            let review = local::Review::prepare(root).map_err(|error| {
                match error.downcast_ref::<local::Refused>() {
                    Some(local::Refused::NotFound) => MISSING,
                    Some(local::Refused::Changing) => "Files in this folder kept changing",
                    Some(local::Refused::Future(_)) => "The change time of a file is in the future",
                    _ => changed,
                }
            })?;
            if &review.root != root || &review.identity != identity {
                return Err("Another folder is at this path now");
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
            let remote =
                target(repository).map_err(|_| "NeedHound cannot use this repository name")?;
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
        return Err("An approved file is now ignored, empty or not usable");
    }
    let key = summary::earlier_key(id, &snapshot.facts, commit.is_some())
        .map_err(|_| "NeedHound could not compare the files")?;
    let changed = changed(&snapshot.items).map_err(|_| "NeedHound could not compare the files")?;
    Ok((
        ProjectDraft {
            scope: scope.clone(),
            started,
            commit,
            items: item_marks(&snapshot.items),
            changed,
            facts: snapshot.facts,
        },
        key,
    ))
}

fn failure(error: github::Error) -> &'static str {
    match error {
        github::Error::NotPublic => "GitHub no longer shows this repository or its files",
        github::Error::Limited => LIMITED,
        github::Error::Unavailable => UNREACHABLE,
        github::Error::Invalid => "The repository, its branch or its files changed",
    }
}
