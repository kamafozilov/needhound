use std::time::Duration;

use needhound::GitHubRevision;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha1::{Digest, Sha1};

use crate::local::{LIMIT, SOURCES, Snapshot, summary};

#[cfg(test)]
pub mod tests;

#[derive(Debug, PartialEq)]
pub enum Error {
    NotPublic,
    Limited,
    Unavailable,
    Invalid,
}

type Result<T> = std::result::Result<T, Error>;
type Fetch = dyn Fn(&str, bool) -> Result<Vec<u8>> + Send + Sync;

#[derive(Serialize)]
pub struct Target {
    repository: String,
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

impl Target {
    pub fn new(input: &str) -> anyhow::Result<Self> {
        let name = input.strip_prefix("https://github.com/").unwrap_or(input);
        anyhow::ensure!(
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
            }),
            "Use owner/repo or https://github.com/owner/repo without credentials or extra paths"
        );
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(10)))
            .user_agent("NeedHound")
            .build()
            .new_agent();
        let fetch = move |path: &str, raw: bool| {
            let accept = if raw {
                "application/vnd.github.raw+json"
            } else {
                "application/vnd.github+json"
            };
            let mut response = agent
                .get(format!("https://api.github.com{path}"))
                .header("Accept", accept)
                .call()
                .map_err(|_| Error::Unavailable)?;
            match response.status().as_u16() {
                200 => response
                    .body_mut()
                    .with_config()
                    .limit(if raw { LIMIT } else { 512 * 1024 })
                    .read_to_vec()
                    .map_err(|_| Error::Unavailable),
                401 | 404 => Err(Error::NotPublic),
                403 | 429 => Err(Error::Limited),
                _ => Err(Error::Unavailable),
            }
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
        let repo: Repository = self.metadata(&format!("/repos/{}", self.repository))?;
        if repo.private || repo.visibility != "public" {
            return Err(Error::NotPublic);
        }
        let branch = repo.default_branch;
        if repo.id <= 0
            || !repo.full_name.eq_ignore_ascii_case(&self.repository)
            || branch.len() > 128
            || !segment(&branch)
        {
            return Err(Error::Invalid);
        }
        let base = format!("/repositories/{}", repo.id);
        let head: Branch = self.metadata(&format!("{base}/branches/{branch}"))?;
        let commit = head.commit.sha;
        let tree_id = head.commit.commit.tree.sha;
        if head.name != branch || !object_id(&commit) || !object_id(&tree_id) {
            return Err(Error::Invalid);
        }
        let tree: Tree = self.metadata(&format!("{base}/git/trees/{tree_id}"))?;
        if tree.truncated || tree.sha != tree_id {
            return Err(Error::Invalid);
        }
        let mut sources = Vec::new();
        for name in SOURCES {
            let mut entries = tree.tree.iter().filter(|entry| entry.path == name);
            let Some(entry) = entries.next() else {
                continue;
            };
            if entries.next().is_some() || !object_id(&entry.sha) {
                return Err(Error::Invalid);
            }
            let unavailable = entry.r#type != "blob"
                || !matches!(entry.mode.as_str(), "100644" | "100755")
                || !matches!(entry.size, Some(1..=LIMIT));
            sources.push(Source {
                name,
                unavailable,
                size: entry.size,
                sha: entry.sha.clone(),
            });
        }
        Ok(Review {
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
    unavailable: bool,
    size: Option<u64>,
    #[serde(skip)]
    sha: String,
}

#[derive(Serialize)]
pub struct Review {
    pub github: GitHubRevision,
    branch: String,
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
                        .any(|s| s.name == name && !s.unavailable)
            })
    }

    pub fn read(&self, names: &[String]) -> Result<Snapshot> {
        if !self.accepts(names) {
            return Err(Error::Invalid);
        }
        let mut used = vec![];
        let mut facts = vec![];
        let mut skipped = vec![];
        for source in &self.sources {
            let name = source.name;
            if !names.iter().any(|n| n == name) {
                let reason = if source.unavailable {
                    "unavailable"
                } else {
                    "not selected"
                };
                skipped.push(format!("{name}: {reason}"));
                continue;
            }
            let path = format!(
                "/repositories/{}/git/blobs/{}",
                self.github.repository_id, source.sha
            );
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
            facts.push(summary::extract(name, &bytes).ok_or(Error::Invalid)?);
            used.push(name);
        }
        Ok(Snapshot::new(used, facts, skipped))
    }
}
