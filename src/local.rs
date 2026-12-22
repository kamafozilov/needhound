use std::{
    fs::File,
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use ignore::gitignore::GitignoreBuilder;
use needhound::schedule::Rule;
use rustix::{
    fs::{Access, AtFlags, accessat},
    io::Errno,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::summary::{LIMIT, SOURCES, Snapshot};
#[cfg_attr(target_os = "linux", path = "local/linux.rs")]
#[cfg_attr(target_os = "macos", path = "local/darwin.rs")]
mod platform;
#[cfg(test)]
mod tests;

const MISSING: &str = "Not in this folder";
const RULES: [&str; 3] = [".git/info/exclude", ".gitignore", ".ignore"];
const EXCLUDED: [&str; 6] = [
    ".git",
    ".needhound",
    "node_modules",
    "vendor",
    ".venv",
    "target",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    NotAbsolute,
    NotFound,
    Linked,
    Nested,
    Excluded,
    Library,
    Rules,
    Changing,
    /// The change time of this file lies ahead of the clock, so a later change cannot be seen.
    Future(&'static str),
    Unsupported,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Folder refused: {self:?}")
    }
}

impl std::error::Error for Refused {}

impl From<Errno> for Refused {
    fn from(error: Errno) -> Self {
        match error {
            Errno::LOOP => Self::Linked,
            Errno::NOENT | Errno::NOTDIR => Self::NotFound,
            _ => Self::Unsupported,
        }
    }
}

#[derive(Debug, PartialEq)]
struct Stamp {
    device: u64,
    inode: u64,
    #[cfg(target_os = "macos")]
    created: std::time::SystemTime,
    changed: (i64, i64),
    modified: (i64, i64),
    size: u64,
}

impl Stamp {
    fn checked(file: &File) -> Result<Self> {
        let m = file.metadata()?;
        ensure!(m.is_file(), Errno::INVAL);
        ensure!(m.nlink() == 1, Errno::MLINK);
        ensure!(m.len() <= LIMIT, Errno::FBIG);
        Ok(Self {
            device: m.dev(),
            inode: m.ino(),
            #[cfg(target_os = "macos")]
            created: m.created()?,
            changed: (m.ctime(), m.ctime_nsec()),
            modified: (m.mtime(), m.mtime_nsec()),
            size: m.len(),
        })
    }

    fn settled(&self) -> Duration {
        let (seconds, nanos) = self.changed;
        let step = if nanos == 0 { 2000 } else { 10 };
        Duration::new(seconds.max(0) as u64, nanos as u32) + Duration::from_millis(step)
    }
}

fn size<S: serde::Serializer>(stamp: &Option<Stamp>, to: S) -> Result<S::Ok, S::Error> {
    stamp.as_ref().map(|stamp| stamp.size).serialize(to)
}

#[derive(Debug, PartialEq, Serialize)]
struct Input {
    name: &'static str,
    #[serde(rename = "size", serialize_with = "size")]
    stamp: Option<Stamp>,
    #[serde(serialize_with = "crate::summary::reason")]
    unavailable: Option<&'static str>,
}

/// Looks at one name without opening the file. The system answers whether it could be opened.
fn inspect(root: &File, name: &'static str) -> Input {
    let stamp = platform::pin(root, name)
        .map_err(anyhow::Error::from)
        .and_then(|file| Stamp::checked(&file))
        .and_then(|stamp| {
            accessat(root, name, Access::READ_OK, AtFlags::empty())?;
            Ok(stamp)
        });
    let unavailable = stamp
        .as_ref()
        .err()
        .map(|error| match error.downcast_ref::<Errno>() {
            Some(&Errno::NOENT) => MISSING,
            Some(&(Errno::LOOP | Errno::MLINK)) => "A link to another file",
            Some(&Errno::FBIG) => "Larger than 64 KB",
            Some(&Errno::XDEV) => "On another disk",
            Some(&Errno::INVAL) => "Not a normal file",
            Some(&Errno::ACCESS) => "You have no permission to read it",
            _ => "It cannot be opened",
        });
    Input {
        name,
        stamp: stamp.ok(),
        unavailable,
    }
}

impl Input {
    fn read(&self, root: &File) -> Result<Vec<u8>> {
        let stamp = self.stamp.as_ref().context("Unavailable input")?;
        let file = platform::open(root, self.name, stamp)?;
        ensure!(&Stamp::checked(&file)? == stamp, "Input changed");
        let mut bytes = Vec::new();
        (&file).take(LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 == stamp.size && &Stamp::checked(&file)? == stamp,
            "Input changed"
        );
        Ok(bytes)
    }
}

#[derive(Debug, Serialize)]
pub struct Review {
    pub root: PathBuf,
    #[serde(skip)]
    pub identity: String,
    #[serde(skip)]
    handle: File,
    rules: Vec<Input>,
    sources: Vec<Input>,
}

#[cfg(test)]
thread_local!(static SLOW: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) });

fn clock() -> Duration {
    #[cfg(test)]
    return platform::clock() - SLOW.get();
    #[cfg(not(test))]
    platform::clock()
}

impl Review {
    fn validate(path: &Path) -> Result<()> {
        ensure!(path.is_absolute(), Refused::NotAbsolute);
        ensure!(
            path.file_name().is_some()
                && path.components().all(|part| part != Component::ParentDir)
                && path
                    .to_str()
                    .is_some_and(|p| !p.chars().any(|c| c.is_control()
                        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))),
            Refused::Unsupported
        );
        for part in path.components() {
            let name = part.as_os_str().to_str().unwrap();
            ensure!(
                !EXCLUDED.iter().any(|&excluded| name == excluded
                    || cfg!(target_os = "macos") && name.eq_ignore_ascii_case(excluded)),
                Refused::Excluded
            );
        }
        Ok(())
    }

    pub fn prepare(path: &Path) -> Result<Self> {
        Self::prepare_outside(path, None)
    }

    pub fn prepare_outside(path: &Path, library: Option<&Path>) -> Result<Self> {
        let started = Instant::now();
        loop {
            let now = clock();
            let review = Self::inspect(path, library)?;
            let (settled, last) = review
                .rules
                .iter()
                .chain(&review.sources)
                .filter_map(|input| Some((input.stamp.as_ref()?.settled(), input.name)))
                .max()
                .unwrap_or_default();
            if settled <= now {
                return Ok(review);
            }
            // A file that changes right now is at most two seconds ahead.
            ensure!(
                settled <= now + Duration::from_secs(3),
                Refused::Future(last)
            );
            ensure!(
                started.elapsed() < Duration::from_secs(3),
                Refused::Changing
            );
            std::thread::sleep((settled - now).min(Duration::from_millis(100)));
        }
    }

    fn inspect(path: &Path, library: Option<&Path>) -> Result<Self> {
        Self::validate(path)?;
        let (root, identity, handle) = platform::root(path.components().collect())?;
        Self::validate(&root)?;
        if let Some(library) = library {
            ensure!(
                !library.starts_with(&root) && !root.starts_with(library),
                Refused::Library
            );
        }
        let rules: Vec<_> = RULES
            .into_iter()
            .map(|name| inspect(&handle, name))
            .filter(|rule| rule.unavailable != Some(MISSING))
            .collect();
        ensure!(
            rules.iter().all(|rule| rule.unavailable.is_none()),
            Refused::Rules
        );
        let sources = SOURCES
            .into_iter()
            .map(|name| inspect(&handle, name))
            .collect();
        Ok(Self {
            root,
            identity,
            handle,
            rules,
            sources,
        })
    }

    fn recheck(&self) -> Result<()> {
        let current = Self::inspect(&self.root, None)?;
        ensure!(
            current.root == self.root
                && current.identity == self.identity
                && current.rules == self.rules
                && current.sources == self.sources,
            "Review changed"
        );
        Ok(())
    }

    pub fn accepts(&self, names: &[String]) -> bool {
        !names.is_empty()
            && names.iter().enumerate().all(|(i, name)| {
                !names[..i].contains(name)
                    && self
                        .sources
                        .iter()
                        .any(|s| s.name == name && s.unavailable.is_none())
            })
    }

    #[cfg(test)]
    pub fn read(&self, names: &[String]) -> Result<Snapshot> {
        self.read_checked(names, None, || true)
    }

    pub fn read_checked(
        &self,
        names: &[String],
        expected: Option<&[Rule]>,
        allowed: impl Fn() -> bool,
    ) -> Result<Snapshot> {
        ensure!(self.accepts(names), "Invalid selection");
        self.recheck()?;
        if let Some(expected) = expected {
            ensure!(
                self.rules
                    .iter()
                    .map(|r| r.name)
                    .eq(expected.iter().map(|r| r.name.as_str())),
                "Ignore files changed"
            );
        }
        let mut rules = Vec::new();
        let mut ignored = GitignoreBuilder::new("");
        let read = |input: &Input| {
            ensure!(allowed(), "Read stopped");
            self.recheck()?;
            input.read(&self.handle)
        };
        for rule in &self.rules {
            let bytes = read(rule)?;
            let rule = Rule {
                name: rule.name.into(),
                digest: Sha256::digest(&bytes)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect(),
            };
            ensure!(
                expected.is_none_or(|e| e[rules.len()] == rule),
                "Ignore policy changed"
            );
            rules.push(rule);
            let text = str::from_utf8(&bytes).map_err(|_| Refused::Rules)?;
            ensure!(!text.contains('\0'), Refused::Rules);
            for line in text.trim_start_matches('\u{feff}').lines() {
                if !line.starts_with('!') {
                    for folded in [false, true] {
                        ignored
                            .case_insensitive(folded)?
                            .add_line(None, line)
                            .map_err(|_| Refused::Rules)?;
                    }
                }
            }
        }
        let ignored = ignored.build().map_err(|_| Refused::Rules)?;
        let mut snapshot = Snapshot::default();
        for source in &self.sources {
            let name = source.name;
            if source.unavailable == Some(MISSING) {
                continue;
            }
            let reason = if let Some(reason) = source.unavailable {
                reason
            } else if !names.iter().any(|n| n == name) {
                "not selected"
            } else if ignored.matched(name, false).is_ignore() {
                "ignored"
            } else if let Err(reason) = snapshot.add(name, &read(source)?) {
                reason
            } else {
                continue;
            };
            snapshot.skipped.push(format!("{name}: {reason}"));
        }
        self.recheck()?;
        snapshot.rules = rules;
        Ok(snapshot)
    }
}
