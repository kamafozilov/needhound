use needhound::GitHubRevision;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha1::{Digest, Sha1};

use crate::summary::{LIMIT, SOURCES, Snapshot};

#[cfg(test)]
pub mod tests;

pub use crate::public::Error;
use crate::public::{Endpoint, Result, anonymous};

const MISSING: &str = "Not in this repository";

type Fetch = dyn Fn(&str, bool) -> Result<Vec<u8>> + Send + Sync;

#[derive(Serialize)]
pub struct Target {
    pub(crate) repository: String,
    #[serde(skip)]
    fetch: Box<Fetch>,
}

fn segment(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn object_id(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn repository(name: &str) -> bool {
    name.split_once('/').is_some_and(|(owner, repo)| {
        !owner.is_empty()
            && owner.len() <= 39
            && !owner.starts_with('-')
            && !owner.ends_with('-')
            && owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && repo.len() <= 100
            && segment(repo)
    })
}

impl Target {
    pub fn new(input: &str) -> anyhow::Result<Self> {
        let name = input.strip_prefix("https://github.com/").unwrap_or(input);
        anyhow::ensure!(
            repository(name),
            "Use owner/repo or https://github.com/owner/repo without credentials or extra paths"
        );
        let read = anonymous();
        let fetch = move |path: &str, raw: bool| {
            read(
                if raw {
                    Endpoint::Blob
                } else {
                    Endpoint::GitHub
                },
                path,
            )
        };
        Ok(Self {
            repository: name.into(),
            fetch: Box::new(fetch),
        })
    }

    fn metadata<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        serde_json::from_slice(&(self.fetch)(path, false)?).map_err(|_| Error::Invalid)
    }

    pub fn check(self) -> Result<Review> {
        self.check_with(None, || true)
    }

    pub fn check_with(
        self,
        expected: Option<(i64, &str)>,
        allowed: impl Fn() -> bool,
    ) -> Result<Review> {
        if !allowed() {
            return Err(Error::Unavailable);
        }
        let started = std::time::SystemTime::now();
        let repo: Repository = self.metadata(&format!("/repos/{}", self.repository))?;
        if repo.private || repo.visibility != "public" {
            return Err(Error::NotPublic);
        }
        let branch = repo.default_branch;
        if repo.id <= 0
            || !repo.full_name.eq_ignore_ascii_case(&self.repository)
            || expected.is_some_and(|(id, name)| {
                id != repo.id || repo.full_name != self.repository || name != branch
            })
            || branch.len() > 128
            || !segment(&branch)
        {
            return Err(Error::Invalid);
        }
        let base = format!("/repositories/{}", repo.id);
        if !allowed() {
            return Err(Error::Unavailable);
        }
        let head: Branch = self.metadata(&format!("{base}/branches/{branch}"))?;
        let commit = head.commit.sha;
        let tree_id = head.commit.commit.tree.sha;
        if head.name != branch || !object_id(&commit) || !object_id(&tree_id) {
            return Err(Error::Invalid);
        }
        if !allowed() {
            return Err(Error::Unavailable);
        }
        let tree: Tree = self.metadata(&format!("{base}/git/trees/{tree_id}"))?;
        if tree.truncated || tree.sha != tree_id {
            return Err(Error::Invalid);
        }
        let mut sources = Vec::new();
        for name in SOURCES {
            let mut entries = tree.tree.iter().filter(|entry| entry.path == name);
            let Some(entry) = entries.next() else {
                sources.push(Source {
                    name,
                    unavailable: Some(MISSING),
                    size: None,
                    sha: String::new(),
                });
                continue;
            };
            if entries.next().is_some() || !object_id(&entry.sha) {
                return Err(Error::Invalid);
            }
            let normal =
                entry.r#type == "blob" && matches!(entry.mode.as_str(), "100644" | "100755");
            let unavailable = match entry.size {
                _ if entry.mode == "120000" => Some("A link to another file"),
                Some(1..=LIMIT) if normal => None,
                Some(0) if normal => Some("Empty"),
                Some(_) if normal => Some("Larger than 64 KB"),
                _ => Some("Not a normal file"),
            };
            sources.push(Source {
                name,
                unavailable,
                size: entry.size,
                sha: entry.sha.clone(),
            });
        }
        Ok(Review {
            started,
            github: GitHubRevision {
                repository_id: repo.id,
                repository: repo.full_name,
                commit,
            },
            branch,
            sources,
            fetch: self.fetch,
        })
    }
}

#[derive(Deserialize)]
struct Repository {
    id: i64,
    full_name: String,
    private: bool,
    visibility: String,
    default_branch: String,
}

#[derive(Deserialize)]
struct Branch {
    name: String,
    commit: Commit,
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
    commit: Details,
}

#[derive(Deserialize)]
struct Details {
    tree: Object,
}

#[derive(Deserialize)]
struct Object {
    sha: String,
}

#[derive(Deserialize)]
struct Tree {
    sha: String,
    truncated: bool,
    tree: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    mode: String,
    r#type: String,
    size: Option<u64>,
    sha: String,
}

#[derive(Serialize)]
struct Source {
    name: &'static str,
    #[serde(serialize_with = "crate::summary::reason")]
    unavailable: Option<&'static str>,
    size: Option<u64>,
    #[serde(skip)]
    sha: String,
}

#[derive(Serialize)]
pub struct Review {
    #[serde(skip)]
    pub started: std::time::SystemTime,
    pub github: GitHubRevision,
    pub branch: String,
    sources: Vec<Source>,
    #[serde(skip)]
    fetch: Box<Fetch>,
}

impl Review {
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
        self.read_checked(names, || true)
    }

    pub fn read_checked(&self, names: &[String], allowed: impl Fn() -> bool) -> Result<Snapshot> {
        if !self.accepts(names) {
            return Err(Error::Invalid);
        }
        let mut snapshot = Snapshot::default();
        for source in &self.sources {
            let name = source.name;
            if source.unavailable == Some(MISSING) {
                continue;
            }
            if !names.iter().any(|n| n == name) {
                let reason = source.unavailable.unwrap_or("not selected");
                snapshot.skipped.push(format!("{name}: {reason}"));
                continue;
            }
            let path = format!(
                "/repositories/{}/git/blobs/{}",
                self.github.repository_id, source.sha
            );
            if !allowed() {
                return Err(Error::Unavailable);
            }
            let bytes = (self.fetch)(&path, true)?;
            let hash = Sha1::new()
                .chain_update(format!("blob {}\0", bytes.len()))
                .chain_update(&bytes)
                .finalize();
            if source.size != Some(bytes.len() as u64)
                || hash.iter().map(|b| format!("{b:02x}")).collect::<String>() != source.sha
            {
                return Err(Error::Invalid);
            }
            if let Err(reason) = snapshot.add(name, &bytes) {
                snapshot.skipped.push(format!("{name}: {reason}"));
            }
        }
        Ok(snapshot)
    }
}
