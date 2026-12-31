#!/bin/sh
# Checks one package on its operating system: the checksum, the version, and a collection. The
# rules are the second list of "Package checks" in
# specs/005-release-installers/contracts/release-artifacts.md. On Windows, use Git Bash.
#
# With an image, the executable runs in a new container of this image, and nothing else is
# installed there.
set -eu

if [ $# -lt 4 ] || [ $# -gt 5 ]; then
    echo "usage: scripts/tests/verify_package.sh <package-directory> <version> <target> <preset> [image]" >&2
    exit 2
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
packages=$(CDPATH='' cd -- "$1" && pwd)
version=$2
target=$3
preset=$4
image=${5:-}
python=$(command -v python3 || command -v python)
work=$(mktemp -d)
server=''

finish() {
    [ -z "$server" ] || kill "$server" 2>/dev/null || true
    rm -rf "$work"
}
trap finish EXIT

fail() {
    echo "error: $target $preset ${image:-host}: $1" >&2
    exit 1
}

format=$(sed -n "s/^$target [^ ]* //p" "$root/scripts/targets.txt")
[ -n "$format" ] || fail "unknown target"
package=apiman-$version-$preset-$target.$format

# 1. The checksum comes before the extraction.
grep "  $package\$" "$packages/SHA256SUMS" >"$work/entry" || fail "SHA256SUMS has no entry for $package"
if command -v sha256sum >/dev/null 2>&1; then
    (cd "$packages" && sha256sum -c "$work/entry" >&2) || fail "the checksum of $package is wrong"
else
    (cd "$packages" && shasum -a 256 -c "$work/entry" >&2) || fail "the checksum of $package is wrong"
fi

mkdir "$work/content" "$work/tree" "$work/state"
program=apiman
case $format in
zip)
    program=apiman.exe
    "$python" -I -m zipfile -e "$packages/$package" "$work/content"
    ;;
*) tar -xzf "$packages/$package" -C "$work/content" ;;
esac

start() {
    if [ -n "$image" ]; then
        docker run --rm --network host -v "$work/content:/package:ro" \
            -v "$root/scripts/tests/smoke/collection:/collection:ro" "$image" "/package/$program" "$@"
    else
        "$work/content/$program" "$@"
    fi
}
collection=$root/scripts/tests/smoke/collection
[ -z "$image" ] || collection=/collection

# 2. The version.
output=$(start --version) || fail "the executable does not start"
[ "$output" = "apiman $version" ] || fail "the version is wrong: $output"

# 3. A collection.
cp "$root/scripts/tests/smoke/server/health.json" "$work/tree/"
"$python" "$root/scripts/tests/server.py" "$work/tree" "$work/state" &
server=$!
tries=0
while [ ! -f "$work/state/port" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 100 ] || fail "the server does not start"
    sleep 0.1
done
port=$(tr -d '\r' <"$work/state/port")
start run --var "base_url=http://127.0.0.1:$port" "$collection" || fail "the collection fails"

# 4. The headless executable has no screen, so it shows the help.
if [ "$preset" = headless ]; then
    start >"$work/help" 2>&1 || true
    start --help >"$work/expected" 2>&1 || fail "apiman --help fails"
    cmp -s "$work/help" "$work/expected" || fail "a start without a command does not show the help"
fi
echo "$package is correct on ${image:-this computer}"
