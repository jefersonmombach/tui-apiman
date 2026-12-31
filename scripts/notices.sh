#!/bin/sh
# Creates the THIRD-PARTY-LICENSES file of one preset, and confirms that it names each crate.
# It needs cargo-about.
set -eu

if [ $# -ne 2 ]; then
    echo "usage: scripts/notices.sh <preset> <output-file>" >&2
    exit 2
fi
preset=$1
output=$2
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)

features=$(sed -n "s/^$preset //p" "$root/scripts/presets.txt")
if [ -z "$features" ]; then
    echo "error: unknown preset: $preset" >&2
    exit 2
fi

cargo about generate --fail --locked \
    --manifest-path "$root/crates/apiman-cli/Cargo.toml" \
    --no-default-features --features "$features" \
    --output-file "$output" "$root/about.hbs"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
grep -v '^#' "$root/scripts/targets.txt" | while read -r target _; do
    # Procedural macros run in the compiler, so the executable does not contain them.
    cargo tree --color never --manifest-path "$root/crates/apiman-cli/Cargo.toml" --locked \
        --no-default-features --features "$features" --target "$target" \
        --edges normal,no-proc-macro --prefix none --format '{p}' >"$work/tree"
    sed 's/ v/ /; s/ (.*//' "$work/tree" >>"$work/all"
done
sort -u "$work/all" >"$work/crates"

missing=0
while read -r name version; do
    if ! grep -qF "  - $name $version" "$output"; then
        echo "error: $output does not name $name $version" >&2
        missing=1
    fi
done <"$work/crates"

# A crate without a readable license text gets the general MIT text, which has no copyright
# holder. The section "More copyright notices" of the template must then name the crate.
sed -n '/^Used by:$/,/^Copyright (c) <year>/p' "$output" |
    awk '/^Used by:$/ { names = "" }
         /^  - / { names = names $2 "\n" }
         /^Copyright \(c\) <year>/ { printf "%s", names }' |
    grep -v '^apiman-' | sort -u >"$work/general" || true
while read -r name; do
    if ! grep -qF "  * $name: " "$output"; then
        echo "error: about.hbs has no copyright notice for $name" >&2
        missing=1
    fi
done <"$work/general"
[ "$missing" -eq 0 ] || exit 1
echo "$output: $(wc -l <"$work/crates" | tr -d ' ') crates"
