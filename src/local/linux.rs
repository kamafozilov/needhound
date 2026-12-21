use std::os::fd::AsRawFd;

use rustix::{
    fs::{AtFlags, CWD, Mode, OFlags, ResolveFlags, StatxFlags, openat2, statx},
    time::{ClockId, clock_gettime},
};

use super::*;

pub(super) fn clock() -> Duration {
    clock_gettime(ClockId::RealtimeCoarse)
        .try_into()
        .unwrap_or_default()
}

pub(super) fn root(path: PathBuf) -> Result<(PathBuf, String, File)> {
    let root = File::from(
        openat2(
            CWD,
            &path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        )
        .context("Cannot open project folder without following links")?,
    );
    for parent in path.ancestors().skip(1) {
        for marker in [".git", ".gitignore", ".ignore"] {
            let result = openat2(
                CWD,
                parent.join(marker),
                OFlags::PATH | OFlags::CLOEXEC,
                Mode::empty(),
                ResolveFlags::NO_SYMLINKS,
            );
            ensure!(
                matches!(result, Err(Errno::NOENT)),
                "Choose a standalone project root without inherited ignore rules"
            );
        }
    }
    let info = statx(
        &root,
        "",
        AtFlags::EMPTY_PATH,
        StatxFlags::INO | StatxFlags::BTIME,
    )?;
    ensure!(
        info.stx_mask & (StatxFlags::INO | StatxFlags::BTIME).bits()
            == (StatxFlags::INO | StatxFlags::BTIME).bits(),
        "This filesystem lacks stable folder identifiers or creation times"
    );
    let identity = format!(
        "{}:{}:{}:{}:{}",
        info.stx_dev_major,
        info.stx_dev_minor,
        info.stx_ino,
        info.stx_btime.tv_sec,
        info.stx_btime.tv_nsec
    );
    Ok((path, identity, root))
}

pub(super) fn pin(root: &File, name: &str) -> rustix::io::Result<File> {
    openat2(
        root,
        name,
        OFlags::PATH | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )
    .map(File::from)
}

pub(super) fn open(root: &File, name: &str, stamp: &Stamp) -> Result<File> {
    let handle = pin(root, name)?;
    ensure!(&Stamp::checked(&handle)? == stamp, "Input changed");
    Ok(File::open(format!("/proc/self/fd/{}", handle.as_raw_fd()))?)
}
