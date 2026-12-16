# NeedHound

**Find your next project in the problems people keep reporting.**

NeedHound is a local-first assistant for developers. It will look for recurring problems in the repositories and communities you follow, check what other tools already solve, and suggest projects that fill the gaps.

**Status:** Read the [first release specification](docs/spec.md) and [technical design](docs/architecture.md). There is no CLI to install yet.

## What an idea looks like

An example with fictional reports:

> **Show developers why a build cache missed.**
>
> Several teams report that changing one file triggers a full rebuild. Their build tools report a cache miss but do not show which input changed. A small CLI could compare two builds and point to the file, setting, or dependency that caused the miss.
>
> **What to check:** Can the tools already explain the miss with a diagnostic flag? If so, a new CLI may not be necessary.

Real suggestions must link to the original reports and explain what existing alternatives miss. An idea can be an app, an internal tool, a library, a rewrite backed by measurements, or a new technology. The goal is to explain **what is worth building and why**, not to prescribe implementation steps.

## How the first release will work

1. Choose public GitHub repositories or Hacker News topics to follow. Pick a model and an output language.
2. Run a scan on your computer. NeedHound will group related reports and check for existing solutions.
3. Review the ranked ideas, follow the evidence, and save or dismiss suggestions.

Your library stays on your computer. You will not need a NeedHound account. Use a local model or opt into a cloud provider. Fetching public reports still requires a network connection.

## Contributing

Found a problem NeedHound should catch? [Open an issue](https://github.com/kamafozilov/needhound/issues/new) with a public example, the closest existing solution, and what it misses. Counterexamples are welcome too, especially ideas that sound useful until you find an existing fix.

Do not include private conversations, personal data, or credentials.

## License

[MIT](LICENSE)
