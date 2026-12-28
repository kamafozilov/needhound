# Install and update NeedHound

For a first install with Rust, use the [source instructions](https://github.com/kamafozilov/needhound#install). If you have used NeedHound before, [back up your library](#update) before you open a new build.

## Packages

A package holds NeedHound for one kind of computer, so that it runs without Rust. There is no published release yet. [Build the package](https://github.com/kamafozilov/needhound/blob/main/docs/architecture.md#packages) on a matching computer or get it from someone you trust.

| Package | Tested on |
| --- | --- |
| `needhound-0.2.0-macos-arm64.tar.gz` | GitHub's hosted Mac, macOS 26, Apple silicon |
| `needhound-0.2.0-linux-x86_64.tar.gz` | GitHub's hosted Ubuntu 24.04, glibc 2.39 |

Packages are not signed. A checksum shows that a file arrived complete, not who made it.

## Install

Put the archive and its `.sha256` file in a new, empty folder and open a terminal there. These commands are for a first install, not an upgrade.

**On a Mac:**

```sh
pkg=needhound-0.2.0-macos-arm64
shasum -a 256 -c "$pkg.tar.gz.sha256" &&
tar -xzf "$pkg.tar.gz" &&
sh "$pkg/manage.sh" install
```

**On Linux:**

```sh
pkg=needhound-0.2.0-linux-x86_64
sha256sum -c "$pkg.tar.gz.sha256" &&
tar -xzf "$pkg.tar.gz" &&
sh "$pkg/manage.sh" install
```

Stop if a step reports an error. The last step copies one program to `~/.local/bin/needhound`. It never replaces a file that is already there, asks for no password and changes no settings. Keep the extracted folder. You need it to update or remove NeedHound.

In each terminal, put the package first on your search path and check the version:

```sh
export PATH="$HOME/.local/bin:$PATH"
command -v needhound
needhound --version
```

Look for `~/.local/bin/needhound` and `needhound 0.2.0`. Run `needhound` to open the browser, or `needhound start --no-open` to print just the launch instructions. Open the printed `http://127.0.0.1:…/` on this computer only. `needhound status` shows the address. Run `needhound` again to reopen it, and `needhound stop` to stop it. Closing a tab does not stop the app.

## If macOS blocks it

The package is not signed, and Apple has not checked it. macOS marks files that come from a browser, a message or AirDrop, and the mark stays when you extract and install them. macOS may then refuse to open NeedHound. If you trust where the package came from:

1. Run `needhound` once, so that macOS notices it. Close the message without moving the program to the Trash.
2. Within an hour, open **System Settings**, then **Privacy & Security**. Under **Security**, choose **Open Anyway** for NeedHound and confirm.
3. Run `needhound` again.

These steps follow [Apple's guide](https://support.apple.com/en-us/102445), which shows the messages. Do not turn this protection off for your whole Mac. A program that the [install command](https://github.com/kamafozilov/needhound#install) builds on your Mac does not get the mark.

## Update

1. Check `command -v needhound`. Keep the original package folder or the old source revision. Run `needhound stop`. If you used a source checkout directly, use its binary, for example `target/debug/needhound stop`. Stop any old `serve` and `run-schedules` commands with Ctrl+C and close any agent sessions using NeedHound.
2. If you have a `~/.needhound` folder, copy all of it while stopped. Keep this private. It includes your paths, reports and decisions. Stop on any error and keep the printed location.

   ```sh
   backup=$(mktemp -d "$HOME/needhound-backup.XXXXXXXX") &&
   cp -Rp "$HOME/.needhound" "$backup/" &&
   printf '%s\n' "$backup"
   ```

3. Update using the same method as before. Do not force a replacement if the installer reports a conflict.
   - **Cargo:** Repeat the [install command](https://github.com/kamafozilov/needhound#install). If you run directly from a checkout, build the new checkout with `cargo build --locked` and use its `target/debug/needhound` instead.
   - **Package:** In a fresh folder, verify and extract the new archive as above, **without** running `install`. From inside the new extracted folder, run `sh manage.sh upgrade "/full/path/to/old/extracted/folder"`. For example, on Linux the old folder may be named `needhound-0.1.0-linux-x86_64`. The helper replaces only a binary matching the old package.
4. Check `command -v needhound` and `needhound --version` again. Expect `needhound 0.2.0`. If you see 0.1.0, check whether a second copy comes first on your search path. Start the new program and open its printed address. The first start upgrades the library in place. Look in **Ideas**, **Discover** and **Schedule** before turning schedules on.

The dashboard replaces the old `serve` and `run-schedules` commands. Earlier Discover schedules that used the Ask HN feed pause because the new search sends the topic to Algolia. Review the new scope before setting them up again.

### Go back

An older NeedHound cannot open an upgraded library. Stop NeedHound and move the entire upgraded `~/.needhound` folder into a new, empty private directory. Keep it: later decisions exist only there. Restore a copy of the backup's `.needhound` folder to your home directory with its original permissions. Do not merge folders or edit the database. Reinstall the matching old program before opening the restored copy.

## Remove

Run `needhound stop`, then `sh manage.sh uninstall` in the extracted folder. This removes only the program. Your library stays in `~/.needhound` until you delete that folder. If you connected an agent, remove NeedHound under **Settings**, **Agents** first.
