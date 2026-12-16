use super::*;
use crate::agent::{AnalysisOffer, Approval, Recipient, Status};
use needhound::{IdeaTarget, discover::Selection};
use serde_json::{Value, json};

pub(super) enum Scope {
    Discover,
    Idea,
}

struct Sharing {
    store: Store,
    slot: Mutex<Slot>,
}

#[derive(Default)]
struct Slot {
    offer: Option<AnalysisOffer>,
    blocked: bool,
}

pub(super) fn router(store: Store, scope: Scope) -> Router {
    let share = get(status).put(release).delete(revoke);
    let (share, settings) = match scope {
        Scope::Discover => (share.post(prepare_discover), get(access)),
        Scope::Idea => (share.post(prepare_idea), get(access).put(block)),
    };
    Router::new()
        .route("/access", settings)
        .route("/share", share)
        .route("/return", put(allow_return))
        .layer(DefaultBodyLimit::max(32768))
        .with_state(Arc::new(Sharing {
            store,
            slot: Mutex::default(),
        }))
}

async fn status(State(app): State<Arc<Sharing>>) -> ApiResult<Json<Option<Status>>> {
    query(app.store.clone(), move |db| {
        let slot = app.slot.lock().map_err(|_| FAILURE)?;
        if slot.blocked {
            return Err(StatusCode::LOCKED);
        }
        Ok(slot.offer.as_ref().map(|offer| offer.checked_status(db)))
    })
    .await
}

async fn access(State(app): State<Arc<Sharing>>) -> ApiResult<Json<Value>> {
    query(app.store.clone(), move |db| {
        let slot = app.slot.lock().map_err(|_| FAILURE)?;
        let offer = slot.offer.as_ref();
        Ok(json!({
            "blocked": slot.blocked,
            "offer": offer.map(|o| o.checked_status(db)),
            "context": offer.map(AnalysisOffer::preview),
        }))
    })
    .await
}

async fn block(State(app): State<Arc<Sharing>>, Json(block): Json<bool>) -> ApiResult<StatusCode> {
    let mut slot = app.slot.lock().map_err(|_| FAILURE)?;
    if !block || slot.offer.is_some() {
        return Err(StatusCode::CONFLICT);
    }
    slot.blocked = true;
    Ok(StatusCode::NO_CONTENT)
}

impl Sharing {
    fn prepare(&self, start: impl FnOnce() -> Result<AnalysisOffer>) -> ApiResult<Value> {
        let mut slot = self.slot.lock().map_err(|_| FAILURE)?;
        if slot.blocked {
            return Err(StatusCode::LOCKED);
        }
        if slot.offer.is_some() {
            return Err(StatusCode::CONFLICT);
        }
        let offer = start().map_err(|_| FAILURE)?;
        let preview = json!({"offer":offer.status(),"context":offer.preview()});
        slot.offer = Some(offer);
        Ok(preview)
    }
}

async fn prepare_discover(
    State(app): State<Arc<Sharing>>,
    Json(selection): Json<Selection>,
) -> ApiResult<Json<Value>> {
    query(app.store.clone(), move |db| {
        let reviewed = db
            .review_reports(selection)
            .map_err(|_| StatusCode::CONFLICT)?;
        if let Some(reference) = db.previous_analysis(&reviewed).map_err(|_| FAILURE)? {
            return Ok(json!({"reference":reference}));
        }
        app.prepare(|| AnalysisOffer::new(app.store.clone(), reviewed))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdeaRequest {
    recipient: Recipient,
    target: IdeaTarget,
}

async fn prepare_idea(
    State(app): State<Arc<Sharing>>,
    Json(request): Json<IdeaRequest>,
) -> ApiResult<Json<Value>> {
    if !matches!(request.recipient, Recipient::Evidence | Recipient::Idea) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    query(app.store.clone(), move |db| {
        let review = db
            .review_idea(request.target)
            .map_err(|_| StatusCode::CONFLICT)?;
        app.prepare(|| AnalysisOffer::idea(app.store.clone(), request.recipient, review))
    })
    .await
}

async fn release(
    State(app): State<Arc<Sharing>>,
    Json(approval): Json<Approval<Value>>,
) -> ApiResult<Json<Status>> {
    grant(app, approval, false).await
}

async fn allow_return(
    State(app): State<Arc<Sharing>>,
    Json(approval): Json<Approval<Value>>,
) -> ApiResult<Json<Status>> {
    grant(app, approval, true).await
}

async fn grant(
    app: Arc<Sharing>,
    approval: Approval<Value>,
    returning: bool,
) -> ApiResult<Json<Status>> {
    query(app.store.clone(), move |db| {
        let slot = app.slot.lock().map_err(|_| FAILURE)?;
        let offer = slot.offer.as_ref().ok_or(StatusCode::GONE)?;
        offer
            .approve(db, approval, returning)
            .map_err(|_| StatusCode::CONFLICT)?;
        Ok(offer.status())
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revocation {
    channel: String,
}

async fn revoke(
    State(app): State<Arc<Sharing>>,
    Json(request): Json<Revocation>,
) -> ApiResult<StatusCode> {
    let mut slot = app.slot.lock().map_err(|_| FAILURE)?;
    if slot
        .offer
        .as_ref()
        .ok_or(StatusCode::GONE)?
        .status()
        .channel
        != request.channel
    {
        return Err(StatusCode::CONFLICT);
    }
    slot.offer.take();
    Ok(StatusCode::NO_CONTENT)
}
