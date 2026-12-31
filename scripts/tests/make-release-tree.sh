#!/bin/sh
# Adds one release to a directory with the same paths as the release addresses of GitHub:
# latest/download/ and download/v<version>/. A local server then replaces GitHub (R17).
set -eu

if [ $# -ne 4 ] || { [ "$4" != latest ] && [ "$4" != earlier ]; }; then
    echo "usage: scripts/tests/make-release-tree.sh <package-directory> <version> <tree> <latest|earlier>" >&2
    exit 2
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
packages=$1
version=$2
tree=$3

add() {
    rm -rf "$1"
    mkdir -p "$1"
    cp "$packages"/apiman-* "$packages/SHA256SUMS" "$1/"
    for installer in install.sh install.ps1; do
        # A release candidate contains its own installers.
        if [ -f "$packages/$installer" ]; then
            cp "$packages/$installer" "$1/"
        elif [ -f "$root/scripts/$installer" ]; then
            cp "$root/scripts/$installer" "$1/"
        fi
    done
}

add "$tree/download/v$version"
[ "$4" = earlier ] || add "$tree/latest/download"
