use super::*;

mod requests;

struct Pattern {
    product: &'static str,
    subjects: &'static [(&'static str, &'static str)],
    pressure: &'static str,
    goal: &'static str,
    features: &'static [(&'static str, &'static str)],
}

const DELIVERIES: &[(&str, &str)] = &[
    ("webhooks", "webhook|webhooks"),
    ("email", "email|emails|e mail|inbox|gmail"),
    ("payments", "payments|payment|transaction|transactions"),
    ("notifications", "notification|notifications|alerts"),
    ("API requests", "api|http requests|http request"),
];

const PATTERNS: &[Pattern] = &[
    Pattern {
        product: "Duplicate guard",
        subjects: DELIVERIES,
        pressure: "duplicate|duplicates|duplicated|twice|two times|more than once|double charged",
        goal: "prevent repeated actions without blocking legitimate retries",
        features: &[
            (
                "event identifier|event id|idempotency|delivery ids|same id",
                "Keep one receipt per incoming ID and show its first outcome on replay.",
            ),
            (
                "response|timeout|timed out|lost connection",
                "Reconcile an uncertain response against completed work before retrying.",
            ),
            (
                "payload|same content|same data",
                "Flag repeats with identical content separately from edits.",
            ),
            (
                "retry|retries|retried|replay",
                "Group repeat attempts in a timeline and let only the first successful attempt take effect.",
            ),
            (
                "charged|paid|charge",
                "Show the original charge alongside a blocked second charge.",
            ),
        ],
    },
    Pattern {
        product: "Recovery queue",
        subjects: DELIVERIES,
        pressure: "failed|failures|failure|never retry|not arrive|lost|missing|dropped|not delivered",
        goal: "recover failed work without losing track of earlier attempts",
        features: &[
            (
                "backoff|retry schedule|500|503|too many requests|429",
                "Preview the next attempt time and cap the wait between attempts.",
            ),
            (
                "monitor|alert|alerts|notifications",
                "Notify the owner when automatic attempts run out, with a direct link to the failure.",
            ),
            (
                "logs|logging|trace|diagnostics",
                "Keep a per-attempt log showing where delivery stopped.",
            ),
            (
                "queue|pending|offline|background",
                "Keep unfinished items across restarts and resume from the last receipt.",
            ),
            (
                "manually|manual|retry button",
                "Let an operator retry only the failed items after a preview.",
            ),
        ],
    },
    Pattern {
        product: "Rerun inspector",
        subjects: &[
            ("test runs", "test|tests|testing|junit"),
            ("builds", "build|builds|pipeline|pipelines"),
        ],
        pressure: "flaky|flakiness|intermittent|nondeterministic|non deterministic",
        goal: "separate intermittent failures from regressions",
        features: &[
            (
                "without a change|same code|without a code change|same commit",
                "Pair failures with passes on the same revision and highlight what changed in the run environment.",
            ),
            (
                "junit|nextest|pytest|playwright|vitest",
                "Group runner output by test name so a passing retry cannot hide the original error.",
            ),
            (
                "quarantine|quarantining|trust",
                "Give quarantined cases an owner and a clean-run threshold for reinstatement.",
            ),
            (
                "slow|minutes|mins|time spent|profiler",
                "Rank recurring failures by time lost to reruns.",
            ),
            (
                "retry|retries|rerun",
                "Show first-pass and retry-only success rates side by side.",
            ),
        ],
    },
    Pattern {
        product: "Preflight checker",
        subjects: &[
            ("CSV imports", "csv"),
            (
                "data imports",
                "import|importing|imports|spreadsheet|spreadsheets",
            ),
        ],
        pressure: "errors|invalid|bad rows|wrong|malformed|validation|missing column|missing field",
        goal: "catch bad records before they change existing data",
        features: &[
            (
                "match the columns|column matcher|mapping|map columns|headers",
                "Preview source-to-destination column matches and flag ambiguous fields.",
            ),
            (
                "without wiping|save nothing|rollback|overwrite|data loss",
                "Stage changes separately and show exactly which existing records would be replaced.",
            ),
            (
                "quantity|missing product|unknown values|unknown fields",
                "Check values against the destination catalog and flag unmatched entries.",
            ),
            (
                "row|rows|line number",
                "Return a repair sheet with the original row numbers and a reason for each rejection.",
            ),
            (
                "format|date format|units",
                "Show sample conversions before applying a format to the whole file.",
            ),
        ],
    },
    Pattern {
        product: "Offline copy verifier",
        subjects: &[
            ("photo libraries", "photo|photos|pictures|icloud"),
            ("backups", "backup|backups|back up"),
        ],
        pressure: "hard drive|external drive|physical drive|offline|cold storage|local copy|local backup|external disk",
        goal: "verify an independent copy before access to the original is lost",
        features: &[
            (
                "encrypted|encryption|encrypt",
                "Offer an encrypted archive with a test restore before disconnecting the drive.",
            ),
            (
                "automatically|automatic|scheduled|weekly",
                "Resume incremental copies on the next drive connection and report skipped items.",
            ),
            (
                "icloud|google photos|onedrive|dropbox",
                "Compare cloud inventories against the drive and list originals still missing locally.",
            ),
            (
                "all my|all on|all of|everything",
                "Produce a completeness receipt with missing and unreadable items separated.",
            ),
        ],
    },
    Pattern {
        product: "Billing reconciler",
        subjects: &[(
            "timesheets",
            "time tracking|tracking time|timer|tracking our hours|timesheets|hours worked",
        )],
        pressure: "billable|billing|invoicing|itemized bill|under bill|invoice|invoices",
        goal: "turn work records into a bill a client can verify",
        features: &[
            (
                "overlapping|overlap|double billing",
                "Flag overlapping entries before they count toward a total.",
            ),
            (
                "itemized|per task|per ticket",
                "Generate itemized lines linked back to the original tasks.",
            ),
            (
                "manually|manual|estimates|guessing",
                "Mark estimated time separately and ask for confirmation before invoicing.",
            ),
            (
                "clients|client|per project",
                "Group entries by client and hold unassigned work for review.",
            ),
            (
                "reports|reporting|export",
                "Export a reconciliation showing recorded, billed and unbilled amounts.",
            ),
        ],
    },
    Pattern {
        product: "Priority digest",
        subjects: &[
            ("email", "email|emails|e mail|inbox|gmail"),
            ("notifications", "notification|notifications|alerts"),
        ],
        pressure: "overload|overwhelming|overwhelmed|too many|inundated|deluge|noise|noisy|flood",
        goal: "reduce interruptions without missing important messages",
        features: &[
            (
                "phone|silent|calls|interruptions",
                "Batch low-priority interruptions into quiet windows with a short urgent list.",
            ),
            (
                "organize|organizing|folders|categories|labels",
                "Group related messages by subject and surface only the latest change.",
            ),
            (
                "inbox zero|workflow|workflows|important|matters",
                "Create a review queue where a person can teach the filter what matters.",
            ),
            (
                "thousands|repeated|repeat|duplicates",
                "Collapse repeated notices into one entry with a count and last occurrence.",
            ),
        ],
    },
    Pattern {
        product: "Quota planner",
        subjects: &[
            ("API requests", "api|requests|http"),
            ("builds", "build|builds|pipeline|pipelines"),
        ],
        pressure: "rate limit|rate limits|rate limited|quota|quotas|429",
        goal: "keep work moving within a service limit",
        features: &[
            (
                "retry after|reset|retry|backoff",
                "Use the reported reset time to schedule retries instead of polling.",
            ),
            (
                "batch|bulk|queue|parallel|concurrent",
                "Estimate how much of a batch can run now and queue the remainder.",
            ),
            (
                "per user|per account|per tenant|per key",
                "Separate usage by account so a busy one cannot exhaust the shared allowance.",
            ),
            (
                "headers|remaining|monitor|usage",
                "Read remaining capacity from responses and warn before the next request exceeds it.",
            ),
        ],
    },
    Pattern {
        product: "Follow-up desk",
        subjects: &[
            ("invoices", "invoice|invoices|invoicing"),
            ("payments", "payments|payment|balances"),
        ],
        pressure: "overdue|outstanding balance|open balances|unpaid|late payment|past due",
        goal: "follow up on overdue balances without chasing someone who already paid",
        features: &[
            (
                "manual|manually|chasing|awkward",
                "Draft a follow-up for the owner to review, with the last contact and amount still due.",
            ),
            (
                "paid or cancelled|no reminder|partial payment|already paid",
                "Recheck the balance and cancellation status just before a reminder goes out.",
            ),
            (
                "schedule|days overdue|days before|due date",
                "Preview the reminder dates and let the owner skip a single installment.",
            ),
            (
                "whatsapp|phone|email|e mails",
                "Keep one contact history across channels so two people do not chase the same debt.",
            ),
        ],
    },
    Pattern {
        product: "Sync bridge",
        subjects: &[
            ("calendars", "calendar|calendars"),
            ("contacts", "contacts|address book"),
            ("task lists", "todo list|tasks|task list"),
        ],
        pressure: "sync|syncing|synchronize|synchronization",
        goal: "keep multiple accounts in step without copying private details",
        features: &[
            (
                "blocker|busy|availability|occupied",
                "Mirror only busy time on other accounts and keep names and descriptions private.",
            ),
            (
                "caldav|carddav|ics feed",
                "Map external feed IDs to local entries so edits update the right copy.",
            ),
            (
                "office365|google calendar|outlook|microsoft",
                "Preview changes per provider before applying them and flag conflicts for review.",
            ),
            (
                "multiple devices|multiple clients|multiple accounts",
                "Show when each account last caught up and which changes still need to travel.",
            ),
        ],
    },
    Pattern {
        product: "Source index",
        subjects: &[
            ("bookmarks", "bookmark|bookmarks|links"),
            ("transcripts", "transcript|transcripts"),
            ("meeting notes", "meeting notes|meeting note"),
        ],
        pressure: "search|fulltext|find relevant|can t find|can t remember|reference content|looking for the ability|can no longer",
        goal: "find a specific passage and get back to its original context",
        features: &[
            (
                "natural language|semantic search",
                "Let readers describe the idea in their own words and inspect matching passages side by side.",
            ),
            (
                "metadata|tags|comments|where i found",
                "Save a short reason and source with each item and let readers filter on both.",
            ),
            (
                "timestamps|time stamps|speaker|reference content",
                "Turn a match into a citation that jumps to the exact moment in the recording.",
            ),
            (
                "fulltext|full text|history|can t find it",
                "Keep a searchable local copy of the text so a missing page does not erase the match.",
            ),
        ],
    },
];

fn words(text: &str) -> String {
    let mut result = String::from(" ");
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        result.push_str(&word.to_ascii_lowercase());
        result.push(' ');
    }
    result
}

fn contains(text: &str, terms: &str) -> bool {
    terms.split('|').any(|term| {
        text.match_indices(term).any(|(i, _)| {
            i > 0
                && text.as_bytes()[i - 1] == b' '
                && text.as_bytes().get(i + term.len()) == Some(&b' ')
        })
    })
}

struct Signal<'a> {
    lead: usize,
    report: &'a Report,
    text: String,
}

impl Signal<'_> {
    fn repository(&self) -> Option<&str> {
        self.report.url.split_once("/issues/").map(|(repo, _)| repo)
    }

    fn separate(&self, other: &Self) -> bool {
        self.lead != other.lead
            && self
                .repository()
                .is_none_or(|repo| other.repository() != Some(repo))
    }

    fn quote(&self, pressure: &str, trigger: &str) -> Option<Citation> {
        let quote = self
            .report
            .excerpt
            .split_inclusive(". ")
            .map(|line| {
                line.rsplit_once("### Summary ")
                    .map_or(line, |(_, s)| s)
                    .trim()
            })
            .filter(|line| line.len() >= 15 && check_field("reports", line, 1600).is_ok())
            .filter_map(|line| {
                let text = words(line);
                contains(&text, trigger).then(|| (contains(&text, pressure), line))
            })
            .max_by_key(|(direct, line)| {
                (*direct, !line.contains('…'), std::cmp::Reverse(line.len()))
            })?
            .1;
        Some(Citation {
            id: self.report.id.clone(),
            quote: quote.into(),
        })
    }
}

fn candidate(
    sources: [&Report; 2],
    reports: Box<[Citation; 2]>,
    title: String,
    audience: String,
    need: String,
    proposal: String,
    goal: &str,
) -> Candidate {
    let comparison = context(sources, &reports[..]);
    Candidate {
        title,
        audience: Some(audience),
        need,
        need_line: None,
        proposal,
        alternative: if comparison.is_some() { "From a report, not verified" } else { "Not verified" }.into(),
        existing_capability: comparison.as_ref().map(|c| c.quote.clone()).unwrap_or_else(||
            "Compare the current tools in this workflow. The reports alone cannot establish what each tool covers.".into()),
        comparison: comparison.unwrap_or_else(|| Citation {
            id: sources[0].id.clone(),
            quote: if sources[0].title == reports[0].quote {
                sources[0].excerpt.clone()
            } else {
                sources[0].title.clone()
            },
        }),
        reports,
        gap: format!("Can one tool already {goal} in both reported cases?"),
        gap_line: None,
    }
}

fn context(reports: [&Report; 2], citations: &[Citation]) -> Option<Citation> {
    reports.iter().find_map(|r| {
        let quote = r.excerpt.split_inclusive(". ").map(str::trim).find(|line| {
            (25..=220).contains(&line.len())
                && !line.contains(['…', '#', '`'])
                && !line.contains("http")
                && !citations.iter().any(|c| line.contains(&c.quote))
                && contains(&words(line), "already|currently|manually|we use|i use|i ve tried|workaround|instead of|we rely|i rely")
                && check_field("comparison", line, 1600).is_ok()
        })?;
        Some(Citation { id: r.id.clone(), quote: quote.into() })
    })
}

impl Search {
    pub fn proposals(&self, topic: &str, analyses: &[Analysis]) -> Result<Vec<Analysis>> {
        let Some(pages) = self.complete.as_ref().filter(|_| self.partial.is_none()) else {
            return Ok(vec![]);
        };
        let signals = pages
            .leads()
            .into_iter()
            .enumerate()
            .flat_map(|(lead, group)| {
                group.into_iter().map(move |report| Signal {
                    lead,
                    report,
                    text: words(&format!("{} {}", report.title, report.excerpt)),
                })
            })
            .filter(|s| {
                !s.repository().is_some_and(|repo| contains(&words(repo), "demo|sandbox|fixture|fixtures|synthetic|e2e|sample app|final project"))
                && !contains(
                    &s.text,
                "generated by|demo issue|synthetic data|on behalf of|workflow wrote|bot counts|do not edit|claim this workstream",
                ) && check_field("comparison", &s.report.title, 1600).is_ok()
            })
            .collect::<Vec<_>>();
        let mut candidates = vec![];
        for pattern in PATTERNS {
            let matches = signals
                .iter()
                .filter(|s| contains(&s.text, pattern.pressure))
                .flat_map(|s| {
                    pattern
                        .features
                        .iter()
                        .enumerate()
                        .filter_map(move |(i, (trigger, _))| {
                            Some((s, i, s.quote(pattern.pressure, trigger)?))
                        })
                })
                .collect::<Vec<_>>();
            let mut best = None;
            for (a, i, first) in &matches {
                for (b, j, second) in &matches {
                    if i >= j || !a.separate(b) || first.quote.eq_ignore_ascii_case(&second.quote) {
                        continue;
                    }
                    let Some((subject, _)) = pattern
                        .subjects
                        .iter()
                        .find(|(_, terms)| contains(&a.text, terms) && contains(&b.text, terms))
                    else {
                        continue;
                    };
                    let score = (
                        [first, second]
                            .iter()
                            .filter(|c| self.changed.contains(&c.id))
                            .count(),
                        [first, second]
                            .iter()
                            .filter(|c| contains(&words(&c.quote), pattern.pressure))
                            .count(),
                        [&first.quote, &second.quote]
                            .iter()
                            .filter(|q| !q.contains('…'))
                            .count(),
                        a.report.id.starts_with("hn:") != b.report.id.starts_with("hn:"),
                        std::cmp::Reverse(i + j),
                        &a.report.published,
                        &b.report.published,
                    );
                    if best.as_ref().is_none_or(|(previous, _)| &score > previous) {
                        best = Some((
                            score,
                            candidate(
                                [a.report, b.report],
                                Box::new([first.clone(), second.clone()]),
                                format!("{} for {subject}", pattern.product),
                                format!("People managing {subject}"),
                                format!("The reports suggest a need to {}.", pattern.goal),
                                format!("{} {}", pattern.features[*i].1, pattern.features[*j].1),
                                pattern.goal,
                            ),
                        ));
                    }
                }
            }
            if let Some((_, candidate)) = best {
                candidates.push(candidate);
            }
        }
        if candidates.is_empty() {
            candidates.extend(requests::matches(&signals, &self.changed));
        }
        let mut proposals = vec![];
        for candidate in candidates {
            let reviewed = Selection {
                topic: topic.into(),
                revision: self.revision,
                ids: candidate.reports.iter().map(|r| r.id.clone()).collect(),
            }
            .review(self)?;
            let earlier: Vec<_> = analyses
                .iter()
                .filter_map(|old| match &old.reply {
                    Reply::Candidate(previous)
                        if old.local && previous.title.eq_ignore_ascii_case(&candidate.title) =>
                    {
                        Some(previous)
                    }
                    _ => None,
                })
                .collect();
            let seen = !earlier.is_empty()
                && candidate.reports.iter().all(|citation| {
                    !self.changed.contains(&citation.id)
                        || earlier.iter().any(|p| {
                            p.reports
                                .iter()
                                .any(|r| words(&r.quote) == words(&citation.quote))
                        })
                });
            if seen {
                continue;
            }
            let reply = Reply::Candidate(Box::new(candidate));
            if reply.validate(&reviewed).is_err() {
                continue;
            }
            let key = serde_json::to_vec(&(topic, &reviewed.reports, &reply))?;
            let digest: String = Sha256::digest(key)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let reference = format!("local-{digest}");
            proposals.push(Analysis {
                reference,
                local: true,
                received: std::cmp::max(&reviewed.github_checked, &reviewed.ask_checked).clone(),
                reviewed,
                reply,
                agent: None,
                assessment: None,
                assessed: None,
                idea_id: None,
                current: true,
                snapshot_id: None,
                idea_revision: None,
                latest: false,
            });
        }
        Ok(proposals)
    }
}
