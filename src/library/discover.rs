use super::*;
use crate::packet::TargetKind;

mod analysis;
pub use analysis::{Analysis, Assessment, Candidate, Citation, Reply, Reviewed, Selection};

pub const GITHUB_HOST: &str = "api.github.com";
pub const ISSUES_PATH: &str = "/search/issues";
pub const ISSUE_LIMIT: usize = 10;
pub const ASK_HOST: &str = "hn.algolia.com";
pub const ASK_PATH: &str = "/api/v1/search";
pub const ASK_LIMIT: usize = 20;

/// What Activity says about a search: the words, and each service that they went to.
pub fn sent(topic: &str, services: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "left":services.join(" and "), "what":format!("The words “{topic}”")
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicScope {
    pub topic: String,
    pub github: String,
    pub query: String,
    pub ask: String,
    pub words: String,
}

impl PublicScope {
    pub fn new(topic: &str) -> Result<Self> {
        ensure!(
            topic.len() <= 64
                && topic.bytes().any(|b| b.is_ascii_alphanumeric())
                && topic
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" -".contains(&b))
                && topic.trim() == topic
                && !topic.contains("  "),
            Refusal::invalid(
                "topic",
                "Use up to 64 letters, digits, spaces and hyphens from the English alphabet."
            )
        );
        // A hyphen in front of a word would ask the service for posts without that word.
        let words = topic
            .split(' ')
            .map(|word| word.trim_matches('-'))
            .filter(|word| !word.is_empty());
        Ok(Self {
            topic: topic.into(),
            github: format!("{GITHUB_HOST}{ISSUES_PATH} · best {ISSUE_LIMIT} matches"),
            query: format!("\"{topic}\" is:issue is:open is:public in:title,body"),
            ask: format!("{ASK_HOST}{ASK_PATH} · best {ASK_LIMIT} Ask HN matches"),
            words: words.collect::<Vec<_>>().join(" "),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub id: String,
    pub url: String,
    pub published: String,
    pub title: String,
    pub excerpt: String,
    pub digest: String,
}

#[derive(Serialize, Deserialize)]
pub struct Page {
    pub checked: String,
    pub error: Option<String>,
    pub reports: Vec<Report>,
    /// The IDs of reports that one person wrote. The name of that person is not kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<Vec<String>>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Collection {
    pub ask: Option<Page>,
    pub github: Option<Page>,
}

#[derive(Deserialize)]
struct StoredCollection {
    #[serde(flatten)]
    pages: Collection,
    #[serde(default)]
    changed: Vec<String>,
}

impl Collection {
    pub fn needs(page: &Option<Page>) -> bool {
        page.as_ref().is_none_or(|p| p.error.is_some())
    }

    pub(super) fn reports(&self) -> impl Iterator<Item = &Report> {
        self.ask.iter().chain(&self.github).flat_map(|p| &p.reports)
    }

    pub fn leads(&self) -> Vec<Vec<&Report>> {
        let mut groups: Vec<Vec<&Report>> = vec![];
        let pages = || self.ask.iter().chain(&self.github);
        let one_person = |a: &Report, b: &Report| {
            pages()
                .flat_map(|page| &page.people)
                .any(|ids| ids.contains(&a.id) && ids.contains(&b.id))
        };
        for report in self.reports() {
            let mut group = vec![report];
            let linked = |a: &Report, b: &Report| {
                a.excerpt
                    .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>' | '#'))
                    .any(|word| {
                        word.trim_end_matches([',', '.'])
                            .eq_ignore_ascii_case(&b.url)
                    })
            };
            for i in (0..groups.len()).rev() {
                if groups[i].iter().any(|other| {
                    other.url.eq_ignore_ascii_case(&report.url)
                        || other.digest == report.digest
                        || (!report.excerpt.is_empty()
                            && other.excerpt.eq_ignore_ascii_case(&report.excerpt))
                        || linked(report, other)
                        || linked(other, report)
                        || one_person(report, other)
                }) {
                    group.extend(groups.remove(i));
                }
            }
            group.sort_by_key(|r| (&r.published, &r.id));
            groups.push(group);
        }
        groups.sort_by_key(|g| std::cmp::Reverse(&g[0].published));
        groups
    }
}

/// Why the newest search has no end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unfinished {
    Stopped,
    Interrupted,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Finished {
    pub github: bool,
    pub ask: bool,
}

#[derive(Default)]
pub struct Search {
    pub revision: i64,
    pub partial: Option<Collection>,
    pub complete: Option<Collection>,
    pub unchanged: bool,
    pub changed: Vec<String>,
}

impl Search {
    /// The sources that the newest search can keep.
    pub fn finished(&self) -> Finished {
        let kept = |page: fn(&Collection) -> &Option<Page>| {
            self.partial
                .as_ref()
                .is_some_and(|p| !Collection::needs(page(p)))
        };
        Finished {
            github: kept(|p| &p.github),
            ask: kept(|p| &p.ask),
        }
    }
}

impl Library {
    pub fn topics(&self) -> Result<Vec<String>> {
        Ok(self
            .db
            .prepare("SELECT topic FROM discover ORDER BY rowid DESC")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn topic_list(&self) -> Result<Vec<serde_json::Value>> {
        let mut list = Vec::new();
        for topic in self.topics()? {
            let search = self.search(&topic)?;
            let analyses = self.analyses(&topic, &search)?;
            let proposals = search.proposals(&topic, &analyses)?;
            let schedule = self.schedule(&topic)?;
            let unfinished = self.unfinished_search(&topic, &search)?.is_some();
            let finished = search.finished();
            let last = search
                .partial
                .as_ref()
                .filter(|_| finished.github || finished.ask || search.complete.is_none())
                .or(search.complete.as_ref());
            let checked = last.and_then(|c| c.github.as_ref().or(c.ask.as_ref()));
            let failed = |page: &Option<Page>| page.as_ref().is_some_and(|p| p.error.is_some());
            let failed = search.partial.as_ref().map_or(vec![], |p| {
                [("GitHub", &p.github), ("Ask HN", &p.ask)]
                    .iter()
                    .filter(|(_, page)| failed(page))
                    .map(|(name, _)| *name)
                    .collect()
            });
            list.push(serde_json::json!({
                "topic":topic, "checked":checked.map(|page| &page.checked),
                "leads":last.map_or(0, |c| c.leads().len()), "analyses":analyses.len(),
                "proposals":proposals.len(), "unchanged":search.unchanged,
                "partial":search.partial.is_some(), "failed":failed, "unfinished":unfinished,
                "scheduled":matches!(schedule.mode, super::schedule::Mode::ReviewFirst { .. }),
                "pending":schedule.pending
            }));
        }
        Ok(list)
    }

    pub fn search(&self, topic: &str) -> Result<Search> {
        let mut query = self.db.prepare(
            "SELECT revision, partial, complete, unchanged FROM discover WHERE topic = ?1",
        )?;
        let mut rows = query.query([topic])?;
        let Some(row) = rows.next()? else {
            return Ok(Search::default());
        };
        let (complete, changed) = row
            .get::<_, Option<String>>(2)?
            .map(|s| serde_json::from_str::<StoredCollection>(&s))
            .transpose()?
            .map(|saved| (Some(saved.pages), saved.changed))
            .unwrap_or_default();
        Ok(Search {
            revision: row.get(0)?,
            partial: row
                .get::<_, Option<String>>(1)?
                .map(|s| serde_json::from_str(&s))
                .transpose()?,
            complete,
            unchanged: row.get(3)?,
            changed,
        })
    }

    pub fn unfinished_search(&self, topic: &str, search: &Search) -> Result<Option<Unfinished>> {
        let state: Option<String> = self
            .db
            .query_row("SELECT state FROM searches WHERE topic=?1", [topic], |r| {
                r.get(0)
            })
            .optional()?;
        // Searches from before version 13 left only a missing page.
        let open = |p: &Collection| p.github.is_none() || p.ask.is_none();
        Ok(match state.as_deref() {
            Some("stopped") => Some(Unfinished::Stopped),
            Some(_) => Some(Unfinished::Interrupted),
            None if search.partial.as_ref().is_some_and(open) => Some(Unfinished::Interrupted),
            None => None,
        })
    }

    /// Saves that a search starts, before its first request. Returns its event.
    pub fn begin_search(
        &self,
        topic: &str,
        revision: i64,
        pages: &Collection,
        out: Option<&serde_json::Value>,
        now: i64,
    ) -> Result<i64> {
        let tx = rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        ensure!(!self.schedule(topic)?.pending, Refusal::PendingReview);
        // Until a source finishes, the last complete search stays as it is.
        let nothing = pages.github.is_none() && pages.ask.is_none();
        let kept = nothing
            && tx.execute(
                "UPDATE discover SET revision=revision+1, partial=NULL
                 WHERE topic=?1 AND revision=?2 AND complete IS NOT NULL",
                params![topic, revision],
            )? == 1;
        if !kept {
            Self::save_search(&tx, topic, revision, pages)?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO searches (topic, state, updated) VALUES (?1, 'running', ?2)",
            params![topic, now],
        )?;
        let event = self.begin_event("search", (TargetKind::Topic, topic), out, now)?;
        tx.commit()?;
        Ok(event)
    }

    pub fn stop_search(&self, topic: &str, event: i64, now: i64) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE searches SET state='stopped', updated=?2 WHERE topic=?1",
            params![topic, now],
        )?;
        let text = match self.search(topic)?.finished() {
            Finished { github: true, .. } => "You stopped it. GitHub had finished",
            Finished { ask: true, .. } => "You stopped it. Ask HN had finished",
            _ => "You stopped it before a source finished",
        };
        self.end_event(event, "stopped", text, now)?;
        tx.commit()?;
        Ok(())
    }

    pub fn checkpoint(
        &mut self,
        topic: &str,
        revision: i64,
        collection: &Collection,
    ) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        ensure!(!self.schedule(topic)?.pending, Refusal::PendingReview);
        Self::save_search(&tx, topic, revision, collection)?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn save_search(
        tx: &Connection,
        topic: &str,
        revision: i64,
        collection: &Collection,
    ) -> Result<()> {
        let previous: Option<(i64, Option<String>)> = tx
            .query_row(
                "SELECT revision, complete FROM discover WHERE topic = ?1",
                [topic],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (current, complete) = previous.unwrap_or_default();
        ensure!(revision == current, Refusal::Stale);
        let (partial, complete, unchanged) =
            if Collection::needs(&collection.ask) || Collection::needs(&collection.github) {
                (Some(serde_json::to_string(collection)?), complete, false)
            } else {
                let prior = complete
                    .as_deref()
                    .map(serde_json::from_str::<StoredCollection>)
                    .transpose()?;
                let unchanged = prior
                    .as_ref()
                    .is_some_and(|old| old.pages.reports().eq(collection.reports()));
                let mut snapshot = serde_json::to_value(collection)?;
                if let Some(old) = prior {
                    let changed = if unchanged {
                        old.changed
                    } else {
                        collection
                            .reports()
                            .filter(|r| {
                                !old.pages.reports().any(|o| {
                                    o.digest == r.digest
                                        || (!r.excerpt.is_empty()
                                            && o.excerpt.eq_ignore_ascii_case(&r.excerpt))
                                })
                            })
                            .map(|r| r.id.clone())
                            .collect::<Vec<_>>()
                    };
                    snapshot["changed"] = serde_json::json!(changed);
                }
                if !unchanged {
                    tx.execute(
                        "UPDATE schedules SET dismissed='[]' WHERE kind='discover' AND target=?1",
                        [topic],
                    )?;
                }
                (None, Some(serde_json::to_string(&snapshot)?), unchanged)
            };
        tx.execute(
            "INSERT OR REPLACE INTO discover (topic, revision, partial, complete, unchanged)
             VALUES (?1, ?2, json_set(?3,'$.updated',CURRENT_TIMESTAMP), ?4, ?5)",
            params![topic, revision + 1, partial, complete, unchanged],
        )?;
        if collection.ask.is_some() && collection.github.is_some() {
            tx.execute("DELETE FROM searches WHERE topic=?1", [topic])?;
        }
        Ok(())
    }
}
