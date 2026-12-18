use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    runtime::Builder,
    task::JoinHandle,
};
use unicode_general_category::{GeneralCategory, get_general_category};

mod analysis;
pub use analysis::AnalysisOffer;
#[cfg(any(test, target_os = "macos"))]
mod filesystem;
#[cfg(target_os = "linux")]
use linux as transport;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
use macos as transport;
#[cfg(target_os = "macos")]
mod macos;
mod mcp;
mod report;
pub use crate::summary::{Context, Link};
pub use report::ReturnApproval;
#[cfg(test)]
mod tests;
use transport::{local_peer, now};

const LIFETIME: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Recipient {
    Codex,
    Cli,
    Report,
    Discover,
    Result,
    Evidence,
    Idea,
}

impl Recipient {
    fn marker(self) -> u8 {
        match self {
            Self::Codex => b'M',
            Self::Cli => b'C',
            Self::Report => b'A',
            Self::Discover => b'D',
            Self::Result => b'J',
            Self::Evidence => b'E',
            Self::Idea => b'I',
        }
    }
}

fn check_peer(uid: u32, pid: i32) -> io::Result<i32> {
    if uid != rustix::process::geteuid().as_raw() || pid <= 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(pid)
}

impl Context {
    pub fn valid(&self) -> bool {
        !self.draft.trim().is_empty()
            && self.draft.len() <= 4096
            && !self.draft.chars().any(|c| {
                matches!(c, '/' | '\\' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
                    || (c != '\n'
                        && matches!(
                            get_general_category(c),
                            GeneralCategory::Control | GeneralCategory::Format
                        ))
            })
    }
}

#[derive(Serialize)]
pub struct Status {
    pub channel: String,
    recipient: Recipient,
    pid: Option<i32>,
    released: bool,
    ended: bool,
    seconds_left: Option<u64>,
    stale: bool,
    returning: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence_ids: Option<Vec<String>>,
    conflict: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approval<T = Context> {
    channel: String,
    recipient: Recipient,
    pid: i32,
    context: T,
}

trait Permit: Send + Sync {
    fn payload(&self) -> &[u8];
    fn evidence_ids(&self) -> Option<Vec<String>> {
        None
    }
    fn submit(&self, gate: &Mutex<Gate>, bytes: &[u8]) -> Result<()>;
}

struct Gate {
    pid: Option<i32>,
    peer: Weak<OwnedFd>,
    expires: Option<Duration>,
    permit: Option<Arc<dyn Permit>>,
    result: Option<serde_json::Value>,
    conflict: bool,
}

impl Gate {
    fn connected(&self) -> bool {
        self.peer
            .upgrade()
            .is_some_and(|fd| transport::connected(&fd))
    }

    fn active(&self) -> bool {
        self.expires.is_some_and(|end| now() < end) && self.connected()
    }
}

pub struct Offer<T = Context> {
    channel: String,
    recipient: Recipient,
    context: T,
    gate: Arc<Mutex<Gate>>,
    task: JoinHandle<()>,
}

impl<T> Drop for Offer<T> {
    fn drop(&mut self) {
        self.gate.lock().unwrap().expires = None;
        self.task.abort();
    }
}

impl<T: Serialize + PartialEq> Offer<T> {
    pub fn prepare(recipient: Recipient, context: T) -> Result<Self> {
        Self::start(recipient, context, None)
    }

    fn start(recipient: Recipient, context: T, source: Option<analysis::Source>) -> Result<Self> {
        let channel = getrandom::u64()?;
        let listener = transport::bind(channel)?;
        let gate = Arc::new(Mutex::new(Gate {
            pid: None,
            peer: Weak::new(),
            expires: None,
            permit: None,
            result: None,
            conflict: false,
        }));
        let state = gate.clone();
        let payload = serde_json::to_vec(&context)?;
        let task = tokio::spawn(async move {
            let _ = serve(listener, recipient, state, payload, source).await;
        });
        Ok(Self {
            channel: channel.to_string(),
            recipient,
            context,
            gate,
            task,
        })
    }

    pub fn status(&self) -> Status {
        let gate = self.gate.lock().unwrap();
        let left = gate.expires.map(|end| end.saturating_sub(now()));
        Status {
            channel: self.channel.clone(),
            recipient: self.recipient,
            pid: gate.pid,
            released: gate.expires.is_some(),
            ended: self.task.is_finished() || left == Some(Duration::ZERO),
            seconds_left: left.map(|d| d.as_secs() + u64::from(d.subsec_nanos() != 0)),
            stale: false,
            returning: gate.permit.is_some(),
            evidence_ids: gate.permit.as_ref().and_then(|p| p.evidence_ids()),
            conflict: gate.conflict,
            result: gate.result.clone(),
        }
    }

    pub fn preview(&self) -> &T {
        &self.context
    }

    fn matches(&self, gate: &Gate, approval: &Approval<T>) -> bool {
        !self.task.is_finished()
            && gate.pid == Some(approval.pid)
            && self.channel == approval.channel
            && self.recipient == approval.recipient
            && self.context == approval.context
            && gate.connected()
    }

    pub fn release(&self, approval: Approval<T>) -> bool {
        let mut gate = self.gate.lock().unwrap();
        if gate.expires.is_some() || !self.matches(&gate, &approval) {
            return false;
        }
        gate.expires = Some(now() + LIFETIME);
        true
    }
}

async fn serve(
    listener: transport::Listener,
    recipient: Recipient,
    gate: Arc<Mutex<Gate>>,
    payload: Vec<u8>,
    source: Option<analysis::Source>,
) -> io::Result<()> {
    let (mut socket, pid) = loop {
        let (mut socket, _) = listener.accept().await?;
        if let Ok(pid) = local_peer(&socket)
            && matches!(tokio::time::timeout(Duration::from_secs(2), socket.read_u8()).await, Ok(Ok(marker)) if marker == recipient.marker())
        {
            break (socket, pid);
        }
    };
    drop(listener);
    let peer = Arc::new(socket.as_fd().try_clone_to_owned()?);
    {
        let mut gate = gate.lock().unwrap();
        gate.pid = Some(pid);
        gate.peer = Arc::downgrade(&peer);
    }
    loop {
        let op = socket.read_u8().await?;
        if op == b'R'
            && let Some(source) = source.clone()
            && !tokio::task::spawn_blocking(move || source.active())
                .await
                .unwrap_or(false)
        {
            break;
        }
        let (expires, permit) = {
            let gate = gate.lock().unwrap();
            if gate.expires.is_some() && !gate.active() {
                break;
            }
            (gate.expires, gate.permit.clone())
        };
        match op {
            b'R' if expires.is_some() => {
                let bytes = permit.as_ref().map_or(payload.as_slice(), |p| p.payload());
                socket.write_u32(bytes.len() as u32).await?;
                socket.write_all(bytes).await?;
                if matches!(
                    recipient,
                    Recipient::Cli | Recipient::Result | Recipient::Idea
                ) {
                    break;
                }
            }
            b'R' => socket.write_u32(0).await?,
            b'W' if matches!(
                recipient,
                Recipient::Report | Recipient::Discover | Recipient::Evidence
            ) =>
            {
                let bytes = frame(&mut socket).await?;
                let accepted = if let Some(permit) = permit {
                    let gate = gate.clone();
                    tokio::task::spawn_blocking(move || permit.submit(&gate, &bytes))
                        .await
                        .is_ok_and(|r| r.is_ok())
                } else {
                    false
                };
                socket.write_u8(u8::from(accepted)).await?;
            }
            _ => break,
        }
    }
    Ok(())
}

const MAX_FRAME: usize = 16384;

async fn frame(socket: &mut UnixStream) -> io::Result<Vec<u8>> {
    let length = socket.read_u32().await?;
    if length as usize > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; length as usize];
    socket.read_exact(&mut bytes).await?;
    Ok(bytes)
}

async fn read(socket: &mut UnixStream) -> Result<Option<String>> {
    socket.write_u8(b'R').await?;
    let bytes = frame(socket).await?;
    Ok((!bytes.is_empty())
        .then(|| String::from_utf8(bytes))
        .transpose()?)
}

async fn submit(socket: &mut UnixStream, bytes: &[u8]) -> Result<Option<String>> {
    ensure!(bytes.len() <= MAX_FRAME, "Invalid result");
    socket.write_u8(b'W').await?;
    socket.write_u32(bytes.len() as u32).await?;
    socket.write_all(bytes).await?;
    Ok((socket.read_u8().await? == 1).then(|| r#"{"accepted":true}"#.to_owned()))
}

pub fn run(channel: u64, recipient: Recipient) -> Result<()> {
    Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut socket = transport::connect(channel).await?;
            socket.write_u8(recipient.marker()).await?;
            match recipient {
                Recipient::Codex
                | Recipient::Report
                | Recipient::Discover
                | Recipient::Evidence => mcp::run(socket, recipient).await,
                Recipient::Cli | Recipient::Result | Recipient::Idea => {
                    eprintln!(
                        "Check PID {} in NeedHound before release.",
                        std::process::id()
                    );
                    loop {
                        if let Some(context) = read(&mut socket).await? {
                            println!("{context}");
                            return Ok(());
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
            }
        })
}
