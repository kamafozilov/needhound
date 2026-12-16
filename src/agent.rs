use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Result, ensure};
use rustix::time::{ClockId, clock_gettime};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    runtime::Builder,
    task::JoinHandle,
};
use unicode_general_category::{GeneralCategory, get_general_category};

mod mcp;
#[cfg(test)]
mod tests;

const LIFETIME: Duration = Duration::from_secs(300);

fn now() -> Duration {
    clock_gettime(ClockId::Boottime).try_into().unwrap()
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Recipient {
    Codex,
    Cli,
}

impl Recipient {
    fn marker(self) -> u8 {
        match self {
            Self::Codex => b'M',
            Self::Cli => b'C',
        }
    }
}

fn address(channel: u64) -> String {
    format!("\0needhound-{channel}")
}

fn local_peer(socket: &UnixStream) -> io::Result<i32> {
    let peer = socket.peer_cred()?;
    peer.pid()
        .filter(|&pid| pid > 0 && peer.uid() == rustix::process::geteuid().as_raw())
        .ok_or(io::ErrorKind::PermissionDenied.into())
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub project_id: String,
    pub draft: String,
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    channel: String,
    recipient: Recipient,
    pid: i32,
    context: Context,
}

struct Gate {
    pid: Option<i32>,
    expires: Option<Duration>,
}

pub struct Offer {
    channel: String,
    recipient: Recipient,
    context: Context,
    gate: Arc<Mutex<Gate>>,
    task: JoinHandle<()>,
}

impl Drop for Offer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Offer {
    pub fn prepare(recipient: Recipient, context: Context) -> Result<Self> {
        let channel = getrandom::u64()?;
        let listener = UnixListener::bind(address(channel))?;
        let gate = Arc::new(Mutex::new(Gate {
            pid: None,
            expires: None,
        }));
        let state = gate.clone();
        let payload = serde_json::to_vec(&context)?;
        let task = tokio::spawn(async move {
            let _ = serve(listener, recipient, state, payload).await;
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
        Status {
            channel: self.channel.clone(),
            recipient: self.recipient,
            pid: gate.pid,
            released: gate.expires.is_some(),
            ended: self.task.is_finished() || gate.expires.is_some_and(|end| now() >= end),
        }
    }

    pub fn release(&self, approval: Approval) -> bool {
        let mut gate = self.gate.lock().unwrap();
        if self.task.is_finished()
            || gate.expires.is_some()
            || gate.pid != Some(approval.pid)
            || self.channel != approval.channel
            || self.recipient != approval.recipient
            || self.context != approval.context
        {
            return false;
        }
        gate.expires = Some(now() + LIFETIME);
        true
    }
}

async fn serve(
    listener: UnixListener,
    recipient: Recipient,
    gate: Arc<Mutex<Gate>>,
    payload: Vec<u8>,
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
    gate.lock().unwrap().pid = Some(pid);
    while socket.read_u8().await? == b'R' {
        let expires = gate.lock().unwrap().expires;
        if let Some(end) = expires {
            if now() >= end {
                break;
            }
            socket.write_u32(payload.len() as u32).await?;
            socket.write_all(&payload).await?;
            if recipient == Recipient::Cli {
                break;
            }
        } else {
            socket.write_u32(0).await?;
        }
    }
    Ok(())
}

async fn read(socket: &mut UnixStream) -> Result<Option<String>> {
    socket.write_u8(b'R').await?;
    let length = socket.read_u32().await?;
    if length == 0 {
        return Ok(None);
    }
    ensure!(length <= 16384, "Invalid reply");
    let mut bytes = vec![0; length as usize];
    socket.read_exact(&mut bytes).await?;
    Ok(Some(String::from_utf8(bytes)?))
}

pub fn run(channel: u64, recipient: Recipient) -> Result<()> {
    Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut socket = UnixStream::connect(address(channel)).await?;
            local_peer(&socket)?;
            socket.write_u8(recipient.marker()).await?;
            match recipient {
                Recipient::Codex => mcp::run(socket).await,
                Recipient::Cli => {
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
