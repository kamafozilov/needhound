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
use rustix::io::Errno;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::summary::{LIMIT, SOURCES, Snapshot};
#[cfg_attr(target_os = "linux", path = "local/linux.rs")]
#[cfg_attr(target_os = "macos", path = "local/darwin.rs")]
mod platform;
#[cfg(test)]
mod tests;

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
        ensure!(
            m.is_file() && m.nlink() == 1 && m.len() <= LIMIT,
            "Unsafe input"
        );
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
    unavailable: bool,
}

fn inspect(root: &File, name: &'static str) -> Option<Input> {
    let stamp = match platform::pin(root, name) {
        Ok(file) => Stamp::checked(&file).ok(),
        Err(Errno::NOENT) => return None,
        Err(_) => None,
    };
    Some(Input {
        name,
        unavailable: stamp.is_none(),
        stamp,
    })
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
            let now = platform::clock();
            let review = Self::inspect(path, library)?;
            let settled = review
                .rules
                .iter()
                .chain(&review.sources)
                .filter_map(|input| input.stamp.as_ref())
                .map(Stamp::settled)
                .max()
                .unwrap_or_default();
            if settled <= now {
                return Ok(review);
            }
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
            .filter_map(|name| inspect(&handle, name))
            .collect();
        ensure!(rules.iter().all(|r| !r.unavailable), Refused::Rules);
        let sources = SOURCES
            .into_iter()
            .filter_map(|name| inspect(&handle, name))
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
                        .any(|s| s.name == name && !s.unavailable)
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
            let text = str::from_utf8(&bytes)?.trim_start_matches('\u{feff}');
            ensure!(!text.contains('\0'), "Invalid ignore rules");
            for line in text.lines() {
                if !line.starts_with('!') {
                    ignored.case_insensitive(false)?.add_line(None, line)?;
                    ignored.case_insensitive(true)?.add_line(None, line)?;
                }
            }
        }
        let ignored = ignored.build()?;
        let mut snapshot = Snapshot::default();
        for source in &self.sources {
            let name = source.name;
            let reason = if source.unavailable {
                "unsafe or over 64 KiB"
            } else if !names.iter().any(|n| n == name) {
                "not selected"
            } else if ignored.matched(name, false).is_ignore() {
                "ignored"
            } else if snapshot.add(name, &read(source)?) {
                continue;
            } else {
                "empty, binary or invalid format"
            };
            snapshot.skipped.push(format!("{name}: {reason}"));
        }
        self.recheck()?;
        snapshot.rules = rules;
        Ok(snapshot)
    }
}
