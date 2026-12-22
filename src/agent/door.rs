use std::{
    env, fs,
    io::{self, ErrorKind, Write},
    net::Shutdown,
    os::{
        fd::OwnedFd,
        unix::{
            fs::{FileTypeExt, MetadataExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use anyhow::{Context, Result, ensure};

use super::{Answer, Ask, Caller, GREETING, peer::peer, read_frame, write_frame};

pub(super) const SOCKET: &str = "agent.sock";
const HELLO: Duration = Duration::from_secs(2);
const SLOW: Duration = Duration::from_secs(5);

type Identity = (u64, u64);

fn mine(path: &Path, socket: bool) -> io::Result<Identity> {
    let meta = fs::symlink_metadata(path)?;
    let kind = if socket {
        meta.file_type().is_socket() && meta.nlink() == 1
    } else {
        meta.is_dir()
    };
    if !kind || meta.uid() != rustix::process::geteuid().as_raw() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok((meta.dev(), meta.ino()))
}

fn private(path: &Path, socket: bool) -> io::Result<Identity> {
    let identity = mine(path, socket)?;
    let others = fs::symlink_metadata(path)?.mode() & 0o077;
    if others != 0 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(identity)
}

/// A socket address holds about 100 bytes, so a long folder path works only as a relative one.
fn address(directory: &Path) -> PathBuf {
    if env::current_dir().is_ok_and(|current| current == directory) {
        SOCKET.into()
    } else {
        directory.join(SOCKET)
    }
}

/// Connect to the NeedHound of this user. Both files must be private, and the server must run as this user.
pub(super) fn connect(directory: &Path) -> io::Result<UnixStream> {
    let path = address(directory);
    let place = || io::Result::Ok((private(directory, false)?, private(&path, true)?));
    let before = place()?;
    let socket = UnixStream::connect(&path)?;
    peer(&socket)?;
    if place()? != before {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(socket)
}

pub struct Bound {
    listener: UnixListener,
    door: Door,
}

/// Closes the socket and removes its file when NeedHound stops.
pub struct Door {
    path: PathBuf,
    identity: Identity,
    closed: Arc<AtomicBool>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        if mine(&self.path, true).ok() == Some(self.identity) {
            let _ = UnixStream::connect(&self.path);
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Only one NeedHound runs in a folder, so a socket that is already there was left behind.
pub fn bind(directory: &Path) -> Result<Bound> {
    private(directory, false).context("The NeedHound folder must be private")?;
    let path = address(directory);
    match mine(&path, true) {
        Ok(_) => fs::remove_file(&path)?,
        Err(error) if error.kind() == ErrorKind::NotFound => (),
        Err(error) => {
            return Err(error).with_context(|| {
                format!("{SOCKET} in the NeedHound folder is not its own socket. Remove it first")
            });
        }
    }
    let listener = UnixListener::bind(&path).context("Cannot open the agent socket")?;
    let door = Door {
        identity: mine(&path, true)?,
        path,
        closed: Arc::default(),
    };
    fs::set_permissions(&door.path, fs::Permissions::from_mode(0o600))?;
    ensure!(
        private(&door.path, true)? == door.identity,
        "The agent socket changed"
    );
    Ok(Bound { listener, door })
}

/// What NeedHound does with one connected program. `None` closes the connection.
pub trait Desk: Send + Sync + 'static {
    fn enter(&self, caller: Caller, pid: i32, socket: OwnedFd) -> Option<u64>;
    fn answer(&self, visitor: u64, ask: Ask) -> Option<Answer>;
    fn leave(&self, visitor: u64);
}

impl Bound {
    pub fn serve<D: Desk>(self, desk: Weak<D>) -> Result<Door> {
        let Self { listener, door } = self;
        let closed = door.closed.clone();
        thread::Builder::new()
            .name("agent door".into())
            .spawn(move || {
                for socket in listener.incoming() {
                    if closed.load(Ordering::SeqCst) {
                        break;
                    }
                    let desk = desk.clone();
                    let started = socket.and_then(|socket| {
                        thread::Builder::new()
                            .name("agent".into())
                            .spawn(move || drop(visit(&socket, &desk)))
                    });
                    if started.is_err() {
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            })?;
        Ok(door)
    }
}

fn visit<D: Desk>(mut socket: &UnixStream, desk: &Weak<D>) -> io::Result<()> {
    let pid = peer(socket)?;
    socket.set_read_timeout(Some(HELLO))?;
    socket.set_write_timeout(Some(SLOW))?;
    socket.write_all(GREETING)?;
    let caller: Caller = serde_json::from_slice(&read_frame(socket)?)?;
    socket.set_read_timeout(None)?;
    let gone = || io::Error::from(ErrorKind::BrokenPipe);
    let desk_now = || desk.upgrade().ok_or_else(gone);
    let watched = OwnedFd::from(socket.try_clone()?);
    let Some(visitor) = desk_now()?.enter(caller.shown(), pid, watched) else {
        let full = "Too many programs are connected to NeedHound. Close some agent sessions first.";
        return write_frame(socket, [b"-", full.as_bytes()]);
    };
    let result = converse(socket, |ask| desk_now().ok()?.answer(visitor, ask));
    let _ = socket.shutdown(Shutdown::Both);
    if let Ok(desk) = desk_now() {
        desk.leave(visitor);
    }
    result
}

fn converse(socket: &UnixStream, mut answer: impl FnMut(Ask) -> Option<Answer>) -> io::Result<()> {
    write_frame(socket, [b"+", b""])?;
    loop {
        let ask = serde_json::from_slice(&read_frame(socket)?)?;
        let Some(Answer { ok, text }) = answer(ask) else {
            return Ok(());
        };
        write_frame(socket, [if ok { b"+" } else { b"-" }, text.as_bytes()])?;
    }
}

#[cfg(test)]
mod tests;
