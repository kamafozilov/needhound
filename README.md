# NeedHound

**Find your next project in the problems people keep reporting.**

NeedHound is a local-first assistant for developers. It will look for recurring problems in the repositories and communities you follow, check what other tools already solve, and suggest projects that fill the gaps.

**Status:** The CLI runs an offline demo from source. It does not connect to GitHub, Hacker News or a model. See the [first release specification](docs/spec.md) and [technical design](docs/architecture.md) for the plan.

## Try the offline demo

Use a recent stable Rust toolchain with Cargo and a C compiler for bundled SQLite. Run these commands from the repository root in a POSIX shell. The first build needs network access to download dependencies.

```sh
cargo build --locked
bin="$PWD/target/debug/needhound"
cd "$(mktemp -d)"
"$bin" init --demo
"$bin" scan
"$bin" ideas
"$bin" scan
```

The demo uses [fictional issues, documentation and a fixed model reply](demo/). The first scan adds one idea: **explain build cache misses between CI runs**. `ideas` reads the saved reports, example links and comparison with KeyWatch from SQLite alone. The links are placeholders. The second scan makes zero model calls and leaves the idea unchanged.

Run each command in the same directory. `init --demo` creates `.needhound-demo/config.toml` and `.needhound-demo/library.sqlite3` there. It refuses to overwrite an existing directory. Use a new directory to start over. The demo covers one workflow only. Ranking, saving and dismissing ideas are not implemented.

## How the first release will work

Real suggestions must link to the original reports and explain what existing alternatives miss. An idea can be an app, an internal tool, a library, a rewrite backed by measurements, or a new technology. The goal is to explain **what is worth building and why**, not to prescribe implementation steps.

1. Choose public GitHub repositories or Hacker News topics to follow. Pick a model and an output language.
2. Run a scan on your computer. NeedHound will group related reports and check for existing solutions.
3. Review the ranked ideas, follow the evidence, and save or dismiss suggestions.

Your library stays on your computer. You will not need a NeedHound account. Use a local model or opt into a cloud provider. Fetching public reports still requires a network connection.

## Contributing

Found a problem NeedHound should catch? [Open an issue](https://github.com/kamafozilov/needhound/issues/new) with a public example, the closest existing solution, and what it misses. Counterexamples are welcome too, especially ideas that sound useful until you find an existing fix.

Do not include private conversations, personal data, or credentials.

## License

[MIT](LICENSE)
