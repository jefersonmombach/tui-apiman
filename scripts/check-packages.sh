#!/bin/sh
# Checks the packages and SHA256SUMS of one release candidate. The rules are in "Package
# checks" of specs/005-release-installers/contracts/release-artifacts.md.
set -eu

if [ $# -ne 2 ]; then
    echo "usage: scripts/check-packages.sh <directory> <version>" >&2
    exit 2
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
directory=$(CDPATH='' cd -- "$1" && pwd)
version=$2
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fail() {
    echo "error: $1" >&2
    exit 1
}

grep -v '^#' "$root/scripts/targets.txt" >"$work/targets"
grep -v '^#' "$root/scripts/presets.txt" >"$work/presets"

# 1. Exactly the expected packages.
while read -r target _ format; do
    while read -r preset _; do
        echo "apiman-$version-$preset-$target.$format"
    done <"$work/presets"
done <"$work/targets" | sort >"$work/expected"
(cd "$directory" && find . -mindepth 1 | sed 's|^\./||') |
    grep -vxE 'SHA256SUMS|install\.sh|install\.ps1' | sort >"$work/present" || true
cmp -s "$work/expected" "$work/present" ||
    fail "wrong packages: $(diff "$work/expected" "$work/present" | grep '^[<>]' | tr '\n' ' ')"

# 2. The manifest. The checksums come before the content of a package.
manifest=$directory/SHA256SUMS
[ -s "$manifest" ] || fail "SHA256SUMS is missing or empty"
if grep -qvE '^[0-9a-f]{64}  [A-Za-z0-9._-]+$' "$manifest"; then
    fail "SHA256SUMS has a malformed line"
fi
cut -c 67- "$manifest" | sort >"$work/listed"
cmp -s "$work/expected" "$work/listed" || fail "SHA256SUMS does not have one entry for each package"
(cd "$directory" && sha256sum --check --strict --quiet SHA256SUMS >&2) || fail "a checksum is wrong"

# 3 and 4. The content.
while read -r package; do
    stage=$work/stage
    rm -rf "$stage"
    mkdir "$stage"
    program=apiman
    case $package in
    *.zip)
        program=apiman.exe
        python3 -I -c 'import sys, zipfile
print("\n".join(zipfile.ZipFile(sys.argv[1]).namelist()))' "$directory/$package" >"$work/names"
        ;;
    *) tar -tzf "$directory/$package" >"$work/names" ;;
    esac
    sort "$work/names" >"$work/sorted"
    printf '%s\n' LICENSE README.md THIRD-PARTY-LICENSES "$program" | sort >"$work/wanted"
    cmp -s "$work/wanted" "$work/sorted" || fail "$package: wrong files: $(tr '\n' ' ' <"$work/sorted")"

    case $package in
    *.zip) python3 -I -m zipfile -e "$directory/$package" "$stage" ;;
    *)
        tar -tvzf "$directory/$package" | awk '{ print $1, $NF }' | sort >"$work/modes"
        {
            echo "-rw-r--r-- LICENSE"
            echo "-rw-r--r-- README.md"
            echo "-rw-r--r-- THIRD-PARTY-LICENSES"
            echo "-rwxr-xr-x apiman"
        } | sort >"$work/wanted"
        cmp -s "$work/wanted" "$work/modes" || fail "$package: wrong file modes"
        tar -xzf "$directory/$package" -C "$stage"
        ;;
    esac
    cmp -s "$root/LICENSE" "$stage/LICENSE" || fail "$package: wrong LICENSE"
    cmp -s "$root/README.md" "$stage/README.md" || fail "$package: wrong README.md"
    grep -q '^THIRD-PARTY LICENSES$' "$stage/THIRD-PARTY-LICENSES" ||
        fail "$package: wrong THIRD-PARTY-LICENSES"
    [ -s "$stage/$program" ] || fail "$package: the executable is empty"

    case $package in
    *-linux-musl.tar.gz)
        headers=$(readelf -lW "$stage/apiman" 2>/dev/null) || fail "$package: not an ELF file"
        dynamic=$(readelf -dW "$stage/apiman" 2>/dev/null) || fail "$package: not an ELF file"
        case $headers$dynamic in *INTERP* | *NEEDED*) fail "$package: the executable is not static" ;; esac
        ;;
    esac
done <"$work/expected"
echo "$(wc -l <"$work/expected" | tr -d ' ') packages of version $version are correct"
