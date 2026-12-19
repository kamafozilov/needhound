use super::*;
use rustix::{
    event::{PollFd, PollFlags, poll},
    time::{ClockId, clock_gettime},
};
pub(super) use tokio::net::UnixListener as Listener;

pub(super) fn now() -> Duration {
    clock_gettime(ClockId::Boottime).try_into().unwrap()
}

fn address(channel: u64) -> String {
    format!("\0needhound-{channel}")
}

pub(super) fn bind(channel: u64) -> io::Result<Listener> {
    Listener::bind(address(channel))
}

pub(super) async fn connect(channel: u64) -> io::Result<UnixStream> {
    let socket = UnixStream::connect(address(channel)).await?;
    local_peer(&socket)?;
    Ok(socket)
}

pub(super) fn local_peer(socket: &UnixStream) -> io::Result<i32> {
    let peer = socket.peer_cred()?;
    check_peer(peer.uid(), peer.pid().unwrap_or_default())
}

pub(super) fn connected(peer: &OwnedFd) -> bool {
    let mut fds = [PollFd::new(peer, PollFlags::RDHUP)];
    matches!(poll(&mut fds, Some(&Default::default())), Ok(0))
}
