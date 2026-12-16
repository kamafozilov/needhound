# NeedHound architecture

The [sample library](../README.md#open-the-sample-library) runs in a desktop browser. The [offline demo](../README.md#try-the-offline-demo) is a separate CLI workflow. The rest of the [product spec](spec.md) is a plan. The library must remain usable when every source and agent is offline.

## One local service

Keep one Rust package. Run one process on demand and bind it to loopback only. The [sample service](../src/web.rs) prints the address to open in a browser. No hosted backend, always-on daemon, separate database server or additional runtime to install.

- **Web:** Use Axum on Tokio for HTTP routing, request limits and shared authentication checks. Embed HTML, CSS and small JavaScript modules in the binary. Native controls and same-origin JSON requests are enough for lists, detail panels and forms. No frontend build chain or remote assets.
- **Application:** Rust owns project identity, permissions, evidence checks, decisions and jobs. Keep routes thin. Later, a local MCP bridge over standard input/output and a CLI will call the same service with their own scoped credentials. Neither opens the database or inherits the browser session.
- **Storage:** Keep `rusqlite` with bundled SQLite. Run blocking database work off the async request loop. Use short transactions and never hold one open while waiting for a source or agent. Bundling needs a C compiler at build time, not on the installed desktop.

Loopback is not authentication. Check the exact Host and port. Require an unpredictable per-launch token for browser API calls. Check Origin on writes and protect against cross-site requests. Reject foreign origins, including other localhost ports. No permissive CORS, state-changing GETs or arbitrary file routes. Serve a restrictive content security policy. Render evidence and agent output as untrusted text, never HTML or instructions.

The sample binds `127.0.0.1` on a port chosen by the OS. The page passes a random session value to the API in a request header, not in a URL or cookie. Only the sample scope is available. These checks keep other websites out. They do not protect against untrusted programs running on the same computer.

## One library

Keep one versioned, per-user SQLite database outside project folders. Separate project IDs from display names and paths. Give each idea a stable ID, a target, a revision and linked evidence. Store decisions separately from generated text. Browser state is a view, never a second library.

The [Rust library](../src/library.rs) now opens `needhound.sqlite3` in an absolute data directory supplied by the service. A new library is empty. `seed_sample()` loads the bundled example once, without reading the demo directory. List, detail and save operations require a sample or personal scope. `set_saved` takes the idea ID, recommendation revision and desired state, not a toggle. The demo CLI still uses only its own database.

Match by target, audience, problem and outcome, not title. Discover searches share one independent pool. Never pool project evidence across targets. Deduplicate writes by request ID, reject conflicting retries and stale revisions, and check authorization again before committing a result.

**Reuse the demo's patterns, not its database.** [Collection](../src/store.rs) commits records and a checkpoint together. [Analysis](../src/scan.rs) fingerprints inputs, checks citation IDs and saves a complete snapshot only on success. Keep the [fixtures](../demo/) and interruption tests. The single demo topic, fixed source, two-report rule and canned reply are not a project schema or a live integration. Leave `.needhound-demo` untouched. Show sample records through the application store in an isolated sample scope, never as real project evidence.

## Read and share boundaries

1. The local process confirms the chosen root and identity. Check that each file is still inside the root when opening it. Limit reads to approved regular files with a size cap. Skip links, junctions, nested repositories, ignored files, dependencies, credentials and `.env*` files. Run no hooks, scripts or project commands.
2. Build the preview locally. Bind one-time approval to the target, source revision, exact reviewed content and recipient. If these change, require review again. Release only the approved snapshot, not a fresh read or filesystem access. Keep provider credentials in the OS credential store, not logs, browser storage, fixtures or prompts.
3. Bind each agent grant to an approved project identity, host and allowed actions. Check on every call, including after revocation. A folder name or model-supplied project ID is not proof of access. Reject ambiguous copies and cross-project requests. A client with independent filesystem rights is outside this boundary.
4. Validate structured results against the approved evidence. Reject unknown or repeated citations. Resolve links from stored records, never generated URLs. A valid ID alone does not prove a claim. Store insufficient evidence as an outcome, not a recommendation. Verify any approval to change a decision outside the model, for the current idea and revision.

## Collection and retry

Read sources independently over HTTPS, respecting access rules, pagination and retry limits. For [GitHub issues](https://docs.github.com/en/rest/issues/issues), exclude pull requests and their comments. Track comments separately. Overlap update boundaries and deduplicate by source and ID. Recheck cited [Hacker News items](https://github.com/HackerNews/API) for edits or deletions. Creation time is not an edit cursor.

Commit each bounded page with its source checkpoint. That means **collected**, not **analyzed**. Group copies by origin and normalized content before analysis. Record alternative checks with query, sources and date. Reuse completed analysis only when target, evidence, alternatives, settings, model and prompt version match. After interruption, resume from saved inputs without resending a request. Keep partial results separate from the last complete snapshot.

## Implementation order

Use isolated fixtures in automated checks. No personal accounts, paid services or live inference. A scripted MCP exchange is not a real client test.

1. **Local foundation.** The [library tests](../tests/library.rs) check explicit seeding, stable IDs, evidence and decisions after reopening. [Storage tests](../src/library/tests.rs) cover isolation, failed writes and incompatible databases. CI checks formatting, build, lint and tests, including the offline demo.
2. **First browser workflow.** The [HTTP tests](../src/web/tests.rs) check request boundaries, rejected writes and session renewal. The [browser check](../tests/browser.py) opens the sample at 1440 × 900 (inline details) and 1024 × 768 (overlay). It checks evidence, a second website on a different port, and the same ID and decision after restarting with a fresh browser profile.
3. **Link one folder.** Verify cancellation reads nothing, excluded files stay private and the outgoing preview matches what can be shared. No agent needed yet.
4. **First real recommendation.** Test one real client with a disposable profile and synthetic project first. Then verify the reviewed request and result through MCP, CLI and browser with one ID, no duplicate on retry and no cross-project access. Also test insufficient evidence.
5. **Extend coverage.** Add read-only GitHub linking and independent Discover. Then complete shared decisions, agent evidence updates and [quality checks](spec.md#measuring-quality-and-speed). Before public preview, add activity, settings, recovery, Manual and Review first schedules. Test installation, upgrade and removal on supported desktops. Publish tested client versions and limits.

To repeat the optional browser check on Linux, install `uv` and Chromium (`chromium` on `PATH`). From the repository root:

```sh
cargo build --locked
uv run --with playwright==1.66.0 tests/browser.py target/screenshots
```

Only the test needs Playwright. It uses temporary home directories, blocks external page requests and writes three PNGs to the output directory.

## Integration limits and later work

- **Agents:** Prioritize Codex and Claude Code as clients, then consider OpenCode and Pi. Tool results can reach the client's provider and consume its plan or credits. A CLI login grants NeedHound neither provider access nor guaranteed quota. Never borrow login credentials. Direct requests need a supported app grant, user consent and cost controls. No provider is assumed eligible for Automatic mode.
- **History:** Start with explicit summaries of decisions and failed attempts. Import is optional and requires separate consent, project matching, redaction, deletion and revocation checks per client.
- **Execution:** Reading and reporting never authorize a launch. A worktree shares Git metadata and is not strict isolation. For a no-touch guarantee, use a disposable copy at a known revision without the original mount, shared metadata, inherited secrets, production access or unrestricted network. Verify the original is unchanged. Applying a patch, closing an idea and merging each require separate approval.
- **More sources:** Evaluate X, Reddit and Product Hunt separately for access, permitted use and cost.
