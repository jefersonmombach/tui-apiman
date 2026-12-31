#!/bin/sh
# Checks one executable of a release: its crates, its libraries, and its signature (R4, R5).
# Run it on the operating system of the target. On Windows, use Git Bash.
set -eu

if [ $# -ne 3 ]; then
    echo "usage: scripts/check-binary.sh <target> <preset> <executable>" >&2
    exit 2
fi
target=$1
preset=$2
file=$3
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)

fail() {
    echo "error: $target $preset: $1" >&2
    exit 1
}

[ -f "$file" ] || fail "no file $file"
features=$(sed -n "s/^$preset //p" "$root/scripts/presets.txt")
[ -n "$features" ] || fail "unknown preset"

# The names must be equal. The permitted crate openssl-probe only finds certificate files.
banned='openssl|openssl-sys|native-tls|git2|libgit2-sys'
if [ "$preset" = headless ]; then
    banned="$banned|apiman-tui|crossterm|arboard|ratatui.*"
fi
crates=$(cargo tree --color never --manifest-path "$root/crates/apiman-cli/Cargo.toml" --locked \
    --no-default-features --features "$features" --target "$target" \
    --edges normal --prefix none --format '{p}')
found=$(printf '%s\n' "$crates" | cut -d ' ' -f 1 | sort -u | grep -xE "$banned" || true)
[ -z "$found" ] || fail "banned crates: $found"

case $target in
*-linux-musl)
    # A static executable has no program interpreter and no needed library.
    headers=$(readelf -lW "$file") || fail "not an ELF file"
    dynamic=$(readelf -dW "$file") || fail "not an ELF file"
    case $headers in *INTERP*) fail "the executable has a program interpreter" ;; esac
    case $dynamic in *NEEDED*) fail "the executable needs a library" ;; esac
    ;;
*-apple-darwin)
    libraries=$(otool -L "$file") || fail "not a Mach-O file"
    other=$(printf '%s\n' "$libraries" | sed 1d | grep -vE '^[[:space:]]+(/usr/lib/|/System/)' || true)
    [ -z "$other" ] || fail "libraries outside the system: $other"
    codesign --verify --strict "$file" || fail "the signature is not valid"
    ;;
*-pc-windows-msvc)
    vswhere="$(printenv 'ProgramFiles(x86)')/Microsoft Visual Studio/Installer/vswhere.exe"
    dumpbin=$("$vswhere" -latest -products '*' -find 'VC\Tools\MSVC\**\Hostx64\x64\dumpbin.exe' |
        head -n 1 | tr -d '\r')
    [ -n "$dumpbin" ] || fail "dumpbin is missing"
    libraries=$("$dumpbin" -nologo -dependents "$file") || fail "not a Windows executable"
    case $libraries in *[.][Dd][Ll][Ll]*) ;; *) fail "dumpbin shows no library" ;; esac
    other=$(printf '%s\n' "$libraries" | grep -iE 'vcruntime|msvcp|ucrtbase|api-ms-win-crt' || true)
    [ -z "$other" ] || fail "the executable needs the Visual C++ runtime: $other"
    ;;
*) fail "no link rule for this target" ;;
esac
echo "$target $preset: the executable is correct"
