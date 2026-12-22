# NeedHound on Linux

This is an unsigned desktop preview, not a hosted service. Tested on x86-64 Ubuntu 24.04.4 (glibc 2.39, Linux 6.1.158+, Chrome 159.0.8154.58). Use a trusted local filesystem, a private home and a desktop browser on the same computer. Project reads and schedules use Linux file identity and safe path resolution, `/proc`, clocks, locking and local peer credentials. No macOS or Windows package.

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

The [README](https://github.com/kamafozilov/needhound#readme) explains how to link a project, search public reports and set a schedule.

## Upgrade, recover or remove

1. Run `needhound stop` before changing versions. The private `~/.needhound` directory holds the SQLite library, including local paths, evidence, decisions, schedules and pending reviews. Treat it as sensitive. Keep the old package. If the directory exists, back up the **whole** directory while stopped:

   ```sh
   backup=$(mktemp -d "$HOME/needhound-backup.XXXXXXXX") &&
   cp -a "$HOME/.needhound" "$backup/" && printf '%s\n' "$backup"
   ```

2. Verify and extract the new archive in a fresh directory. From the new package directory run `sh manage.sh upgrade /absolute/path/to/old-package`. This replaces only a binary matching the old package. For an earlier source build, leave it separate and use **install** instead. Check `needhound --version` and open the library before you turn schedules on. The first open upgrades older data to version 13. Check your ideas and Schedule.
3. If opening fails, stop. Do not edit SQLite or run an older app on upgraded data. To roll back, keep the new library by moving the entire directory to a fresh private location. Restore a **copy** of the stopped pre-upgrade backup to `~/.needhound` with its original owner and private permissions. Switch back to the matching old binary. Later decisions and drafts stay in the set-aside copy. Review restored schedules before you turn them on.
4. To uninstall, run `sh manage.sh uninstall` from the matching package directory. It removes only the matching installed binary. Reinstall to reopen your data. Neither operation removes the library, backups, original projects, CLI settings or client accounts.
