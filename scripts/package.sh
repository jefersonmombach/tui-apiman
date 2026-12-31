#!/bin/sh
# Creates the packages and SHA256SUMS of one release (R6). It needs GNU tar and python3.
#
# The input directory has <target>/<preset>/apiman (or apiman.exe) for each platform and
# preset, and THIRD-PARTY-LICENSES-<preset> for each preset.
set -eu

if [ $# -ne 3 ]; then
    echo "usage: scripts/package.sh <input-directory> <version> <output-directory>" >&2
    exit 2
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
input=$(CDPATH='' cd -- "$1" && pwd)
version=$2
mkdir -p "$3"
output=$(CDPATH='' cd -- "$3" && pwd)

if [ -n "$(ls -A "$output")" ]; then
    echo "error: the output directory is not empty: $output" >&2
    exit 1
fi

# The same commit gives the same packages.
time=${SOURCE_DATE_EPOCH:-$(git -C "$root" log -1 --format=%ct)}
umask 022
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

grep -v '^#' "$root/scripts/targets.txt" >"$work/targets"
grep -v '^#' "$root/scripts/presets.txt" >"$work/presets"

while read -r target _ format; do
    program=apiman
    [ "$format" != zip ] || program=apiman.exe
    while read -r preset _; do
        stage=$work/$target-$preset
        mkdir "$stage"
        cp "$input/$target/$preset/$program" "$stage/$program"
        cp "$root/LICENSE" "$root/README.md" "$stage/"
        cp "$input/THIRD-PARTY-LICENSES-$preset" "$stage/THIRD-PARTY-LICENSES"
        # A workflow artifact loses the permission to execute.
        chmod 0755 "$stage/$program"
        chmod 0644 "$stage/LICENSE" "$stage/README.md" "$stage/THIRD-PARTY-LICENSES"
        (cd "$stage" && TZ=UTC touch -d "@$time" -- *)

        package=$output/apiman-$version-$preset-$target.$format
        case $format in
        tar.gz)
            tar --format=ustar --sort=name --owner=0 --group=0 --numeric-owner \
                -cf "$work/package.tar" -C "$stage" \
                "$program" LICENSE README.md THIRD-PARTY-LICENSES
            gzip -9 -n <"$work/package.tar" >"$package"
            ;;
        zip)
            (cd "$stage" && TZ=UTC python3 -I -m zipfile -c "$package" \
                "$program" LICENSE README.md THIRD-PARTY-LICENSES)
            ;;
        *)
            echo "error: unknown format in targets.txt: $format" >&2
            exit 1
            ;;
        esac
    done <"$work/presets"
done <"$work/targets"

(cd "$output" && sha256sum -- apiman-* >"$work/SHA256SUMS")
cp "$work/SHA256SUMS" "$output/SHA256SUMS"
cat "$output/SHA256SUMS"
