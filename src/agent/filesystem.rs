use super::*;
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tokio::net::{UnixListener, unix::SocketAddr};

fn directory(channel: u64) -> PathBuf {
    let uid = rustix::process::geteuid().as_raw();
    let root = if cfg!(target_os = "macos") {
        "/private/tmp"
    } else {
        "/tmp"
    };
    Path::new(root).join(format!("needhound-{uid}-{channel}"))
}

fn check_root(dir: &Path) -> io::Result<()> {
    let root = fs::symlink_metadata(dir.parent().unwrap())?;
    if !root.is_dir() || root.uid() != 0 || root.mode() & 0o1000 == 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn check(path: &Path, directory: bool) -> io::Result<(u64, u64)> {
    let metadata = fs::symlink_metadata(path)?;
    let mode = metadata.mode() & 0o7777;
    let valid = if directory {
        metadata.is_dir() && mode == 0o700
    } else {
        metadata.file_type().is_socket() && metadata.nlink() == 1 && mode == 0o600
    };
    if !valid || metadata.uid() != rustix::process::geteuid().as_raw() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok((metadata.dev(), metadata.ino()))
}

pub(super) struct Listener {
    socket: UnixListener,
    path: PathBuf,
    directory_id: (u64, u64),
    socket_id: (u64, u64),
}

impl Listener {
    pub(super) async fn accept(&self) -> io::Result<(UnixStream, SocketAddr)> {
        self.socket.accept().await
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let dir = self.path.parent().unwrap();
        if check(dir, true).ok() == Some(self.directory_id)
            && check(&self.path, false).ok() == Some(self.socket_id)
        {
            let _ = fs::remove_file(&self.path);
            let _ = fs::remove_dir(dir);
        }
    }
}

pub(super) fn bind(channel: u64) -> io::Result<Listener> {
    let dir = directory(channel);
    check_root(&dir)?;
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let path = dir.join(std::process::id().to_string());
    let open = || {
        let directory_id = check(&dir, true)?;
        let socket = UnixListener::bind(&path)?;
        let bound = fs::symlink_metadata(&path)?;
        let listener = Listener {
            socket,
            path: path.clone(),
            directory_id,
            socket_id: (bound.dev(), bound.ino()),
        };
        if !bound.file_type().is_socket() || bound.nlink() != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        if check(&path, false)? != listener.socket_id || check(&dir, true)? != directory_id {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(listener)
    };
    let result = open();
    if result.is_err() {
        let _ = fs::remove_dir(&dir);
    }
    result
}

pub(super) async fn connect(channel: u64) -> io::Result<UnixStream> {
    let dir = directory(channel);
    check_root(&dir)?;
    let directory_id = check(&dir, true)?;
    let mut entries = fs::read_dir(&dir)?;
    let entry = entries.next().ok_or(io::ErrorKind::NotFound)??;
    let pid = entry
        .file_name()
        .to_str()
        .and_then(|s| s.parse::<i32>().ok())
        .ok_or(io::ErrorKind::InvalidData)?;
    if entries.next().is_some() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let path = entry.path();
    let socket_id = check(&path, false)?;
    let socket = UnixStream::connect(&path).await?;
    if local_peer(&socket)? != pid
        || check(&dir, true)? != directory_id
        || check(&path, false)? != socket_id
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(socket)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[tokio::test]
    async fn private_socket_checks_both_peers_and_cleans_up() -> Result<()> {
        let channel = getrandom::u64()?;
        let listener = bind(channel)?;
        let dir = directory(channel);
        let path = listener.path.clone();
        assert_eq!(fs::symlink_metadata(&dir)?.mode() & 0o7777, 0o700);
        assert_eq!(fs::symlink_metadata(&path)?.mode() & 0o7777, 0o600);
        assert!(bind(channel).is_err());
        let client = connect(channel).await?;
        let (server, _) = listener.accept().await?;
        drop(listener);
        assert!(!dir.try_exists()?);
        for socket in [&client, &server] {
            assert_eq!(local_peer(socket)?, std::process::id() as i32);
        }
        drop(client);
        #[cfg(target_os = "macos")]
        assert!(local_peer(&server).is_err());
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs passwordless sudo for a second account"]
    async fn another_account_cannot_reach_or_pass_the_peer_check() -> Result<()> {
        use std::process::{Command, Stdio};
        let channel = getrandom::u64()?;
        let listener = bind(channel)?;
        let client = |program: &str, args: &[&str]| {
            Command::new(program)
                .args(args)
                .args([
                    "-MIO::Socket::UNIX",
                    "-e",
                    "$s = IO::Socket::UNIX->new(Peer => $ARGV[0]) or exit 3; <STDIN>",
                ])
                .arg(&listener.path)
                .stdin(Stdio::piped())
                .spawn()
        };
        let mut own = client("/usr/bin/perl", &[])?;
        let (socket, _) = listener.accept().await?;
        assert_eq!(local_peer(&socket)?, own.id() as i32);
        drop(own.stdin.take());
        own.wait()?;
        let mut other = client("sudo", &["-n", "-u", "nobody", "/usr/bin/perl"])?;
        assert_eq!(other.wait()?.code(), Some(3));
        let mut root = client("sudo", &["-n", "/usr/bin/perl"])?;
        let (socket, _) = listener.accept().await?;
        assert_eq!(
            local_peer(&socket).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        drop(root.stdin.take());
        root.wait()?;
        Ok(())
    }

    #[tokio::test]
    async fn reject_open_permissions_links_and_wrong_server_pid() -> Result<()> {
        let channel = getrandom::u64()?;
        let listener = bind(channel)?;
        let dir = directory(channel);
        let path = &listener.path;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
        assert!(connect(channel).await.is_err());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o666))?;
        assert!(connect(channel).await.is_err());
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        let other = dir.join((std::process::id() + 1).to_string());
        fs::rename(path, &other)?;
        assert!(connect(channel).await.is_err());
        fs::rename(&other, path)?;
        let alias = getrandom::u64()?;
        symlink(&dir, directory(alias))?;
        assert!(bind(alias).is_err());
        assert!(connect(alias).await.is_err());
        fs::remove_file(directory(alias))?;
        let target = tempfile::tempdir()?;
        fs::remove_file(path)?;
        symlink(target.path(), path)?;
        assert!(connect(channel).await.is_err());
        drop(listener);
        let path = dir.join(std::process::id().to_string());
        assert!(path.is_symlink());
        fs::remove_file(path)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
