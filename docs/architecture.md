# NeedHound architecture

NeedHound is one web app behind the bare `needhound` command, on Linux and macOS. This describes the code as it is. The [product spec](spec.md) is the plan. The library must remain usable when every source and agent is offline.

## One local service

Keep one Rust package. Run one process on demand and bind it to loopback only. No hosted backend, always-on daemon, separate database server or additional runtime to install.

- **Web:** Use Axum on Tokio for HTTP routing, request limits and shared authentication checks. Embed one HTML shell, CSS and native JavaScript modules in the binary. No frontend build chain or remote assets.
- **Application:** Rust owns project identity, permissions, evidence checks, decisions and jobs. Keep routes thin.
- **Storage:** Keep `rusqlite` with bundled SQLite. Run blocking database work off the async request loop. Use short transactions and never hold one open while waiting for a source or agent. Bundling needs a C compiler at build time, not on the installed desktop.

Loopback is not authentication. Check the exact Host and port. Require an unpredictable per-launch token for browser API calls. Check Origin on writes and protect against cross-site requests. Reject foreign origins, including other localhost ports. No permissive CORS, state-changing GETs or arbitrary file routes. Serve a restrictive content security policy. Render evidence and agent output as untrusted text, never HTML or instructions.

The service binds `127.0.0.1` on a port that the OS chooses at the first start. The library keeps that port for the next start, so open tabs and bookmarks still work. If another program has taken it, the OS chooses a new one. The page passes a random session value to the API in a request header, not in a URL or cookie. These checks keep other websites out. They do not protect against untrusted programs running on the same computer.

The [launcher](../src/launcher.rs) starts one background library per private `~/.needhound` on Linux and macOS. It resolves links on the way to the home folder first, because SQLite refuses a library behind a link. `~/.needhound` itself must be a real private folder. One file lock serializes commands. The child starts a new session and holds a separate lock until shutdown. A relative Unix socket inside the private directory avoids platform path length limits. Both ends check the peer user ID and match parent and child PIDs on startup. Only a live control connection can report the port. That connection and an authenticated `POST /api/quit` can request shutdown. No PID files, saved tokens or login service. A stale socket is removed only with the service lock and a refused connection.

Before creating its own locks and pipes, the launcher marks inherited descriptors above standard error close-on-exec using `/proc/self/fd` on Linux or `/dev/fd` on macOS. Neither the background service nor the browser opener keeps a caller’s pipes or locks alive.

Before asking `xdg-open` or `open` to open the loopback URL, the launcher checks the root HTTP response and gets a final acknowledgement on that same control connection. A failed initial handshake ends the child. Reopening a running service reuses its session. Restarting creates a new session.

### Pages and the API

[web.rs](../src/web.rs) serves one shell for every address in `PAGES` and a 404 status with the same shell for any other. The shell carries the session value and the saved theme. [assets.rs](../src/web/assets.rs) lists every embedded file. Tests compare that list with `web/` and refuse HTML built from text. Views live in `web/js/views`, one file each. Only `web/js/api.js` sends requests.

- Every API error is `{"error":{"code","message","field"}}` from [error.rs](../src/web/error.rs). The interface branches on `code` and shows `message`.
- `GET` never writes, reads a project, starts a program or contacts a service. `PUT` prepares, `POST` approves and `DELETE` cancels.
- `PUT` returns a random value for exactly what it shows. [approvals.rs](../src/web/approvals.rs) keeps up to 64 per workflow in memory. Each works once, for five minutes of a clock that includes sleep, and a newer one for the same target replaces it. Never put one in an address or in browser storage.
- `GET /api/state` gives one version number for the library and for work in progress. The page asks every two seconds while something runs, and otherwise when it gets focus.
- One read of a folder or repository goes through [read.rs](../src/web/read.rs): the same locks, link, activity and evidence for both.

## One library

Keep one versioned, per-user SQLite database outside project folders. Separate project IDs from display names and paths. Give each idea a stable ID, a target, a revision and linked evidence. Store decisions separately from generated text. Browser state is a view, never a second library.

The [Rust library](../src/library.rs) opens `needhound.sqlite3` in an absolute data directory supplied by the service. A new library is empty. An upgrade runs in one transaction, so a failed one leaves the file as it was. A library from a newer version is refused.

The library reads personal project ideas and supported Discover records in one SQLite snapshot. Home sorts by the original result or assessment time, not the bookmark or agent note date. Earlier Discover evidence stays labeled.

Version 7 registers existing idea IDs and converts saved and unsaved bookmarks to the first entry in a [decision log](../src/library/decisions.rs). Old bookmarks have no known date. The latest version wins. A personal write checks scope, idea revision and decision version in one transaction. A stale write needs a refresh. Undo appends the previous state. A retry or a new source check never writes a decision.

Version 8 adds [agent notes](../src/library/evidence.rs). Store one unverified source and observation (160 and 1,024 UTF-8 bytes), the revision and the receipt time. The same trimmed text pair for the same ID and revision keeps the first row. Reports neither revise evidence nor change decisions, dates on original records or ranking. Refresh other tabs to see changes.

Version 2 validates the version 1 schema before adding `local_links` in a transaction. A link joins a personal project ID to a folder identity (device, inode and creation time), last approved path and names of files used. Renaming the same folder on the same filesystem keeps its ID after a new review. Replacing it or copying it to a new folder does not. A link is not a permission or a content snapshot.

### Identity across results

Version 9 adds [snapshot links](../src/library/identity.rs), project read times and local gap checks without rewriting older records. Each existing ID stays independent. A new result after the first recommendation in a project or the first supported Discover idea waits outside Home and decisions. Only the person can confirm the same audience, problem and outcome or keep it separate. No matching by title. Both comparison and linking recheck the pending snapshot, exact scope, current revision, decision and gap-check versions in a transaction. Original references keep their original text and provenance.

A link keeps the stable ID. Advancing also requires a later result, no older read or source check, and a cited observation not seen on earlier revisions. Compare project facts or Discover excerpts (title if empty). A matching body digest or repeated excerpt counts once. Agent wording, uncited reports, collection dates and selection order do not qualify. The person judges whether a difference matters. Older notes keep their revision. An upstream fix needs a separate local confirmation, never a change to the decision.

### Version 13

Version 13 adds [settings](../src/library/settings.rs), a permanent `mark` and a state for each project, up to three ideas for one result, the agent and evidence of each result, [agent runs](../src/library/runs.rs), fingerprints of shared items, an [event log](../src/library/activity.rs) and what a stopped or interrupted search had finished. Existing rows keep their values. An old result has no recorded agent, type or audience. The shapes that the API, the agent bridge and the library share are in [packet.rs](../src/packet.rs), and the reasons to refuse a write are in [refusal.rs](../src/library/refusal.rs).

`record_run` saves one agent result. It checks every field, resolves cited item IDs against the approved items and stores only those items. The same result again is accepted without a new idea. A different one is refused.

### Disconnecting, moving and removing

A project is `linked`, `not_found` (its folder or repository was missing at the last look) or `disconnected`. [projects.rs](../src/web/projects.rs) and [removal.rs](../src/web/removal.rs) change that.

- **Disconnect** keeps every record. It stops an open run, ends the schedule and drops a scheduled result that waits for review. Reviews that were opened before it no longer work. Only a new approved read connects the project again.
- **Locate** compares the old and new folder first, without reading a file. The ideas stay, also when it is a different folder. The schedule stays off. One folder can belong to one project only.
- **Remove** takes one project, one topic or everything. The approval belongs to the numbers on the screen. If they changed, nothing is deleted. A topic keeps the ideas that came from it, with the reports they cite.

[Deletion](../src/library/removal.rs) is one transaction. SQLite overwrites deleted text with zeros (`secure_delete`), and `VACUUM` before and after clears what earlier versions left in the file. This covers the library and its journal, not backups, snapshots or freed disk blocks. A read, search or scheduled job that was on its way checks before each request and before it saves. If its project or topic is gone, it saves nothing.

## Local folders

The [folder selector](../src/web/browsing/folder.rs) accepts `PUT /api/folder` with an empty JSON object for the system window, or with one typed path. Both go through the same checks and give the same reasons for a refusal. For the window, the service runs a fixed `choose folder` script with `/usr/bin/osascript` on macOS or `/usr/bin/zenity` on Linux. The macOS script first starts as a small AppKit app and asks for focus, so keys such as Escape reach the dialog instead of the browser and assistive tools can read it. One dialog or folder read can run at a time. The dialog times out after five minutes. Choosing a folder pins a directory handle and returns a metadata preview with a single-use ID. A new preview for the same folder replaces the previous one. `DELETE` cancels. `POST` needs the ID and selected names, and checks the saved review version before the read. The prompt expires after five minutes and does not survive restart.

Use a standalone project on a trusted local filesystem. Both resolvers refuse links in the project path and check ancestor metadata for `.git`, `.gitignore` and `.ignore` rather than reading inherited rules. [Linux](../src/local/linux.rs) uses `openat2`, `statx` creation times and `/proc/self/fd`. [macOS](../src/local/darwin.rs) maps the standard `/var` and `/tmp` links to their verified targets under `/private`, opens each directory without following links and identifies the root by device, inode and birth time. File handles must stay on the root device and match the exact name under the physical root, even on case-insensitive volumes. A differently capitalized input can be unavailable. Unsafe ignore rules stop the review.

- **Before consent:** [Inspect metadata](../src/local.rs) for a fixed list of root files and ignore rules. `DELETE` consumes the review without a read. An authenticated `POST` accepts only a nonempty subset of available names. It consumes the same single review, even if a read fails.
- **After consent:** First check any listed `.git/info/exclude`, `.gitignore` and `.ignore` files. Exclude a file if either case-sensitive or case-insensitive matching excludes it. Case folding alone can miss a negated range like `[!a-z]*.md`. Ignore re-inclusions. No global Git configuration, custom excludes files or Git commands. Do not select a private file that relies on those settings. Unsafe or unreadable rules stop the review. Linked worktrees with a `.git` file are not supported.
- **Read limits:** Only `README.md`, `Cargo.toml`, `package.json` and `pyproject.toml` can supply facts. Resolve beneath a pinned directory without crossing mounts or following links. Check the actual file handle, single link, regular type, size (64 KiB per input), timestamps and identity. Recheck metadata around the read and reject changes. No recursion, script execution or source rendering. These checks are not a filesystem-wide atomic snapshot. Use a trusted local filesystem, not an adversarial or network mount.
- **Evidence:** [Items](../src/summary.rs) that a person can choose one by one. A README gives one item for each paragraph, list, table or code block, with its nearest heading. A short line such as "Then run:" stays with the block below it. Images, comments, link addresses and lists of internal links are left out. A manifest gives its name and description, dependency names with versions, script names and tool names, never a command, a path or an address. An item holds at most 2,000 bytes and a read at most 500 items for each file.
- **Items that cannot be chosen:** [text that looks like a password, a token or a private key](../src/summary/secrets.rs), and text with characters that nobody sees. The server drops the text of such an item and keeps its place. This is a safety net, not a guarantee.
- **What is kept:** items stay in memory for 30 minutes. The database holds SHA-256 fingerprints of the items of the last read, the time when the project first had exactly these items, and fingerprints of the items that an agent read. A read that finds the same items again points to the newest result since that time. It holds the text of an item only when a result cites it. A schedule keeps fingerprints and the number of changed items, never their text. Discard raw input after processing. If no file has text to choose from, save no link.

**What the preview says.** All four names are listed. A file that cannot be selected has a reason: not in this folder, a link, larger than 64 KB, on another disk, not a normal file or no permission. The system answers the last one without opening the file.

**Changes after the preview.** A file’s change time only moves in steps, often several milliseconds long. A same-size rewrite in the same step as the preview could restore the old modification time and look unchanged. So the preview reads the system clock before it inspects the files, and returns only when every change time is at least 10 ms older than that reading (2 seconds if the filesystem appears to store whole seconds). Any later write then gets a newer change time and the read is refused. The preview waits and inspects again for up to three seconds. It fails if a file keeps changing. If a change time lies more than a moment in the future, it names that file and asks to check the clock. This reads no contents before consent. It relies on the system clock not being set back, and it cannot see writes by a program that already had the file mapped into memory.

## Public GitHub repositories

`PUT /api/public/github` accepts a repository name or clean HTTPS GitHub link and contacts nothing. The [reader](../src/github.rs) accepts no other host, credentials, port, query or extra path. Only the parsed name enters the lookup. Then:

1. An approved `POST` starts three anonymous HTTPS requests to `api.github.com`: repository metadata, the default branch and its nonrecursive Git tree. Require a matching public name, a numeric repository ID, a complete tree and full Git object IDs. Only simple default branch names up to 128 ASCII letters, digits, dots, hyphens or underscores are supported. Use the numeric repository ID after lookup. Ignore URLs from responses.
2. Show the pinned commit and eligible files from the same four root names as the local preview. Only regular blobs of 1 to 65,536 bytes qualify. Local ignore settings do not apply to published files. `POST /api/public/github/files` requires the commit and a nonempty selection. Fetch up to four raw blobs by ID from that tree. Check size and Git object hash, then make the same items as for a folder. A file without text to choose from is skipped with a reason.
3. No Git commands, credentials, cookies, proxy settings or redirects. Each request has a ten-second timeout and each metadata response a 512 KiB limit. A missing object, rate limit, wrong hash or interrupted read discards that attempt. If the repository is linked, Activity shows the failed attempt, because it left the computer. Start over explicitly. No partial link, automatic retry or replacement of a previous result.

Version 4 adds `github_links` and migrates results in a transaction. Repository ID, not name or commit, determines project identity. A rename keeps the ID when reviewed under its new name. A replacement gets its own project. Store the latest link separately from each result's original repository ID, name and commit.

## Agent runs

An agent starts [`needhound mcp`](../src/agent/bridge.rs) itself. This MCP server has two tools, `read_context` and `submit_result`, holds no text and writes nothing. It asks the background app over `~/.needhound/agent.sock`. The folder and the [socket](../src/agent/door.rs) must be private, and [both ends check](../src/agent/peer.rs) that the other process runs as the same user. NeedHound knows a program by its connection. A program names itself, so its name is shown, but it proves nothing.

`PUT /api/runs` writes the [exact text](../src/web/runs/text.rs) and returns it with a one-use ID. Nothing can read it. `POST` opens the run, one at a time. The [desk](../src/web/runs/desk.rs) holds every rule about access:

- The first program with the name of the chosen agent claims the review. Any other name waits until the person allows it, and the answer counts only for the name they saw. The page ignores a press in the first moment after the question appears, because it was meant for something else. Nobody else can read the review after that.
- The library records who read the text and when before the text leaves. If it cannot, the text stays.
- The agent gets the shown text byte for byte. Only a review ID, the permission for a result and the time left are added before it.
- A result needs its own permission. The permission, the time, the reader and the open connection are checked again inside the transaction, just before the commit.
- A run ends after ten minutes without a reader, fifteen minutes after the first read, on **Stop**, when the reader closes, or when its project, search, idea or decision changes. A restart marks it as interrupted and never sends the text again.

The library keeps the size, the item names, your question and the outcome of a run, never the text. `GET /api/runs/{id}` returns the text only while the run is open. A result that waited for a comparison shows the idea it became.

## Read and share boundaries

1. The local process confirms the chosen root and identity. Check that each file is still inside the root when opening it. Limit reads to approved regular files with a size cap. Skip links, junctions, nested repositories, ignored files, dependencies, credentials and `.env*` files. Run no hooks, scripts or project commands.
2. Build the preview locally. Bind one-time approval to the target, source revision, exact reviewed content and recipient. If these change, require review again. Release only the approved snapshot, not a fresh read or filesystem access. Keep provider credentials in the OS credential store, not logs, browser storage, fixtures or prompts.
3. Bind each agent grant to an approved project identity, host and allowed actions. Check on every call, including after revocation. A folder name or model-supplied project ID is not proof of access. Reject ambiguous copies and cross-project requests. A client with independent filesystem rights is outside this boundary.
4. Validate structured results against the approved evidence. Reject unknown or repeated citations. Resolve links from stored records, never generated URLs. A valid ID alone does not prove a claim. Store insufficient evidence as an outcome, not a recommendation. Verify any approval to change a decision outside the model, for the current idea and revision.

### Agent setup

[agents.rs](../src/web/agents.rs) connects Claude Code and Codex through their own commands. NeedHound never edits their settings files.

- **Only after a click:** opening the page starts no program and shows the last check. **Check this computer** runs the version, sign-in and settings commands of each program. They may contact their provider.
- **How a program runs:** by its full path, without a shell and without input, in `/`, so no project settings apply. It gets 10 seconds, and then its whole process group ends. One check or change runs at a time. A change that has started runs to its end, also when the page closes.
- **Another entry is never changed:** NeedHound reads the entry `needhound` before each change, because Codex replaces an entry without a question. An entry is ours only if it is in the user settings and starts a program named `needhound` with the one argument `mcp`. The request must repeat the command that the page showed.
- **What is kept:** whether the program was found, its version, signed in or not, the kind of sign-in and the path in our entry. Never an account, an organisation or a key. The words of a program that failed are shown once and not saved.

## Discover collection

[Discover](../src/web/discover.rs) has no access to projects. `GET /api/public/discover` lists local topics. `PUT` prepares a one-use review for a typed topic or a missing-source retry. Only a matching `POST` starts that manual collection. The [anonymous reader](../src/public.rs) uses fixed HTTPS hosts, no proxies, cookies, credentials or redirects and a ten-second timeout per request.

- **GitHub:** one `api.github.com/search/issues` page in the order of best match, up to 10 open public issues and 512 KiB. The newest issues often hold the words apart, and the local phrase match then drops them. Quote the topic and restrict search to titles and bodies. Reject incomplete pages. Skip pull requests and closed issues. Require matching repository, API and issue URLs. No comments.
- **Ask HN:** one page of the [Hacker News search](https://hn.algolia.com/api), `hn.algolia.com/api/v1/search`, up to 20 posts with the tag `ask_hn` and 64 KiB. Algolia runs this service and receives the words of the topic, without hyphens at the start or end of a word, because a hyphen in front of a word means “without this word” there. The page holds the text of each post, so no second request follows. Reject a page with another kind of post. Keep titles that start with `Ask HN:`. The search covers all years, so a post can be old, and it can still hold a post that was removed from Hacker News since.
- **Evidence:** check each match locally, ignoring case and requiring whole words. A GitHub issue must hold the topic as one phrase in its title or body. People rarely write Ask HN posts in the same phrase, so there each word, or its plural or singular, must be in the title or close together in the text. Then the title and the excerpt show every word. Store a source ID, canonical link, publication date, up to 200 title and 400 excerpt characters plus truncation marks, and a digest of the normalized body (title if absent). No author profiles. Count repeated IDs once. Group matching links, matching digests, identical nonempty excerpts, direct references in excerpts and Ask HN posts by one person. For that, keep the IDs of the posts that belong together, not the name. This can group unrelated posts or miss paraphrases. The number of leads is not a count of independent incidents.

Version 5 adds a [Discover table](../src/library/discover.rs) keyed by topic. Each source page commits separately with its check time or error. An interrupted or failed attempt cannot replace the last complete collection. Retrying reuses successful pages, which may be older. A new search refreshes both sources. Compare retained reports without collection times to flag unchanged evidence. A complete collection covers only the bounded sample. It is **not** an analysis, a recommendation or a sharing grant.

## Review first schedules

Version 11 adds [schedules](../src/library/schedule.rs) keyed by target kind and identity, without importing permission from older records. No row or no interval means Manual. A complete Discover search is required for a topic. The [review](../src/web/schedules.rs) binds a one-use offer to this launch, search revision, schedule version, exact topic, destinations, query, limits, interval and first slot. It expires after five minutes. Stopping and replacing invalidate earlier approval. No project read, agent connection, delivery or spend permission follows.

The [runner](../src/web/runner.rs) covers topics, folders and repositories. Intervals are 6, 24 or 168 hours, not a recurring local clock time. The UI formats slots in the browser’s time zone. It works serially and waits five seconds between polls. It must be awake by the start of a slot. The claim checks the clock after obtaining the SQLite write lock and skips at 30 seconds late. This is not a real-time guarantee. Contention or other work can delay or miss a slot. No catch-up bursts.

- Claim and advance the slot in a short SQLite write transaction. A per-target file lock in the private library directory excludes competing manual and scheduled file reads or topic collections across processes. Empty lock files can remain after exit. An incomplete manual search needs a manual retry or refresh. A crash releases the lock but does not replay the claimed slot. “Unfinished” can mean running or interrupted.
- Use the same anonymous reader, GitHub first. Recheck consent before admitting each request and again in the final write transaction. Stop rejects late completion, not a request already admitted. Suspend or a three-minute job timeout abandons the attempt. Source failure or a changed public scope requires fresh approval. No partial scheduled collection replaces a saved search.
- Hold at most one local set of changed, nonempty reports per topic. Compare retained fields without check times. Discard remembers a digest of each new report, so only other reports come back. Keep writes a new complete search and clears the pending set together. Neither action changes an analysis, decision or ranking. A new search revision invalidates old Discover reviews.

### Browser schedules

[schedules.rs](../src/web/schedules.rs) holds setup, pending reviews and the runner switch. Offers and pending reviews use the same approvals as manual reviews. An offer binds the kind, target, schedule version, interval and first slot, plus the search revision for a topic or the review revision and exact scope for a folder or repository. A project offer needs a successful read in this launch. Inspecting a pending review issues a separate ID for that version. Keep or discard checks it again in the write transaction. A stop, replacement, new search, new read or resolution in another tab or process therefore makes older IDs stale. They answer `stale` and contact no source.

- **Runner:** off on every launch, never saved and independent of schedules. Start opens a second private SQLite connection and one worker thread. It polls every five seconds for every approved target. Stop clears the flag. The worker then admits no request and drops a late result. A local error, a full disk or a crash stops the runner and shows a message. A new start first waits for the last request of the one before.
- **Time:** the runner starts at the current second plus one, so slots due before it started are skipped once they are 30 seconds late. A jump between the suspend-inclusive clock and the awake clock (`CLOCK_MONOTONIC` on Linux, `CLOCK_UPTIME_RAW` on macOS) resets the start after sleep. The same pair interrupts an admitted job.
- **Locks:** the per-target lock is a nonblocking `flock` on a no-follow file in the private library directory. It excludes a manual read in the same process, the browser runner and any other process. A test holds a lock from a child process to check this on each platform.

### Project schedules

Version 12 adds [project review bindings](../src/library/schedule/project.rs) without touching pending topics, decisions or saved results. Only a successful one-time file read can prepare a [recurring offer](../src/web/schedules.rs) in that launch. The five-minute offer binds the personal project ID, manual review revision, exact files used, source policy, schedule version, interval and first slot. A later manual read cannot silently change that policy.

- **Folder:** bind the approved path, directory identity and names and digests of project ignore files. Recheck ancestors, root, types, limits and ignore rules on each read. Reject new, missing or changed rules before opening selected content. A failed scheduled read also retires the folder review, so only a new one-time read can prepare another schedule. Include current edits only in the approved root files.
- **GitHub:** bind the public name, numeric ID and default branch. Check all three before following the branch. Pin the tree and selected blobs to one commit on each read. Use the same anonymous transport and object checks as a manual review. No project data enters Discover.
- **Recovery:** check permission before each file or request and at commit. An admitted operation cannot be recalled. Pause on failure or scope change. A pending summary blocks another file read. Store only bounded observations and provenance, not file bytes. Compare observation digests across manual reads and resolved summaries, and check for an existing result on the exact unedited inputs. A commit change alone is not new evidence.
- **Review:** a pending result opens offline. Discard or keep it once with the current schedule version, even after switching to manual. Neither shares anything, changes a decision or grants a return.

## Discover analysis

An analysis covers one to three reports from distinct groups of a complete search. The library resolves their IDs against that topic and revision.

A result is an `insufficient_evidence` reason or a candidate, never an idea or decision. A candidate cites two different reports of the same need and a distinct passage on the alternative, possibly in one of those reports. The [validator](../src/library/discover/analysis.rs) checks IDs, exact passages and required fields, not meaning, authorship or current availability. The browser shows the agent’s interpretation separately. Only the person can confirm independent demand, a common need and the remaining gap, with a dated record of what they checked and found. Source notes are plain text, never fetched. A solved or unsupported finding creates no idea. An unfinished check stays pending.

Version 6 stores the reviewed reports, response and optional human assessment in `discover_analyses`. Only a supported finding gets an idea ID. No project row or decision. A fingerprint covers the topic, your question and the sorted selected reports, including links and digests, not check times. So another question about the same reports has its own result. Identical inputs reuse even an older result, not a claim of freshness. Conflicting retries cannot replace it. The library checks the revision in the write transaction. Later partial searches and pending checks leave previous results readable. Different selections and topics stay separate. This does not deduplicate ideas by meaning.

## Activity and recovery

[Activity](../src/library/activity.rs) is a local record. The event log keeps one row for each read, search and check, with its time, outcome and what left the computer. Scheduled reads and the person’s answers to them are in the same list. `GET /api/activity` joins it with agent runs, 30 lines at a time, and names the last attempt and the last complete result of each project and topic. For older records it uses recorded results and Discover checkpoints. Version 10 adds one row per linked project for the latest approved file read: time, status and counts. It adds no rows for old links, failed first reads, metadata checks or cancellations. Success commits with the link. A read that NeedHound did not finish becomes interrupted at the next start.

Discover records a search before the first request and saves a checkpoint after each source. **Stop** and quitting prevent the next request, and a late answer is not saved. A stopped or interrupted search keeps the source that finished and goes on only after a new review. A reviewed retry keeps successful pages and their check times. An explicit new search starts both sources again. Neither replaces the last complete collection until both succeed. Project recovery requires a new review and approval. Activity stores no drafts or grants and cannot confirm agent delivery.

## Run and check

`cargo +stable run --locked` opens the app with your own library. Two more ways to open it need no library, source or agent:

- `python3 tests/fixture.py [FOLDER]` runs the real routes with a fake GitHub, Ask HN, folder window and clock. Its help text says how to change them while it runs.
- `python3 tests/design.py` serves the same pages with a server written in JavaScript that runs in the browser, for work on a screen. `/gallery` lists every state. Neither it nor `tests/mock` is in the binary.

Use isolated fixtures in automated checks. No personal accounts, paid services or live inference. The [HTTP tests](../src/web/tests.rs) check sessions, consent, staleness and network use on every route. The [file tests](../src/local/tests.rs), [GitHub tests](../src/github/tests.rs) and [library tests](../src/library/tests.rs) cover their parts, and the [upgrade tests](../src/library/migrate/tests.rs) open a library from each earlier version. The browser checks need `uv` and Chromium (`chromium` on `PATH`, or `NEEDHOUND_TEST_CHROMIUM`):

```sh
cargo +stable build --locked
uv run --with playwright==1.66.0 tests/shell.py target/screenshots
uv run --with playwright==1.66.0 tests/design.py check
uv run --with playwright==1.66.0 tests/desktop.py
uv run --with playwright==1.66.0 tests/settings.py
uv run --with playwright==1.66.0 tests/agents.py
uv run --with playwright==1.66.0 tests/setup_clients.py CLAUDE CODEX
uv run --with playwright==1.66.0 tests/folder_reviews.py target/screenshots
uv run --with playwright==1.66.0 tests/public_reviews.py target/screenshots
uv run --with playwright==1.66.0 tests/schedules.py target/screenshots
uv run --with playwright==1.66.0 tests/schedule_states.py
uv run --with playwright==1.66.0 tests/breaks.py
uv run --with playwright==1.66.0 tests/flows.py
uv run --with playwright==1.66.0 tests/ideas.py
uv run --with playwright==1.66.0 tests/projects.py
uv run --with playwright==1.66.0 tests/runs.py
uv run --with playwright==1.66.0 tests/discover.py
uv run --with playwright==1.66.0 tests/journey.py PROGRAM HOME
```

[shell.py](../tests/shell.py) opens every address at five sizes and checks that opening one writes and contacts nothing. It also stops and restarts the service under an open page. [desktop.py](../tests/desktop.py) uses the built program with a recording opener. [settings.py](../tests/settings.py) goes from the first start through the example and Settings, quits and starts again. [agents.py](../tests/agents.py) reaches every state of the agent setup with [stand-in programs](../tests/fake_agents.py). [setup_clients.py](../tests/setup_clients.py) does the setup with the real Claude Code and Codex, signed out, in an empty home folder. [folder_reviews.py](../tests/folder_reviews.py), [public_reviews.py](../tests/public_reviews.py) and [schedules.py](../tests/schedules.py) go through the consent steps on synthetic sources.

[breaks.py](../tests/breaks.py) tries to break the pages with double clicks, held keys, late clicks and slow or failed answers. **The protections it checks are part of consent.** [flows.py](../tests/flows.py) goes through the main paths. Both run the same steps against the JavaScript server and the real routes. [runs.py](../tests/runs.py) goes through every state of an agent run on the real routes, with a scripted agent on the real `needhound mcp`. With `SCREENS=folder` it keeps a picture of each state. [ideas.py](../tests/ideas.py) reaches every state of Home, an idea, a comparison, the library and search on the real routes, also with a second window. [projects.py](../tests/projects.py) goes through every state of the project screens on the real routes, and searches the raw library files after each removal. [stage.py](../tests/stage.py) explains the options, and how a check says that it waits for an unfinished part.

[audit.py](../tests/audit.py) looks for accessibility errors, overlaps, cut text and sideways scrolling in every state and at every address. It downloads one pinned test library, axe-core, into `target/`.

[CI](../.github/workflows/ci.yml) runs on GitHub's standard Linux and macOS runners. What depends on the system runs on both. What only a page can break runs once, on Linux. On both, CI also installs NeedHound with the one command into an empty home folder, runs [journey.py](../tests/journey.py) from the first start to a saved project idea and a saved Discover idea, and builds and checks the package. The packages are kept as files of the run. [terminal.py](../tests/terminal.py) kills the background service, recovers its stale socket from a pseudo-terminal and closes that terminal. On macOS, [macos_desktop.py](../tests/macos_desktop.py) also uses the real `open` command, the default browser and the real folder window. It controls the keyboard, so it runs only on a disposable CI desktop. CI does not put a machine to sleep.

SQLite refuses links in the library path. Before `cargo +stable test --locked` on a Mac, run `export TMPDIR="$(cd "$TMPDIR" && pwd -P)"` to replace the `/var` alias.

## Packages

`cargo install --locked --git` is the normal way to install, because it needs no release and no signature. A program that was built on the same Mac has no download mark, so macOS runs it without a question.

From a clean checkout on x86-64 Linux with glibc or on a Mac with Apple silicon, use stable Rust via rustup, a C compiler and Python 3.12 or newer. Use the default Cargo target directory and paths without spaces. No cross-compilation. The first build needs the locked crates. Build and check from the repository root:

```sh
python3 packaging/build.py
sh tests/package.sh target/needhound-0.1.0-linux-x86_64.tar.gz
```

The [builder](../packaging/build.py) runs `cargo +stable build --release --locked`, remaps build paths and writes a versioned archive and its SHA-256 file to `target/`. The archive holds the program, the [instructions](install.md), a [shell helper](../packaging/manage.sh) and the licences of NeedHound, Rust, every locked dependency, and each typeface and icon set in `web/`. The build fails if a dependency has no licence file. File order, modes, timestamps and ownership are fixed. Compare checksums with the same toolchain and inputs, not across compiler or system upgrades.

The [check](../tests/package.sh) also needs Chromium and `uv`. It verifies the checksum and contents, installs in a home folder with a space in its path, checks version, help, upgrade, removal, conflicts and reinstall, then runs the desktop check and the Home baseline with the installed program. No agent or live source is needed.

The program is not signed or notarised. That needs a paid Apple developer account.

## Home quality

With a debug build, Chromium and `uv`, run the [top-five check](../tests/home_quality.py) separately:

```sh
uv run --with playwright==1.66.0 python -B tests/home_quality.py
```

The check seeds [synthetic records](../tests/home_records.py) directly in disposable libraries. It reads Home in rendered order, checks the returned evidence and compares each list and API snapshot after restart. The [answer key](../tests/home_reference.py) labels needs without using recency or rank. Count a supported, unresolved need once per library in the first five rows, even across IDs. Divide by rows shown for precision and by all reference needs for coverage. Empty ratios are undefined.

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
