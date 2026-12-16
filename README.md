# NeedHound

**Decide what to improve in a project or what to build next.**

NeedHound is a local-first assistant for developers. Each recommendation should show the problem, the evidence, the closest existing solution and the gap it leaves. The goal is a direction worth exploring, not a build plan.

**What runs today:** a desktop web app with an offline sample and a separate local project preview on Linux. The command-line demo uses fictional data. No workflow contacts a provider or generates a live recommendation.

## Open the sample library

Use stable Rust with Cargo and a C compiler for bundled SQLite. Run this from the repository root:

```sh
cargo run --locked -- serve --sample
```

Open the `http://127.0.0.1:…/` address printed in the terminal on the same computer. Select the Rivet idea to read both reports, compare KeyWatch and see what's missing. On wide screens the details start open. Choose **Save idea**, then check **Saved**.

Press Ctrl+C to stop. Run the same command and open the newly printed address. The same idea stays saved until you choose **Unsave**. The first build needs network access unless dependencies are cached. After that, you can run the built `target/debug/needhound serve --sample` directly offline. No frontend tools or account are required.

`--sample` loads the example once in a separate sample scope in `~/.needhound/needhound.sqlite3`. The browser does not store the library. Keep the service on this computer. Do not forward its port.

## Preview one local project

On Linux, build in the NeedHound checkout. Use the built binary, not Cargo, to select a standalone project by its absolute path:

```sh
cargo build --locked
target/debug/needhound serve --project /absolute/path/to/project
```

1. Open the printed address. Check the folder, file names and any listed ignore rules. Only metadata has been checked. **Cancel** reads no file contents and saves no link.
2. Keep or clear `README.md`. Select `Cargo.toml`, `package.json` or `pyproject.toml` individually. Only project ignore rules apply. Leave private files unchecked, including any covered only by personal Git settings.
3. Choose **Link and read**. Review the local observations, skipped files and exact draft. Edit it or add a short description. There is no send action, recipient or charge.

A successful read stores the folder name, path, identity and file names used in the local library, separate from the sample. It does not store file contents or drafts. The [read limits](docs/architecture.md#local-folder-preview) exclude links, nested projects and files over 64 KiB. No project code runs.

Each launch allows one review. Press Ctrl+C and restart to review again, including after cancellation or a file change. The same folder keeps its ID. A saved link never grants another read.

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

The next steps for the local app:

- **Improve a project.** Ask your agent for a recommendation or an explanation of what's missing after approving the exact request. Read-only GitHub links will follow.
- **Discover ideas.** Look for recurring problems in Ask HN and public GitHub issues without linking a project or sharing project data.

The first agent clients to test are Codex and Claude Code. The plan is for your agent to call NeedHound, not for NeedHound to take over your login. See the [product spec](docs/spec.md) and [architecture and next steps](docs/architecture.md).

## Contributing

Found a problem NeedHound should catch? [Open an issue](https://github.com/kamafozilov/needhound/issues/new) with a public example, the closest existing solution, and what it misses. Counterexamples are welcome too, especially ideas that sound useful until you find an existing fix.

Do not include private conversations, personal data, or credentials.

## License

[MIT](LICENSE). The bundled [Inter](https://github.com/rsms/inter) font uses the [SIL Open Font License](web/inter-license.txt).
