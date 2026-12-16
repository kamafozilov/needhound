use std::{
    fs::File,
    io::Read,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use ignore::gitignore::GitignoreBuilder;
use needhound::schedule::Rule;
use rustix::{
    fs::{AtFlags, CWD, Mode, OFlags, ResolveFlags, StatxFlags, openat2, statx},
    io::Errno,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub(crate) mod summary;
#[cfg(test)]
mod tests;

pub(crate) const LIMIT: u64 = 64 * 1024;
const RULES: [&str; 3] = [".git/info/exclude", ".gitignore", ".ignore"];
pub(crate) const SOURCES: [&str; 4] = ["README.md", "Cargo.toml", "package.json", "pyproject.toml"];

fn check_ancestors(path: &Path) -> Result<()> {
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
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Stamp {
    device: u64,
    inode: u64,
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
            changed: (m.ctime(), m.ctime_nsec()),
            modified: (m.mtime(), m.mtime_nsec()),
            size: m.len(),
        })
    }
}

#[derive(Debug, PartialEq, Serialize)]
struct Input {
    name: &'static str,
    #[serde(skip)]
    stamp: Option<Stamp>,
    unavailable: bool,
}

fn pin(root: &File, name: &str) -> rustix::io::Result<File> {
    openat2(
        root,
        name,
        OFlags::PATH | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )
    .map(File::from)
}

fn inspect(root: &File, name: &'static str) -> Option<Input> {
    let stamp = match pin(root, name) {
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
        let handle = pin(root, self.name)?;
        ensure!(&Stamp::checked(&handle)? == stamp, "Input changed");
        let file = File::open(format!("/proc/self/fd/{}", handle.as_raw_fd()))?;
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

#[derive(Debug, PartialEq, Serialize)]
pub struct Review {
    pub root: PathBuf,
    #[serde(skip)]
    pub identity: String,
    rules: Vec<Input>,
    sources: Vec<Input>,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub used: Vec<String>,
    pub skipped: Vec<String>,
    pub facts: Vec<String>,
    pub draft: String,
    #[serde(skip)]
    pub rules: Vec<Rule>,
}

impl Review {
    pub fn prepare(path: &Path) -> Result<Self> {
        ensure!(
            path.is_absolute()
                && path.file_name().is_some()
                && path.components().all(|part| part != Component::ParentDir)
                && path
                    .to_str()
                    .is_some_and(|p| !p.chars().any(|c| c.is_control()
                        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))),
            "Choose an absolute project path without parent references or control characters"
        );
        for part in path.components() {
            ensure!(
                !matches!(
                    part.as_os_str().to_str(),
                    Some(".git" | ".needhound" | "node_modules" | "vendor" | ".venv" | "target")
                ),
                "Choose a project root, not a dependency or data directory"
            );
        }
        Ok(Self::inspect(&path.components().collect::<PathBuf>())?.0)
    }

    fn inspect(path: &Path) -> Result<(Self, File)> {
        check_ancestors(path)?;
        let root = File::from(
            openat2(
                CWD,
                path,
                OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
                ResolveFlags::NO_SYMLINKS,
            )
            .context("Cannot open project folder without following links")?,
        );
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
        let rules: Vec<_> = RULES
            .into_iter()
            .filter_map(|name| inspect(&root, name))
            .collect();
        ensure!(
            rules.iter().all(|r| !r.unavailable),
            "Cannot safely check project ignore rules"
        );
        let sources = SOURCES
            .into_iter()
            .filter_map(|name| inspect(&root, name))
            .collect();
        Ok((
            Self {
                root: path.to_owned(),
                identity,
                rules,
                sources,
            },
            root,
        ))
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
        let (current, root) = Self::inspect(&self.root)?;
        ensure!(&current == self, "Review changed");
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
            ensure!(&Self::inspect(&self.root)?.0 == self, "Review changed");
            input.read(&root)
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
        let mut used = vec![];
        let mut facts = vec![];
        let mut skipped = vec![];
        for source in &self.sources {
            let name = source.name;
            let reason = if source.unavailable {
                "unsafe or over 64 KiB"
            } else if !names.iter().any(|n| n == name) {
                "not selected"
            } else if ignored.matched(name, false).is_ignore() {
                "ignored"
            } else if let Some(fact) = summary::extract(name, &read(source)?) {
                used.push(name.to_owned());
                facts.push(fact);
                continue;
            } else {
                "empty, binary or invalid format"
            };
            skipped.push(format!("{name}: {reason}"));
        }
        ensure!(&Self::inspect(&self.root)?.0 == self, "Review changed");
        let mut snapshot = Snapshot::new(used, facts, skipped);
        snapshot.rules = rules;
        Ok(snapshot)
    }
}

impl Snapshot {
    pub fn new(used: Vec<String>, facts: Vec<String>, skipped: Vec<String>) -> Self {
        let draft = if facts.is_empty() {
            String::new()
        } else {
            format!(
                "Suggest one project improvement based on these observations. Compare it with an existing solution and explain the remaining gap. If evidence is insufficient, say what is missing.\n\n{}",
                facts.join("\n")
            )
        };
        Snapshot {
            used,
            skipped,
            facts,
            draft,
            rules: vec![],
        }
    }
}
