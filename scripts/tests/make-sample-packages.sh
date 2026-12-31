#!/bin/sh
# Creates packages for the tests of the scripts. Each executable is a small C program that
# prints "apiman <version>". On Linux it is static, as the real executable.
set -eu

if [ $# -ne 2 ]; then
    echo "usage: scripts/tests/make-sample-packages.sh <version> <output-directory>" >&2
    exit 2
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
version=$1
output=$2
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

printf '#include <stdio.h>\nint main(void) { puts("apiman %s"); return 0; }\n' "$version" >"$work/main.c"
cc -static -o "$work/program" "$work/main.c"
grep -v '^#' "$root/scripts/targets.txt" >"$work/targets"
grep -v '^#' "$root/scripts/presets.txt" >"$work/presets"
while read -r target _ format; do
    program=apiman
    [ "$format" != zip ] || program=apiman.exe
    while read -r preset _; do
        mkdir -p "$work/input/$target/$preset"
        cp "$work/program" "$work/input/$target/$preset/$program"
        echo 'THIRD-PARTY LICENSES' >"$work/input/THIRD-PARTY-LICENSES-$preset"
    done <"$work/presets"
done <"$work/targets"
"$root/scripts/package.sh" "$work/input" "$version" "$output" >"$work/log" || {
    cat "$work/log" >&2
    exit 1
}
