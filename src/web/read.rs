use std::time::{Duration, SystemTime};

use needhound::{
    ProjectInput, ReadSource,
    packet::{Item, TargetKind},
    schedule::{ProjectScope, ProjectSource},
};
use serde_json::{Value, json};

use super::{
    approvals::random,
    approvals::uptime,
    error::{EXPIRED, STALE},
    *,
};
use crate::{github, local, summary};

pub(super) const KEPT: Duration = Duration::from_secs(1800);

#[derive(Default)]
pub(super) struct Reads(Mutex<Vec<(String, Duration, Arc<ProjectInput>)>>);

#[allow(dead_code, reason = "Runs take evidence from here")]
impl Reads {
    pub(super) fn keep(&self, input: ProjectInput) -> ApiResult<String> {
        let handle = random()?;
        let mut reads = lock(&self.0);
        reads.retain(|(_, read, old)| old.id != input.id && uptime().saturating_sub(*read) < KEPT);
        reads.push((handle.clone(), uptime(), Arc::new(input)));
        Ok(handle)
    }

    pub(super) fn get(&self, handle: &str) -> ApiResult<Arc<ProjectInput>> {
        lock(&self.0)
            .iter()
            .find(|(name, read, _)| name == handle && uptime().saturating_sub(*read) < KEPT)
            .map(|(_, _, input)| input.clone())
            .ok_or(EXPIRED.because("This text is no longer in memory. Read the files again."))
    }

    pub(super) fn forget(&self, project: &str) {
        lock(&self.0).retain(|(_, _, input)| input.id != project);
    }

    pub(super) fn clear(&self) {
        lock(&self.0).clear();
    }
}

pub(super) enum Review {
    Folder(local::Review),
    GitHub(github::Review),
}

impl Review {
    fn source(&self) -> ReadSource<'_> {
        match self {
            Self::Folder(folder) => ReadSource::Folder(&folder.identity, &folder.root),
            Self::GitHub(remote) => ReadSource::GitHub(&remote.github),
        }
    }

    fn accepts(&self, files: &[String]) -> bool {
        match self {
            Self::Folder(folder) => folder.accepts(files),
            Self::GitHub(remote) => remote.accepts(files),
        }
    }

    fn read(&self, files: &[String], allowed: impl Fn() -> bool) -> ApiResult<summary::Snapshot> {
        match self {
            Self::Folder(folder) => folder
                .read_checked(files, None, allowed)
                .map_err(|_| STALE.because("The files changed. Nothing was read.")),
            Self::GitHub(remote) => Ok(remote.read_checked(files, allowed)?),
        }
    }

    fn scope(&self, snapshot: &summary::Snapshot) -> ProjectScope {
        let source = match self {
            Self::Folder(folder) => ProjectSource::Folder {
                root: folder.root.clone(),
                identity: folder.identity.clone(),
                rules: snapshot.rules.clone(),
            },
            Self::GitHub(remote) => ProjectSource::GitHub {
                repository: remote.github.repository.clone(),
                repository_id: remote.github.repository_id,
                branch: remote.branch.clone(),
            },
        };
        ProjectScope {
            source,
            files: snapshot.used.clone(),
        }
    }
}

pub(super) type Version = Option<(String, i64)>;

pub(super) fn version(db: &Library, source: ReadSource<'_>) -> Result<Version> {
    match source {
        ReadSource::Folder(identity, _) => db.folder_version(identity),
        ReadSource::GitHub(remote) => db.github_version(remote.repository_id),
    }
}

/// GitHub did not show a linked repository. The name left this computer, so Activity says it.
pub(super) fn unreachable(app: &App, db: &Library, project: &str, error: &Error) -> Result<()> {
    if error.code == "repository_not_public" {
        db.mark_found(project, false)?;
    }
    let out = json!({"left":"GitHub", "what":"The repository name"});
    let target = (TargetKind::Project, project);
    let event = db.begin_event("read", target, Some(&out), app.now())?;
    db.end_event(event, "failed", error.message(), app.now())
}

fn outcome(snapshot: &summary::Snapshot) -> (&'static str, String) {
    let files = |names: &[String]| match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    match snapshot.items.len() {
        0 => ("nothing", "No usable text was found".into()),
        1 => ("done", format!("{}, 1 item found", files(&snapshot.used))),
        n => (
            "done",
            format!("{}, {n} items found", files(&snapshot.used)),
        ),
    }
}

pub(super) fn read(
    app: &App,
    review: &Review,
    files: &[String],
    expected: &Version,
) -> ApiResult<Json<Value>> {
    if !review.accepts(files) {
        return Err(STALE);
    }
    let github = match review {
        Review::GitHub(remote) => Some(remote),
        Review::Folder(_) => None,
    };
    let (began, started) = (
        app.now(),
        github.map_or_else(SystemTime::now, |r| r.started),
    );
    let source = review.source();
    let (_lock, attempt, erased, _reading) = {
        let db = lock(&app.store);
        let held = db.manual_lock(source)?;
        if version(&db, source)? != *expected {
            return Err(STALE);
        }
        let reading = app.live.read(expected.as_ref().map(|(id, _)| id.clone()));
        (held, db.begin_read(source)?, db.erased(), reading)
    };
    let current = |db: &Library| -> Result<bool> {
        Ok(db.erased() == erased && version(db, source)? == *expected)
    };
    let result = review.read(files, || current(&lock(&app.store)).unwrap_or(false));
    let mut db = lock(&app.store);
    if !current(&db)? {
        if let (Some(attempt), Some((id, _))) = (attempt, expected)
            && db.project_place(id)?.is_some()
        {
            db.end_without_link(attempt, None)?;
        }
        return Err(NOT_FOUND.because(
            "This project was removed or changed while NeedHound read it. Nothing was saved.",
        ));
    }
    let mut project = expected.as_ref().map(|(id, _)| id.clone());
    let mut reviewed = None;
    match &result {
        Ok(snapshot) if !snapshot.used.is_empty() => {
            let link = db.link_review(
                source,
                attempt,
                snapshot.skipped.len(),
                review.scope(snapshot),
                &snapshot.facts,
            )?;
            project = Some(link.id.clone());
            reviewed = Some(link);
        }
        other => {
            if let Some(attempt) = attempt {
                db.end_without_link(attempt, other.as_ref().ok().map(|s| s.skipped.len()))?;
            }
        }
    }
    if let Some(id) = &project {
        let (outcome, text) = match &result {
            Ok(snapshot) => outcome(snapshot),
            Err(error) => ("failed", error.message().to_owned()),
        };
        let out = github.map(|_| json!({"left":"GitHub", "what":"The repository name"}));
        let event = db.begin_event("read", (TargetKind::Project, id), out.as_ref(), began)?;
        db.end_event(event, outcome, &text, app.now())?;
    }
    let snapshot = result?;
    let mut answer = json!({"project_id":null, "recorded":null, "snapshot":snapshot,
        "read":null, "expires":null, "items":[]});
    let Some(reviewed) = reviewed else {
        return Ok(Json(answer));
    };
    let key =
        summary::earlier_key(&reviewed.id, &snapshot.facts, github.is_some()).map_err(|_| LOCAL)?;
    let mut items: Vec<Item> = snapshot.items;
    db.mark_shared(&reviewed.id, &mut items)?;
    db.remember_items(&reviewed.id, &items)?;
    answer["project_id"] = json!(reviewed.id);
    answer["recorded"] = json!(db.recorded(&reviewed.id, &key)?);
    answer["items"] = json!(items);
    answer["expires"] = json!(app.now() + KEPT.as_secs() as i64);
    answer["read"] = json!(app.reads.keep(ProjectInput {
        id: reviewed.id.clone(),
        started,
        github: github.map(|remote| remote.github.clone()),
        items,
    })?);
    app.schedules.reviewed(reviewed);
    Ok(Json(answer))
}

#[test]
fn a_read_stays_in_memory_until_it_is_replaced_or_forgotten() {
    let reads = Reads::default();
    let keep = |id: &str| {
        let input = ProjectInput {
            id: id.into(),
            started: SystemTime::now(),
            github: None,
            items: vec![],
        };
        reads.keep(input).unwrap()
    };
    let (old, other, new) = (keep("a"), keep("b"), keep("a"));
    let known = |handle: &str| reads.get(handle).map(|input| input.id.clone()).ok();
    assert_eq!(reads.get(&old).err().unwrap().code, "expired");
    assert_eq!(known(&new).as_deref(), Some("a"));
    reads.forget("a");
    assert_eq!(known(&new), None);
    lock(&reads.0)[0].1 = uptime().saturating_sub(KEPT);
    assert_eq!(known(&other).is_none(), uptime() >= KEPT);
}
