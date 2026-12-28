#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::Result;
use rusqlite::Connection;

struct Desktop(PathBuf);

impl Desktop {
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_needhound"));
        command
            .current_dir(&self.0)
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", &self.0);
        command
    }

    fn run(&self, args: &[&str]) -> String {
        let output = self.command().args(args).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// What NeedHound says when it does not do what it was asked.
    fn refusal(&self, args: &[&str]) -> String {
        let output = self.command().args(args).output().unwrap();
        assert!(
            !output.status.success() && output.stdout.is_empty(),
            "{output:?}"
        );
        String::from_utf8(output.stderr).unwrap()
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.command().arg("stop").output();
    }
}

fn address(output: &str) -> &str {
    output
        .split_whitespace()
        .find(|word| word.starts_with("http://127.0.0.1:"))
        .unwrap()
}

fn request(url: &str, path: &str, headers: &str) -> String {
    let host = url
        .strip_prefix("http://")
        .unwrap()
        .strip_suffix('/')
        .unwrap();
    let mut connection = TcpStream::connect(host).unwrap();
    connection
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        connection,
        "GET {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    connection.read_to_string(&mut response).unwrap();
    response
}

fn session(url: &str) -> String {
    let html = request(url, "/", "");
    assert!(html.starts_with("HTTP/1.1 200"));
    let token = html
        .split_once("name=\"needhound-session\" content=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    format!("X-NeedHound-Session: {token}\r\n")
}

fn opener(home: &Path) -> Result<()> {
    for name in ["open", "xdg-open"] {
        let stub = home.join(name);
        fs::write(
            &stub,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$HOME/opened\"\n",
        )?;
        fs::set_permissions(stub, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[test]
fn one_background_library_with_no_source_or_agent_access() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path().canonicalize()?.join("long home ".repeat(12));
    fs::create_dir(&home)?;
    opener(&home)?;
    let app = Desktop(home.clone());
    assert_eq!(app.run(&["status"]), "NeedHound is not running.\n");
    assert_eq!(app.run(&["stop"]), "NeedHound is not running.\n");
    assert!(!home.join(".needhound").exists());
    let starts = (0..5)
        .map(|_| {
            std::thread::spawn({
                let mut command = app.command();
                move || command.args(["start", "--no-open"]).output().unwrap()
            })
        })
        .collect::<Vec<_>>();
    let outputs = starts
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect::<Vec<_>>();
    assert!(
        outputs.iter().all(|output| output.status.success()),
        "{outputs:?}"
    );
    let state = app.run(&["status"]);
    let url = address(&state);
    assert!(
        outputs
            .iter()
            .all(|output| address(std::str::from_utf8(&output.stdout).unwrap()) == url)
    );
    assert!(!home.join("opened").exists());
    assert_eq!(
        app.run(&[]),
        format!("NeedHound is already running at\n{url}\n")
    );
    assert_eq!(address(&app.run(&["start"])), url);
    assert_eq!(
        fs::read_to_string(home.join("opened"))?,
        format!("{url}\n{url}\n")
    );
    let token = session(url);
    let data = request(url, "/api/library", &token);
    assert!(data.starts_with("HTTP/1.1 200") && data.contains("\"ideas\":[]"));
    assert!(request(url, "/api/library", "").starts_with("HTTP/1.1 403"));
    assert!(request(url, "/", "Origin: https://example.invalid\r\n").starts_with("HTTP/1.1 403"));
    for path in [
        "/api/ideas",
        "/api/project",
        "/api/discover",
        "/api/library/agent/share",
        "/api/library/agent/access",
        "/stop",
    ] {
        assert!(
            request(url, path, &token).starts_with("HTTP/1.1 404"),
            "{path}"
        );
    }
    let other = tempfile::tempdir()?;
    let second = Desktop(other.path().canonicalize()?);
    let independent = second.run(&["start", "--no-open"]);
    assert_ne!(url, address(&independent));
    assert_eq!(
        app.run(&["stop"]),
        "NeedHound has stopped. Your library stays in ~/.needhound.\n"
    );
    assert_eq!(app.run(&["stop"]), "NeedHound is not running.\n");
    assert!(!home.join(".needhound/desktop.sock").exists());
    assert_eq!(second.run(&["status"]), independent);
    let reopened = app.run(&["start", "--no-open"]);
    assert_eq!(
        reopened,
        format!("NeedHound is running at\n{url}\nRun needhound stop to stop it.\n")
    );
    assert!(request(address(&reopened), "/api/library", &token).starts_with("HTTP/1.1 403"));
    Ok(())
}

#[test]
fn wrapper_descriptors_do_not_reach_the_service_or_browser() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path().canonicalize()?;
    let app = Desktop(home.clone());
    for name in ["open", "xdg-open"] {
        let stub = home.join(name);
        fs::write(
            &stub,
            "#!/bin/sh\n(printf leaked >&9) 2>/dev/null || :\nprintf '%s\\n' \"$@\" >> \"$HOME/opened\"\n",
        )?;
        fs::set_permissions(stub, fs::Permissions::from_mode(0o700))?;
    }
    let lock = home.join("wrapper.lock");
    let held = fs::File::create(&lock)?;
    held.try_lock()?;
    let (mut reader, writer) = std::io::pipe()?;
    rustix::fs::fcntl_setfl(&reader, rustix::fs::OFlags::NONBLOCK)?;
    let status = Command::new("/bin/sh")
        .env_clear()
        .env("HOME", &home)
        .env("PATH", &home)
        .current_dir(&home)
        .args([
            "-c",
            r#"exec 7>&2 8>&1 9>extra; exec "$1" >/dev/null 2>/dev/null"#,
            "wrapper",
            env!("CARGO_BIN_EXE_needhound"),
        ])
        .stdout(writer)
        .stderr(held)
        .status()?;
    assert!(status.success());
    let state = app.run(&["status"]);
    assert_eq!(
        fs::read_to_string(home.join("opened"))?.trim(),
        address(&state)
    );
    let unlocked = fs::File::options()
        .write(true)
        .open(lock)?
        .try_lock()
        .is_ok();
    let eof = matches!(reader.read(&mut [0]), Ok(0));
    let leaked = !fs::read(home.join("extra"))?.is_empty();
    assert!(
        unlocked && eof && !leaked,
        "unlocked={unlocked}, eof={eof}, opener inherited fd 9={leaked}"
    );
    Ok(())
}

#[test]
fn refuses_links_and_failed_start_never_opens_the_browser() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path().canonicalize()?;
    opener(&home)?;
    let app = Desktop(home.clone());
    let data = home.join(".needhound");
    let target = home.join("unrelated");
    fs::write(&target, "untouched")?;
    let fail = || {
        assert!(!app.command().output().unwrap().status.success());
        assert!(!home.join("opened").exists());
    };
    symlink(&home, &data)?;
    fail();
    fs::remove_file(&data)?;
    fs::create_dir(&data)?;
    fs::set_permissions(&data, fs::Permissions::from_mode(0o755))?;
    fail();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
    for name in [
        "launcher.lock",
        "desktop.lock",
        "desktop.sock",
        "needhound.sqlite3",
    ] {
        if data.join(name).exists() {
            fs::remove_file(data.join(name))?;
        }
        symlink(&target, data.join(name))?;
        fail();
        fs::remove_file(data.join(name))?;
    }
    fs::hard_link(&target, data.join("needhound.sqlite3"))?;
    fail();
    assert_eq!(fs::read_to_string(&target)?, "untouched");
    assert_eq!(app.run(&["status"]), "NeedHound is not running.\n");
    Ok(())
}

/// Some systems reach home folders through a link, such as /home that points to another disk.
#[test]
fn a_home_folder_behind_a_link_is_the_same_library() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dir = dir.path().canonicalize()?;
    let (disk, link) = (dir.join("other disk"), dir.join("home"));
    let home = disk.join("dana");
    fs::create_dir_all(&home)?;
    symlink(&disk, &link)?;
    let linked = Desktop(link.join("dana"));
    let direct = Desktop(home.clone());
    let started = linked.run(&["start", "--no-open"]);
    let token = session(address(&started));
    let data = request(address(&started), "/api/data", &token);
    assert!(data.contains("\"path\":\"~/.needhound\""), "{data}");
    assert_eq!(direct.run(&["status"]), started);
    direct.run(&["stop"]);
    assert_eq!(linked.run(&["status"]), "NeedHound is not running.\n");
    // Only the way to the home folder may be a link. The library itself may not.
    fs::rename(home.join(".needhound"), dir.join("moved"))?;
    symlink(dir.join("moved"), home.join(".needhound"))?;
    assert_eq!(
        linked.refusal(&[]),
        "~/.needhound is a link. NeedHound uses only a real folder. Nothing was read.\n"
    );
    Ok(())
}

#[test]
fn the_address_survives_a_restart_unless_another_program_has_it() -> Result<()> {
    for everywhere in [false, true] {
        let dir = tempfile::tempdir()?;
        let app = Desktop(dir.path().canonicalize()?);
        let first = app.run(&["start", "--no-open"]);
        let url = address(&first).to_owned();
        app.run(&["stop"]);
        let port = url.trim_end_matches('/').rsplit_once(':').unwrap().1;
        let host = if everywhere { "0.0.0.0" } else { "127.0.0.1" };
        let other = TcpListener::bind(format!("{host}:{port}"))?;
        let moved = app.run(&["start", "--no-open"]);
        let moved = address(&moved);
        assert_ne!(moved, url);
        session(moved);
        app.run(&["stop"]);
        drop(other);
        assert_eq!(address(&app.run(&["start", "--no-open"])), moved);
    }
    Ok(())
}

#[test]
fn every_refusal_says_what_to_do() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path().canonicalize()?;
    let app = Desktop(home.clone());
    let started = app.run(&["start"]);
    let output = app.command().output()?;
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stderr)?,
        format!(
            "Could not open your browser. Open this address on this computer:\n{}\n",
            address(&started)
        )
    );
    app.run(&["stop"]);

    let data = home.join(".needhound");
    let library = Connection::open(data.join("needhound.sqlite3"))?;
    let version: i64 = library.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    library.execute_batch("PRAGMA user_version=99")?;
    assert_eq!(
        app.refusal(&[]),
        "This library was made by a newer NeedHound. Update NeedHound, then try again. Nothing was changed.\n"
    );
    library.execute_batch(&format!("PRAGMA user_version={version}"))?;
    drop(library);

    let lock = fs::File::options()
        .write(true)
        .open(data.join("launcher.lock"))?;
    lock.try_lock()?;
    assert_eq!(
        app.refusal(&["status"]),
        "Another needhound command is starting or stopping NeedHound. Wait a few seconds, then try again.\n"
    );
    drop(lock);

    fs::set_permissions(&data, fs::Permissions::from_mode(0o755))?;
    assert_eq!(
        app.refusal(&[]),
        "Other users can open ~/.needhound. Run chmod 700 ~/.needhound, then try again. Nothing was read.\n"
    );
    fs::remove_dir_all(&data)?;
    symlink(&home, &data)?;
    assert_eq!(
        app.refusal(&["stop"]),
        "~/.needhound is a link. NeedHound uses only a real folder. Nothing was read.\n"
    );
    fs::remove_file(&data)?;
    fs::write(&data, "")?;
    assert_eq!(
        app.refusal(&["status"]),
        "~/.needhound is not a folder. Move it away, then try again. Nothing was read.\n"
    );
    Ok(())
}
