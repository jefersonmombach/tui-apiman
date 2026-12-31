#!/bin/sh
# Confirms that the project and each of its crates have the MIT license (FR-001, FR-002).
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)

# The checksum of the standard text without line 3, which has the copyright holder.
expected=c9b7c49cdeb4ccab2f2cb69e67f3405518e4bcf611bd3b01de101b070659d11d
actual=$(sed 3d "$root/LICENSE" | sha256sum | cut -d ' ' -f 1)
if [ "$actual" != "$expected" ]; then
    echo "error: LICENSE is not the standard MIT text" >&2
    exit 1
fi
if ! sed -n 3p "$root/LICENSE" | grep -qE '^Copyright \(c\) [0-9]{4} .+'; then
    echo "error: line 3 of LICENSE has no copyright holder" >&2
    exit 1
fi

metadata=$(cargo metadata --manifest-path "$root/Cargo.toml" --no-deps --locked --format-version 1)
crates=$(printf '%s' "$metadata" | grep -o '"manifest_path":' | wc -l)
licensed=$(printf '%s' "$metadata" | grep -o '"license":"MIT"' | wc -l)
if [ "$crates" -eq 0 ] || [ "$crates" -ne "$licensed" ]; then
    echo "error: $licensed of $crates crates have the MIT license" >&2
    exit 1
fi
echo "LICENSE and $crates crates have the MIT license"
