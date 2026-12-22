use std::{
    os::unix::fs::symlink,
    process::{Child, Command, Stdio},
    sync::Mutex,
};

use tempfile::TempDir;

use super::*;
use crate::agent::{
    client::{Link, Missed},
    peer::connected,
};

#[derive(Default)]
struct Book {
    entered: Mutex<Vec<(Caller, i32, OwnedFd)>>,
    asked: Mutex<Vec<String>>,
    left: Mutex<Vec<u64>>,
    full: AtomicBool,
}

impl Desk for Book {
    fn enter(&self, caller: Caller, pid: i32, socket: OwnedFd) -> Option<u64> {
        if self.full.load(Ordering::SeqCst) {
            return None;
        }
        let mut entered = self.entered.lock().unwrap();
        entered.push((caller, pid, socket));
        Some(entered.len() as u64)
    }

    fn answer(&self, visitor: u64, ask: Ask) -> Option<Answer> {
        self.asked.lock().unwrap().push(format!("{ask:?}"));
        match ask {
            Ask::Read => Some(Answer::yes(format!("text for {visitor}"))),
            Ask::Submit { review_id, .. } if review_id == "gone" => None,
            Ask::Submit { .. } => Some(Answer::no("refused")),
        }
    }

    fn leave(&self, visitor: u64) {
        self.left.lock().unwrap().push(visitor);
    }
}

fn private_folder() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

fn caller() -> Caller {
    Caller {
        name: "claude-code".into(),
        version: Some("2.1.354".into()),
    }
}

fn open(dir: &Path) -> Result<Link, String> {
    Link::open(dir, caller()).map_err(|missed| match missed {
        Missed::NotRunning => "not running".into(),
        Missed::OtherVersion => "other version".into(),
        Missed::Refused(reason) => reason,
    })
}

fn until(check: impl Fn() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("It did not happen in five seconds");
}

#[test]
fn a_program_enters_asks_and_leaves() -> Result<()> {
    let dir = private_folder();
    let path = dir.path().join(SOCKET);
    assert_eq!(open(dir.path()).err().unwrap(), "not running");
    let book = Arc::new(Book::default());
    let door = bind(dir.path())?.serve(Arc::downgrade(&book))?;
    assert_eq!(fs::symlink_metadata(&path)?.mode() & 0o7777, 0o600);

    let link = open(dir.path()).unwrap();
    {
        let entered = book.entered.lock().unwrap();
        assert_eq!(entered[0].0, caller());
        assert_eq!(entered[0].1, std::process::id() as i32);
        assert!(connected(&entered[0].2));
    }
    assert_eq!(link.ask(&Ask::Read)?, Answer::yes("text for 1"));
    let submit = |id: &str| Ask::Submit {
        review_id: id.into(),
        result: serde_json::json!({"kind":"note"}),
    };
    assert_eq!(link.ask(&submit("1"))?, Answer::no("refused"));
    assert!(link.ask(&submit("gone")).is_err());
    until(|| *book.left.lock().unwrap() == [1]);

    let link = open(dir.path()).unwrap();
    drop(link);
    until(|| *book.left.lock().unwrap() == [1, 2]);
    assert!(!connected(&book.entered.lock().unwrap()[1].2));

    book.full.store(true, Ordering::SeqCst);
    assert!(
        open(dir.path())
            .err()
            .unwrap()
            .starts_with("Too many programs")
    );
    book.full.store(false, Ordering::SeqCst);

    drop(door);
    assert!(!path.exists());
    assert_eq!(open(dir.path()).err().unwrap(), "not running");
    Ok(())
}

#[test]
fn a_wrong_greeting_a_huge_frame_and_noise_change_nothing() -> Result<()> {
    let dir = private_folder();
    let book = Arc::new(Book::default());
    let _door = bind(dir.path())?.serve(Arc::downgrade(&book))?;
    for noise in [
        &b"\0\0\0\x04nope"[..],
        &b"\0\0\0\x02{}"[..],
        &u32::MAX.to_be_bytes(),
        b"GET / HTTP/1.1\r\n\r\n",
        b"",
    ] {
        let mut socket = UnixStream::connect(dir.path().join(SOCKET))?;
        socket.write_all(noise)?;
        socket.shutdown(Shutdown::Write)?;
        let mut heard = Vec::new();
        let _ = io::Read::read_to_end(&mut socket, &mut heard);
        assert_eq!(heard, GREETING);
    }
    let mut socket = UnixStream::connect(dir.path().join(SOCKET))?;
    socket.set_read_timeout(Some(SLOW))?;
    let hello = format!("{{\"name\":\"{}\"}}", "x".repeat(70_000));
    socket.write_all(&(hello.len() as u32).to_be_bytes())?;
    let _ = socket.write_all(hello.as_bytes());
    let _ = io::Read::read_to_end(&mut socket, &mut Vec::new());
    assert!(book.entered.lock().unwrap().is_empty());

    let link = open(dir.path()).unwrap();
    let large = Ask::Submit {
        review_id: "1".into(),
        result: "x".repeat(70_000).into(),
    };
    assert!(link.ask(&large).is_err());
    assert_eq!(link.ask(&Ask::Read)?, Answer::yes("text for 1"));
    assert_eq!(*book.asked.lock().unwrap(), ["Read"]);
    Ok(())
}

#[test]
fn another_version_is_named() -> Result<()> {
    let dir = private_folder();
    let path = dir.path().join(SOCKET);
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"NHA0").unwrap();
        // Like a real one, it waits for an answer. macOS refuses to set up a socket whose other end has closed.
        let _ = io::Read::read_to_end(&mut socket, &mut Vec::new());
    });
    assert_eq!(open(dir.path()).err().unwrap(), "other version");
    server.join().unwrap();
    Ok(())
}

#[test]
fn open_permissions_links_and_other_files_are_refused() -> Result<()> {
    let dir = private_folder();
    let path = dir.path().join(SOCKET);
    let book = Arc::new(Book::default());
    let mode = |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode));
    let door = bind(dir.path())?.serve(Arc::downgrade(&book))?;
    for wrong in [0o755, 0o710, 0o707] {
        mode(dir.path(), wrong)?;
        assert!(connect(dir.path()).is_err());
        assert!(bind(dir.path()).is_err());
    }
    mode(dir.path(), 0o700)?;
    for wrong in [0o666, 0o660, 0o606] {
        mode(&path, wrong)?;
        assert!(connect(dir.path()).is_err());
    }
    mode(&path, 0o600)?;
    assert!(connect(dir.path()).is_ok());

    let alias = private_folder();
    let linked = alias.path().join("folder");
    symlink(dir.path(), &linked)?;
    assert!(connect(&linked).is_err());
    assert!(bind(&linked).is_err());
    symlink(&path, alias.path().join(SOCKET))?;
    assert!(connect(alias.path()).is_err());
    assert!(bind(alias.path()).is_err());
    assert!(alias.path().join(SOCKET).is_symlink());

    fs::remove_file(&path)?;
    fs::write(&path, "mine")?;
    assert!(bind(dir.path()).is_err());
    drop(door);
    assert_eq!(fs::read(&path)?, b"mine");
    Ok(())
}

#[test]
fn a_socket_that_a_crash_left_is_replaced() -> Result<()> {
    let dir = private_folder();
    let path = dir.path().join(SOCKET);
    drop(UnixListener::bind(&path)?);
    assert_eq!(open(dir.path()).err().unwrap(), "not running");
    let book = Arc::new(Book::default());
    let door = bind(dir.path())?.serve(Arc::downgrade(&book))?;
    let link = open(dir.path()).unwrap();
    let next = bind(dir.path())?.serve(Arc::downgrade(&book))?;
    drop(door);
    assert!(path.exists(), "An older door removed the newer one");
    assert_eq!(link.ask(&Ask::Read)?, Answer::yes("text for 1"));
    drop(open(dir.path()).unwrap());
    drop(next);
    assert!(!path.exists());
    Ok(())
}

#[test]
#[ignore = "needs passwordless sudo for a second account"]
fn another_account_cannot_reach_or_pass_the_peer_check() -> Result<()> {
    let dir = private_folder();
    let path = dir.path().join(SOCKET);
    let book = Arc::new(Book::default());
    let _door = bind(dir.path())?.serve(Arc::downgrade(&book))?;
    let greeted = |program: &str, args: &[&str]| -> Result<i32> {
        let script = "$s = IO::Socket::UNIX->new(Peer => $ARGV[0]) or exit 3; \
                      exit(read($s, $b, 4) == 4 ? 0 : 4)";
        let child: Child = Command::new(program)
            .args(args)
            .args(["-MIO::Socket::UNIX", "-e", script])
            .arg(&path)
            .stdin(Stdio::null())
            .spawn()?;
        Ok(child.wait_with_output()?.status.code().unwrap())
    };
    assert_eq!(greeted("/usr/bin/perl", &[])?, 0);
    let nobody = ["-n", "-u", "nobody", "/usr/bin/perl"];
    assert_eq!(greeted("sudo", &nobody)?, 3);
    assert_eq!(greeted("sudo", &["-n", "/usr/bin/perl"])?, 4);
    assert!(book.entered.lock().unwrap().is_empty());
    Ok(())
}
