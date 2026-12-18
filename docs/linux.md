# NeedHound on Linux

This is an unsigned desktop preview, not a hosted service. Tested on x86-64 Ubuntu 24.04.4 (glibc 2.39, Linux 6.1.158+, Chrome 159.0.8154.58). Use a trusted local filesystem, a private home and a desktop browser on the same computer. Project reviews, sharing and schedule runners use Linux file identity and safe path resolution, `/proc`, clocks, locking and local peer credentials. No macOS or Windows package.

## Install for your user

Use an archive from a trusted build. Check the SHA-256 against an independently trusted digest. A checksum alone does not authenticate the download. In a new private directory with the archive and its `.sha256` file, run:

```sh
pkg=needhound-0.1.0-linux-x86_64
sha256sum -c "$pkg.tar.gz.sha256" &&
tar -xzf "$pkg.tar.gz" &&
sh "$pkg/manage.sh" install
```

Stop on error. Keep the extracted directory for upgrades and removal. The helper uses standard Linux shell tools, never `sudo`. It installs just `~/.local/bin/needhound`, refuses existing files and does not edit your shell or register services. Or run the extracted binary directly. No Rust, Python, Node, database server or account needed.

In each terminal you use:

```sh
export PATH="$HOME/.local/bin:$PATH"
needhound --version
needhound
```

Home starts offline in the background. Run `needhound` again to reopen it, `needhound status` for the address or `needhound stop` to stop it. If `xdg-open` is unavailable, open the printed `http://127.0.0.1:…/` address. Never forward that port. Closing a tab doesn’t stop the app. Nothing starts at login.

`needhound serve --library` adds sharing controls in a separate foreground window. `needhound serve --sample` opens a separate fictional example. Use Ctrl+C for each foreground command.

## Try one project

1. Run `needhound serve --project /absolute/path/to/project` for a standalone local folder. Check the path and scope. **Cancel** reads no project content. Approve only safe root files, up to 64 KiB each. Personal Git exclusions do not apply.
2. **Link and read** saves local metadata and shows observations. No project code runs. A link grants no future reads. Keep it local or edit the draft. Remove sensitive text. Keep facts to cite on separate, unchanged lines.
3. Optional: **Codex with return tool**. Start the displayed command in an empty directory with a dedicated client session. Check the bridge PID and its parent, the project ID and full text. **Release to Codex** permits reads for five minutes. **Allow one result** is separate. Ask the client to use `read_context` again and `submit_result`. Inspect the original observations, proposed change, alternative and gap. Insufficient evidence creates no idea.
4. In **Sharing access**, **Revoke access** stops further reads and returns on this launch. Closing a tab does not. Revocation cannot recall a copy or sign you out. Stop the command and reopen `needhound serve --library` offline for the same idea and decision. `needhound serve --results PROJECT_ID` opens recorded results without the folder or agent.

NeedHound makes no model requests. The client can have independent file access, send data to a provider and incur charges. No quota or account guarantee. Only scripted tool calls through the signed-out Codex CLI 0.178.0 app-server were tested, not interactive use, inference, recommendation quality or other clients.

## Control collection

Manual is the default. `serve --github OWNER/REPO` and `serve --discover` ask before anonymous public requests. Use only public names and topics. GitHub receives the repository lookup or search query. Ask HN is filtered locally. Services see your IP.

Review first requires approval per target. `needhound run-schedules` checks approved Discover topics only. `needhound run-schedules --projects` checks approved folders and public repositories only. Each is a separate foreground process. Missed slots are skipped. A changed summary or reports wait locally, not with an agent. No Automatic mode or paid fallback.

Use **Switch to Manual** in project Activity or the topic's Schedule to stop that target. An admitted request may finish. Ctrl+C stops a runner, not saved schedules. Pending reviews remain. Inspect a project with `needhound serve --draft PROJECT_ID` offline. **Use summary** moves it into that window, not a queue. Review pending reports in Discover.

## Upgrade, recover or remove

1. Stop all launches, bridges and runners before changing versions. The private `~/.needhound` directory holds the SQLite library, including local paths, evidence, decisions, schedules and pending reviews. Treat it as sensitive. Keep the old package. If the directory exists, back up the **whole** directory while stopped:

   ```sh
   backup=$(mktemp -d "$HOME/needhound-backup.XXXXXXXX") &&
   cp -a "$HOME/.needhound" "$backup/" && printf '%s\n' "$backup"
   ```

2. Verify and extract the new archive in a fresh directory. From the new package directory run `sh manage.sh upgrade /absolute/path/to/old-package`. This replaces only a binary matching the old package. For an earlier source build, leave it separate and use **install** instead. Check `needhound --version` and open the library before starting any runner. The first open migrates older data, including schema 11 to 12. Check Activity and Schedule. Old links do not enable project schedules.
3. If opening fails, stop. Do not edit SQLite or run an older app on upgraded data. To roll back, keep the new library by moving the entire directory to a fresh private location. Restore a **copy** of the stopped pre-upgrade backup to `~/.needhound` with its original owner and private permissions. Switch back to the matching old binary. Later decisions and drafts stay in the set-aside copy. Review restored schedules before restarting runners.
4. To uninstall, run `sh manage.sh uninstall` from the matching package directory. It removes only the matching installed binary. Reinstall to reopen your data. Neither operation removes the library, backups, original projects, CLI settings, client accounts or the separate `.needhound-demo` in a demo working directory.
