use std::sync::atomic::{AtomicU64, Ordering};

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
    collecting: Mutex<Vec<(String, Stages)>>,
    reading: Mutex<Vec<Option<String>>>,
    pub(super) quit: Notify,
}

pub(super) struct Collecting {
    live: Arc<Live>,
    topic: String,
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

    pub(super) fn collects(&self, topic: Option<&str>) -> bool {
        lock(&self.collecting)
            .iter()
            .any(|(name, _)| topic.is_none_or(|topic| topic == name))
    }

    pub(super) fn changed(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn collect(self: &Arc<Self>, topic: &str, stages: Stages) -> Collecting {
        lock(&self.collecting).push((topic.into(), stages));
        self.changed();
        Collecting {
            live: self.clone(),
            topic: topic.into(),
        }
    }

    pub(super) fn stages(&self, topic: &str) -> Option<Stages> {
        lock(&self.collecting)
            .iter()
            .find(|(name, _)| name == topic)
            .map(|(_, stages)| *stages)
    }

    pub(crate) async fn quit(&self) {
        self.quit.notified().await;
    }
}

impl Collecting {
    pub(super) fn stage(&self, update: impl FnOnce(&mut Stages)) {
        if let Some((_, stages)) = lock(&self.live.collecting)
            .iter_mut()
            .find(|(name, _)| *name == self.topic)
        {
            update(stages);
        }
        self.live.changed();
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

impl Drop for Collecting {
    fn drop(&mut self) {
        lock(&self.live.collecting).retain(|(name, _)| *name != self.topic);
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
        let collecting: Vec<String> = lock(&app.live.collecting)
            .iter()
            .map(|(topic, _)| topic.clone())
            .collect();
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
            "collecting": collecting,
            "settings": db.settings()?,
            "welcome": db.welcome()?,
        }))
    })
    .await
}
