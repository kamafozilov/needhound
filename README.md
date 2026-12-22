# NeedHound

**Decide what to improve in a project or what to build next.**

NeedHound is a local-first assistant for developers. Each recommendation should show the problem, the evidence, the closest existing solution and the gap it leaves. The goal is a direction worth exploring, not a build plan.

**What runs today:** a personal library on Linux, reviews of local folders and public GitHub repositories, and project-free public searches. You can share selected reports or a reviewed draft with a local agent and separately allow one result. NeedHound makes no model calls. The sample and command-line demo use fictional data.

**Linux x86-64 desktop preview:** [Install, upgrade or remove a local archive](docs/linux.md) or [build and check one](docs/architecture.md#linux-package). With the installed binary, replace `cargo run --locked --` or `target/debug/needhound` in the examples below with `needhound`.

## Open your ideas offline

Run `needhound` to open your personal Home in the default browser. From a source checkout, use stable Rust, Cargo and a C compiler for bundled SQLite:

```sh
cargo run --locked
```

After the first build, run `target/debug/needhound` offline. The prompt returns while the library runs. Run it again to reopen the same instance. If the browser doesn’t open, use the printed `http://127.0.0.1:…/` address on this computer. Never forward that port.

- `needhound status` shows the address without starting anything. `needhound start --no-open` skips the browser.
- `needhound stop` stops this background library only. Closing a tab doesn’t stop it. Nothing starts at login.
- Opening Home or switching pages only reads local records. Each folder read needs your approval. This window doesn’t share with agents. Schedules run only after you choose **Start runner**.

The Linux preview has been tested locally. The macOS source build is experimental, not a Mac package or a verified Mac release. Agent sharing still uses the separate Linux commands below.

- **Home** combines project recommendations and [Discover ideas you confirmed](#review-a-possible-idea), newest evidence first. **Projects** narrows the list to one project.
- **Save idea** adds it to **Library**. **Dismiss** and **Mark implemented** hide it from recommendations everywhere. Neither changes files or issues. **Undo** returns to the previous decision. **Restore as unsaved** clears a dismissal or implementation.
- **Activity** shows the latest recorded read or collection separately from the last analysis for each target. Reopen it to refresh. Opening Activity never retries or shares anything.

### Review a folder in the same window

1. Select **Local folder** and then **Choose folder**. Pick a standalone project in the system dialog. NeedHound checks file names and metadata, not contents. On Linux the dialog needs `/usr/bin/zenity`. Without it, use the [terminal selector](#preview-one-local-project).
2. Check the folder path and listed ignore rules. Select individual files, including the README if you want it. Only project ignore rules apply. Leave private files unchecked. **Cancel** reads no contents and saves no link.
3. Choose **Link and read** within five minutes. Review the local summary and skipped files. No code runs and nothing is shared. Only a successful read saves a link. To read again, choose the folder again.

See the [file and folder limits](docs/architecture.md#local-folder-preview). On macOS, a path starting with `/var` or `/tmp` may appear under `/private`.

### Review public sources in the same window

- **GitHub** opens linked repositories and saved results offline. Enter `owner/repository` or a clean HTTPS GitHub link. **Review repository** shows the target locally. **Check repository** looks up public metadata and the root file list. Check the commit, choose files and select **Link and read** to see the local summary. An exact match lets you reopen the original result with its original commit. The draft itself is not saved.
- **Discover** opens local topic history. Enter a public topic and choose **Review search** to see the destinations and outgoing query. **Collect once** searches public GitHub issues and filters an Ask HN sample locally. If a source fails, review a retry for just the missing sources. You can still open the last complete search.
- **Home** returns to the personal library. A summary or lead isn’t a recommendation. A new review of the same target replaces the earlier prompt across tabs. Approve each step within five minutes. Leaving the page doesn’t recall an approved request.

### Schedule reviews in the same window

Every topic, folder and repository starts in **Manual**. A search or read never enables a schedule.

1. Open **Schedule**, or choose the schedule button after a complete Discover search or after **Link and read** in Local folder or GitHub. Choose 6 hours, 24 hours or 7 days. **Review schedule** shows the first slot and the exact scope: the GitHub query and Ask HN feed for a topic, the path, files and ignore rules for a folder, or the repository ID, branch and files for a repository. **Enable schedule** approves repeating only those reads. A folder or repository needs a successful read in this launch first.
2. Choose **Start runner** to collect. The runner is off on every launch and stops with **Stop runner** or `needhound stop`. Closing the tab doesn’t stop it. Keep the computer awake. Missed times are skipped, not replayed. A busy target or a stopped runner skips the slot.
3. **Ready to review** lists changed reports and summaries. **Inspect** shows them locally. **Keep in Discover** replaces the last complete search. **Use summary** shows a project’s new observations here. **Discard** keeps the earlier state. Nothing is shared and no agent starts.
4. **Switch to Manual** stops a target across launches and keeps a pending review. Any change makes an open approval in another tab stale. It is rejected without contacting a source. Prepare it again.

Each scheduled folder read includes current edits in the approved files. A moved or replaced folder, a missing or unsafe file or a changed ignore rule pauses the schedule. Choose the folder again to approve a new one.

Use only public names and topics. Each contacted service sees your IP address. No sign-in or project credentials. See the [GitHub limits](#preview-a-public-github-repository), [Discover coverage](#discover-public-reports) and separate Linux review options below.

### Check or stop sharing

On Linux, `needhound serve --library` opens the same records in a separate foreground service with sharing controls. Open **Settings** there or **Sharing access** in a project, results or Discover window. Use the address printed by the original command, even after closing a tab. Check the local process ID, reviewed content, return permission and time left. Cancel a pending review or **Revoke access** to stop new reads and returns. The CLI can print once. A return never extends the five-minute limit.

With no open review, **Block sharing** prevents new CLI and agent reviews in all tabs of this library launch until restart. Closing a tab does not end access. If unsure, press Ctrl+C in that command’s terminal. These controls don’t affect other launches, sign you out, remove records or recall data already released.

### Review updates

The first recommendation for a project and the first supported Discover idea appear immediately. Later results wait under **Review updates** in Home. Compare within the same project or across Discover topics. Identical retries skip this step.

- Different audience, problem or outcome? Choose **Separate idea**. If unsure, choose **Not now**.
- Same need? **Link only** keeps the ID, decision, evidence and date. **Update evidence** is available for a new observation. Check the difference before confirming. This creates a revision, not another recommendation. Both links are permanent. Earlier results remain available in their original reviews.
- Verified a fix upstream? Open **Check an upstream fix** and name the source. The **Resolved** tab keeps the idea and its decision, but it leaves recommendations until you reopen the gap. A solved Discover report alone does not identify an existing idea.

### Share one idea or add a note

Use the Linux foreground library (`needhound serve --library`), not the background window.

1. Open a specific idea in Home, a project or Library. Choose **Review for Codex**. Read the full JSON preview, including the idea ID, **current decision** and the current revision’s recommendation or Discover candidate. Your checks, decision history, earlier versions and agent reports stay local. **Codex may send the text to its provider. Costs and limits are unknown.**
2. With `needhound` on your `PATH`, run the displayed command in an empty folder. Use a dedicated session. Check the bridge PID and its Codex parent before choosing **Allow read for 5 minutes**. The agent can call `read_context` for this snapshot only.
3. Optionally choose **Allow one note**. Ask Codex to call `read_context` again, then `add_evidence` with the review ID, idea ID, revision, source and what changed. No new deadline, file access, execution or decision rights. **Revoke access** ends both grants. Closing a tab does not. Reload to end a previous connection or stop the service.
4. **What changed** shows the dated, unverified report separately from the original evidence. Identical retries keep the first date. Even a passing test leaves the order and your decision unchanged.

To print the same preview once, choose **Review for CLI** instead. Run the displayed `needhound idea` command, match its PID and choose **Release to CLI**. This needs its own approval and cannot add notes.

## Open the sample library

To try the fictional example instead:

```sh
cargo run --locked -- serve --sample
```

Open the `http://127.0.0.1:…/` address printed in the terminal on the same computer. Select the Rivet idea to read both reports, compare KeyWatch and see what's missing. On wide screens the details start open. Choose **Save idea**, then check **Saved**.

Press Ctrl+C to stop. Run the same command and open the newly printed address. The same idea stays saved until you choose **Unsave**. The first build needs network access unless dependencies are cached. After that, you can run the built `target/debug/needhound serve --sample` directly offline. No frontend tools or account are required.

`--sample` loads the example once in a separate sample scope in `~/.needhound/needhound.sqlite3`. The browser does not store the library. Keep the service on this computer. Do not forward its port.

## Discover public reports

On Linux, start without a project or account:

```sh
cargo run --locked -- serve --discover
```

1. Open the printed address. Enter a **public** topic such as `webhook retries` (up to 64 English letters, digits, spaces or hyphens). **Review search** shows the destinations and GitHub query. Cancel to stay offline.
2. **Collect once** sends that query to GitHub for up to 10 recent open public issues. NeedHound also reads up to 12 posts from the Ask HN feed and filters them locally. Each service sees your IP address. No project data or credentials are sent.
3. Select a lead to see dates, excerpts and original links. Opening a link uses your browser session. [Grouping](docs/architecture.md#discover-collection) catches some copies, not every repeated incident. Matches are leads, not verified problems or recommendations.
4. Restart with the same command to read **Local history** offline. A partial search keeps the last complete search for that topic. Review a retry to check only the missing sources, or enter the topic again to refresh both.

### Schedule a public topic

Every topic starts in **Manual**. A search, project link or agent approval never enables a schedule.

1. After a complete Discover search, choose **Schedule** and the exact topic. Choose 6 hours, 24 hours or 7 days. **Review schedule** shows the first time, both services and the exact public GitHub query. **Enable schedule** approves repeating only those public reads. Don’t include private details.
2. Start `target/debug/needhound run-schedules` in a separate terminal. Keep the computer awake and the command open. It checks all enabled Discover topics in this library, including ones you enable while it runs. It never reads projects. No daemon is installed. Closing a browser tab does not stop it. Missed slots are skipped, not replayed.
3. Reopen **Schedule** to refresh. **Ready to review** holds one changed collection locally and stops further searches for that topic. **Inspect reports** to **Discard** it or **Keep in Discover** as the new complete search. Keeping invalidates sharing reviews of the previous search. No agent starts or receives anything. [Sharing](#review-a-possible-idea) still needs separate approval.
4. **Switch to Manual** stops that topic across launches, keeping any pending reports. One request already approved may still go out. Late results are ignored. Ctrl+C stops only that runner, not saved schedules or other launches. Sharing controls don’t stop public collection.

No matches, unchanged reports and discarded sets on the same evidence don’t prompt again. A failed source or changed scope stops the schedule for fresh approval. The last complete search and recorded results remain available. Check **Activity** offline or reopen **Schedule** for the latest status. [Runner limits](docs/architecture.md#review-first-schedules)

### Review a possible idea

1. After a complete search, choose **Review for Codex**. Select up to three reports, one per lead. Look for two independent accounts of the same problem and a passage describing an existing solution. Only include material you can safely share and have permission to reuse.
2. **Preview sharing** shows the exact outgoing topic, IDs, publication times, titles and excerpts. Treat public text as untrusted. **Codex may retain it or send it to a provider. Costs and limits are unknown.** Use a dedicated session without private context or other tools. With `needhound` on your `PATH`, run the displayed command in an empty folder. Verify the bridge PID and its Codex parent before choosing **Release to Codex**.
3. This permits reads for five minutes. **Allow one result** separately permits one response on the same connection. Ask Codex to call `read_context` again and `submit_result`. Revoke access or stop the service to end both permissions, not copies already delivered. Closing the tab does not revoke access.
4. **End access and review** opens the local result. A reason for insufficient evidence creates no idea. For a candidate, compare the highlighted passages with the originals. Check the closest alternative yourself. Record your source and what works today. Only confirm a remaining gap if the two accounts are independent and support the same need. Record solved or unsupported cases without an idea. If a check fails, close and return later.

Reopen the topic offline for the original reports and any results. The same selection with unchanged evidence reopens its [analysis](docs/architecture.md#discover-analysis) without sharing again. The client connection was tested with scripted calls, not live model output.

## Preview one local project

On Linux, build in the NeedHound checkout. Use the built binary, not Cargo, to select a standalone project by its absolute path:

```sh
cargo build --locked
target/debug/needhound serve --project /absolute/path/to/project
```

1. Open the printed address. Check the folder, file names and any listed ignore rules. Only metadata has been checked. **Cancel** reads no file contents and saves no link.
2. Keep or clear `README.md`. Select `Cargo.toml`, `package.json` or `pyproject.toml` individually. Only project ignore rules apply. Leave private files unchecked, including any covered only by personal Git settings.
3. Choose **Link and read**. Review the local observations, skipped files and draft. Edit it or add a short description. Stop here to keep it local. No agent starts and nothing is shared.

A successful read stores the folder name, path, identity, file names and fingerprints locally, separate from the sample. It does not store raw files or your draft edits. The [read limits](docs/architecture.md#local-folder-preview) exclude links, nested projects and files over 64 KiB. No project code runs.

Each launch allows one review. Press Ctrl+C and restart to review again, including after cancellation or a file change. The same folder keeps its ID. A saved link never grants another read.

## Preview a public GitHub repository

On Linux, use the built binary with `owner/repo` or `https://github.com/owner/repo`. Use only a public name, not a token or private repository.

```sh
target/debug/needhound serve --github kamafozilov/needhound
```

1. Open the printed address. **Cancel** now to stay offline. **Check repository** contacts `api.github.com` without signing in. GitHub sees the repository lookup and your IP address. NeedHound checks public visibility, the default branch, its commit and the root file list. It sends no local project data.
2. Check the commit and select individual files. **Cancel** here saves nothing and reads no file contents. **Link and read** fetches just the selected files at that commit, without cloning or running code. The [limits](docs/architecture.md#public-github-preview) exclude links and files over 64 KiB.
3. Check the local observations and edit the outgoing draft. The repository name and commit stay out of the agent request. Sharing and recording still require separate approval. A stored result includes its original repository and commit, also visible before CLI export.

Restart for a manual refresh. A successful read saves the repository ID, name, commit, file names and fingerprints locally, separate from any checkout. An unchanged original draft with a recorded result shows a command to open that exact result offline. A failed read leaves previous results intact. If GitHub limits requests, try later or use the saved `--results` command. No private repositories or sign-in.

## Schedule a project

Each folder and public repository starts in **Manual**. Linking it never schedules another read.

1. After a successful one-time read, open **Schedule** in that project window. Choose 6 hours, 24 hours or 7 days. **Review schedule** shows the exact files used, source, interval and first slot. To change the files, start another one-time review.
2. Approve repeated reads only for that source. A folder includes current edits and the listed project ignore rules. Public GitHub follows new commits on the approved default branch. GitHub sees anonymous requests for that repository, branch, tree and selected blobs. Each read uses one commit.
3. In a separate terminal run `target/debug/needhound run-schedules --projects`. This checks all approved projects, including newly enabled ones, not Discover. Keep the computer awake and the command open. Missed or busy slots are skipped. Closing a tab does not stop it.
4. Check **Activity** in `serve --library` offline. A changed summary blocks further file reads for that project. Run the displayed `needhound serve --draft PROJECT_ID` command to inspect it without reading the source. **Discard** clears it. **Use summary** moves it into that window for editing and [optional sharing](#release-a-draft-to-one-local-connection). Neither sends anything. Closing the window after using it loses unsent edits.
5. **Switch to Manual** in Schedule or Activity stops that project across launches and keeps a pending summary. An admitted read may finish, but its late result is ignored. Ctrl+C stops only that runner. Sharing controls do not stop schedules.

No repeat prompt for identical observations, even after discard or a new commit. A changed identity, scope, ignore policy or failed scheduled read requires fresh approval. Start another one-time review to recover. Earlier results and decisions stay available. [Runner limits](docs/architecture.md#review-first-schedules)

## Release a draft to one local connection

Use only a trusted client. **Codex may retain the result or send it to its provider. Usage limits and charges are unknown.** NeedHound cannot check your account, control what the client does next or revoke a copy it already has.

1. Remove private details and secrets. Use plain text up to 4 KiB without paths or slashes. Put the built binary on your `PATH` in the terminal where you will start the client, for example `export PATH="$PWD/target/debug:$PATH"` from the NeedHound checkout.
2. Choose **Review for Codex**. Start Codex in a separate, empty folder with the command shown. It configures `needhound mcp` for that invocation. The number is a public channel, not a credential.
3. Check the process IDs as shown. NeedHound checks the local user and binds access to one connected process. **Codex is your intended recipient, not a verified app identity.** If the parent process does not match your Codex session, go back without releasing.
4. Review the project ID and full text, then choose **Release to Codex**. The `read_context` tool takes no arguments and returns just those two fields as JSON. The connection can read them for five minutes. Choose **Revoke access** or stop the service to end access sooner. Closing a tab alone does not revoke it.

For a local check without Codex, choose **Review for CLI** instead. Run the displayed `needhound context` command in a private terminal. Match its PID and choose **Release to CLI**. It prints the same JSON once and exits. Editing or switching recipients requires a new review and release, not a new file read.

## Allow one result

1. Keep each observation you want the agent to cite on its own unchanged line. Choose **Codex with return tool** instead of the read-only options above. Start the displayed command, verify the process and release the draft. This still grants only a read.
2. Check the listed evidence IDs, then choose **Allow one result**. Ask your agent to call `read_context` and `submit_result`. This uses the same connection and original five-minute deadline. NeedHound does not start a conversation or authorize work on your project.
3. Review the cited observations separately from the agent's claims about a problem, solution, closest alternative and gap. NeedHound checks citations, not whether those claims are true. Without usable evidence the agent can return a reason instead of an idea.

The result, including any draft text the agent repeats, stays in SQLite after revocation. An identical retry keeps the same idea ID. A different answer for the same reviewed inputs cannot replace it. Keep the displayed `needhound serve --results PROJECT_ID` command to open this project's results offline without the folder, agent or account. Choose a result, then **Review for CLI**. Run the displayed `needhound result` command, verify its PID and release just that record as JSON.

Tested with the Codex CLI 0.178.0 app-server and a scripted response, not a live model or the interactive terminal UI.

## Try the offline demo

To try the collection and analysis steps separately, start at the repository root in a POSIX shell with Cargo's default target directory.

```sh
cargo build --locked
bin="$PWD/target/debug/needhound"
cd "$(mktemp -d)"
"$bin" init --demo
"$bin" scan
"$bin" ideas
"$bin" scan
```

The first scan reports `2 new` and `1 added`. `Model calls: 1` means it used the [fixed reply bundled with the sample issues and documentation](demo/). No request leaves your computer.

`ideas` reads **Explain build cache misses between CI runs**, both reports and the comparison with KeyWatch from SQLite alone. The links are placeholders. The second scan reports `Model calls: 0. Ideas: unchanged.`

`init --demo` creates `.needhound-demo/config.toml` and `.needhound-demo/library.sqlite3` in the temporary directory. It refuses to overwrite an existing directory. Stay there to repeat a scan or use a fresh directory to start over. The demo does not change the app's library.

## Where we're headed

The [Home baseline](docs/architecture.md#home-quality) measures supported suggestions and missed opportunities on fixed cases. Live recommendation quality is still unverified.

The first agent clients to test are Codex and Claude Code. The plan is for your agent to call NeedHound, not for NeedHound to take over your login. See the [product spec](docs/spec.md) and [architecture and next steps](docs/architecture.md).

## Contributing

Found a problem NeedHound should catch? [Open an issue](https://github.com/kamafozilov/needhound/issues/new) with a public example, the closest existing solution, and what it misses. Counterexamples are welcome too, especially ideas that sound useful until you find an existing fix.

Do not include private conversations, personal data, or credentials.

## License

[MIT](LICENSE). The bundled [Inter](https://github.com/rsms/inter) font uses the [SIL Open Font License](web/inter-license.txt).
