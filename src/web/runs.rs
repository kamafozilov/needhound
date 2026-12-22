use axum::routing::post;
use needhound::{
    Earlier, IdeaTarget, ProjectInput, Refusal, Review, Source, check_field,
    discover::Selection,
    packet::{Agent, ItemState, Run, RunState, Start, Target, TargetKind},
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    approvals::{Approvals, random},
    error::{INVALID, RUN_OPEN, SHARING_BLOCKED, STALE, TOO_LARGE, invalid},
    *,
};

mod desk;
mod text;

use desk::Open;
pub(super) use desk::{Runs, current, start, stop_where};

/// How long a review waits for the agent, and how long the agent then has.
const WAITING: i64 = 600;
const WORKING: i64 = 900;
const PROMPT: &str = "Use the needhound tools. Call read_context, follow its task, then call submit_result once. Do not use other tools.";

/// A review as the person saw it. Nothing can read it before they approve it.
pub(super) struct Offer {
    review: Arc<Review>,
    text: Arc<str>,
    target: Target,
    items: Vec<String>,
    read: Option<String>,
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route(
            "/runs",
            put(prepare)
                .layer(DefaultBodyLimit::max(8192))
                .post(share)
                .delete(cancel),
        )
        .route("/runs/{id}", get(open).put(change))
        .route("/runs/{id}/stop", post(stop))
        .with_state(app.clone())
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Wanted {
    Project { read: String, items: Vec<String> },
    Discover(Selection),
    Idea(IdeaTarget),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prepare {
    target: Wanted,
    question: Option<String>,
}

#[derive(Serialize)]
struct Prepared {
    nonce: String,
    text: String,
    bytes: usize,
    items: Vec<String>,
    previous: Option<Earlier>,
}

fn asked(question: Option<String>) -> ApiResult<Option<String>> {
    let Some(question) = question
        .map(|text| text.trim().replace("\r\n", "\n"))
        .filter(|text| !text.is_empty())
    else {
        return Ok(None);
    };
    if question.len() > text::QUESTION {
        return Err(TOO_LARGE
            .because("Shorten the question to 1,000 bytes.")
            .on("question"));
    }
    let line = question.replace(['\n', '\t'], " ");
    check_field("question", &line, text::QUESTION)
        .map_err(|_| invalid("question", "Use plain text without hidden characters."))?;
    Ok(Some(question))
}

fn chosen(input: &ProjectInput, ids: &[String]) -> ApiResult<ProjectInput> {
    let items: Vec<_> = input
        .items
        .iter()
        .filter(|item| ids.contains(&item.id))
        .cloned()
        .collect();
    if items.is_empty() || items.len() != ids.len() {
        return Err(invalid(
            "items",
            "Choose items from this read, each one once.",
        ));
    }
    if items
        .iter()
        .any(|item| !matches!(item.state, ItemState::New | ItemState::Shared))
    {
        return Err(invalid("items", "One of these items cannot be shared."));
    }
    Ok(ProjectInput {
        id: input.id.clone(),
        started: input.started,
        github: input.github.clone(),
        items,
    })
}

async fn prepare(
    State(app): State<Arc<App>>,
    Input(Prepare { target, question }): Input<Prepare>,
) -> ApiResult<Json<Prepared>> {
    query(&app.clone(), move |db| {
        if db.settings()?.sharing_blocked {
            return Err(SHARING_BLOCKED);
        }
        let question = asked(question)?;
        let mut handle = None;
        let (kind, id, items, source) = match target {
            Wanted::Project { read, items } => {
                let input = chosen(&*app.reads.get(&read)?, &items)?;
                handle = Some(read);
                let items = input.items.iter().map(|item| item.id.clone()).collect();
                (
                    TargetKind::Project,
                    input.id.clone(),
                    items,
                    Source::Project(input),
                )
            }
            Wanted::Discover(selection) => {
                let reviewed = db.review_reports(selection)?.asking(question.clone());
                let topic = reviewed.topic().to_owned();
                (
                    TargetKind::Topic,
                    topic,
                    reviewed.ids(),
                    Source::Discover(reviewed),
                )
            }
            Wanted::Idea(target) => {
                let id = target.idea_id.clone();
                let idea = db.review_idea(target)?;
                (TargetKind::Idea, id.clone(), vec![id], Source::Idea(idea))
            }
        };
        if !db.holds(&source)? {
            return Err(match kind {
                TargetKind::Project => Refusal::Disconnected.into(),
                _ => STALE,
            });
        }
        let review = Review { source, question };
        let text = text::write(&review)?;
        let previous = db.earlier(&review)?;
        let key = format!("{kind:?} {id}");
        let offer = Offer {
            target: Target {
                name: db.target_name(kind, &id)?,
                kind,
                id,
            },
            review: Arc::new(review),
            text: text.as_str().into(),
            items: items.clone(),
            read: handle,
        };
        Ok(Prepared {
            nonce: app.runs.offers.issue(key, offer)?,
            bytes: text.len(),
            text,
            items,
            previous,
        })
    })
    .await
}

fn starting(agent: Agent) -> Start {
    let command = match agent {
        Agent::Claude => format!("claude '{PROMPT}'"),
        Agent::Codex => format!("codex '{PROMPT}'"),
        Agent::Other => PROMPT.into(),
    };
    let encoded = percent_encoding::utf8_percent_encode(PROMPT, percent_encoding::NON_ALPHANUMERIC);
    Start {
        link: (agent == Agent::Claude).then(|| format!("claude-cli://open?q={encoded}")),
        command,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Share {
    nonce: String,
    agent: Agent,
    allow_result: bool,
}

async fn share(
    State(app): State<Arc<App>>,
    Input(choice): Input<Share>,
) -> ApiResult<(StatusCode, Json<Run>)> {
    let run = query(&app.clone(), move |db| {
        if db.settings()?.sharing_blocked {
            return Err(SHARING_BLOCKED);
        }
        let mut gate = app.runs.settled(&app, db);
        if let Some(open) = &gate.open {
            if open.run.ended.is_some() {
                db.update_run(&open.run)?;
            }
            return Err(RUN_OPEN);
        }
        let offer = app.runs.offers.take(&choice.nonce)?;
        let known = offer.read.is_none_or(|read| app.reads.get(&read).is_ok());
        if !known || !db.holds(&offer.review.source)? {
            return Err(STALE);
        }
        let now = app.now();
        let run = Run {
            id: random()?,
            target: offer.target,
            agent: choice.agent,
            allow_result: choice.allow_result,
            state: RunState::Waiting,
            started: now,
            expires: now + WAITING,
            read_at: None,
            ended: None,
            client: None,
            asking: None,
            bytes: offer.text.len() as i64,
            items: offer.items,
            question: offer.review.question.clone(),
            refused: None,
            late: false,
            result: None,
            start: Some(starting(choice.agent)),
        };
        let open = Open::new(run, offer.review, offer.text)?;
        db.save_run(&open.run)?;
        let run = app.runs.begin(&app, &mut gate, open);
        desk::watch(&app, &run)?;
        Ok(run)
    })
    .await?;
    Ok((StatusCode::CREATED, run))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    nonce: String,
}

async fn cancel(
    State(app): State<Arc<App>>,
    Input(Cancel { nonce }): Input<Cancel>,
) -> ApiResult<StatusCode> {
    app.runs.offers.take(&nonce)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn open(State(app): State<Arc<App>>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    query(&app.clone(), move |db| {
        let mut run = json!(app.runs.find(&app, db, &id)?);
        if let Some(text) = app.runs.text(&app, &id) {
            run["text"] = (*text).into();
        }
        Ok(run)
    })
    .await
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Allow,
    Refuse,
}

/// The name says which program the person saw. Another one may ask while they decide.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    allow_result: Option<bool>,
    client: Option<Verdict>,
    name: Option<String>,
}

async fn change(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Input(change): Input<Change>,
) -> ApiResult<Json<Run>> {
    query(&app.clone(), move |db| match change {
        Change {
            allow_result: Some(true),
            client: None,
            name: None,
        } => app.runs.allow_result(&app, db, &id),
        Change {
            allow_result: None,
            client: Some(verdict),
            name: Some(name),
        } => app
            .runs
            .judge(&app, db, &id, &name, verdict == Verdict::Allow),
        _ => Err(INVALID),
    })
    .await
}

async fn stop(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Input(_): Input<Empty>,
) -> ApiResult<Json<Run>> {
    query(&app.clone(), move |db| {
        stop_where(&app, db, |run| run.id == id).ok_or(STALE.because("This run already ended."))
    })
    .await
}

#[test]
fn a_possible_secret_and_an_unusable_item_cannot_be_chosen() {
    let item = |id: &str, state| needhound::packet::Item {
        id: id.into(),
        file: "README.md".into(),
        heading: None,
        text: id.into(),
        state,
    };
    let input = ProjectInput {
        id: "tide".into(),
        started: std::time::SystemTime::now(),
        github: None,
        items: vec![
            item("new", ItemState::New),
            item("shared", ItemState::Shared),
            item("secret", ItemState::Secret),
            item("hidden", ItemState::Unavailable),
        ],
    };
    let choose = |ids: &[&str]| {
        let ids: Vec<_> = ids.iter().map(|id| (*id).to_owned()).collect();
        chosen(&input, &ids).map(|input| input.items.len())
    };
    assert_eq!(choose(&["shared", "new"]).unwrap(), 2);
    for wrong in [
        &["secret"][..],
        &["new", "secret"],
        &["hidden"],
        &["other"],
        &[],
    ] {
        assert_eq!(choose(wrong).unwrap_err().code, "invalid");
    }
}
