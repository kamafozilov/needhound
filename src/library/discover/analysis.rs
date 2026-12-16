use super::*;
use sha2::{Digest, Sha256};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub topic: String,
    pub revision: i64,
    pub ids: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Reviewed {
    selection: Selection,
    ask_checked: String,
    github_checked: String,
    reports: Vec<Report>,
}

impl Selection {
    fn review(mut self, search: &Search) -> Result<Reviewed> {
        ensure!(
            self.revision == search.revision && search.partial.is_none(),
            "Refresh the search"
        );
        let collection = search.complete.as_ref().context("Incomplete search")?;
        ensure!(
            (1..=3).contains(&self.ids.len()),
            "Select up to three reports"
        );
        self.ids.sort();
        let mut reports = Vec::new();
        for group in collection.leads() {
            let mut selected = group.iter().filter(|r| self.ids.contains(&r.id));
            if let Some(report) = selected.next() {
                ensure!(selected.next().is_none(), "One report per lead");
                reports.push((*report).clone());
            }
        }
        reports.sort_by(|a, b| a.id.cmp(&b.id));
        ensure!(
            reports.iter().map(|r| &r.id).eq(&self.ids),
            "Unknown or repeated report"
        );
        Ok(Reviewed {
            selection: self,
            ask_checked: collection
                .ask
                .as_ref()
                .context("Missing Ask HN")?
                .checked
                .clone(),
            github_checked: collection
                .github
                .as_ref()
                .context("Missing GitHub")?
                .checked
                .clone(),
            reports,
        })
    }
}

impl Reviewed {
    pub(in crate::library) fn matches(&self, search: &Search) -> bool {
        let mut selection = self.selection.clone();
        selection.revision = search.revision;
        selection
            .review(search)
            .is_ok_and(|fresh| fresh.reports == self.reports)
    }

    pub(in crate::library) fn cited(self, reply: Reply) -> Result<Vec<Report>> {
        let Reply::Candidate {
            reports,
            comparison,
            ..
        } = reply
        else {
            anyhow::bail!("Missing candidate");
        };
        Ok(self
            .reports
            .into_iter()
            .filter(|r| comparison.id == r.id || reports.iter().any(|c| c.id == r.id))
            .collect())
    }

    pub fn packet(&self) -> serde_json::Value {
        use serde_json::json;
        let reports: Vec<_> = self
            .reports
            .iter()
            .map(|r| {
                json!({
                    "id":r.id, "published":r.published, "title":r.title, "excerpt":r.excerpt
                })
            })
            .collect();
        json!({"topic":self.selection.topic, "reports":reports})
    }

    fn fingerprint(&self) -> Result<[u8; 32]> {
        Ok(Sha256::digest(serde_json::to_vec(&(
            "discover-v1",
            &self.selection.topic,
            &self.reports,
        ))?)
        .into())
    }

    fn current(&self, db: &Connection) -> Result<bool> {
        let complete: Option<String> = db
            .query_row(
                "SELECT complete FROM discover WHERE topic=?1 AND revision=?2 AND partial IS NULL",
                params![self.selection.topic, self.selection.revision],
                |row| row.get(0),
            )
            .optional()?;
        let Some(snapshot) = complete else {
            return Ok(false);
        };
        let search = Search {
            revision: self.selection.revision,
            complete: Some(serde_json::from_str(&snapshot)?),
            ..Search::default()
        };
        Ok(self.selection.clone().review(&search)?.reports == self.reports)
    }

    pub fn active(&self, library: &Library) -> bool {
        self.current(&library.db).unwrap_or(false)
    }

    fn verify(&self, citation: &Citation) -> Result<()> {
        validate_text(&citation.quote, 1600)?;
        let report = self
            .reports
            .iter()
            .find(|r| r.id == citation.id)
            .context("Unknown citation")?;
        ensure!(
            report.excerpt.contains(&citation.quote) || report.title.contains(&citation.quote),
            "Passage not found"
        );
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    id: String,
    quote: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Candidate {
        title: String,
        need: String,
        proposal: String,
        reports: Box<[Citation; 2]>,
        alternative: String,
        comparison: Citation,
        existing_capability: String,
        gap: String,
    },
    InsufficientEvidence {
        reason: String,
    },
}

impl Reply {
    fn validate(&self, reviewed: &Reviewed) -> Result<()> {
        match self {
            Self::InsufficientEvidence { reason } => validate_text(reason, 1024),
            Self::Candidate {
                title,
                need,
                proposal,
                reports,
                alternative,
                comparison,
                existing_capability,
                gap,
            } => {
                validate_text(title, 160)?;
                validate_text(alternative, 160)?;
                for value in [need, proposal, existing_capability, gap] {
                    validate_text(value, 1024)?;
                }
                for citation in [&reports[0], &reports[1], comparison] {
                    reviewed.verify(citation)?;
                }
                ensure!(
                    reports.iter().all(|r| r.id != comparison.id || r.quote.trim() != comparison.quote.trim()),
                    "Cite a distinct comparison passage"
                );
                ensure!(
                    reports[0].id != reports[1].id
                        && reports[0].quote.trim().to_lowercase()
                            != reports[1].quote.trim().to_lowercase(),
                    "Need two accounts"
                );
                Ok(())
            }
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Assessment {
    Supported {
        independent: bool,
        same_need: bool,
        gap_confirmed: bool,
        source: String,
        observation: String,
    },
    Solved {
        source: String,
        observation: String,
    },
    InsufficientEvidence {
        reason: String,
    },
}

impl Assessment {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Supported {
                independent: true,
                same_need: true,
                gap_confirmed: true,
                source,
                observation,
            }
            | Self::Solved {
                source,
                observation,
            } => {
                validate_text(source, 512)?;
                validate_text(observation, 1024)
            }
            Self::InsufficientEvidence { reason } => validate_text(reason, 1024),
            _ => anyhow::bail!("Incomplete review"),
        }
    }
}

#[derive(Serialize)]
pub struct Analysis {
    pub reference: String,
    reviewed: Reviewed,
    reply: Reply,
    received: String,
    assessment: Option<Assessment>,
    pub(crate) assessed: Option<String>,
    pub idea_id: Option<String>,
    pub current: bool,
    #[serde(skip)]
    pub(in crate::library) snapshot_id: Option<String>,
    #[serde(skip)]
    pub(in crate::library) idea_revision: Option<i64>,
    #[serde(skip)]
    pub(in crate::library) latest: bool,
}

#[derive(Debug)]
pub struct ConflictingReply;

impl std::fmt::Display for ConflictingReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Conflicting reply")
    }
}

impl Library {
    pub fn discover_decision(&self, reference: &str) -> Result<Option<String>> {
        let id: Option<String> = self
            .db
            .query_row(
                "SELECT v.idea_id FROM discover_analyses a JOIN idea_versions v ON v.snapshot_id=a.idea_id
                 WHERE reference=?1 AND v.idea_id IS NOT NULL",
                [reference],
                |r| r.get(0),
            )
            .optional()?;
        id.map(|id| self.decision(&id)).transpose()
    }

    pub fn review_reports(&self, selection: Selection) -> Result<Reviewed> {
        let search = self.search(&selection.topic)?;
        selection.review(&search)
    }

    pub fn previous_analysis(&self, reviewed: &Reviewed) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT reference FROM discover_analyses WHERE topic=?1 AND fingerprint=?2",
                params![reviewed.selection.topic, reviewed.fingerprint()?],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn analyses(&self, topic: &str, search: &Search) -> Result<Vec<Analysis>> {
        let mut statement = self.db.prepare(
            "SELECT reference, reviewed, reply, received, assessment, assessed, v.idea_id,
                    a.idea_id, v.revision, coalesce(v.is_current,0)
             FROM discover_analyses a LEFT JOIN idea_versions v ON v.snapshot_id=a.idea_id
             WHERE topic=?1 ORDER BY a.rowid DESC",
        )?;
        let mut rows = statement.query([topic])?;
        let mut results = Vec::new();
        while let Some(row) = rows.next()? {
            let reviewed: Reviewed = serde_json::from_str(&row.get::<_, String>(1)?)?;
            let current = reviewed.matches(search);
            results.push(Analysis {
                reference: row.get(0)?,
                reviewed,
                reply: serde_json::from_str(&row.get::<_, String>(2)?)?,
                received: row.get(3)?,
                assessment: row
                    .get::<_, Option<String>>(4)?
                    .map(|s| serde_json::from_str(&s))
                    .transpose()?,
                assessed: row.get(5)?,
                idea_id: row.get(6)?,
                snapshot_id: row.get(7)?,
                idea_revision: row.get(8)?,
                latest: row.get(9)?,
                current,
            });
        }
        Ok(results)
    }

    pub fn receive_analysis<G>(
        &mut self,
        reviewed: &Reviewed,
        reply: Reply,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<String> {
        reply.validate(reviewed)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Exclusive)?;
        ensure!(reviewed.current(&tx)?, "Search changed");
        let fingerprint = reviewed.fingerprint()?;
        let response = serde_json::to_string(&reply)?;
        tx.execute(
            "INSERT INTO discover_analyses(topic, fingerprint, reviewed, reply)
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT(topic, fingerprint) DO NOTHING",
            params![
                reviewed.selection.topic,
                fingerprint,
                serde_json::to_string(reviewed)?,
                response
            ],
        )?;
        let reference = tx.query_row(
            "SELECT reference FROM discover_analyses WHERE topic=?1 AND fingerprint=?2 AND reply=?3",
            params![reviewed.selection.topic, fingerprint, response], |row| row.get(0),
        ).optional()?.context(ConflictingReply)?;
        let _grant = authorize()?;
        tx.commit()?;
        Ok(reference)
    }

    pub fn assess(
        &mut self,
        topic: &str,
        revision: i64,
        reference: &str,
        assessment: Assessment,
    ) -> Result<()> {
        assessment.validate()?;
        let search = self.search(topic)?;
        ensure!(search.revision == revision, "Stale review");
        let result = self
            .analyses(topic, &search)?
            .into_iter()
            .find(|a| {
                a.reference == reference && a.current && matches!(a.reply, Reply::Candidate { .. })
            })
            .context("No matching candidate")?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changes = tx.execute(
            "UPDATE discover_analyses SET assessment=?1, assessed=CURRENT_TIMESTAMP,
             idea_id=CASE WHEN ?2 THEN lower(hex(randomblob(16))) END
             WHERE reference=?3 AND assessment IS NULL
             AND EXISTS(SELECT 1 FROM discover WHERE topic=?4 AND revision=?5)",
            params![
                serde_json::to_string(&assessment)?,
                matches!(assessment, Assessment::Supported { .. }),
                result.reference,
                topic,
                revision
            ],
        )?;
        ensure!(changes == 1, "Stale review");
        if matches!(assessment, Assessment::Supported { .. }) {
            let id: String = tx.query_row(
                "SELECT idea_id FROM discover_analyses WHERE reference=?1",
                [reference],
                |r| r.get(0),
            )?;
            identity::queue(&tx, &id, None)?;
        }
        tx.commit()?;
        Ok(())
    }
}
