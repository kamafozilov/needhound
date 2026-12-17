#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::Result;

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
    assert!(app.run(&["status"]).contains("stopped"));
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
    assert_eq!(address(&app.run(&[])), url);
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
    app.run(&["stop"]);
    assert!(app.run(&["stop"]).contains("stopped"));
    assert!(!home.join(".needhound/desktop.sock").exists());
    assert_eq!(second.run(&["status"]), independent);
    let reopened = app.run(&["start", "--no-open"]);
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
    assert!(app.run(&["status"]).contains("stopped"));
    Ok(())
}
