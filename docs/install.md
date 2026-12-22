# NeedHound packages

A package holds NeedHound for one kind of computer, so that it runs without Rust. There is no release yet, so you build the package yourself or get it from someone you trust. If you have Rust, the [install command](https://github.com/kamafozilov/needhound#install) is easier.

| Package | Tested on |
| --- | --- |
| `needhound-0.1.0-macos-arm64.tar.gz` | GitHub's hosted Mac, macOS 26, Apple silicon |
| `needhound-0.1.0-linux-x86_64.tar.gz` | GitHub's hosted Ubuntu 24.04, glibc 2.39 |

Packages are not signed. A checksum shows that a file arrived complete, not who made it.

## Install

Put the archive and its `.sha256` file in a new folder and open a terminal there.

**On a Mac:**

```sh
shasum -a 256 -c needhound-0.1.0-macos-arm64.tar.gz.sha256
tar -xzf needhound-0.1.0-macos-arm64.tar.gz
sh needhound-0.1.0-macos-arm64/manage.sh install
```

**On Linux:**

```sh
sha256sum -c needhound-0.1.0-linux-x86_64.tar.gz.sha256
tar -xzf needhound-0.1.0-linux-x86_64.tar.gz
sh needhound-0.1.0-linux-x86_64/manage.sh install
```

Stop if a step reports an error. The last step copies one program to `~/.local/bin/needhound`. It never replaces a file that is already there, asks for no password and changes no settings. Keep the extracted folder. You need it to update or remove NeedHound.

If your terminal does not find `needhound`, add its folder first:

```sh
export PATH="$HOME/.local/bin:$PATH"
```

Then run `needhound`. The [README](https://github.com/kamafozilov/needhound#start) explains the rest.

## If macOS blocks it

The package is not signed, and Apple has not checked it. macOS marks files that come from a browser, a message or AirDrop, and the mark stays when you extract and install them. macOS may then refuse to open NeedHound. If you trust where the package came from:

1. Run `needhound` once, so that macOS notices it. Close the message without moving the program to the Trash.
2. Within an hour, open **System Settings**, then **Privacy & Security**. Under **Security**, choose **Open Anyway** for NeedHound and confirm.
3. Run `needhound` again.

These steps follow [Apple's guide](https://support.apple.com/en-us/102445), which shows the messages. Do not turn this protection off for your whole Mac. A program that the [install command](https://github.com/kamafozilov/needhound#install) builds on your Mac does not get the mark.

## Update

1. Run `needhound stop`. Keep the old extracted folder.
2. Make a copy of your library:

   ```sh
   cp -Rp ~/.needhound ~/needhound-backup
   ```

3. Extract the new archive in a new folder. There, run `sh manage.sh upgrade` with the full path of the old extracted folder. It replaces only the program that came from that folder.
4. Run `needhound`. The first start brings an older library up to date.

An older NeedHound cannot open a library that a newer one has updated. To go back, stop NeedHound, put your copy back at `~/.needhound` and install the old package. What you decided after the copy is not in it.

## Remove

Run `needhound stop`, then `sh manage.sh uninstall` in the extracted folder. This removes only the program. Your library stays in `~/.needhound` until you delete that folder. If you connected an agent, remove NeedHound under **Settings**, **Agents** first.
