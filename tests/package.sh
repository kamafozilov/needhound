#!/bin/sh
set -eu
archive=$(realpath "$1")
name=$(basename "$archive" .tar.gz)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
home="$tmp/test home"
bin=$home/.local/bin
mkdir "$home" "$tmp/run"
(
    cd "$tmp/run"
    export HOME="$home"
    (cd "$(dirname "$archive")" && sha256sum -c "$name.tar.gz.sha256")
    tar -xzf "$archive"
    test "$(find . -type f | wc -l)" -eq 7
    for file in needhound LICENSE INSTALL.md inter-license.txt third-party.txt COPYRIGHT-library.html manage.sh; do
        test -s "$name/$file"
    done
    test -z "$(find . -type l)"
    sh "$name/manage.sh" install
    test ! -e "$HOME/.needhound"
    env -i HOME="$HOME" PATH="$bin" needhound --help >/dev/null
    env -i HOME="$HOME" PATH="$bin" needhound --version
    env -i HOME="$HOME" PATH="$bin" needhound init --demo
    mkdir -m 700 "$HOME/.needhound"
    echo retain >"$HOME/.needhound/keep"
    touch "$bin/other"
    sh "$name/manage.sh" upgrade "$name"
    sh "$name/manage.sh" uninstall
    test ! -e "$bin/needhound"
    test -f "$bin/other"
    test -f .needhound-demo/library.sqlite3
    test "$(cat "$HOME/.needhound/keep")" = retain
    for kind in file link; do
        if [ "$kind" = file ]; then
            echo unrelated >"$bin/needhound"
        else
            ln -s "$PWD/$name/needhound" "$bin/needhound"
        fi
        if sh "$name/manage.sh" install || sh "$name/manage.sh" upgrade "$bin" ||
            sh "$name/manage.sh" upgrade "$name" ||
            sh "$name/manage.sh" uninstall; then
            exit 1
        fi
        if [ "$kind" = file ]; then
            test "$(cat "$bin/needhound")" = unrelated
        else
            test -L "$bin/needhound"
        fi
        rm "$bin/needhound"
    done
    sh "$name/manage.sh" install
    cmp "$name/needhound" "$bin/needhound"
)
export NEEDHOUND_TEST_BIN="$bin/needhound"
uv run --with playwright==1.66.0 python -B tests/browser.py target/screenshots
uv run --with playwright==1.66.0 python -B tests/home_quality.py
