# NeedHound architecture

The [sample library](../README.md#open-the-sample-library) and Linux previews for [folders](../README.md#preview-one-local-project) and [public GitHub repositories](../README.md#preview-a-public-github-repository) run in a desktop browser. The [offline demo](../README.md#try-the-offline-demo) is a separate CLI workflow. The rest of the [product spec](spec.md) is a plan. The library must remain usable when every source and agent is offline.

## One local service

Keep one Rust package. Run one process on demand and bind it to loopback only. The [sample service](../src/web.rs) prints the address to open in a browser. No hosted backend, always-on daemon, separate database server or additional runtime to install.

- **Web:** Use Axum on Tokio for HTTP routing, request limits and shared authentication checks. Embed HTML, CSS and small JavaScript modules in the binary. Native controls and same-origin JSON requests are enough for lists, detail panels and forms. No frontend build chain or remote assets.
- **Application:** Rust owns project identity, permissions, evidence checks, decisions and jobs. Keep routes thin. A local MCP bridge over standard input/output and a CLI call the same service over a separately approved connection. Neither opens the database or inherits the browser session.
- **Storage:** Keep `rusqlite` with bundled SQLite. Run blocking database work off the async request loop. Use short transactions and never hold one open while waiting for a source or agent. Bundling needs a C compiler at build time, not on the installed desktop.

Loopback is not authentication. Check the exact Host and port. Require an unpredictable per-launch token for browser API calls. Check Origin on writes and protect against cross-site requests. Reject foreign origins, including other localhost ports. No permissive CORS, state-changing GETs or arbitrary file routes. Serve a restrictive content security policy. Render evidence and agent output as untrusted text, never HTML or instructions.

The service binds `127.0.0.1` on a port chosen by the OS. The page passes a random session value to the API in a request header, not in a URL or cookie. Standalone launches serve the personal library, the sample, a project review, one project's recorded results or Discover. These checks keep other websites out. They do not protect against untrusted programs running on the same computer.

The [launcher](../src/launcher.rs) starts one background library per private `~/.needhound` on Linux and in the experimental macOS source build. One file lock serializes commands. The child starts a new session and holds a separate lock until shutdown. A relative Unix socket inside the private directory avoids platform path length limits. Both ends check the peer user ID and match parent and child PIDs on startup. Only a live control connection can report the port or request shutdown. No PID files, HTTP stop route, saved tokens or login service. A stale socket is removed only with the service lock and a refused connection.

Before creating its own locks and pipes, the launcher marks inherited descriptors above standard error close-on-exec using `/proc/self/fd` on Linux or `/dev/fd` on macOS. Neither the background service nor the browser opener keeps a caller’s pipes or locks alive.

Before asking `xdg-open` or `open` to open the loopback URL, the launcher checks the root HTTP response and gets a final acknowledgement on that same control connection. A failed initial handshake ends the child. Reopening a running service reuses its session. Restarting creates a new session. Explicit Linux `serve` and runner processes are independent.

### Manual public reviews

The [background router](../src/web/browsing.rs) serves Home, `/folder`, `/github`, `/discover` and `/schedule` in one browser session. The same Host, Origin, request-size and session checks cover `/api/folder` and `/api/public`. There is no agent bridge here. Navigation loads local records only. Neither a link nor history restores a prompt.

- `PUT` prepares the exact target offline. The service keeps up to 32 prompts per workflow in memory. Each expires after five minutes, has a random single-use ID and replaces any older prompt for that target. No prompt IDs in URLs or browser storage. `DELETE` cancels. Only a matching `POST` can contact a source.
- GitHub has separate prompts for metadata and selected files. Check the repository, pinned commit, eligible names and local project review version before reading. Only one GitHub project operation runs at once. The [shared read](../src/web/read.rs) uses the same link, activity, pending-summary and fingerprint checks as the standalone preview. Only GitHub results open here, including exact prior results with their original provenance.
- Discover uses the same source plan, topic revision, per-topic lock, partial checkpoints and bounded queries as the standalone launch. Local history includes earlier results, but no assessment or agent controls. Stale tabs must prepare another review.
- Prompt lifetimes use a suspend-inclusive clock as well as wall time: `CLOCK_BOOTTIME` on Linux and `CLOCK_MONOTONIC_RAW` on macOS.

## One library

Keep one versioned, per-user SQLite database outside project folders. Separate project IDs from display names and paths. Give each idea a stable ID, a target, a revision and linked evidence. Store decisions separately from generated text. Browser state is a view, never a second library.

The [Rust library](../src/library.rs) opens `needhound.sqlite3` in an absolute data directory supplied by the service. A new library is empty. `seed_sample()` loads the bundled example once, without reading the demo directory. The demo CLI still uses only its own database.

The [personal library](../README.md#open-your-ideas-offline) reads personal project ideas and supported Discover records in one SQLite snapshot. Home sorts by the original result or assessment time, not the bookmark or agent note date. Earlier Discover evidence stays labeled. Review modes can check the current state of an existing result in scope, not read its decision history or change it. Existing project and Discover bridge payloads are unchanged.

Version 7 registers existing idea IDs and converts saved and unsaved bookmarks to the first entry in a [decision log](../src/library/decisions.rs). Old bookmarks have no known date. The latest version wins. A personal write checks scope, idea revision and decision version in one transaction. A stale write needs a refresh. Undo appends the previous state. A retry or a new source check never writes a decision.

### One-idea review

Only a [separate release from the personal library](../README.md#share-one-idea-or-add-a-note) can include a decision. Resolve the selected idea ID, revision and decision version against a personal project and its result, or a supported project-free Discover record. The preview includes the original recommendation or candidate, not the project name, root, GitHub metadata, human assessment, earlier notes or decision history. Treat its text as untrusted. The agent may have its own file access outside NeedHound.

`mcp --evidence` and the one-shot `idea` CLI use distinct connection markers and the [local release checks](#local-read-only-release). Recheck the exact snapshot on approval and each read. Only a second approval for the MCP connection adds a random review ID and permits `add_evidence`. A changed decision or revision invalidates the review. Recheck the snapshot in the exclusive write transaction and the peer, deadline, use and revocation under the grant lock at commit.

Version 8 adds [agent notes](../src/library/evidence.rs). Store one unverified source and observation (160 and 1,024 UTF-8 bytes), the local bridge PID, revision and receipt time. The PID is not proof of client identity. Only an identical retry is accepted on that grant. Across grants the same trimmed text pair for the same ID and revision keeps the first row. Reports neither revise evidence nor change decisions, dates on original records or ranking. Refresh other tabs to see changes.

Version 2 validates the version 1 schema before adding `local_links` in a transaction. A link joins a personal project ID to a folder identity (device, inode and creation time), last approved path and names of files used. Renaming the same folder on the same filesystem keeps its ID after a new review. Replacing it or copying it to a new folder does not. A link is not a permission or a content snapshot.

### Identity across results

Version 9 adds [snapshot links](../src/library/identity.rs), project read times and local gap checks without rewriting older records. Each existing ID stays independent. A new result after the first recommendation in a project or the first supported Discover idea waits outside Home, decisions and idea grants. Only the personal library can confirm the same audience, problem and outcome or keep it separate. No matching by title. Both comparison and linking recheck the pending snapshot, exact scope, current revision, decision and gap-check versions in a transaction. Original references keep their original text and provenance.

A link keeps the stable ID. Advancing also requires a later result, no older read or source check, and a cited observation not seen on earlier revisions. Compare project facts or Discover excerpts (title if empty). A matching body digest or repeated excerpt counts once. Agent wording, uncited reports, collection dates and selection order do not qualify. The person judges whether a difference matters. Older notes keep their revision. An upstream fix needs a separate local confirmation, never a change to the decision. A new revision or gap check invalidates one-idea grants.

**Reuse the demo's patterns, not its database.** [Collection](../src/store.rs) commits records and a checkpoint together. [Analysis](../src/scan.rs) fingerprints inputs, checks citation IDs and saves a complete snapshot only on success. Keep the [fixtures](../demo/) and interruption tests. The single demo topic, fixed source, two-report rule and canned reply are not a project schema or a live integration. Leave `.needhound-demo` untouched. Show sample records through the application store in an isolated sample scope, never as real project evidence.

## Local folder preview

The [folder selector](../src/web/browsing/folder.rs) accepts an authenticated `PUT /api/folder` with an empty JSON object, never a path. The service runs a fixed `choose folder` script with `/usr/bin/osascript` on macOS or `/usr/bin/zenity` on Linux. The macOS script first starts as a small AppKit app and asks for focus, so keys such as Escape reach the dialog instead of the browser and assistive tools can read it. One dialog or folder read can run at a time. The dialog times out after five minutes. Choosing a folder pins a directory handle and returns a metadata preview with a single-use ID. A new preview for the same folder replaces the previous one. `DELETE` cancels. `POST` needs the ID and selected names, and checks the saved review version before the read. The prompt expires after five minutes and does not survive restart.

Use a standalone project on a trusted local filesystem. Both resolvers refuse links in the project path and check ancestor metadata for `.git`, `.gitignore` and `.ignore` rather than reading inherited rules. [Linux](../src/local/linux.rs) uses `openat2`, `statx` creation times and `/proc/self/fd`. [macOS](../src/local/darwin.rs) maps the standard `/var` and `/tmp` links to their verified targets under `/private`, opens each directory without following links and identifies the root by device, inode and birth time. File handles must stay on the root device and match the exact name under the physical root, even on case-insensitive volumes. A differently capitalized input can be unavailable. Unsafe ignore rules stop the review.

- **Before consent:** [Inspect metadata](../src/local.rs) for a fixed list of root files and ignore rules. The standalone Linux `serve --project` command takes a trusted path from the terminal and shows the scope through `GET /api/project`. In both workflows `DELETE` consumes the review without a read. An authenticated `POST` accepts only a nonempty subset of available names. It consumes the same single review, even if a read fails. No path, arbitrary file or repeat-read API exists.
- **After consent:** First check any listed `.git/info/exclude`, `.gitignore` and `.ignore` files. Exclude a file if either case-sensitive or case-insensitive matching excludes it. Case folding alone can miss a negated range like `[!a-z]*.md`. Ignore re-inclusions. No global Git configuration, custom excludes files or Git commands. Do not select a private file that relies on those settings. Unsafe or unreadable rules stop the review. Linked worktrees with a `.git` file are not supported.
- **Read limits:** Only `README.md`, `Cargo.toml`, `package.json` and `pyproject.toml` can supply facts. Resolve beneath a pinned directory without crossing mounts or following links. Check the actual file handle, single link, regular type, size (64 KiB per input), timestamps and identity. Recheck metadata around the read and reject changes. No recursion, script execution or source rendering. These checks are not a filesystem-wide atomic snapshot. Use a trusted local filesystem, not an adversarial or network mount.
- **Preview:** [Extract counts and fixed terms](../src/summary.rs), not raw text, paths, project names, dependency names or script bodies. An approved file can contain sensitive bytes, so do not approve files that must not be read. Discard raw input after processing. If no files yield observations, save no link and produce no draft. Otherwise save the link in a private library directory. Edits stay in the page until the user chooses a sharing review.

**Changes after the preview.** A file’s change time only moves in steps, often several milliseconds long. A same-size rewrite in the same step as the preview could restore the old modification time and look unchanged. So the preview reads the system clock before it inspects the files, and returns only when every change time is at least 10 ms older than that reading (2 seconds if the filesystem appears to store whole seconds). Any later write then gets a newer change time and the read is refused. The preview waits and inspects again for up to three seconds. It fails if a file keeps changing or has a change time in the future. This reads no contents before consent. It relies on the system clock not being set back, and it cannot see writes by a program that already had the file mapped into memory.

## Public GitHub preview

The background browser and the standalone `--github OWNER/REPO` command both accept a repository name or clean HTTPS GitHub link. The [reader](../src/github.rs) accepts no other host, credentials, port, query or extra path. Only the parsed name enters the lookup. The standalone launch permits one check and read. Startup and `GET /api/project` make no external requests. Its flow is:

1. An authenticated same-origin `PUT /api/project` starts three anonymous HTTPS requests to `api.github.com`: repository metadata, the default branch and its nonrecursive Git tree. Require a matching public name, a numeric repository ID, a complete tree and full Git object IDs. Only simple default branch names up to 128 ASCII letters, digits, dots, hyphens or underscores are supported. Use the numeric repository ID after lookup. Ignore URLs from responses.
2. Show the pinned commit and eligible files from the same four root names as the local preview. Only regular blobs of 1 to 65,536 bytes qualify. Local ignore settings do not apply to published files. `DELETE` before either step ends the review. `POST` requires the commit and a nonempty selection. Fetch up to four raw blobs by ID from that tree. Check size and Git object hash, then extract the same fixed observations as for a folder. No raw content in the browser, agent payload or database.
3. No Git commands, credentials, cookies, proxy settings or redirects. Each request has a ten-second timeout and each metadata response a 512 KiB limit. A missing object, rate limit, invalid selected file or interrupted read discards that attempt. Start over explicitly. No partial link, automatic retry or replacement of a previous result.

Version 4 adds `github_links` and migrates results in a transaction. Repository ID, not name or commit, determines project identity. A rename keeps the ID when reviewed under its new name. A replacement gets its own project. Store the latest link separately from each result's original repository ID, name and commit. The agent still sees only the approved fields below. CLI export of an offline result includes the displayed provenance.

## Local read-only release

Only a successful project review can prepare a release. The [browser API](../src/web/project.rs) holds one immutable `{project_id, draft}` in memory for the selected recipient. No other evidence, paths or raw files accompany the text. Blank drafts, slashes, control characters other than newlines and drafts over 4 KiB are refused. This is not a secret detector. Check edits before release.

The [local service](../src/agent.rs) listens for one review only. Its public channel number grants no access. Both ends require the same user and a valid kernel-reported process ID. The service closes the listener after pairing, shows the peer PID and requires a separate browser approval matching the connection, recipient, ID and exact text. The user must verify the expected process. This does not authenticate an executable, account, model or individual conversation. Use a dedicated session. Hostile local programs and independent client access to files are outside this boundary.

[Linux](../src/agent/linux.rs) uses an abstract Unix socket and `CLOCK_BOOTTIME`. The experimental [macOS bridge](../src/agent/macos.rs) uses a [filesystem socket](../src/agent/filesystem.rs) (0600) in a new user-owned directory (0700) under `/private/tmp` for each review. The client checks the socket name against the service PID. Both ends use `getpeereid` and `LOCAL_PEERPID`. Pairing or cancelling removes the listener path. A crash can leave an unused path, never a grant. macOS uses `CLOCK_MONOTONIC`, which includes sleep on Darwin, and checks for disconnects with `kqueue` before release, reads and return commits. The Mac commands need a review from a service. No Mac browser route creates one yet. Starting NeedHound never starts an agent, signs in, reads a source or authorizes a return or spending.

The [stdio MCP tool](../src/agent/mcp.rs) takes no arguments. Each read checks the live connection and a five-minute deadline including suspend time. The CLI uses the same response and requires its own approval for a single delivery. Ending a review closes the connection. A new connection cannot inherit approval. Revocation stops new reads, not delivery already in progress. Closing the browser does not stop the service. Reload to revoke or stop it in the terminal.

The authenticated [access panel](../web/access.js) reads this launch’s offer, reviewed content and remaining time from the service. It cannot grant access. Revocation names the original channel, never a replacement. Only `--library` can block new sharing reviews, under the same lock that creates them and only with no open review. Neither grants nor the block persist across launches.

## Optional result

`mcp --report` advertises `submit_result` but grants no write. Only after a read release can a separate browser approval bind a return to that connection, PID, recipient, project, draft and evidence IDs. The [service](../src/agent/report.rs) matches whole draft lines to observations from the approved read. A subsequent `read_context` adds only their file names as IDs and a fresh review ID. No other files, history, tools or stored ideas are available through MCP.

Submit that review ID and one structured result. A recommendation requires distinct, known citations, a title, trigger, proposal, closest alternative, existing capability and gap. Otherwise return `insufficient_evidence` with a reason. The service supplies the observations, not the agent. Treat the rest as unverified text. The agent gets an acknowledgment, not a library record.

Version 3 adds [local results](../src/library/results.rs). An exclusive transaction checks authorization again before commit, under the same lock as revocation. The project and a fingerprint of the exact draft and retained evidence identify one outcome. A retry cannot add or overwrite it. This is not semantic deduplication across changed drafts. Only recommendations create ideas. The trusted terminal selector `serve --results PROJECT_ID` opens an offline snapshot. A separate one-shot CLI connection needs approval for one exact record.

For GitHub, changes outside the approved draft and observations do not create a new analysis. If the original draft already has a result, the preview offers `serve --results PROJECT_ID:REFERENCE` with an opaque local identifier. It selects only that result, even if newer results exist. Edits are not checked until submission. An identical retry returns the original record with its original commit, not a claim of fresh analysis.

## Read and share boundaries

1. The local process confirms the chosen root and identity. Check that each file is still inside the root when opening it. Limit reads to approved regular files with a size cap. Skip links, junctions, nested repositories, ignored files, dependencies, credentials and `.env*` files. Run no hooks, scripts or project commands.
2. Build the preview locally. Bind one-time approval to the target, source revision, exact reviewed content and recipient. If these change, require review again. Release only the approved snapshot, not a fresh read or filesystem access. Keep provider credentials in the OS credential store, not logs, browser storage, fixtures or prompts.
3. Bind each agent grant to an approved project identity, host and allowed actions. Check on every call, including after revocation. A folder name or model-supplied project ID is not proof of access. Reject ambiguous copies and cross-project requests. A client with independent filesystem rights is outside this boundary.
4. Validate structured results against the approved evidence. Reject unknown or repeated citations. Resolve links from stored records, never generated URLs. A valid ID alone does not prove a claim. Store insufficient evidence as an outcome, not a recommendation. Verify any approval to change a decision outside the model, for the current idea and revision.

## Discover collection

The standalone Linux [Discover](../src/web/discover.rs) has no project routes. `GET /api/discover` lists local topics. `PUT` prepares a one-use review for a typed topic or a missing-source retry. Only a matching `POST` starts that manual collection. The [anonymous reader](../src/public.rs) uses fixed HTTPS hosts, no proxies, cookies, credentials or redirects and a ten-second timeout per request.

- **GitHub:** one `api.github.com/search/issues` page, newest first, up to 10 open public issues and 512 KiB. Quote the topic and restrict search to titles and bodies. Reject incomplete pages. Skip pull requests and closed issues. Require matching repository, API and issue URLs. No comments.
- **Ask HN:** `hacker-news.firebaseio.com/v0/askstories.json` and at most the first 12 item IDs, 64 KiB per response. No topic in these requests. Keep live `Ask HN:` stories only. This is a feed sample, not a full search or an edit cursor.
- **Evidence:** match the phrase locally in the title or body, ignoring ASCII case and requiring word boundaries. Store a source ID, canonical link, publication date, up to 200 title and 400 excerpt characters plus truncation marks, and a digest of the normalized body (title if absent). No author profiles. Count repeated IDs once. Group matching links, matching digests, identical nonempty excerpts and direct references in excerpts. This can group unrelated posts or miss paraphrases. The number of leads is not a count of independent incidents.

Version 5 adds a [Discover table](../src/library/discover.rs) keyed by topic. Each source page commits separately with its check time or error. An interrupted or failed attempt cannot replace the last complete collection. Retrying reuses successful pages, which may be older. A new search refreshes both sources. Compare retained reports without collection times to flag unchanged evidence. A complete collection covers only the bounded sample. It is **not** an analysis, a recommendation or a sharing grant.

## Review first schedules

Version 11 adds [schedules](../src/library/schedule.rs) keyed by target kind and identity, without importing permission from older records. No row or no interval means Manual. A complete Discover search is required for a topic. The [Discover review](../src/web/discover/schedule.rs) binds a one-use offer to this launch, search revision, schedule version, exact topic, destinations, query, limits, interval and first slot. It expires after five minutes. Stopping and replacing invalidate earlier approval. No project read, agent connection, delivery or spend permission follows.

The [foreground Linux runner](../src/web/runner.rs) handles Discover only with `run-schedules` and projects only with `run-schedules --projects`. No `serve` launch runs it. Intervals are 6, 24 or 168 hours, not a recurring local clock time. The UI formats slots in the browser’s time zone. Each runner works serially and waits five seconds between polls. It must be awake by the start of a slot. The claim checks the clock after obtaining the SQLite write lock and skips at 30 seconds late. This is not a real-time guarantee. Contention or other work can delay or miss a slot. No catch-up bursts. The UI shows saved state, not runner liveness.

- Claim and advance the slot in a short SQLite write transaction. A per-target file lock in the private library directory excludes competing manual and scheduled file reads or topic collections across processes. Empty lock files can remain after exit. An incomplete manual search needs a manual retry or refresh. A crash releases the lock but does not replay the claimed slot. “Unfinished” can mean running or interrupted.
- Use the same anonymous reader, GitHub first. Recheck consent before admitting each request and again in the final write transaction. Stop rejects late completion, not a request already admitted. Suspend or a three-minute job timeout abandons the attempt. Source failure or a changed public scope requires fresh approval. No partial scheduled collection replaces a saved search.
- Hold at most one local set of changed, nonempty reports per topic. Compare retained fields without check times. Discard remembers only the set’s digest until the accepted evidence changes. Keep writes a new complete search and clears the pending set together. Neither action changes an analysis, decision, ranking or agent grant. A new search revision invalidates old Discover reviews.

### Browser schedules

The [browser controller](../src/web/schedules.rs) puts Review first setup, pending reviews and a runner switch in the background session. Offers and pending reviews use the same per-target prompt store as manual public reviews: one random single-use ID per target, five minutes, never in a URL. An offer binds the kind, target, schedule version, interval and first slot, plus the search revision for a topic or the review revision and exact scope for a folder or repository. A project offer needs a successful read in this launch. Inspecting a pending review issues a separate ID for that version. Keep or discard checks it again in the write transaction. A stop, replacement, new search, new read or resolution in another tab or process therefore makes older IDs stale. They return 409 and contact no source.

- **Runner:** off on every launch, never saved and independent of schedules. Start opens a second private SQLite connection and one worker thread. It polls every five seconds and runs Discover, folder and GitHub project claims with the same functions as `run-schedules`, on Linux and macOS. It covers every approved target, including those approved in a separate Linux launch. Stop clears the flag. The worker then admits no request and drops a late result. A local error stops the runner and shows a message.
- **Time:** the runner starts at the current second plus one, so slots due before it started are skipped once they are 30 seconds late. A jump between the suspend-inclusive clock and the awake clock (`CLOCK_MONOTONIC` on Linux, `CLOCK_UPTIME_RAW` on macOS) resets the start after sleep. The same pair interrupts an admitted job.
- **Locks:** the per-target lock is a nonblocking `flock` on a no-follow file in the private library directory. It excludes a manual read in the same process, the browser runner and any other process. A test holds a lock from a child process to check this on each platform.

### Project schedules

Version 12 adds [project review bindings](../src/library/schedule/project.rs) without touching pending topics, decisions or saved results. Only a successful one-time file read can prepare a [recurring offer](../src/web/project/schedule.rs) in that launch. The five-minute offer binds the personal project ID, manual review revision, exact files used, source policy, schedule version, interval and first slot. A later manual read cannot silently change that policy.

- **Folder:** bind the approved path, directory identity and names and digests of project ignore files. Recheck ancestors, root, types, limits and ignore rules on each read. Reject new, missing or changed rules before opening selected content. A failed scheduled read also retires the folder review, so only a new one-time read can prepare another schedule. Include current edits only in the approved root files.
- **GitHub:** bind the public name, numeric ID and default branch. Check all three before following the branch. Pin the tree and selected blobs to one commit on each read. Use the same anonymous transport and object checks as a manual review. No project data enters Discover.
- **Recovery:** check permission before each file or request and at commit. An admitted operation cannot be recalled. Pause on failure or scope change. A pending summary blocks another file read. Store only bounded observations and provenance, not file bytes. Compare observation digests across manual reads and resolved summaries, and check for an existing result on the exact unedited inputs. A commit change alone is not new evidence.
- **Review:** `serve --draft PROJECT_ID` opens one pending snapshot offline. Discard or use it once with the current schedule version, even after switching to Manual. Use moves the evidence into that launch’s normal preview. It does not start sharing, change a decision or grant a return. Preserve the original read time and, for GitHub, the commit on a result.

## Discover analysis

From a complete search, select one to three reports from distinct groups. The service resolves their IDs against that topic and revision. It shares only the topic and each selected ID, publication time, title and excerpt. The [Discover bridge](../src/agent/analysis.rs) uses `mcp --discover` with a separate connection marker and tool schema. It reuses the local peer check, five-minute deadline and revocation. The exact preview and PID need approval for reading, then again for one return. A new search checkpoint invalidates the old review. A return needs the fresh review ID from `read_context`. No project, CLI export, other tools or network requests through this bridge.

`submit_result` accepts an `insufficient_evidence` reason or a candidate, never an idea or decision. A candidate cites two different reports of the same need and a distinct passage on the alternative, possibly in one of those reports. The [validator](../src/library/discover/analysis.rs) checks IDs, exact passages and required fields, not meaning, authorship or current availability. The browser shows the agent’s interpretation separately. Only the person can confirm independent demand, a common need and the remaining gap, with a dated record of what they checked and found. Source notes are plain text, never fetched. A solved or unsupported finding creates no idea. An unfinished check stays pending.

Version 6 stores the reviewed reports, response and optional human assessment in `discover_analyses`. Only a supported finding gets an idea ID. No project row or decision. A fingerprint covers the topic and sorted selected reports, including links and digests, not check times. Identical inputs reuse even an older result, not a claim of freshness. Conflicting retries cannot replace it. The service checks the revision in the write transaction and holds the live grant through commit. Later partial searches and pending checks leave previous results readable. Different selections and topics stay separate. This does not deduplicate ideas by meaning.

## Activity and recovery

Only the personal library serves [Activity](../src/library/activity.rs). This is a local snapshot, not a job log. It uses recorded results and Discover checkpoints, including earlier evidence. Version 10 adds one row per linked project for the latest approved file read: time, status and counts. It adds no rows for old links, failed first reads, metadata checks or cancellations. Success commits with the link. An incomplete read may still be running in another launch.

Discover saves a partial checkpoint before the first request and after each source. A reviewed retry keeps successful pages and their check times. An explicit new search starts both sources again. Neither replaces the last complete collection until both succeed. Project recovery requires a new review and approval. Activity stores no drafts or grants and cannot confirm agent delivery.

## Collection and retry

Read sources independently over HTTPS, respecting access rules, pagination and retry limits. For [GitHub issues](https://docs.github.com/en/rest/issues/issues), exclude pull requests and their comments. Track comments separately. Overlap update boundaries and deduplicate by source and ID. Recheck cited [Hacker News items](https://github.com/HackerNews/API) for edits or deletions. Creation time is not an edit cursor.

Commit each bounded page with its source checkpoint. That means **collected**, not **analyzed**. Group copies by origin and normalized content before analysis. Record alternative checks with query, sources and date. Reuse completed analysis only when target, evidence, alternatives, settings, model and prompt version match. After interruption, resume from saved inputs without resending a request. Keep partial results separate from the last complete snapshot.

## Implementation order

Use isolated fixtures in automated checks. No personal accounts, paid services or live inference. A scripted MCP exchange is not a real client test.

1. **Local foundation.** The [library tests](../tests/library.rs) check explicit seeding, stable IDs, evidence and decisions after reopening. [Storage tests](../src/library/tests.rs) cover isolation, failed writes and incompatible databases. CI checks formatting, build, lint and tests, including the offline demo.
2. **First browser workflow.** The [HTTP tests](../src/web/tests.rs) check request boundaries, rejected writes and session renewal. The [browser check](../tests/browser.py) opens the sample at 1440 × 900 (inline details) and 1024 × 768 (overlay). It checks evidence, a second website on a different port, and the same ID and decision after restarting with a fresh browser profile.
3. **Link one folder.** [File tests](../src/local/tests.rs) check access events, links, special files, ignore rules, changed inputs and fixed-vocabulary summaries. HTTP tests check cancellation, origin and scope enforcement. Chromium checks the editable text against the local draft, then verifies stable identity after restart.
4. **First recommendation path.** Codex CLI 0.178.0 read a synthetic draft and returned a scripted result via the [app-server](https://learn.chatgpt.com/docs/app-server) `mcpServer/tool/call` interface in a disposable, signed-out profile. This checks client transport, not the interactive UI, live inference or quality.
5. **Extend coverage.** [GitHub tests](../src/github/tests.rs) check fixed endpoints, public visibility, tree modes and content integrity. [HTTP tests](../src/web/tests/github.rs) cover cancellation and partial failure. [Discover tests](../src/web/tests/discover.rs) cover public queries, copies and recovery. [Agent tests](../src/agent/tests.rs) cover separate approval and stale reviews.
6. **Shared decisions.** Chromium checks identity, decisions, notes, gap checks and original exports across revisions and restarts. Codex CLI 0.178.0 also read a synthetic saved idea and returned one scripted note through its signed-out app-server. [Home quality](#home-quality) uses fixed cases.
7. **Public preview.** Chromium interrupts a search between sources, opens Activity offline, checks the retry scope and tests sharing controls across tabs and launches. Two fixture processes compete for a controlled slot. Chromium checks consent, discard and stop for Discover and both project sources. Project summaries open offline for a separate read and return approval. The [Linux package check](#linux-package) runs these workflows against the installed executable.

[CI](../.github/workflows/ci.yml) runs on GitHub's standard Linux and macOS runners. Both run the Rust checks, the bridge check against a second account and all scripts below except `browser.py` and `home_quality.py`, which are Linux only. [terminal.py](../tests/terminal.py) kills the background library, recovers its stale socket from a pseudo-terminal and closes that terminal. On macOS, [macos_desktop.py](../tests/macos_desktop.py) also uses the real `open` command, the default browser and the real folder dialog. It controls the keyboard, so it runs only on a disposable CI desktop. The workflow keeps its screenshots for seven days. CI does not put a machine to sleep.

SQLite refuses links in the library path. Before `cargo +stable test --locked` on a Mac, run `export TMPDIR="$(cd "$TMPDIR" && pwd -P)"` to replace the `/var` alias.

To check the CLI and MCP bridge on Linux or macOS after `cargo +stable build --locked`, run `uv run --with playwright==1.66.0 tests/agent.py`. It uses the browser suite's scripted MCP client and a synthetic service, without launching a browser or a real agent.

To repeat the optional browser check on Linux, install `uv` and Chromium (`chromium` on `PATH`). From the repository root:

```sh
cargo build --locked
uv run --with playwright==1.66.0 tests/desktop.py
uv run --with playwright==1.66.0 tests/public_reviews.py target/screenshots
uv run --with playwright==1.66.0 tests/folder_reviews.py target/folder-screenshots
uv run --with playwright==1.66.0 tests/schedules.py target/screenshots
uv run --with playwright==1.66.0 tests/browser.py target/screenshots
```

Only the tests need Playwright. `desktop.py` uses a recording opener and a fresh browser profile for the background library. Set `NEEDHOUND_TEST_CHROMIUM` to a Chromium executable if it is not on `PATH`. `public_reviews.py` checks the background router with synthetic GitHub and Discover responses, including offline results, cancellation, a partial search and a missing-source retry. `folder_reviews.py` uses a recording picker and temporary projects, not the system dialog. `schedules.py` uses the same synthetic sources and a test clock. It enables a topic, a repository and a temporary folder, starts and stops the runner, inspects the pending reviews, rejects a stale tab, checks that a changed ignore rule pauses the folder and that a restart leaves the runner off. The full Linux test uses temporary homes and projects, blocks external page requests and writes PNGs. It builds GitHub and Discover fixtures with `cargo +stable` and runs them on loopback without contacting either public source. Its scripted MCP client and CLI check read-only sharing, return approval, citation failures, retries across restarts, insufficient evidence, offline ID parity and provenance after a failed refresh. It does not run Codex.

## Linux package

From a clean checkout on native x86-64 Linux with glibc, use stable Rust via rustup, GCC, CMake, Make and Python 3.12. Use the default Cargo target directory and paths without spaces. No cross-compilation. The first build needs the locked crates. Build and verify from the repository root:

```sh
python3 packaging/linux.py
sh tests/package.sh target/needhound-0.1.0-linux-x86_64.tar.gz
```

The [builder](../packaging/linux.py) runs `cargo +stable build --release --locked`, remaps build paths and emits a versioned archive and SHA-256 file in `target/`. It packages one executable, the [user instructions](linux.md), shell helper and notices for NeedHound, Inter, Rust and the locked Linux dependencies. File order, modes, timestamps and ownership are fixed. Compare checksums with the same toolchain and inputs, not across compiler or system upgrades.

The [check](../tests/package.sh) additionally needs Chromium, `uv` and standard GNU shell tools. It verifies the checksum and contents, installs outside the checkout, checks version, help, demo, upgrade, removal, conflicts and reinstall, then runs the browser suite and Home baseline. App launches use temporary homes and only the installed binary directory on `PATH`. Test-only source servers and controlled schedule slots still use Rust fixtures. No agent or live sources required.

## Home quality

With the same Linux build, Chromium and `uv`, run the [top-five check](../tests/home_quality.py) separately:

```sh
uv run --with playwright==1.66.0 python -B tests/home_quality.py
```

The check seeds [synthetic records](../tests/home_records.py) directly in disposable libraries. It reads **Home → All ideas** in rendered order, checks the returned evidence and compares each list and API snapshot after restart. The [answer key](../tests/home_reference.py) labels needs without using recency or rank. Count a supported, unresolved need once per library in the first five rows, even across IDs. Divide by rows shown for precision and by all reference needs for coverage. Empty ratios are undefined.

| Library | Hits / shown | Hits / needs | What Home missed |
| --- | --- | --- | --- |
| Quiet | 0/0 | 0/0 | Nothing. An existing grade export, a copied incident and insufficient evidence warrant no idea. |
| Short | 2/3 | 2/3 | No approved passage suggestion. The scripted answer inferred cache failures from demo keywords. |
| Busy | 3/5 | 3/6 | Phrase search, diagram descriptions and bill splitting ranked 6, 7 and 8. A speculative rewrite and a second handover idea took two earlier slots. |

These are deliberately imperfect replies, assessments and identity decisions. Home orders eligible records by update time, not evidence strength. This checks [fixed cases](spec.md#measuring-quality-and-speed), not ingestion, automatic detection of equivalent needs, provider quality or speed. When adding a case, label the need, observations, alternative and gap before measuring. Keep the expected needs separate from the observed order.

## Integration limits and later work

- **Agents:** Prioritize Codex and Claude Code as clients, then consider OpenCode and Pi. Tool results can reach the client's provider and consume its plan or credits. A CLI login grants NeedHound neither provider access nor guaranteed quota. Never borrow login credentials. Direct requests need a supported app grant, user consent and cost controls. No provider is assumed eligible for Automatic mode.
- **History:** Start with explicit summaries of decisions and failed attempts. Import is optional and requires separate consent, project matching, redaction, deletion and revocation checks per client.
- **Execution:** Reading and reporting never authorize a launch. A worktree shares Git metadata and is not strict isolation. For a no-touch guarantee, use a disposable copy at a known revision without the original mount, shared metadata, inherited secrets, production access or unrestricted network. Verify the original is unchanged. Applying a patch, closing an idea and merging each require separate approval.
- **More sources:** Evaluate X, Reddit and Product Hunt separately for access, permitted use and cost.
