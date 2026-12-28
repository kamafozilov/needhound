use super::*;
use crate::packet::Placed;
use sha2::{Digest, Sha256};

mod proposals;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    question: Option<String>,
}

impl Selection {
    fn review(mut self, search: &Search) -> Result<Reviewed> {
        ensure!(
            self.revision == search.revision && search.partial.is_none(),
            Refusal::Stale
        );
        let collection = search.complete.as_ref().context(Refusal::Stale)?;
        ensure!(
            (1..=3).contains(&self.ids.len()),
            Refusal::invalid("ids", "Choose one to three reports.")
        );
        self.ids.sort();
        let mut reports = Vec::new();
        for group in collection.leads() {
            let mut selected = group.iter().filter(|r| self.ids.contains(&r.id));
            if let Some(report) = selected.next() {
                ensure!(
                    selected.next().is_none(),
                    Refusal::invalid("ids", "Choose one report from each lead.")
                );
                reports.push((*report).clone());
            }
        }
        reports.sort_by(|a, b| a.id.cmp(&b.id));
        ensure!(
            reports.iter().map(|r| &r.id).eq(&self.ids),
            Refusal::invalid("ids", "Choose reports from this search.")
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
            question: None,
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

    pub(in crate::library) fn cited(self, candidate: &Candidate) -> Vec<Report> {
        self.reports
            .into_iter()
            .filter(|r| {
                candidate.comparison.id == r.id || candidate.reports.iter().any(|c| c.id == r.id)
            })
            .collect()
    }

    pub fn topic(&self) -> &str {
        &self.selection.topic
    }

    /// Another question about the same reports is another review, with its own result.
    pub fn asking(self, question: Option<String>) -> Self {
        Self { question, ..self }
    }

    pub fn ids(&self) -> Vec<String> {
        self.selection.ids.clone()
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
        let (topic, reports) = (&self.selection.topic, &self.reports);
        let key = match &self.question {
            None => serde_json::to_vec(&("discover-v1", topic, reports))?,
            Some(question) => serde_json::to_vec(&("discover-v2", topic, reports, question))?,
        };
        Ok(Sha256::digest(key).into())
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

    fn verify(&self, field: &'static str, citation: &Citation) -> Result<()> {
        check_field(field, &citation.quote, 1600)?;
        let report = self
            .reports
            .iter()
            .find(|r| r.id == citation.id)
            .with_context(|| Refusal::invalid(field, "Quote a report from this review."))?;
        ensure!(
            report.excerpt.contains(&citation.quote) || report.title.contains(&citation.quote),
            Refusal::invalid(field, "Quote the exact words of the report.")
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    pub id: String,
    pub quote: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub title: String,
    pub need: String,
    pub proposal: String,
    pub reports: Box<[Citation; 2]>,
    pub alternative: String,
    pub comparison: Citation,
    pub existing_capability: String,
    pub gap: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need_line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_line: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Candidate(Box<Candidate>),
    InsufficientEvidence { reason: String },
}

impl Candidate {
    pub(in crate::library) fn read(reply: &str) -> Result<Self> {
        match serde_json::from_str(reply)? {
            Reply::Candidate(candidate) => Ok(*candidate),
            Reply::InsufficientEvidence { .. } => anyhow::bail!("Missing candidate"),
        }
    }
}

impl Reply {
    fn validate(&self, reviewed: &Reviewed) -> Result<()> {
        let candidate = match self {
            Self::InsufficientEvidence { reason } => return check_field("reason", reason, 1024),
            Self::Candidate(candidate) => candidate,
        };
        check_field("title", &candidate.title, 160)?;
        check_field("alternative", &candidate.alternative, 160)?;
        for (field, value) in [
            ("need", &candidate.need),
            ("proposal", &candidate.proposal),
            ("existing_capability", &candidate.existing_capability),
            ("gap", &candidate.gap),
        ] {
            check_field(field, value, 1024)?;
        }
        if let Some(audience) = &candidate.audience {
            check_field("audience", audience, 160)?;
        }
        check_line("need_line", candidate.need_line.as_deref(), 60)?;
        check_line("gap_line", candidate.gap_line.as_deref(), 48)?;
        let [first, second] = &*candidate.reports;
        let comparison = &candidate.comparison;
        for (field, citation) in [
            ("reports", first),
            ("reports", second),
            ("comparison", comparison),
        ] {
            reviewed.verify(field, citation)?;
        }
        ensure!(
            [first, second]
                .iter()
                .all(|r| r.id != comparison.id || r.quote.trim() != comparison.quote.trim()),
            Refusal::invalid("comparison", "Quote a passage that the reports do not use.")
        );
        ensure!(
            first.id != second.id
                && first.quote.trim().to_lowercase() != second.quote.trim().to_lowercase(),
            Refusal::invalid("reports", "Quote two different reports.")
        );
        Ok(())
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
                check_field("source", source, 512)?;
                check_field("observation", observation, 1024)
            }
            Self::InsufficientEvidence { reason } => check_field("reason", reason, 1024),
            _ => Err(Refusal::invalid("assessment", "Confirm all three points first.").into()),
        }
    }
}

#[derive(Serialize)]
pub struct Analysis {
    pub reference: String,
    pub local: bool,
    reviewed: Reviewed,
    reply: Reply,
    received: String,
    agent: Option<String>,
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

impl Library {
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
                    a.idea_id, v.revision, coalesce(v.is_current,0),
                    (SELECT agent FROM result_agents g WHERE g.reference=a.reference)
             FROM discover_analyses a LEFT JOIN idea_versions v ON v.snapshot_id=a.idea_id
             WHERE topic=?1 ORDER BY a.rowid DESC",
        )?;
        let mut rows = statement.query([topic])?;
        let mut results = Vec::new();
        while let Some(row) = rows.next()? {
            let reviewed: Reviewed = serde_json::from_str(&row.get::<_, String>(1)?)?;
            let current = reviewed.matches(search);
            let reference: String = row.get(0)?;
            results.push(Analysis {
                local: reference.starts_with("local-"),
                reference,
                reviewed,
                reply: serde_json::from_str(&row.get::<_, String>(2)?)?,
                received: row.get(3)?,
                agent: row.get(10)?,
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

    pub(in crate::library) fn save_analysis<G>(
        &mut self,
        reviewed: &Reviewed,
        reply: Reply,
        agent: Option<&str>,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<String> {
        reply.validate(reviewed)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Exclusive)?;
        ensure!(reviewed.current(&tx)?, Refusal::Stale);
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
        let reference: String = tx.query_row(
            "SELECT reference FROM discover_analyses WHERE topic=?1 AND fingerprint=?2 AND reply=?3",
            params![reviewed.selection.topic, fingerprint, response], |row| row.get(0),
        ).optional()?.context(Refusal::Conflict)?;
        if let Some(agent) = agent {
            tx.execute(
                "INSERT INTO result_agents VALUES (?1,?2) ON CONFLICT(reference) DO NOTHING",
                [&reference, agent],
            )?;
        }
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
    ) -> Result<Placed> {
        assessment.validate()?;
        let search = self.search(topic)?;
        ensure!(search.revision == revision, Refusal::Stale);
        let mut results = self.analyses(topic, &search)?;
        if reference.starts_with("local-") {
            results.extend(search.proposals(topic, &results)?);
        }
        let result = results
            .into_iter()
            .find(|a| {
                a.reference == reference && a.current && matches!(a.reply, Reply::Candidate(_))
            })
            .context(Refusal::Stale)?;
        ensure!(result.assessment.is_none(), Refusal::AlreadyReviewed);
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if result.local {
            result.reply.validate(&result.reviewed)?;
            ensure!(result.reviewed.current(&tx)?, Refusal::Stale);
            tx.execute(
                "INSERT INTO discover_analyses(reference, topic, fingerprint, reviewed, reply)
                 VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(reference) DO NOTHING",
                params![
                    reference,
                    topic,
                    reference.as_bytes(),
                    serde_json::to_string(&result.reviewed)?,
                    serde_json::to_string(&result.reply)?
                ],
            )?;
        }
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
        ensure!(changes == 1, Refusal::Stale);
        let mut placed = Placed {
            id: None,
            snapshot: None,
        };
        if matches!(assessment, Assessment::Supported { .. }) {
            let id: String = tx.query_row(
                "SELECT idea_id FROM discover_analyses WHERE reference=?1",
                [reference],
                |r| r.get(0),
            )?;
            identity::queue(&tx, &[&id], None)?;
            placed = tx.query_row(
                "SELECT idea_id, CASE WHEN idea_id IS NULL THEN snapshot_id END
                 FROM idea_versions WHERE snapshot_id=?1",
                [&id],
                |r| {
                    Ok(Placed {
                        id: r.get(0)?,
                        snapshot: r.get(1)?,
                    })
                },
            )?;
        }
        tx.commit()?;
        Ok(placed)
    }
}
