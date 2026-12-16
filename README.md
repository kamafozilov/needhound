# NeedHound

**Decide what to improve in a project or what to build next.**

NeedHound is a local-first assistant for developers. Each recommendation should show the problem, the evidence, the closest existing solution and the gap it leaves. The goal is a direction worth exploring, not a build plan.

**What runs today:** an offline command-line demo built from source. It uses fictional data, not your projects, live sources or an AI service. There is no web app or agent integration yet.

## Try the offline demo

Use stable Rust with Cargo and a C compiler for bundled SQLite. Start at the repository root in a POSIX shell with Cargo's default target directory. The first build needs network access unless the dependencies are cached. The demo itself runs offline.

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

`init --demo` creates `.needhound-demo/config.toml` and `.needhound-demo/library.sqlite3` in the temporary directory. It refuses to overwrite an existing directory. Stay there to repeat a scan or use a fresh directory to start over. Scans store results automatically. You can't rank, bookmark or dismiss ideas yet.

## Where we're headed

A desktop web app on localhost, with an offline library and no NeedHound account:

- **Improve a project.** Start with one local folder. Approve selected files, then review exactly what your agent could receive. Ask it for a recommendation or an explanation of what's missing. Read-only GitHub links will follow.
- **Discover ideas.** Look for recurring problems in Ask HN and public GitHub issues without linking a project or sharing project data.

The first agent clients to test are Codex and Claude Code. The plan is for your agent to call NeedHound, not for NeedHound to take over your login. See the [product spec](docs/spec.md) and [architecture and next steps](docs/architecture.md).

## Contributing

Found a problem NeedHound should catch? [Open an issue](https://github.com/kamafozilov/needhound/issues/new) with a public example, the closest existing solution, and what it misses. Counterexamples are welcome too, especially ideas that sound useful until you find an existing fix.

Do not include private conversations, personal data, or credentials.

## License

[MIT](LICENSE)
