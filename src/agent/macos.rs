use super::*;
use rustix::{
    event::kqueue::{Event, EventFilter, EventFlags, kevent, kqueue},
    time::{ClockId, clock_gettime},
};
use std::os::fd::AsRawFd;

pub(super) use filesystem::{Listener, bind, connect};

pub(super) fn now() -> Duration {
    clock_gettime(ClockId::Monotonic).try_into().unwrap()
}

pub(super) fn local_peer(socket: &UnixStream) -> io::Result<i32> {
    let fd = socket.as_raw_fd();
    let (mut uid, mut gid, mut pid) = (0, 0, 0i32);
    let mut length = size_of::<libc::pid_t>() as libc::socklen_t;
    if unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } != 0
        || unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&raw mut pid).cast(),
                &mut length,
            )
        } != 0
    {
        return Err(io::Error::last_os_error());
    }
    if length as usize != size_of::<libc::pid_t>() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    check_peer(uid, pid)
}

pub(super) fn connected(peer: &OwnedFd) -> bool {
    let Ok(queue) = kqueue() else { return false };
    let read = Event::new(
        EventFilter::Read(peer.as_raw_fd()),
        EventFlags::ADD,
        std::ptr::null_mut(),
    );
    let mut events = [read];
    match unsafe { kevent(queue, &[read], &mut events, Some(Duration::ZERO)) } {
        Ok(0) => true,
        Ok(1) => !events[0]
            .flags()
            .intersects(EventFlags::EOF | EventFlags::ERROR),
        _ => false,
    }
}
