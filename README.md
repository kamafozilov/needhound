# NeedHound

**Decide what to improve in a project or what to build next.**

NeedHound is a local-first assistant for developers. Each idea should show who has the problem, the evidence, the closest existing solution and the gap it leaves. The goal is a direction worth exploring, not a build plan.

> **This branch is being rebuilt.** All of NeedHound now lives in one web app behind the bare `needhound` command. The activity log and removing a project are drawn but not connected yet. Those screens say so.

## Open NeedHound

NeedHound runs on Linux and macOS. The Linux version has a [local package](docs/linux.md). On macOS, build it from source. You need stable Rust, Cargo and a C compiler for the bundled SQLite:

```sh
cargo run --locked
```

After the first build, `target/debug/needhound` works offline. It starts NeedHound in the background, prints its address and opens your browser. Run it again to open the same app. If the browser does not open, use the printed `http://127.0.0.1:…/` address on this computer. Never forward that port. The address stays the same after a restart, unless another program has taken it.

- `needhound status` shows the address without starting anything.
- `needhound start --no-open` skips the browser.
- `needhound stop` stops NeedHound. Closing a tab does not. **Quit NeedHound** in Settings does the same.

Nothing starts at login. Opening a screen reads only your local library, in `~/.needhound`. NeedHound has no server, no account and makes no model calls.

## Link a project

A folder and its GitHub repository are separate projects.

1. Open **Projects**, then **Add a project**. Choose a folder in the system window or type its full path. For a public repository, type `owner/name` or its GitHub link. On Linux the window needs `/usr/bin/zenity`.
2. Check what NeedHound shows. For a folder it has looked only at file names and ignore rules. **Check repository** contacts `api.github.com` once, without signing in. GitHub sees your IP address and the repository name.
3. Select files. NeedHound can read only `README.md`, `Cargo.toml`, `package.json` and `pyproject.toml` in the main folder, up to 64 KiB each. **Link and read** reads them once. **Cancel** reads nothing and saves nothing.

Each approval works once, for five minutes. If a file changes after you looked, nothing is read. No project code runs. See the [file and folder limits](docs/architecture.md#local-folders).

## Search public reports

1. Open **Discover** and type a public topic, such as `webhook retries`. **Review the search** shows the exact query and both services.
2. **Search once** asks GitHub for up to 10 recent open public issues and reads the first 12 Ask HN posts. Ask HN never receives your topic. Both services see your IP address.
3. Open a report for its date, excerpt and original link. [Grouping](docs/architecture.md#discover-collection) catches some copies, not every repeated incident. Reports are leads, not proof of a need.

If one source fails, you can try only that source again. The last complete search stays available. Use only public names and topics.

## Repeat a read on a schedule

Every project and topic is manual until you set a schedule. A read or search never sets one.

1. Read the project or finish a search first. Then open **Schedule**, choose 6 hours, 24 hours or 7 days, and check the exact scope.
2. Turn schedules on. This one switch is off after each start. The computer must be awake and NeedHound must be running. Missed times are not repeated.
3. New results wait for your review. Keep or discard them. Nothing is shared with an agent.

A moved folder, a missing file or a changed ignore rule pauses a schedule. Read the project again to approve a new one.

## Decide

- **Save** keeps an idea on Home and in the Library. **Dismiss** and **Mark as implemented** move it to the Library only. **Undo** returns to the last decision. None of them changes your files.
- A result that may match an idea you have waits under **new results to compare**. You decide whether it is the same need. Both choices are permanent.
- If an upstream fix closes the gap, record its source on the idea. It moves to **Resolved** and keeps your decision.

## Get ideas from your own agent

1. Open **Settings**, then **Agents**, and choose **Check this computer**. NeedHound looks for Claude Code and Codex. It runs only their version, sign-in and settings commands, which may contact their provider.
2. **Add to Claude Code** or **Add to Codex** runs the command on the screen. It adds NeedHound to the settings of that program. **Remove** takes it out again. NeedHound never changes another server with the name `needhound`. For any other MCP client, copy the command `needhound mcp` from the same page.
3. Choose the text, read exactly what your agent will get, and share it once. A result is a separate choice that starts off. Then start your agent yourself.

Your agent may send the text to its provider, and a run may use your plan or credits. NeedHound starts no model and never sees your account.

## Where we're headed

The [Home baseline](docs/architecture.md#home-quality) measures useful suggestions and missed opportunities on fixed cases. Live recommendation quality is still unverified. See the [product spec](docs/spec.md) and [architecture](docs/architecture.md).

## Contributing

Found a problem NeedHound should catch? [Open an issue](https://github.com/kamafozilov/needhound/issues/new) with a public example, the closest existing solution, and what it misses. Counterexamples are welcome too, especially ideas that sound useful until you find an existing fix.

Do not include private conversations, personal data, or credentials. To work on the code, start with [how to run and check it](docs/architecture.md#run-and-check).

## License

[MIT](LICENSE). The bundled typefaces use the SIL Open Font License: [National Park](web/fonts/national-park-OFL.txt), [Onest](web/fonts/onest-OFL.txt), [Atkinson Hyperlegible Mono](web/fonts/atkinson-mono-OFL.txt) and [JetBrains Mono](web/fonts/jetbrains-mono-OFL.txt).
