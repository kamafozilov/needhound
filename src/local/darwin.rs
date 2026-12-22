use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

use rustix::fs::{AtFlags, CWD, Mode, OFlags, fstat, getpath, openat, statat};

use super::*;

pub(super) fn clock() -> Duration {
    std::time::UNIX_EPOCH.elapsed().unwrap_or_default()
}

fn physical(file: &File) -> rustix::io::Result<PathBuf> {
    Ok(OsStr::from_bytes(getpath(file)?.as_bytes()).into())
}

fn directory(parent: &File, name: &OsStr) -> rustix::io::Result<File> {
    let before = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    match before.st_mode & libc::S_IFMT {
        libc::S_IFDIR => (),
        libc::S_IFLNK => return Err(Errno::LOOP),
        _ => return Err(Errno::NOTDIR),
    }
    let file = File::from(
        openat(
            parent,
            name,
            OFlags::from_bits_retain(libc::O_SEARCH as _) | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| Errno::IO)?,
    );
    let after = fstat(&file)?;
    if (before.st_dev, before.st_ino) != (after.st_dev, after.st_ino) {
        return Err(Errno::IO);
    }
    Ok(file)
}

pub(super) fn root(mut path: PathBuf) -> Result<(PathBuf, String, File)> {
    for alias in ["/var", "/tmp"] {
        if let Ok(rest) = path.strip_prefix(alias) {
            let target = format!("private{alias}");
            ensure!(
                std::fs::read_link(alias)? == Path::new(&target),
                "Unexpected system alias"
            );
            path = Path::new("/").join(target).join(rest);
            break;
        }
    }
    let mut root = File::from(openat(
        CWD,
        "/",
        OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let mut nested = false;
    for component in path.iter().skip(1) {
        nested |= [".git", ".gitignore", ".ignore"].iter().any(|marker| {
            !matches!(
                statat(&root, *marker, AtFlags::SYMLINK_NOFOLLOW),
                Err(Errno::NOENT)
            )
        });
        root = directory(&root, component).map_err(Refused::from)?;
    }
    ensure!(!nested, Refused::Nested);
    let info = fstat(&root)?;
    ensure!(
        info.st_ino != 0
            && info.st_birthtime > 0
            && (0..1_000_000_000).contains(&info.st_birthtime_nsec),
        Refused::Unsupported
    );
    let identity = format!(
        "darwin:{}:{}:{}:{}",
        info.st_dev, info.st_ino, info.st_birthtime, info.st_birthtime_nsec
    );
    Ok((physical(&root)?, identity, root))
}

fn resolve(root: &File, name: &str, access: OFlags) -> rustix::io::Result<File> {
    let device = fstat(root)?.st_dev;
    let mut parent = root.try_clone().map_err(|_| Errno::IO)?;
    let mut components = name.split('/').peekable();
    while let Some(part) = components.next() {
        if components.peek().is_some() {
            parent = directory(&parent, part.as_ref())?;
            if fstat(&parent)?.st_dev != device {
                return Err(Errno::XDEV);
            }
            continue;
        }
        let before = statat(&parent, part, AtFlags::SYMLINK_NOFOLLOW)?;
        match before.st_mode & libc::S_IFMT {
            libc::S_IFLNK => return Err(Errno::LOOP),
            _ if before.st_dev != device => return Err(Errno::XDEV),
            libc::S_IFREG => (),
            _ => return Err(Errno::INVAL),
        }
        if before.st_nlink != 1 {
            return Err(Errno::MLINK);
        }
        if !(0..=LIMIT as i64).contains(&before.st_size) {
            return Err(Errno::FBIG);
        }
        let file = File::from(
            openat(
                &parent,
                part,
                access | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY,
                Mode::empty(),
            )
            .map_err(|error| match error {
                Errno::ACCESS => error,
                _ => Errno::IO,
            })?,
        );
        let after = fstat(&file)?;
        if after.st_dev != device
            || after.st_ino != before.st_ino
            || physical(&file).map_err(|_| Errno::IO)?
                != physical(root).map_err(|_| Errno::IO)?.join(name)
        {
            return Err(Errno::INVAL);
        }
        return Ok(file);
    }
    Err(Errno::INVAL)
}

pub(super) fn pin(root: &File, name: &str) -> rustix::io::Result<File> {
    resolve(root, name, OFlags::from_bits_retain(libc::O_EVTONLY as _))
}

pub(super) fn open(root: &File, name: &str, stamp: &Stamp) -> Result<File> {
    let handle = pin(root, name)?;
    ensure!(&Stamp::checked(&handle)? == stamp, "Input changed");
    Ok(resolve(root, name, OFlags::RDONLY)?)
}
