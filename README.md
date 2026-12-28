# NeedHound

**Decide what to improve in a project, or what to build next.**

NeedHound is a web app that runs on your own Mac or Linux computer. It has two jobs:

- **Improve a project.** Link a folder or a public GitHub repository and get features, improvements and technologies that its own text supports.
- **Find something new.** Search public reports for a need that nobody has met yet.

Each idea says who has the problem, what shows it, the closest existing solution and the gap that is left. It is a direction to explore, not a build plan. The thinking is done by your own Claude Code or Codex, after you have read and approved the exact text it gets.

<!-- Screenshot: Home with ideas to decide -->

## Install

You need [Rust](https://rustup.rs) 1.91 or newer and a C compiler. On a Mac, `xcode-select --install` gives you the compiler. On Ubuntu or Debian, use `sudo apt install build-essential`.

```sh
cargo install --locked --git https://github.com/kamafozilov/needhound
```

This downloads the source, builds one program and puts it in `~/.cargo/bin`. It takes a few minutes.

There is no release to download yet. To build an archive for a computer without Rust, see [packages](docs/install.md).

## Start

```sh
needhound
```

NeedHound starts in the background, prints its address and opens your browser. You can close the terminal. Run `needhound` again to come back to the same app. If the browser does not open, open the printed `http://127.0.0.1:…/` address on the same computer. Do not forward that port to other computers.

| Command | What it does |
| --- | --- |
| `needhound` | Opens NeedHound, and starts it if needed |
| `needhound start --no-open` | The same, without the browser |
| `needhound status` | Shows the address |
| `needhound stop` | Stops NeedHound. Closing the browser tab does not |

NeedHound does not start by itself when you log in.

## Connect Claude Code or Codex

1. Open **Settings**, then **Agents**, and choose **Check this computer**. NeedHound looks for both programs and asks each one for its version, sign-in and settings. They may contact their provider for that.
2. Choose **Add to Claude Code** or **Add to Codex**. The page shows the command before it runs. NeedHound never changes another entry with the name `needhound`.

Any other MCP client can use the command `needhound mcp`. Your agent starts it, not you.

<!-- Screenshot: Settings, Agents -->

## Get ideas for a project

1. Choose **Add a project**. Pick a folder, type its path, or type a public repository as `owner/name`.
2. Select files and choose **Link and read**. NeedHound reads them once.
3. Choose the text that shows a real problem, and add a question if you like.
4. Read exactly what your agent will get. Allow one result if you want ideas back, then share.
5. Start your agent with the prompt that NeedHound gives you. Its ideas appear in NeedHound.

<!-- Screenshot: the step that shows the exact text -->

On Linux, the folder window needs `zenity`. You can always type the path instead.

## Find a new idea

1. Open **Discover** and type a public topic, such as `webhook retries`. NeedHound shows the exact search first.
2. **Search once** sends the topic to two public searches. It gets up to 10 open GitHub issues and up to 20 Ask HN posts that match your words best.
3. Select up to three reports and share them with your agent, as for a project.
4. If it returns a candidate, check it yourself. Only your check turns it into an idea.

<!-- Screenshot: the reports of a topic -->

## Decide

**Save** and **Dismiss** ideas, or mark them as implemented. You can undo each of these. NeedHound never changes your files.

A result that may match an idea you already have waits under **To review** on Home. You decide whether it is the same need. That choice is permanent.

You can repeat a read or a search every 6 hours, 24 hours or 7 days in **Schedule**. Schedules run only while NeedHound runs, and only after you turn them on. The switch is off after each start. What they find waits for you, and nothing goes to an agent.

## What is read, shared and stored

| | |
| --- | --- |
| **Read from a project** | Only the files you select, and only `README.md`, `Cargo.toml`, `package.json` and `pyproject.toml` in its main folder, up to 64 KB each. No source code. Ignored files stay closed |
| **Sent to GitHub** | The name of a repository you check, or the topic you search. NeedHound does not sign in. GitHub sees your IP address |
| **Sent to Algolia** | The topic you search. Algolia runs the search of Hacker News at `hn.algolia.com`, where NeedHound finds Ask HN posts. It sees your IP address |
| **Shared with your agent** | Only the text on the approval page, once. Your agent may send it to its provider, and a run may use your plan or credits |
| **Stored** | Ideas, the text they cite, reports, decisions, folder paths, topics and a list of what was read or shared. All of it is in `~/.needhound` |
| **Never stored** | The full text of your files or of a review, and the accounts or keys of your agent |

Opening a page contacts nothing. NeedHound has no server, no account and no statistics, and it starts no model.

NeedHound hides text that looks like a password or a key, but it can miss one. Read the text before you share it.

## Update or remove

To update, run `needhound stop` and then the install command again. Your library stays.

To remove NeedHound:

1. In **Settings**, **Agents**, choose **Remove from Claude Code** and **Remove from Codex**.
2. Run `needhound stop`, then `cargo uninstall needhound`.
3. To delete your library too, delete the folder `~/.needhound`. This cannot be undone.

## Good to know

- NeedHound is new and has no release. The quality of its ideas with real models has not been measured yet.
- A project must be a folder of its own. NeedHound refuses folders inside another Git repository and paths that go through a link.
- Private repositories and Windows are not supported.
- NeedHound keeps other websites out of its pages. It cannot protect you from a harmful program that already runs under your account.

## Contribute

Found a problem NeedHound should catch? [Open an issue](https://github.com/kamafozilov/needhound/issues/new) with a public example, the closest existing solution and what it misses. Ideas that sounded useful until you found an existing fix are welcome too. Leave out private conversations, personal data and passwords.

To work on the code, start with [how to run and check it](docs/architecture.md#run-and-check). The [product spec](docs/spec.md) says where NeedHound is going.

## License

[MIT](LICENSE). NeedHound includes typefaces and icons by other people. Their licences are in [web/fonts](web/fonts) and [web/icons](web/icons), and in the app under **Settings**, **About**.
