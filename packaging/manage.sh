#!/bin/sh
set -eu
umask 077

stop() {
    echo "$*" >&2
    exit 1
}

case ${HOME-} in
    /*) ;;
    *) stop 'Use an absolute HOME.' ;;
esac
bin=$HOME/.local/bin
dest=$bin/needhound
source_dir=$(dirname "$0")
for dir in "$HOME/.local" "$bin"; do
    [ ! -L "$dir" ] || stop "Not following a link: $dir"
done

match_installed() {
    original=$1/needhound
    [ ! -L "$original" ] && [ -f "$original" ] &&
        [ ! -L "$dest" ] && [ -f "$dest" ] && [ ! "$original" -ef "$dest" ] &&
        cmp -s "$original" "$dest" ||
        stop "Not a matching installation: $dest"
}

case "$#:${1-}" in
    1:install)
        [ ! -L "$dest" ] && [ ! -e "$dest" ] || stop "Already there: $dest"
        mkdir -p "$bin"
        ;;
    2:upgrade)
        match_installed "$2"
        ;;
    1:uninstall)
        match_installed "$source_dir"
        rm "$dest"
        exit 0
        ;;
    *) stop 'Usage: sh manage.sh install | upgrade OLD_PACKAGE_DIRECTORY | uninstall' ;;
esac

stage=$(mktemp "$bin/.needhound.XXXXXXXX")
trap 'rm -f "$stage"' EXIT
# cp keeps the mark that macOS puts on a download, so its own check still happens.
cp "$source_dir/needhound" "$stage"
chmod 700 "$stage"
if [ "$1" = install ]; then
    ln "$stage" "$dest"
else
    mv -f "$stage" "$dest"
fi
