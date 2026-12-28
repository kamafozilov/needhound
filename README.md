# NeedHound

**Decide what to improve in a project, or what to build next.**

NeedHound is a web app that runs on your own Mac or Linux computer. It has two jobs:

- **Find something new.** Search public reports for a problem people keep running into. No project required.
- **Improve a project.** Link a folder or a public GitHub repository and look for improvements its own text supports.

You can search, review evidence and explore a fictional example without an agent. For project ideas or an optional review of public reports, use your own Claude Code, Codex or another compatible MCP client. You choose what it can read and whether it can return a result. NeedHound never starts a model run for you.

## Install

Already have NeedHound? [Stop and back it up first](docs/install.md#update). The new dashboard updates the library the first time it opens.

You need [Rust](https://rustup.rs) 1.91 or newer and a C compiler. On a Mac, `xcode-select --install` gives you the compiler. On Ubuntu or Debian, use `sudo apt install build-essential`.

Install the dashboard from the default branch:

```sh
cargo install --locked --git https://github.com/kamafozilov/needhound needhound@0.2.0
```

The version check stops Cargo from installing the old 0.1.0 app if the default branch still has it. To install the version you have checked out instead, run `cargo install --locked --path .` from the repository root.

Cargo builds one program and normally puts it in `~/.cargo/bin`. Run `needhound --version` and look for `needhound 0.2.0`. If your terminal cannot find it or shows an older version, check `command -v needhound` and try `~/.cargo/bin/needhound --version`. There is no published release yet. For a computer without Rust, see [packages](docs/install.md#packages).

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

NeedHound does not start by itself when you log in. It tries to reuse its address after a restart. If a bookmark stops working, run `needhound status` for the current address and reload the page.

## Find a new idea without a project

1. Choose **Find something new** or open **Discover**. Enter a public topic such as `webhook retries` and choose **Review the search**. Nothing has gone out yet.
2. Check the words and destinations. **Search once** asks GitHub for up to 10 open issues and Algolia for up to 20 Ask HN posts.
3. If **Local proposals** appears, choose **Review proposal**. These suggestions come from English rules that look for a common problem and a specific detail in each of two reports. They need no agent. They can miss problems, mistake copies for independent reports, or suggest something that already exists.
4. Check the original reports, their dates and the closest existing solution. Choose **The gap is real** only if different people describe the same need and the solution still misses it. Confirm all three points, record what you checked and what you found, then choose **Save my check**. Only a supported proposal becomes an idea. Choose **Save** to keep it under **Ideas**, **Saved**. This does not create a project.

No match? Try a narrower task. You can also select two or three independent reports, choose **Continue** and [ask your agent](#ask-your-agent). Check any candidate it returns the same way.

To look again, open the topic in **Discover** and choose **Search again**, or [set a schedule](#repeat-a-search-or-read). The same reports do not give you a new idea each time.

## Get ideas for a project

1. Choose **Add a project**. Pick a folder, type its path, or enter a public GitHub repository as `owner/name`. For GitHub, approve **Check repository** first and check the commit it found.
2. Select files and choose **Link and read**. NeedHound reads them once. This does not send them to an agent.
3. Open **Choose the text**. Select passages or dependency names that show a problem, then [ask your agent](#ask-your-agent). Reading alone does not generate a project recommendation. A project result can include up to three ideas or say why there is not enough evidence.

On Linux, the folder window needs `zenity`. You can always type the path instead.

## Ask your agent

1. Install [Claude Code](https://code.claude.com/docs/en/setup) or [Codex](https://learn.chatgpt.com/docs/codex/cli). Run `claude` or `codex` and sign in there. Start NeedHound from a terminal where that command works.
2. In **Settings**, **Agents**, choose **Check this computer**. NeedHound asks the installed clients for their version, sign-in and settings. They may contact their providers.
3. Review the command before choosing **Add to Claude Code** or **Add to Codex**. Use a fresh client session after adding it. For another MCP client, add the local command shown under **Another MCP client**. The client starts `needhound mcp`, not you.
4. With your reports or project text selected, add an optional question. Choose **Review the exact text**. Read it and check which agent will receive it. Your agent can send the text to its provider and may use your plan or credits.
5. Turn on **Allow one result** if you want an answer in NeedHound. It is off by default. Without return permission, read the answer in your client instead.
6. Share only when ready. For Codex, paste the command in a terminal. Claude Code can open from a [registered link](https://code.claude.com/docs/en/deep-links). If it does not open, copy the fallback command into a terminal. Check the prompt and press Enter to start.

You can stop a run in NeedHound. This cannot recall text the client has read or stop spending in that client.

## Decide

**Save** and **Dismiss** ideas, or mark them as implemented. You can undo each of these. NeedHound never edits your project files.

A result that may match an idea you already have waits under **To review** on Home. You decide whether it is the same need. That choice is permanent.

## Repeat a search or read

After a complete search or project read, choose **Set a schedule**. Review what it will read every 6 hours, 24 hours or 7 days. Turn schedules on in **Schedule**. The switch is off each time NeedHound starts. The computer must be awake and NeedHound running. Missed times are skipped.

Changes wait for your review. For a topic, choose **Keep in Discover** to look for proposals in the new reports, or **Discard** to keep the previous search. Schedules do not run agents or add ideas automatically.

## What is read, shared and stored

| | |
| --- | --- |
| **Read from a project** | Only the files you select, and only `README.md`, `Cargo.toml`, `package.json` and `pyproject.toml` in its main folder, up to 64 KB each. No source code. Ignored files stay closed |
| **Sent to GitHub** | The name of a repository you check, or the topic you search. NeedHound does not sign in. GitHub sees your IP address |
| **Sent to Algolia** | The topic you search. Algolia runs the search of Hacker News at `hn.algolia.com`, where NeedHound finds Ask HN posts. It sees your IP address |
| **Shared with your agent** | Only the text on the approval page, once. Your agent may send it to its provider, and a run may use your plan or credits |
| **Stored** | Ideas, the text they cite, reports, decisions, folder paths, topics and a list of what was read or shared. All of it is in `~/.needhound` |
| **Never stored** | The full text of your files or of a review, and the accounts or keys of your agent |

Opening a page contacts only the local app. NeedHound has no hosted service, user accounts or usage tracking.

NeedHound hides text that looks like a password or a key, but it can miss one. Read the text before you share it.

## Update or remove

Follow the [update and recovery steps](docs/install.md#update) for your installation. If you used `serve` or `run-schedules`, those commands are gone. Use the browser for both.

To remove a Cargo installation:

1. In **Settings**, **Agents**, remove NeedHound from any clients you connected.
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
