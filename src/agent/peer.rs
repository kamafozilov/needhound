use std::{
    io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
};

fn check(uid: u32, pid: i32) -> io::Result<i32> {
    if uid != rustix::process::geteuid().as_raw() || pid <= 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(pid)
}

/// The process at the other end, if it runs as this user.
#[cfg(target_os = "linux")]
pub fn peer(socket: &UnixStream) -> io::Result<i32> {
    let mut peer = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut length = size_of::<libc::ucred>() as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut peer).cast(),
            &mut length,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    if length as usize != size_of::<libc::ucred>() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    check(peer.uid, peer.pid)
}

#[cfg(target_os = "macos")]
pub fn peer(socket: &UnixStream) -> io::Result<i32> {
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
    check(uid, pid)
}

/// Whether the other end is still open. Bytes that wait in the socket do not hide a closed one.
#[cfg(target_os = "linux")]
pub fn connected(peer: &OwnedFd) -> bool {
    use rustix::event::{PollFd, PollFlags, poll};
    let mut fds = [PollFd::new(peer, PollFlags::RDHUP)];
    matches!(poll(&mut fds, Some(&Default::default())), Ok(0))
}

#[cfg(target_os = "macos")]
pub fn connected(peer: &OwnedFd) -> bool {
    use rustix::event::kqueue::{Event, EventFilter, EventFlags, kevent, kqueue};
    let Ok(queue) = kqueue() else { return false };
    let read = Event::new(
        EventFilter::Read(peer.as_raw_fd()),
        EventFlags::ADD,
        std::ptr::null_mut(),
    );
    let mut events = [read];
    let wait = Some(std::time::Duration::ZERO);
    match unsafe { kevent(queue, &[read], &mut events, wait) } {
        Ok(0) => true,
        Ok(1) => !events[0]
            .flags()
            .intersects(EventFlags::EOF | EventFlags::ERROR),
        _ => false,
    }
}

#[test]
fn other_users_and_missing_process_ids_are_refused() {
    let uid = rustix::process::geteuid().as_raw();
    assert!(check(uid ^ 1, 1).is_err());
    assert!(check(uid, 0).is_err());
    assert!(check(uid, -1).is_err());
    assert_eq!(check(uid, 7).unwrap(), 7);
}

#[test]
fn queued_bytes_cannot_hide_a_disconnect() {
    use std::{io::Write, net::Shutdown};
    let (mut client, server) = UnixStream::pair().unwrap();
    let peer = OwnedFd::from(server);
    assert!(connected(&peer));
    client.write_all(b"R").unwrap();
    assert!(connected(&peer));
    client.shutdown(Shutdown::Write).unwrap();
    assert!(!connected(&peer));
    drop(client);
    assert!(!connected(&peer));
}
