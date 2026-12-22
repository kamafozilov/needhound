use std::{
    collections::BTreeMap,
    fs::File,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

use needhound::packet::Run;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::Notify;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Stage {
    Waiting,
    Checking,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(super) struct Stages {
    pub(super) github: Stage,
    pub(super) ask: Stage,
}

#[derive(Default)]
pub(crate) struct Live {
    changes: AtomicU64,
    collecting: Mutex<Vec<Arc<Collecting>>>,
    unsaved: Mutex<BTreeMap<String, String>>,
    reading: Mutex<Vec<Option<String>>>,
    pub(super) quit: Notify,
}

/// One search on its way. Stop takes it out of the list and gives its lock back.
pub(super) struct Collecting {
    topic: String,
    pub(super) event: i64,
    stages: Mutex<Stages>,
    stopped: AtomicBool,
    claim: Mutex<Option<File>>,
}

pub(super) struct Progress {
    live: Arc<Live>,
    search: Arc<Collecting>,
}

pub(super) struct Reading {
    live: Arc<Live>,
    project: Option<String>,
}

impl Live {
    /// Counts one read until the answer is dropped. A folder that is not linked yet has no project.
    pub(super) fn read(self: &Arc<Self>, project: Option<String>) -> Reading {
        lock(&self.reading).push(project.clone());
        self.changed();
        Reading {
            live: self.clone(),
            project,
        }
    }

    pub(super) fn reads(&self, project: Option<&str>) -> bool {
        lock(&self.reading)
            .iter()
            .any(|one| project.is_none() || one.as_deref() == project)
    }

    /// The topics that a search reads now.
    pub(super) fn collecting(&self) -> Vec<String> {
        let collecting = lock(&self.collecting);
        collecting.iter().map(|one| one.topic.clone()).collect()
    }

    pub(super) fn changed(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn collect(
        self: &Arc<Self>,
        topic: &str,
        stages: Stages,
        event: i64,
        claim: File,
    ) -> Progress {
        let search = Arc::new(Collecting {
            topic: topic.into(),
            event,
            stages: Mutex::new(stages),
            stopped: AtomicBool::new(false),
            claim: Mutex::new(Some(claim)),
        });
        lock(&self.unsaved).remove(topic);
        lock(&self.collecting).push(search.clone());
        self.changed();
        Progress {
            live: self.clone(),
            search,
        }
    }

    pub(super) fn stages(&self, topic: &str) -> Option<Stages> {
        lock(&self.collecting)
            .iter()
            .find(|search| search.topic == topic)
            .map(|search| *lock(&search.stages))
    }

    /// Hold the library while you call this, so that the search cannot save after it.
    pub(super) fn stop(&self, topic: &str) -> Option<Arc<Collecting>> {
        let search = {
            let mut collecting = lock(&self.collecting);
            let place = collecting.iter().position(|s| s.topic == topic)?;
            collecting.remove(place)
        };
        search.stopped.store(true, Ordering::SeqCst);
        lock(&search.claim).take();
        self.changed();
        Some(search)
    }

    pub(super) fn unsaved(&self, topic: &str) -> Option<String> {
        lock(&self.unsaved).get(topic).cloned()
    }

    pub(super) fn not_saved(&self, topic: &str, reason: &str) {
        lock(&self.unsaved).insert(topic.into(), reason.into());
        self.changed();
    }

    /// Forgets why a search was not saved, for one topic or for all.
    pub(super) fn forget(&self, topic: Option<&str>) {
        lock(&self.unsaved).retain(|one, _| topic.is_some_and(|topic| one != topic));
    }

    /// Hold this while NeedHound serves. When it goes, no search sends another request.
    pub(crate) fn serving(self: &Arc<Self>) -> Serving {
        Serving(self.clone())
    }

    pub(crate) async fn quit(&self) {
        self.quit.notified().await;
    }
}

pub(crate) struct Serving(Arc<Live>);

impl Drop for Serving {
    fn drop(&mut self) {
        for search in lock(&self.0.collecting).iter() {
            search.stopped.store(true, Ordering::SeqCst);
        }
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        let mut reading = lock(&self.live.reading);
        if let Some(at) = reading.iter().position(|one| *one == self.project) {
            reading.remove(at);
        }
        drop(reading);
        self.live.changed();
    }
}

impl Progress {
    pub(super) fn stage(&self, update: impl FnOnce(&mut Stages)) {
        update(&mut lock(&self.search.stages));
        self.live.changed();
    }

    pub(super) fn stopped(&self) -> bool {
        self.search.stopped.load(Ordering::SeqCst)
    }

    pub(super) fn event(&self) -> i64 {
        self.search.event
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        lock(&self.live.collecting).retain(|search| !Arc::ptr_eq(search, &self.search));
        self.live.changed();
    }
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/state", get(state))
        .with_state(app.clone())
}

async fn state(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    query(&app.clone(), move |db| {
        let run: Option<Run> = runs::current(&app, db)?;
        Ok(json!({
            "version": db.version()? + app.live.changes.load(Ordering::SeqCst),
            "now": app.now(),
            "app": env!("CARGO_PKG_VERSION"),
            "system": std::env::consts::OS,
            "port": app.port,
            "counts": db.counts()?,
            "runner": app.schedules.status(),
            "run": run,
            "last_run": db.last_run()?,
            "collecting": app.live.collecting(),
            "settings": db.settings()?,
            "welcome": db.welcome()?,
        }))
    })
    .await
}
