use std::{
    env,
    fs::{self, File, TryLockError},
    io::{ErrorKind, Read},
    net::Ipv4Addr,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use rustix::{
    fs::{Mode, OFlags},
    process,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UnixListener, UnixStream},
    runtime::Builder,
    time::{sleep, timeout},
};

use crate::{loopback::Loopback, web};

const SOCKET: &str = "desktop.sock";
const PROTOCOL: &[u8; 4] = b"NH02";
const LIMIT: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_millis(25);
const GRACE: Duration = Duration::from_secs(2);
const PROBE: Duration = Duration::from_secs(1);
const PORT: &str = "port";
const BUSY: &str = "Another needhound command is starting or stopping NeedHound. Wait a few seconds, then try again.";
const SILENT: &str = "NeedHound does not answer. Run needhound stop, then try again.";
const UNREACHABLE: &str =
    "NeedHound does not answer, so it did not stop. End the needhound process, then try again.";
const NOT_STOPPED: &str =
    "NeedHound is still stopping. Wait a few seconds, then run needhound status.";

#[derive(clap::Subcommand)]
pub enum Action {
    /// Open NeedHound in your browser. Starts it if needed (default)
    Start {
        /// Print the address without opening a browser
        #[arg(long)]
        no_open: bool,
    },
    /// Show the address without starting anything
    Status,
    /// Stop NeedHound. Your library stays
    Stop,
    #[command(hide = true)]
    Background,
}

fn lock_file(name: &str) -> Result<File> {
    let file = File::options()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(name)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file()
            && meta.uid() == process::geteuid().as_raw()
            && meta.nlink() == 1
            && meta.mode() & 0o077 == 0,
        "NeedHound cannot trust ~/.needhound/{name}. Move it away, then try again."
    );
    Ok(file)
}

fn socket_exists() -> Result<bool> {
    match fs::symlink_metadata(SOCKET) {
        Ok(meta) => {
            ensure!(
                meta.file_type().is_socket()
                    && meta.nlink() == 1
                    && meta.uid() == process::geteuid().as_raw(),
                "NeedHound cannot trust ~/.needhound/{SOCKET}. Move it away, then try again."
            );
            Ok(true)
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn acquire(file: &File) -> Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(err)) => Err(err.into()),
    }
}

async fn wait_lock(file: &File) -> Result<()> {
    while !acquire(file)? {
        sleep(RETRY).await;
    }
    Ok(())
}

/// Whether NeedHound has stopped. One that is still stopping holds its lock for a moment but no longer answers.
async fn settled(service: &File) -> Result<bool> {
    loop {
        if acquire(service)? {
            return Ok(true);
        }
        if socket_exists()? && UnixStream::connect(SOCKET).await.is_ok() {
            return Ok(false);
        }
        sleep(RETRY).await;
    }
}

fn isolate_caller_descriptors() -> Result<()> {
    let directory = if cfg!(target_os = "macos") {
        "/dev/fd"
    } else {
        "/proc/self/fd"
    };
    for entry in fs::read_dir(directory)? {
        let name = entry?.file_name();
        let Some(fd) = name.to_str().and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        if fd > 2 && unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::EBADF) {
                return Err(error.into());
            }
        }
    }
    Ok(())
}

/// A message that is a full sentence is ready to show. Any other error comes from a library or the system.
pub fn run(action: Action) -> Result<()> {
    let task = match action {
        Action::Status => "look at ~/.needhound",
        Action::Stop => "stop",
        Action::Start { .. } | Action::Background => "start",
    };
    if let Err(error) = act(action) {
        let text = error.to_string();
        if full(&error) {
            eprintln!("Your disk is full. Free some space, then try again.");
        } else if text.ends_with('.') {
            eprintln!("{text}");
        } else {
            let causes = format!("{error:#}");
            eprintln!(
                "NeedHound could not {task}: {}.",
                causes.trim_end_matches('.')
            );
        }
        std::process::exit(1);
    }
    Ok(())
}

fn full(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<rusqlite::Error>()
            .is_some_and(|error| error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull))
            || cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == ErrorKind::StorageFull)
    })
}

fn act(action: Action) -> Result<()> {
    if matches!(action, Action::Start { .. }) {
        isolate_caller_descriptors().context("cannot isolate inherited file descriptors")?;
    }
    // SQLite refuses a library behind a link. Some systems reach the home folder itself through one.
    let home = env::home_dir()
        .and_then(|home| home.canonicalize().ok())
        .context("NeedHound could not find your home folder.")?;
    let dir = home.join(".needhound");
    if matches!(action, Action::Status | Action::Stop) && !dir.try_exists()? {
        println!("NeedHound is not running.");
        return Ok(());
    }
    web::private_directory(&dir)?;
    env::set_current_dir(&dir)?;
    let service = lock_file("desktop.lock")?;
    if matches!(action, Action::Background) {
        process::setsid()?;
        process::umask(Mode::from_raw_mode(0o077));
        ensure!(acquire(&service)?, "NeedHound is already running.");
        return background(&dir);
    }

    Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(launch(action, service))
}

async fn launch(action: Action, service: File) -> Result<()> {
    let commands = lock_file("launcher.lock")?;
    timeout(LIMIT, wait_lock(&commands)).await.context(BUSY)??;
    let silent = if matches!(action, Action::Stop) {
        UNREACHABLE
    } else {
        SILENT
    };
    let stopped = timeout(LIMIT, settled(&service)).await.context(silent)??;
    if stopped && socket_exists()? {
        match timeout(LIMIT, UnixStream::connect(SOCKET)).await? {
            Err(err) if err.kind() == ErrorKind::ConnectionRefused => fs::remove_file(SOCKET)?,
            _ => bail!(BUSY),
        }
    }
    if stopped && !matches!(action, Action::Start { .. }) {
        println!("NeedHound is not running.");
        return Ok(());
    }
    let mut child = if stopped {
        service.unlock()?;
        Some(
            Command::new(env::current_exe()?)
                .arg("background")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()?,
        )
    } else {
        None
    };
    let stop = matches!(action, Action::Stop);
    let result = timeout(LIMIT, contact(child.as_mut(), &action))
        .await
        .context(silent)
        .and_then(|inner| inner);
    if result.is_err()
        && let Some(mut child) = child
    {
        let _ = child.kill();
        let _ = child.wait();
    }
    let port = result?;
    if stop {
        timeout(LIMIT, wait_lock(&service))
            .await
            .context(NOT_STOPPED)??;
        println!("NeedHound has stopped. Your library stays in ~/.needhound.");
    } else {
        let url = format!("http://127.0.0.1:{port}/");
        if !stopped && matches!(action, Action::Start { .. }) {
            println!("NeedHound is already running at\n{url}");
        } else {
            println!("NeedHound is running at\n{url}\nRun needhound stop to stop it.");
        }
        if matches!(action, Action::Start { no_open: false }) && open(&url).await.is_err() {
            eprintln!("Could not open your browser. Open this address on this computer:\n{url}");
        }
    }
    Ok(())
}

async fn open(url: &str) -> Result<()> {
    let command = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut opener = Command::new(command)
        .arg(url)
        .current_dir("/")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    for _ in 0..20 {
        if let Some(status) = opener.try_wait()? {
            ensure!(status.success(), "Browser opener failed");
            break;
        }
        sleep(RETRY).await;
    }
    Ok(())
}

fn peer(socket: &UnixStream) -> Result<u32> {
    let credentials = socket.peer_cred()?;
    ensure!(
        credentials.uid() == process::geteuid().as_raw(),
        "Unexpected desktop user"
    );
    let pid = credentials.pid().context("Missing desktop process ID")?;
    ensure!(pid > 0, "Invalid desktop process ID");
    Ok(pid as u32)
}

async fn contact(mut child: Option<&mut Child>, action: &Action) -> Result<u16> {
    let mut socket = loop {
        if let Some(child) = child.as_mut()
            && child.try_wait()?.is_some()
        {
            let mut error = String::new();
            child.stderr.take().unwrap().read_to_string(&mut error)?;
            bail!("{}", error.trim());
        }
        if !socket_exists()? && child.is_some() {
            sleep(RETRY).await;
            continue;
        }
        match UnixStream::connect(SOCKET).await {
            Ok(socket) => break socket,
            Err(err)
                if child.is_some()
                    && matches!(
                        err.kind(),
                        ErrorKind::NotFound | ErrorKind::ConnectionRefused
                    ) =>
            {
                sleep(RETRY).await
            }
            Err(err) => return Err(err).context("cannot reach NeedHound"),
        }
    };
    let pid = peer(&socket)?;
    ensure!(
        child.is_none_or(|child| child.id() == pid),
        "Unexpected background process"
    );
    let mut greeting = [0; 4];
    socket.read_exact(&mut greeting).await?;
    if &greeting == b"NH01" {
        ensure!(
            !matches!(action, Action::Start { .. }),
            "An older NeedHound is still running. Run needhound stop, back up ~/.needhound, then run needhound again."
        );
        if matches!(action, Action::Status) {
            eprintln!("An older NeedHound is still running.");
        }
    } else {
        ensure!(&greeting == PROTOCOL, "Unknown desktop protocol");
    }
    let stop = matches!(action, Action::Stop);
    let port = socket.read_u16().await?;
    if !stop {
        let mut http = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
        let probe =
            format!("HEAD / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
        http.write_all(probe.as_bytes()).await?;
        let mut status = [0; 13];
        http.read_exact(&mut status).await?;
        ensure!(&status == b"HTTP/1.1 200 ", "Library not ready");
    }
    socket.write_u8(if stop { b'X' } else { b'?' }).await?;
    ensure!(
        socket.read_u8().await? == b'!',
        "Missing desktop acknowledgement"
    );
    Ok(port)
}

fn background(dir: &Path) -> Result<()> {
    let library = web::private_library(dir)?;
    let control = std::os::unix::net::UnixListener::bind(SOCKET)?;
    let bound = fs::symlink_metadata(SOCKET)?;
    let owns_socket = || {
        fs::symlink_metadata(dir.join(SOCKET))
            .is_ok_and(|current| (bound.dev(), bound.ino()) == (current.dev(), current.ino()))
    };
    control.set_nonblocking(true)?;
    let last = library.setting::<u16>(PORT).unwrap_or_default();
    let runtime = Builder::new_current_thread().enable_all().build()?;
    let result = runtime.block_on(async {
        let listener = listen(last).await?;
        let addr = listener.local_addr()?;
        if last != Some(addr.port()) {
            // A full disk must not stop NeedHound. The next start then takes another address.
            let _ = library.set_setting(PORT, &addr.port());
        }
        let (app, live) = web::open(addr.port(), library, web::Outside::real())?;
        let _serving = live.serving();
        let control = UnixListener::from_std(control)?;
        let _http = tokio::spawn(axum::serve(Loopback(listener), app).into_future());
        let parent = process::getppid().context("Launcher exited")?;
        let (socket, _) = timeout(LIMIT, control.accept()).await??;
        ensure!(
            peer(&socket)? == parent.as_raw_pid() as u32,
            "Launcher exited"
        );
        ensure!(
            !timeout(LIMIT, respond(socket, addr.port())).await??,
            "Startup cancelled"
        );
        while owns_socket() {
            let accepted = tokio::select! {
                accepted = control.accept() => accepted,
                () = live.quit() => return Ok(()),
                () = sleep(Duration::from_secs(5)) => continue,
            };
            let (socket, _) = accepted?;
            if peer(&socket).is_ok()
                && matches!(
                    timeout(LIMIT, respond(socket, addr.port())).await,
                    Ok(Ok(true))
                )
            {
                return Ok(());
            }
        }
        Ok(())
    });
    // Work that cannot be cancelled, such as an answer that GitHub is still sending, must not hold the locks.
    runtime.shutdown_timeout(GRACE);
    if owns_socket() {
        fs::remove_file(SOCKET)?;
    }
    result
}

/// The address of the last start, so that open tabs and bookmarks still work. Another program may have taken it.
async fn listen(last: Option<u16>) -> Result<TcpListener> {
    if let Some(port) = last.filter(|port| *port > 0)
        && !taken(port).await
        && let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await
    {
        return Ok(listener);
    }
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?)
}

/// On macOS, an address can be bound although a program that listens on every address answers there.
async fn taken(port: u16) -> bool {
    match timeout(PROBE, TcpStream::connect((Ipv4Addr::LOCALHOST, port))).await {
        // A connection to a free port can meet itself, because both ends use the same port.
        Ok(Ok(found)) => found.local_addr().ok() != found.peer_addr().ok(),
        Ok(Err(_)) => false,
        Err(_) => true,
    }
}

async fn respond(mut socket: UnixStream, port: u16) -> Result<bool> {
    socket.write_all(PROTOCOL).await?;
    socket.write_u16(port).await?;
    let command = socket.read_u8().await?;
    ensure!(matches!(command, b'?' | b'X'), "Unknown desktop request");
    socket.write_u8(b'!').await?;
    Ok(command == b'X')
}
