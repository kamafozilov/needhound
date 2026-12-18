use super::*;
use crate::{
    github,
    summary::{Link, Snapshot},
};
use needhound::schedule::{ProjectScope, ProjectSource, ReviewedProject};
use serde::Serialize;

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Pending {
    Folder(crate::local::Review),
    #[cfg(target_os = "linux")]
    Repository(github::Target),
    GitHub(github::Review),
}

pub(super) fn remote_error(error: github::Error) -> StatusCode {
    match error {
        github::Error::NotPublic => StatusCode::NOT_FOUND,
        github::Error::Limited => StatusCode::TOO_MANY_REQUESTS,
        github::Error::Unavailable => StatusCode::BAD_GATEWAY,
        github::Error::Invalid => StatusCode::CONFLICT,
    }
}

#[derive(Serialize)]
pub(super) struct Preview {
    pub(super) project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) recorded: Option<String>,
    pub(super) snapshot: Snapshot,
}

pub(super) enum Destination<'a> {
    #[cfg(target_os = "linux")]
    Standalone(&'a std::path::Path),
    Personal(&'a Store, Option<(String, i64)>),
}

pub(super) fn read(
    review: Pending,
    files: &[String],
    destination: Destination<'_>,
) -> ApiResult<(Preview, Option<(Link, ReviewedProject)>)> {
    let open = || match &destination {
        #[cfg(target_os = "linux")]
        Destination::Standalone(path) => private_library(path)
            .map(|db| Arc::new(Mutex::new(db)))
            .map_err(|_| FAILURE),
        Destination::Personal(store, _) => Ok::<_, StatusCode>(Arc::clone(store)),
    };
    let library = match destination {
        #[cfg(target_os = "linux")]
        Destination::Standalone(path) if !path.exists() => None,
        _ => Some(open()?),
    };
    #[cfg(target_os = "linux")]
    let started = match &review {
        Pending::GitHub(remote) => remote.started,
        _ => std::time::SystemTime::now(),
    };
    let source = match &review {
        Pending::Folder(local) => needhound::ReadSource::Folder(&local.identity, &local.root),
        Pending::GitHub(remote) => needhound::ReadSource::GitHub(&remote.github),
        #[cfg(target_os = "linux")]
        Pending::Repository(_) => return Err(StatusCode::CONFLICT),
    };
    let (_lock, attempt) = if let Some(store) = &library {
        let db = store.lock().map_err(|_| FAILURE)?;
        let lock = db.manual_lock(source).map_err(|_| StatusCode::LOCKED)?;
        let expected = match &destination {
            Destination::Personal(_, version) => Some(version),
            #[cfg(target_os = "linux")]
            Destination::Standalone(_) => None,
        };
        if let Some(expected) = expected {
            let current = match source {
                needhound::ReadSource::Folder(identity, _) => db.folder_version(identity),
                needhound::ReadSource::GitHub(remote) => db.github_version(remote.repository_id),
            };
            if current.map_err(|_| FAILURE)? != *expected {
                return Err(StatusCode::CONFLICT);
            }
        }
        (lock, db.begin_read(source).map_err(|_| FAILURE)?)
    } else {
        (None, None)
    };
    let snapshot = match &review {
        Pending::Folder(local) => local.read(files).map_err(|_| StatusCode::CONFLICT),
        Pending::GitHub(remote) => remote.read(files).map_err(remote_error),
        #[cfg(target_os = "linux")]
        Pending::Repository(_) => unreachable!(),
    };
    if let (Some(db), Some(attempt)) = (&library, attempt)
        && snapshot.as_ref().ok().is_none_or(|s| s.used.is_empty())
    {
        db.lock()
            .map_err(|_| FAILURE)?
            .end_without_link(attempt, snapshot.as_ref().ok().map(|s| s.skipped.len()))
            .map_err(|_| FAILURE)?;
    }
    let mut preview = Preview {
        project_id: None,
        recorded: None,
        snapshot: snapshot?,
    };
    let snapshot = &preview.snapshot;
    if snapshot.used.is_empty() {
        return Ok((preview, None));
    }
    let library = match library {
        Some(library) => library,
        None => open()?,
    };
    let origin = match &review {
        Pending::Folder(folder) => ProjectSource::Folder {
            root: folder.root.clone(),
            identity: folder.identity.clone(),
            rules: snapshot.rules.clone(),
        },
        Pending::GitHub(remote) => ProjectSource::GitHub {
            repository: remote.github.repository.clone(),
            repository_id: remote.github.repository_id,
            branch: remote.branch.clone(),
        },
        #[cfg(target_os = "linux")]
        Pending::Repository(_) => unreachable!(),
    };
    let reviewed = library
        .lock()
        .map_err(|_| FAILURE)?
        .link_review(
            source,
            attempt,
            snapshot.skipped.len(),
            ProjectScope {
                source: origin,
                files: snapshot.used.clone(),
            },
            &snapshot.facts,
        )
        .map_err(|_| FAILURE)?;
    let github = match review {
        Pending::GitHub(remote) => Some(remote.github),
        _ => None,
    };
    let link = Link {
        #[cfg(target_os = "linux")]
        started,
        id: reviewed.id.clone(),
        facts: snapshot.facts.clone(),
        github,
        library,
    };
    if link.github.is_some() {
        preview.recorded = link.recorded(&snapshot.draft).map_err(|_| FAILURE)?;
    }
    preview.project_id = Some(reviewed.id.clone());
    Ok((preview, Some((link, reviewed))))
}
