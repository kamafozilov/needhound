//! The web side answers only programs of this user. Every account on the computer can connect to a loopback
//! address, and the page holds the session value, so without this check any of them could read this user's files.

use std::{
    io,
    net::{SocketAddr, SocketAddrV4},
};

use axum::serve::Listener;
use tokio::net::{TcpListener, TcpStream};

const TRIES: usize = 3;

pub struct Loopback(pub TcpListener);

impl Listener for Loopback {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        loop {
            let (stream, client) = Listener::accept(&mut self.0).await;
            if ours(&stream) {
                return (stream, client);
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }
}

/// Root can read every file anyway, and it is root that passes on a browser on Windows to WSL.
fn allowed(owner: u32) -> bool {
    owner == rustix::process::geteuid().as_raw() || owner == 0
}

fn ours(stream: &TcpStream) -> bool {
    let (Ok(SocketAddr::V4(client)), Ok(SocketAddr::V4(server))) =
        (stream.peer_addr(), stream.local_addr())
    else {
        return false;
    };
    // The system's list can miss a connection while others open and close.
    (0..TRIES)
        .find_map(|_| owner(client, server).ok().flatten())
        .is_some_and(allowed)
}

/// The account that opened the connection from `client` to `server`.
#[cfg(target_os = "linux")]
fn owner(client: SocketAddrV4, server: SocketAddrV4) -> io::Result<Option<u32>> {
    let name = |address: SocketAddrV4| {
        let ip = u32::from_ne_bytes(address.ip().octets());
        format!("{ip:08X}:{:04X}", address.port())
    };
    let ends = [name(client), name(server)];
    let table = std::fs::read_to_string("/proc/net/tcp")?;
    Ok(table.lines().find_map(|line| {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        // A closed connection has no inode, and Linux then names root as its owner.
        let open = fields.get(1..3)? == ends && *fields.get(9)? != "0";
        open.then(|| fields[7].parse().ok()).flatten()
    }))
}

/// The list holds one `xtcpcb64` for each connection, from netinet/tcp_var.h, between two shorter `xinpgen`.
#[cfg(target_os = "macos")]
fn owner(client: SocketAddrV4, server: SocketAddrV4) -> io::Result<Option<u32>> {
    const SERVER_PORT: usize = 20;
    const CLIENT_PORT: usize = 22;
    const SERVER_IP: usize = 112;
    const CLIENT_IP: usize = 128;
    const OWNER: usize = 252;
    let table = connections()?;
    let mut rest = &table[..];
    while let Some(length) = rest.first_chunk().map(|size| u32::from_ne_bytes(*size)) {
        let Some((entry, after)) = rest.split_at_checked(length as usize) else {
            break;
        };
        if entry.is_empty() {
            break;
        }
        rest = after;
        if entry.len() >= OWNER + 4
            && entry[SERVER_PORT..][..2] == server.port().to_be_bytes()
            && entry[CLIENT_PORT..][..2] == client.port().to_be_bytes()
            && entry[SERVER_IP..][..4] == server.ip().octets()
            && entry[CLIENT_IP..][..4] == client.ip().octets()
        {
            return Ok(entry[OWNER..]
                .first_chunk()
                .map(|id| u32::from_ne_bytes(*id)));
        }
    }
    Ok(None)
}

#[cfg(target_os = "macos")]
fn connections() -> io::Result<Vec<u8>> {
    let ask = |table: *mut libc::c_void, size: &mut usize| {
        let name = c"net.inet.tcp.pcblist64".as_ptr();
        match unsafe { libc::sysctlbyname(name, table, size, std::ptr::null_mut(), 0) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    };
    let mut size = 0;
    ask(std::ptr::null_mut(), &mut size)?;
    let mut table = vec![0; size];
    ask(table.as_mut_ptr().cast(), &mut size)?;
    table.truncate(size);
    Ok(table)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, TcpStream as Client},
        process::Command,
        thread,
    };

    use anyhow::Result;

    use super::*;

    #[test]
    fn a_connection_belongs_to_the_account_that_opened_it() -> Result<()> {
        let me = rustix::process::geteuid().as_raw();
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let ends = |one: &Client| match (one.local_addr(), one.peer_addr()) {
            (Ok(SocketAddr::V4(client)), Ok(SocketAddr::V4(server))) => (client, server),
            _ => unreachable!(),
        };
        let clients = (0..3)
            .map(|_| Client::connect(listener.local_addr()?))
            .collect::<io::Result<Vec<_>>>()?;
        for (client, server) in clients.iter().map(ends) {
            assert_eq!(owner(client, server)?, Some(me));
            let other = SocketAddrV4::new(*server.ip(), server.port() ^ 1);
            assert_eq!(owner(client, other)?, None);
        }
        assert!(allowed(me) && allowed(0) && !allowed(me + 1));
        Ok(())
    }

    #[test]
    #[ignore = "needs passwordless sudo for a second account"]
    fn another_account_gets_no_answer_from_the_web_side() -> Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = runtime.block_on(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))?;
        let port = listener.local_addr()?.port();
        thread::spawn(move || {
            runtime.block_on(async {
                let mut loopback = Loopback(listener);
                loop {
                    let mut stream = loopback.accept().await.0.into_std().unwrap();
                    stream.write_all(b"page").unwrap();
                }
            })
        });
        let script = "$s = IO::Socket::INET->new(PeerAddr => \"127.0.0.1:$ARGV[0]\") or exit 3; \
                      exit((read($s, $b, 4) // 0) == 4 ? 0 : 4)";
        let answered = |program: &str, before: &[&str]| -> Result<Option<i32>> {
            let mut command = Command::new(program);
            command
                .args(before)
                .args(["-MIO::Socket::INET", "-e", script]);
            Ok(command.arg(port.to_string()).status()?.code())
        };
        assert_eq!(answered("/usr/bin/perl", &[])?, Some(0));
        let nobody = ["-n", "-u", "nobody", "/usr/bin/perl"];
        assert_eq!(answered("sudo", &nobody)?, Some(4));
        let mut page = [0; 4];
        Client::connect((Ipv4Addr::LOCALHOST, port))?.read_exact(&mut page)?;
        assert_eq!(&page, b"page");
        Ok(())
    }
}
