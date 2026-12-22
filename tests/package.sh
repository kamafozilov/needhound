#!/bin/sh
# Install, replace and remove the archive as a person does, then use the installed program:
#   sh tests/package.sh target/needhound-VERSION-SYSTEM.tar.gz
# It needs uv and Chromium, like the other browser checks.
set -eu
archive=$(realpath "$1")
name=$(basename "$archive" .tar.gz)
tmp=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$tmp"' EXIT
home="$tmp/test home"
bin=$home/.local/bin
mkdir "$home" "$tmp/run"
if [ "$(uname)" = Darwin ]; then
    check='shasum -a 256 -c'
else
    check='sha256sum -c'
fi
(
    cd "$tmp/run"
    export HOME="$home"
    (cd "$(dirname "$archive")" && $check "$name.tar.gz.sha256")
    tar -xzf "$archive"
    for file in needhound manage.sh INSTALL.md LICENSE third-party.txt COPYRIGHT-library.html; do
        test -s "$name/$file"
    done
    # Every font and icon set in the program has its licence beside it.
    for file in "$OLDPWD"/web/*/*.txt; do
        cmp "$file" "$name/$(basename "$file")"
    done
    test "$(find . -type f | wc -l)" -eq "$(($(ls "$OLDPWD"/web/*/*.txt | wc -l) + 6))"
    test -z "$(find . -type l)"
    sh "$name/manage.sh" install
    test ! -e "$HOME/.needhound"
    env -i HOME="$HOME" PATH="$bin" needhound --help >/dev/null
    env -i HOME="$HOME" PATH="$bin" needhound --version
    mkdir -m 700 "$HOME/.needhound"
    echo retain >"$HOME/.needhound/keep"
    touch "$bin/other"
    sh "$name/manage.sh" upgrade "$name"
    sh "$name/manage.sh" uninstall
    test ! -e "$bin/needhound"
    test -f "$bin/other"
    test "$(cat "$HOME/.needhound/keep")" = retain
    for kind in file link directory; do
        case $kind in
            file) echo unrelated >"$bin/needhound" ;;
            link) ln -s "$PWD/$name/needhound" "$bin/needhound" ;;
            directory) mkdir "$bin/needhound" ;;
        esac
        if sh "$name/manage.sh" install || sh "$name/manage.sh" upgrade "$bin" ||
            sh "$name/manage.sh" upgrade "$name" ||
            sh "$name/manage.sh" uninstall; then
            exit 1
        fi
        case $kind in
            file) test "$(cat "$bin/needhound")" = unrelated ;;
            link) test -L "$bin/needhound" ;;
            directory) test -z "$(ls -A "$bin/needhound")" ;;
        esac
        rm -r "$bin/needhound"
    done
    sh "$name/manage.sh" install
    cmp "$name/needhound" "$bin/needhound"
    test "$(ls -A "$bin")" = "needhound
other"
)
export NEEDHOUND_TEST_BIN="$bin/needhound"
uv run --with playwright==1.66.0 python -B tests/desktop.py
uv run --with playwright==1.66.0 python -B tests/home_quality.py
