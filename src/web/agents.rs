use std::{
    collections::BTreeMap,
    env,
    ffi::OsStr,
    io::ErrorKind,
    os::unix::fs::PermissionsExt,
    path::{Path as FilePath, PathBuf},
    process::Stdio,
    time::Duration,
};

use axum::routing::post;
use needhound::packet::Agent;
use rustix::process::{Pid, Signal, kill_process_group};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    sync::Mutex as Turn,
    time::timeout,
};

use super::{
    error::{BUSY, STALE, invalid},
    *,
};
use crate::summary::secrets;

const LIMIT: Duration = Duration::from_secs(10);
/// How long to wait for more output after a program has ended, because its own helpers may keep the pipe open.
const REST: Duration = Duration::from_millis(300);
const OUTPUT: u64 = 64 * 1024;
const MESSAGE: usize = 500;
const FACTS: &str = "agents";
const HIDDEN: &str = "(NeedHound hides this line, because it can hold a key or an account.)";

struct Client {
    agent: Agent,
    title: &'static str,
    status: &'static [&'static str],
    get: &'static [&'static str],
    add: &'static [&'static str],
    remove: &'static [&'static str],
}

const CLIENTS: [Client; 2] = [
    Client {
        agent: Agent::Claude,
        title: "Claude Code",
        status: &["auth", "status"],
        get: &["mcp", "get", "needhound"],
        add: &["mcp", "add", "--scope", "user", "needhound"],
        remove: &["mcp", "remove", "--scope", "user", "needhound"],
    },
    Client {
        agent: Agent::Codex,
        title: "Codex",
        status: &["login", "status"],
        get: &["mcp", "get", "needhound", "--json"],
        add: &["mcp", "add", "needhound"],
        remove: &["mcp", "remove", "needhound"],
    },
];

/// What the settings of a client hold under the name needhound.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Entry {
    Free,
    Ours {
        program: String,
        off: bool,
    },
    /// Another server, or an entry that NeedHound cannot read. NeedHound never changes it.
    Taken,
}

/// What the last check found. No account name, address or key is ever part of it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
struct Facts {
    checked: Option<i64>,
    found: Option<bool>,
    version: Option<String>,
    signed_in: Option<bool>,
    method: Option<String>,
    entry: Option<Entry>,
}

type Known = BTreeMap<String, Facts>;

/// Why a program gave no usable answer: in its own words, or in the words of NeedHound.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Problem {
    said: bool,
    text: String,
}

struct Desk {
    app: Arc<App>,
    program: PathBuf,
    /// One command at a time, because each one may change the settings that the next one reads.
    turn: Arc<Turn<()>>,
    /// Why the last check could not finish. The words of a program are never saved.
    problems: Mutex<BTreeMap<&'static str, Problem>>,
}

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/agents", get(list))
        .route("/agents/check", post(check))
        .route("/agents/{agent}/add", post(add))
        .route("/agents/{agent}/remove", post(remove))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(Arc::new(Desk {
            app: app.clone(),
            program: own_program(),
            turn: Arc::default(),
            problems: Mutex::default(),
        }))
}

/// Read at the start, because Linux changes the answer when an update replaces the file.
fn own_program() -> PathBuf {
    let program = env::current_exe().unwrap_or_else(|_| "needhound".into());
    if program.components().any(|part| part.as_os_str() == "..") {
        return program.canonicalize().unwrap_or(program);
    }
    program.components().collect()
}

impl Client {
    fn key(&self) -> &'static str {
        self.agent.key()
    }

    fn command(&self, parts: &[&str]) -> String {
        format!("{} {}", self.key(), parts.join(" "))
    }
}

impl Desk {
    fn server(&self) -> String {
        format!("{} mcp", quoted(&self.program.to_string_lossy()))
    }

    fn add_command(&self, client: &Client) -> String {
        format!("{} -- {}", client.command(client.add), self.server())
    }

    fn matches(&self, program: &str) -> bool {
        let program = FilePath::new(program);
        if program == self.program {
            return true;
        }
        // A link to this program, or its bare name, starts this program too.
        let found = if program.is_absolute() {
            Some(program.to_owned())
        } else {
            find(&program.to_string_lossy())
        };
        let own = self.program.canonicalize().ok();
        own.is_some() && found.and_then(|path| path.canonicalize().ok()) == own
    }

    fn view(&self, db: &Library) -> ApiResult<Vec<Value>> {
        let known: Known = db.setting(FACTS)?.unwrap_or_default();
        let problems = lock(&self.problems);
        CLIENTS
            .iter()
            .map(|client| {
                let facts = known.get(client.key()).cloned().unwrap_or_default();
                let own = match &facts.entry {
                    Some(Entry::Ours { program, off }) => Some((self.matches(program), *off)),
                    _ => None,
                };
                Ok(json!({
                    "agent":client.key(), "found":facts.found, "version":facts.version,
                    "signed_in":facts.signed_in, "method":facts.method,
                    "added":facts.entry.as_ref().map(|_| own.is_some()),
                    "taken":facts.entry == Some(Entry::Taken),
                    "command_matches":own.map(|(matches, _)| matches),
                    "off":own.is_some_and(|(_, off)| off),
                    "seen":db.seen(client.agent)?, "checked":facts.checked,
                    "problem":problems.get(client.key()),
                    "commands":{
                        "add":self.add_command(client), "remove":client.command(client.remove),
                        "server":self.server(), "program":self.program.to_string_lossy()
                    }
                }))
            })
            .collect()
    }

    async fn save(
        self: &Arc<Self>,
        change: impl FnOnce(&mut Known) + Send + 'static,
    ) -> ApiResult<Json<Vec<Value>>> {
        let desk = self.clone();
        query(&self.app, move |db| {
            let mut known: Known = db.setting(FACTS)?.unwrap_or_default();
            change(&mut known);
            db.set_setting(FACTS, &known)?;
            desk.view(db)
        })
        .await
    }

    /// Keep what the settings of one client hold now. The rest of its facts stay as the last check found them.
    async fn keep(
        self: &Arc<Self>,
        client: &'static Client,
        entry: Option<Entry>,
    ) -> ApiResult<Json<Vec<Value>>> {
        lock(&self.problems).remove(client.key());
        self.save(move |known| {
            let facts = known.entry(client.key().into()).or_default();
            facts.found = Some(true);
            facts.entry = entry;
        })
        .await
    }

    /// Read the settings again after a command that may have changed them.
    async fn settle(
        self: &Arc<Self>,
        client: &'static Client,
        path: &FilePath,
    ) -> ApiResult<(Entry, Json<Vec<Value>>)> {
        let entry = client.entry(path).await.ok();
        let known = self.keep(client, entry.clone()).await;
        match (entry, known) {
            (Some(entry), Ok(known)) => Ok((entry, known)),
            (_, Err(error)) => Err(error.because(client.uncertain())),
            _ => Err(LOCAL.because(client.uncertain())),
        }
    }
}

impl Client {
    /// The command ran, but what it did is not known or not saved.
    fn uncertain(&self) -> String {
        format!(
            "NeedHound does not know whether {} changed its settings. Check this computer again.",
            self.title
        )
    }
}

async fn list(State(desk): State<Arc<Desk>>) -> ApiResult<Json<Vec<Value>>> {
    query(&desk.app.clone(), move |db| desk.view(db)).await
}

/// A change to another program's settings runs to its end, also when the page that asked for it is closed.
async fn finish<T: Send + 'static>(
    desk: Arc<Desk>,
    work: impl Future<Output = ApiResult<T>> + Send + 'static,
) -> ApiResult<T> {
    let turn = desk.turn.clone().try_lock_owned().map_err(|_| BUSY)?;
    task::spawn(async move {
        let _turn = turn;
        work.await
    })
    .await
    .map_err(|_| LOCAL)?
}

async fn check(
    State(desk): State<Arc<Desk>>,
    Input(_): Input<Empty>,
) -> ApiResult<Json<Vec<Value>>> {
    finish(desk.clone(), async move {
        let [claude, codex] = &CLIENTS;
        let (first, second) = tokio::join!(look(claude), look(codex));
        let checked = desk.app.now();
        let mut found = Vec::new();
        for (client, (mut facts, problem)) in CLIENTS.iter().zip([first, second]) {
            facts.checked = Some(checked);
            let mut problems = lock(&desk.problems);
            problems.remove(client.key());
            if let Some(problem) = problem {
                problems.insert(client.key(), problem);
            }
            found.push((client, facts));
        }
        desk.save(move |known| {
            for (client, facts) in found {
                known.insert(client.key().into(), facts);
            }
        })
        .await
    })
    .await
}

async fn look(client: &Client) -> (Facts, Option<Problem>) {
    let mut facts = Facts::default();
    let Some(path) = find(client.key()) else {
        facts.found = Some(false);
        return (facts, None);
    };
    facts.found = Some(true);
    match client.run(&path, &["--version"]).await {
        Ok(output) if output.success => facts.version = version(&output.text),
        Ok(output) => return (facts, Some(output.problem())),
        Err(problem) => return (facts, Some(problem)),
    }
    // The output of this command can name an account, so only the two facts are kept.
    if let Ok(output) = client.run(&path, client.status).await {
        (facts.signed_in, facts.method) = client.signed_in(&output);
    }
    match client.entry(&path).await {
        Ok(entry) => facts.entry = Some(entry),
        Err(problem) => return (facts, Some(problem)),
    }
    (facts, None)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shown {
    command: String,
}

fn client(name: &str) -> ApiResult<&'static Client> {
    CLIENTS
        .iter()
        .find(|client| client.key() == name)
        .ok_or(NOT_FOUND)
}

impl From<Problem> for Error {
    fn from(problem: Problem) -> Self {
        if problem.said {
            invalid("command", problem.text)
        } else {
            LOCAL.because(problem.text)
        }
    }
}

fn installed(client: &Client) -> ApiResult<PathBuf> {
    find(client.key()).ok_or_else(|| {
        STALE.because(format!(
            "NeedHound does not find {} on this computer any more. Check this computer again.",
            client.title
        ))
    })
}

fn not_ours(client: &Client) -> Error {
    STALE.because(format!(
        "Another server in {} already uses the name needhound. NeedHound changed nothing.",
        client.title
    ))
}

async fn add(
    State(desk): State<Arc<Desk>>,
    Path(name): Path<String>,
    Input(shown): Input<Shown>,
) -> ApiResult<Json<Vec<Value>>> {
    let client = client(&name)?;
    if shown.command != desk.add_command(client) {
        return Err(STALE);
    }
    finish(desk.clone(), async move {
        let path = installed(client)?;
        if !desk.program.is_file() {
            return Err(STALE.because(
                "NeedHound was moved while it was running. Quit it, then start it again.",
            ));
        }
        // Codex replaces an entry without a question, so the name must be free first.
        match client.entry(&path).await? {
            Entry::Free => (),
            Entry::Taken => {
                return desk
                    .keep(client, Some(Entry::Taken))
                    .await
                    .and(Err(not_ours(client)));
            }
            Entry::Ours { program, off } => {
                let matches = desk.matches(&program);
                let known = desk
                    .keep(client, Some(Entry::Ours { program, off }))
                    .await?;
                return if matches {
                    Ok(known)
                } else {
                    Err(STALE.because(format!(
                        "{} already has NeedHound with an old path. Repair it instead.",
                        client.title
                    )))
                };
            }
        }
        let mut parts = client.add.iter().map(OsStr::new).collect::<Vec<_>>();
        parts.extend([
            OsStr::new("--"),
            desk.program.as_os_str(),
            OsStr::new("mcp"),
        ]);
        let done = client.run(&path, &parts).await;
        let (entry, known) = desk.settle(client, &path).await?;
        let added = matches!(&entry, Entry::Ours { program, .. } if desk.matches(program));
        if added {
            Ok(known)
        } else {
            Err(done
                .map_or_else(|problem| problem, |output| output.problem())
                .into())
        }
    })
    .await
}

async fn remove(
    State(desk): State<Arc<Desk>>,
    Path(name): Path<String>,
    Input(shown): Input<Shown>,
) -> ApiResult<Json<Vec<Value>>> {
    let client = client(&name)?;
    if shown.command != client.command(client.remove) {
        return Err(STALE);
    }
    finish(desk.clone(), async move {
        let path = installed(client)?;
        match client.entry(&path).await? {
            Entry::Free => return desk.keep(client, Some(Entry::Free)).await,
            Entry::Taken => {
                return desk
                    .keep(client, Some(Entry::Taken))
                    .await
                    .and(Err(not_ours(client)));
            }
            Entry::Ours { .. } => (),
        }
        let done = client.run(&path, client.remove).await;
        let (entry, known) = desk.settle(client, &path).await?;
        let removed = entry == Entry::Free;
        if removed {
            Ok(known)
        } else {
            Err(done
                .map_or_else(|problem| problem, |output| output.problem())
                .into())
        }
    })
    .await
}

// Reading what the two programs print

fn version(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|word| word.starts_with(|first: char| first.is_ascii_digit()) && word.len() <= 40)
        .map(str::to_owned)
}

fn ours(program: &str) -> bool {
    FilePath::new(program).file_name() == Some(OsStr::new("needhound"))
        || env::current_exe().is_ok_and(|own| own == FilePath::new(program))
}

fn kind(ours: bool, program: &str, off: bool) -> Entry {
    if ours {
        Entry::Ours {
            program: program.into(),
            off,
        }
    } else {
        Entry::Taken
    }
}

impl Client {
    async fn run(&self, path: &FilePath, args: &[impl AsRef<OsStr>]) -> Result<Output, Problem> {
        run(path, args).await.map_err(|text| Problem {
            said: false,
            text: format!("{} {text}", self.title),
        })
    }

    async fn entry(&self, path: &FilePath) -> Result<Entry, Problem> {
        let output = self.run(path, self.get).await?;
        if !output.success {
            let none = output.errors.contains("No MCP server named");
            return if none {
                Ok(Entry::Free)
            } else {
                Err(output.problem())
            };
        }
        Ok(match self.agent {
            Agent::Claude => claude_entry(&output.text),
            _ => codex_entry(&output.text),
        })
    }

    fn signed_in(&self, output: &Output) -> (Option<bool>, Option<String>) {
        let (signed_in, method) = match self.agent {
            Agent::Claude => claude_account(&output.text),
            _ => codex_account(output),
        };
        (signed_in, method.map(str::to_owned))
    }
}

fn claude_entry(text: &str) -> Entry {
    let field = |name: &str| {
        let mut found = text
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix(name)?.strip_prefix(": "));
        found.next().filter(|_| found.next().is_none())
    };
    let program = field("Command").unwrap_or_default();
    let own = field("Scope").is_some_and(|scope| scope.starts_with("User config"))
        && field("Type") == Some("stdio")
        && field("Args") == Some("mcp")
        && ours(program);
    kind(own, program, false)
}

#[derive(Deserialize)]
struct CodexEntry {
    enabled: bool,
    transport: Transport,
}

#[derive(Deserialize)]
struct Transport {
    r#type: String,
    #[serde(default)]
    command: String,
    #[serde(default)]
    args: Vec<String>,
}

fn codex_entry(text: &str) -> Entry {
    let Ok(CodexEntry { enabled, transport }) = serde_json::from_str(text) else {
        return Entry::Taken;
    };
    let own = transport.r#type == "stdio" && transport.args == ["mcp"] && ours(&transport.command);
    kind(own, &transport.command, !enabled)
}

fn claude_account(text: &str) -> (Option<bool>, Option<&'static str>) {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Status {
        logged_in: bool,
        auth_method: Option<String>,
    }
    let Ok(status) = serde_json::from_str::<Status>(text) else {
        return (None, None);
    };
    let method = match status.auth_method.as_deref() {
        _ if !status.logged_in => None,
        Some("claude.ai" | "oauth_token") => Some("account"),
        Some("api_key" | "api_key_helper") => Some("api_key"),
        Some("third_party") => Some("provider"),
        _ => None,
    };
    (Some(status.logged_in), method)
}

fn codex_account(output: &Output) -> (Option<bool>, Option<&'static str>) {
    let says = |words: &str| output.errors.lines().any(|line| line.starts_with(words));
    if !output.success {
        return (says("Not logged in").then_some(false), None);
    }
    let method = if says("API key configured") {
        Some("api_key")
    } else if says("Logged in using Amazon Bedrock") {
        Some("provider")
    } else if says("Logged in") {
        Some("account")
    } else {
        None
    };
    (Some(true), method)
}

// Starting a program

/// The first program with this name in the folders where a terminal looks.
fn find(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|path| {
            path.metadata()
                .is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
        })
}

struct Output {
    success: bool,
    code: Option<i32>,
    text: String,
    errors: String,
}

impl Output {
    fn problem(&self) -> Problem {
        Problem {
            said: true,
            text: self.message(),
        }
    }

    fn message(&self) -> String {
        let text = [&self.errors, &self.text]
            .map(|text| plain(&public(text)))
            .into_iter()
            .find(|text| !text.is_empty());
        text.unwrap_or_else(|| match self.code {
            Some(code) => format!("It ended with code {code} and said nothing."),
            None => "It was stopped before it finished.".into(),
        })
    }
}

/// The text without what a program repeats from its settings: numbered lines of a file, and lines that look
/// like a key or name an account.
fn public(text: &str) -> String {
    let private = |line: &str| {
        let numbered = line.split_once('|').is_some_and(|(number, _)| {
            let number = number.trim();
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        });
        let account = |word: &str| {
            word.split_once('@')
                .is_some_and(|(name, host)| !name.is_empty() && host.contains('.'))
        };
        numbered || secrets::found(line) || line.split_whitespace().any(account)
    };
    text.lines()
        .map(|line| if private(line) { HIDDEN } else { line })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Text without colours and control characters, short enough for a message.
fn plain(text: &str) -> String {
    let mut clean = String::new();
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter == '\x1b' {
            letters
                .by_ref()
                .skip(1)
                .find(|end| ('@'..='~').contains(end));
        } else if letter == '\n' || !letter.is_control() {
            clean.push(letter);
        } else if letter == '\t' {
            clean.push(' ');
        }
    }
    clean
        .trim()
        .chars()
        .take(MESSAGE)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// The pipe closes at the limit, so a program that prints without end stops.
async fn collect(pipe: Option<impl AsyncRead + Unpin>, into: &mut Vec<u8>) {
    if let Some(pipe) = pipe {
        let _ = pipe.take(OUTPUT).read_to_end(into).await;
    }
}

/// Run one program without a shell, without input and outside every project folder. Claude Code starts the
/// servers it knows when it is asked about them in a folder that the person trusts.
async fn run(program: &FilePath, args: &[impl AsRef<OsStr>]) -> Result<Output, String> {
    let mut child = Command::new(program)
        .args(args)
        .current_dir("/")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            ErrorKind::NotFound => "could not start, because a part of it is missing.".into(),
            _ => format!("could not start: {error}."),
        })?;
    let group = child.id().and_then(|id| Pid::from_raw(id as i32));
    let (mut text, mut errors) = (Vec::new(), Vec::new());
    let (output, problems) = (child.stdout.take(), child.stderr.take());
    let work = async {
        let read =
            async { tokio::join!(collect(output, &mut text), collect(problems, &mut errors)) };
        tokio::pin!(read);
        tokio::select! {
            _ = &mut read => child.wait().await,
            ended = child.wait() => {
                let _ = timeout(REST, &mut read).await;
                ended
            }
        }
    };
    match timeout(LIMIT, work).await {
        Ok(Ok(status)) => Ok(Output {
            success: status.success(),
            code: status.code(),
            text: String::from_utf8_lossy(&text).into_owned(),
            errors: String::from_utf8_lossy(&errors).into_owned(),
        }),
        Ok(Err(error)) => Err(format!("could not finish: {error}.")),
        Err(_) => {
            for signal in [Signal::TERM, Signal::KILL] {
                if let Some(group) = group {
                    let _ = kill_process_group(group, signal);
                }
                if timeout(Duration::from_secs(1), child.wait()).await.is_ok() {
                    break;
                }
            }
            Err("did not answer within 10 seconds, so NeedHound stopped it.".into())
        }
    }
}

/// One word for a shell, for a command that the person copies.
fn quoted(text: &str) -> String {
    let safe = |letter: char| letter.is_ascii_alphanumeric() || "/._-+,:@%".contains(letter);
    if !text.is_empty() && text.chars().all(safe) {
        text.into()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests;
