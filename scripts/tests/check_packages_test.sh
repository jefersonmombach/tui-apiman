#!/bin/sh
# Confirms that scripts/check-packages.sh rejects each defect of a release candidate (SC-012).
# It needs Linux, a C compiler, GNU tar, and python3.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
version=0.1.0
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
linux=apiman-$version-tui-x86_64-unknown-linux-musl.tar.gz
windows=apiman-$version-tui-x86_64-pc-windows-msvc.zip

"$root/scripts/tests/make-sample-packages.sh" "$version" "$work/good"

# Runs the check on "$work/case". The output must contain the text $2.
rejects() {
    if "$root/scripts/check-packages.sh" "$work/case" "$version" >"$work/output" 2>&1; then
        echo "FAIL $1: the check accepted the defect"
        failures=$((failures + 1))
    elif ! grep -qF -- "$2" "$work/output"; then
        echo "FAIL $1: wrong message:"
        cat "$work/output"
        failures=$((failures + 1))
    else
        echo "ok   $1"
    fi
}

start() {
    rm -rf "$work/case"
    cp -R "$work/good" "$work/case"
}

manifest() {
    (cd "$work/case" && sha256sum -- apiman-* >SHA256SUMS)
}

# Extracts the Linux package, and creates it again after the command in "$@".
rebuild() {
    rm -rf "$work/stage"
    mkdir "$work/stage"
    tar -xzf "$work/case/$linux" -C "$work/stage"
    (cd "$work/stage" && "$@")
    (cd "$work/stage" && tar -czf "$work/case/$linux" -- *)
    manifest
}

start
if "$root/scripts/check-packages.sh" "$work/case" "$version" >"$work/output" 2>&1; then
    echo "ok   correct packages"
else
    echo "FAIL correct packages:"
    cat "$work/output"
    failures=$((failures + 1))
fi

start
rm "$work/case/$windows"
manifest
rejects "a missing package" "wrong packages: < $windows"

start
echo x >"$work/case/notes.txt"
rejects "an extra file in the release" "wrong packages: > notes.txt"

start
rm "$work/case/SHA256SUMS"
rejects "a missing manifest" "SHA256SUMS is missing or empty"

start
printf 'x' >>"$work/case/$linux"
rejects "a wrong checksum" "a checksum is wrong"

start
sed 's/  / /' "$work/good/SHA256SUMS" >"$work/case/SHA256SUMS"
rejects "a malformed manifest" "SHA256SUMS has a malformed line"

start
sed 1p "$work/good/SHA256SUMS" >"$work/case/SHA256SUMS"
rejects "two entries for one package" "does not have one entry for each package"

start
rebuild rm LICENSE
rejects "a missing license" "$linux: wrong files"

start
rebuild rm THIRD-PARTY-LICENSES
rejects "missing third-party notices" "$linux: wrong files"

start
rebuild touch extra
rejects "an extra file in a package" "$linux: wrong files"

start
rebuild sh -c 'echo other >LICENSE'
rejects "a different license" "$linux: wrong LICENSE"

start
rebuild chmod 0644 apiman
rejects "a wrong file mode" "$linux: wrong file modes"

start
printf 'int main(void) { return 0; }\n' >"$work/dynamic.c"
cc -o "$work/dynamic" "$work/dynamic.c"
rebuild cp "$work/dynamic" apiman
rejects "a dynamic executable" "$linux: the executable is not static"

start
(cd "$work" && echo x >extra && python3 -I -c 'import sys, zipfile
zipfile.ZipFile(sys.argv[1], "a").write("extra")' "$work/case/$windows")
manifest
rejects "an extra file in a Windows package" "$windows: wrong files"

[ "$failures" -eq 0 ] || exit 1
