# How NeedHound will work

The [first release](spec.md) is a Rust command-line program with an embedded SQLite database. It runs when you invoke it. There is no background service, hosted account, or separate database to manage.

The main design constraint is that **reading your library must work even when every source and model is offline**. Only a scan needs external services.

## What runs where

| Component | Responsibility |
| --- | --- |
| CLI | Parse commands with `clap`. Read preferences from `~/.needhound/config.toml`. Show progress, results, and actionable errors. |
| Source adapters | Fetch public records over HTTPS with `reqwest`. Convert each record to a source name, stable ID, canonical link, timestamps, and text. |
| Local store | Use `rusqlite` with [bundled SQLite](https://github.com/rusqlite/rusqlite#notes-on-building-rusqlite-and-libsqlite3-sys). Store reports, checkpoints, analysis results, evidence links, and user decisions in `~/.needhound/`. |
| Analysis | Group related reports, compare existing solutions, and ask the selected model for a structured suggestion. Verify its references before saving it. |
| Library | Read ideas and evidence from SQLite. Save, dismiss, or restore an idea without contacting a model or source. |

Start with modules in one Rust package. Keep the source and model interfaces separate so tests can substitute recorded responses. The first release does not need a plugin runtime, a vector database, or a job server.

## One scan

1. **Collect changes.** Fetch a bounded page at a time. In one SQLite transaction, store the records and advance that source's checkpoint. If the transaction fails, retry the page. Never keep a write transaction open during a network or model call.
2. **Find work.** Match records by source and ID. Hash the fields used in analysis to skip unchanged content. Group copies by original link and normalized text before looking for related problems. A repeated link is not an independent report.
3. **Check alternatives.** Compare each candidate with existing projects, documented features, and issue resolutions. Record the query, date, and sources checked. A failed lookup leaves the candidate pending. A successful search with no match only establishes what that search found.
4. **Evaluate the gap.** Give the model selected excerpts and record IDs. Require a structured response that separates observations from hypotheses. Reject unknown IDs. Resolve links from stored records, not from generated URLs. A valid ID proves that a record exists, not that it supports the claim.
5. **Update the library.** Revise an existing idea in place. Keep saved and dismissed states separate from generated text. Recompute personal fit locally when feedback changes. Report source failures and pending checks even if the scan found other ideas.

A checkpoint records what was **collected**, not what was **analyzed**. If inference fails after a page is saved, the next scan resumes from the stored records. Cache analysis by evidence content, relevant settings, model, and prompt version. Recheck an existing solution when its evidence changes.

## First integrations

- **GitHub:** Read [issues](https://docs.github.com/en/rest/issues/issues) and issue comments separately. Exclude pull requests and their comments. Follow pagination, use conditional requests where available, and respect retry headers. Overlap timestamp boundaries and deduplicate by ID so tied updates are not lost.
- **Hacker News:** Use [HN Search](https://hn.algolia.com/api) to discover posts and comments by topic and date. Keep the original Hacker News item links. A creation time is not an edit cursor. Revisit cited items through the [official API](https://github.com/HackerNews/API) when refreshing evidence.
- **Local inference:** Start with [Ollama](https://docs.ollama.com/api/introduction) and a model the user has already downloaded. Request [structured output](https://docs.ollama.com/capabilities/structured-outputs) and validate it in Rust. Ollama is a separate install, not part of the NeedHound binary.

A loopback address alone is not a privacy guarantee: Ollama can route requests to cloud models. In local mode, connect only to the user's local Ollama server, disable redirects, and require [local-only mode](https://docs.ollama.com/faq). Before sending evidence, check that the server reports cloud features disabled. Treat the status API as version-dependent. If the check fails, explain how to configure the server and keep the analysis pending. Never switch to cloud inference without explicit consent.

## Why Rust

The CLI should start quickly, use little memory, and ship without requiring a language runtime on the user's machine. Rust with bundled SQLite fits those goals. The tradeoff is a more involved build: SQLite needs a C compiler on the build machine. Build and test release binaries on each supported operating system.

Go with [pure Go SQLite](https://pkg.go.dev/modernc.org/sqlite) is a good alternative if cross-compilation becomes the main constraint. TypeScript has [first-party Playwright support](https://playwright.dev/docs/languages) for browser integrations, but the first two sources need only HTTPS. If browser support becomes necessary, keep it optional rather than adding a browser to every installation.

## First implementation milestone

Prove one complete path before adding more sources. Use fixed GitHub and model responses to produce a single idea with evidence. Run the same scan again and expect no extra model calls. Interrupt a scan after collection and verify that it resumes. Then disconnect the network and confirm that the saved idea and its evidence still open.

Measure local processing, network waits, and model time separately. Use the [quality and speed checks](spec.md#measuring-quality-and-speed) to judge the full product. Faster database writes alone do not make better suggestions.
