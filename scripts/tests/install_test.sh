#!/bin/sh
# Tests scripts/install.sh against a local server (R17).
#
# Environment:
#   APIMAN_TEST_PACKAGES  A directory with the packages of a release candidate. Without it, the
#                         packages contain small programs.
#   APIMAN_TEST_SHELL     The shell that runs the installer. Default: sh
#   APIMAN_TEST_URL       The address of a server that runs already, for a system without Python.
#   APIMAN_TEST_TREE      The directory of that server.
#   APIMAN_TEST_PREVIOUS  The address of the public releases, to upgrade from the latest one.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
shell=$(command -v "${APIMAN_TEST_SHELL:-sh}")
work=$(mktemp -d)
work=$(cd "$work" && pwd -P)
server=''
failures=0
passed=0
name=''

finish() {
    [ -z "$server" ] || kill "$server" 2>/dev/null || true
    chmod -R u+w "$work" 2>/dev/null || true
    rm -rf "$work"
    [ -z "${tree:-}" ] || rm -rf "$tree"/case-*
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

has() {
    command -v "$1" >/dev/null 2>&1
}

digest() {
    if has sha256sum; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

# --- Platform and server ---------------------------------------------------------------------

processor=$(uname -m)
[ "$processor" != arm64 ] || processor=aarch64
case $(uname -s) in
Darwin)
    [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" != 1 ] || processor=aarch64
    target=$processor-apple-darwin
    ;;
*) target=$processor-unknown-linux-musl ;;
esac

if [ -n "${APIMAN_TEST_URL:-}" ]; then
    url=$APIMAN_TEST_URL
    tree=$APIMAN_TEST_TREE
else
    tree=$work/tree
    mkdir "$tree" "$work/state"
    python3 "$root/scripts/tests/server.py" "$tree" "$work/state" &
    server=$!
    tries=0
    while [ ! -f "$work/state/port" ]; do
        tries=$((tries + 1))
        [ "$tries" -lt 300 ] || {
            echo "error: the server does not start" >&2
            exit 1
        }
        sleep 0.1
    done
    url=http://127.0.0.1:$(cat "$work/state/port")
fi

# --- Release trees ---------------------------------------------------------------------------

# Creates a package with a small program: directory, version, preset, target, program text.
make_package() {
    rm -rf "$work/stage"
    mkdir "$work/stage"
    printf '#!/bin/sh\n%s\n' "$5" >"$work/stage/apiman"
    chmod 0755 "$work/stage/apiman"
    echo license >"$work/stage/LICENSE"
    (cd "$work/stage" && tar -czf "$1/apiman-$2-$3-$4.tar.gz" apiman LICENSE)
}

make_manifest() {
    (cd "$1" && digest apiman-* >"$work/SHA256SUMS" && cp "$work/SHA256SUMS" SHA256SUMS)
}

# Adds a version with small programs to the tree $1.
add_version() {
    mkdir -p "$1/download/v$2"
    for preset in tui headless; do
        make_package "$1/download/v$2" "$2" "$preset" "$target" "echo 'apiman $2'"
    done
    make_manifest "$1/download/v$2"
}

set_latest() {
    mkdir -p "$1/latest/download"
    cp "$1/download/v$2/SHA256SUMS" "$1/latest/download/SHA256SUMS"
}

good=$work/good
installer=$root/scripts/install.sh
if [ -n "${APIMAN_TEST_PACKAGES:-}" ]; then
    packages=$(cd "$APIMAN_TEST_PACKAGES" && pwd)
    version=$(cd "$packages" && echo apiman-*-tui-"$target".tar.gz)
    version=${version#apiman-}
    version=${version%-tui-"$target".tar.gz}
    mkdir -p "$good/download/v$version"
    cp "$packages"/apiman-*-"$target".tar.gz "$packages/SHA256SUMS" "$good/download/v$version/"
    [ ! -f "$packages/install.sh" ] || installer=$packages/install.sh
else
    version=0.1.0
    add_version "$good" "$version"
fi
set_latest "$good" "$version"
cp "$installer" "$good/latest/download/install.sh"
package=apiman-$version-tui-$target.tar.gz

# --- Cases -----------------------------------------------------------------------------------

# Starts a case with its own home directory, temporary directory, and release tree.
begin() {
    end_case
    name=$1
    bad=''
    number=$((${number:-0} + 1))
    case_dir=$work/case-$number
    home=$case_dir/home
    temp=$case_dir/temp
    bin=$home/.local/bin
    release=$tree/case-$number
    base=$url/case-$number
    mkdir -p "$home/.config/fish" "$temp" "$case_dir/tools"
    for file in .profile .bashrc .bash_profile .zshrc .config/fish/config.fish; do
        echo "# $file" >"$home/$file"
    done
    cp -R "$good" "$release"
    search=$PATH
}

problem() {
    bad=yes
    echo "FAIL $name: $1"
}

end_case() {
    [ -n "$name" ] || return 0
    if [ -n "$bad" ]; then
        failures=$((failures + 1))
        echo "--- exit status: ${status:-none}, stdout:"
        cat "$case_dir/stdout" 2>/dev/null || true
        echo "--- stderr:"
        cat "$case_dir/stderr" 2>/dev/null || true
    else
        passed=$((passed + 1))
        echo "ok   $name"
    fi
    chmod -R u+w "$case_dir"
    rm -rf "$case_dir" "$release"
    name=''
}

# Runs a program with only the environment of the case. $settings has more settings.
settings=''
isolated() {
    # shellcheck disable=SC2086 # Each word of $settings is one setting.
    env -i HOME="$home" TMPDIR="$temp" PATH="$search" SHELL=/bin/sh APIMAN_BASE_URL="$base" \
        $settings "$@"
}

# Runs the installer with the options "$@".
install() {
    status=0
    isolated "$shell" "$installer" "$@" </dev/null \
        >"$case_dir/stdout" 2>"$case_dir/stderr" || status=$?
}

expect_status() {
    [ "$status" = "$1" ] || problem "the exit status is $status, not $1"
}

expect_output() {
    grep -qF -- "$1" "$case_dir/stdout" || problem "stdout does not contain: $1"
}

expect_error() {
    grep -qF -- "$1" "$case_dir/stderr" || problem "stderr does not contain: $1"
}

# After a failure: one error, a non-zero status, and no temporary file.
expect_failure() {
    expect_status 1
    [ "$(grep -c '^error: ' "$case_dir/stderr")" = 1 ] || problem "stderr does not have one error"
    [ "$(head -c 7 "$case_dir/stderr")" = 'error: ' ] || problem "stderr does not start with an error"
    for text in "$@"; do expect_error "$text"; done
    expect_clean
}

expect_clean() {
    [ -z "$(ls -A "$temp")" ] || problem "temporary files remain: $(ls -A "$temp")"
    leftover=$(find "$case_dir" -name '.apiman*' 2>/dev/null)
    [ -z "$leftover" ] || problem "a staged file remains: $leftover"
    for file in .profile .bashrc .bash_profile .zshrc .config/fish/config.fish; do
        [ "$(cat "$home/$file")" = "# $file" ] || problem "the installer changed $file"
    done
}

expect_nothing_installed() {
    [ ! -e "$bin/apiman" ] || problem "the installer created $bin/apiman"
}

# After a success: preset, version, and directory.
expect_installed() {
    expect_status 0
    [ ! -s "$case_dir/stderr" ] || problem "stderr is not empty"
    program=${3:-$bin}/apiman
    expect_output "Installed apiman $2 ($1): $program"
    [ "$("$program" --version 2>/dev/null)" = "apiman $2" ] || problem "$program does not start"
    [ "$(find "${3:-$bin}" -mindepth 1 | wc -l | tr -d ' ')" = 1 ] ||
        problem "the install directory has other files"
    expect_same_program "$1" "$2"
    expect_clean
}

# The installed file is the file of the package.
expect_same_program() {
    rm -rf "$work/compare"
    mkdir "$work/compare"
    tar -xzf "$release/download/v$2/apiman-$2-$1-$target.tar.gz" -C "$work/compare" apiman
    cmp -s "$work/compare/apiman" "$program" || problem "$program is a different file"
}

old_program() {
    mkdir -p "$bin"
    printf '#!/bin/sh\necho "apiman 0.0.1"\n' >"$bin/apiman"
    chmod 0755 "$bin/apiman"
}

expect_old_program() {
    [ "$("$bin/apiman" --version 2>/dev/null)" = 'apiman 0.0.1' ] ||
        problem "the old program does not start"
    [ "$(find "$bin" -mindepth 1 | wc -l | tr -d ' ')" = 1 ] ||
        problem "the install directory has other files"
}

# Creates the program $1 of the case. It has priority over the program of the system.
fake() {
    printf '#!/bin/sh\n%s\n' "$2" >"$case_dir/tools/$1"
    chmod 0755 "$case_dir/tools/$1"
}

fake_platform() {
    fake uname "case \$1 in -s) echo '$1' ;; -m) echo '$2' ;; esac"
    search=$case_dir/tools:$PATH
}

# Creates a program that does "$2" first and then starts the program $1 of the system. The
# program of the system gets the full search path again.
fake_before() {
    fake "$1" "$2
PATH='$PATH'
export PATH
exec '$(command -v "$1")' \"\$@\""
}

# Makes a search path that has only the tools of installers.md, without the tools in "$@".
only_tools() {
    for each in uname mktemp tar gzip chmod cp mv mkdir rm curl wget sha256sum shasum sysctl cat; do
        case " $* " in *" $each "*) continue ;; esac
        if has "$each"; then
            fake_before "$each" ''
        fi
    done
    search=$case_dir/tools
}

echo "Target: $target, version: $version, shell: $shell"

# --- Default installation (US1) --------------------------------------------------------------

for one in "$shell" sh dash bash; do
    has "$one" || continue
    for downloader in curl wget; do
        has "$downloader" || continue
        begin "the documented command: $downloader and $one"
        only_tools
        rm -f "$case_dir/tools/curl" "$case_dir/tools/wget"
        fake_before "$downloader" ''
        program_path=$(command -v "$one")
        case $downloader in
        curl) command='curl -fsSL' ;;
        wget) command='wget -qO-' ;;
        esac
        status=0
        isolated /bin/sh -c \
            "$command '$base/latest/download/install.sh' | '$program_path'" \
            >"$case_dir/stdout" 2>"$case_dir/stderr" || status=$?
        expect_installed tui "$version"
    done
done

begin "a directory with spaces and a quote"
install --install-dir "$home/my own 'programs'/bin"
expect_installed tui "$version" "$home/my own 'programs'/bin"
# The user can copy the command that the installer shows.
line=$(grep '^  export PATH=' "$case_dir/stdout")
found=$(isolated /bin/sh -c "$line; command -v apiman")
[ "$found" = "$program" ] || problem "the command does not work: $line"

begin "a relative directory and a directory with a tilde"
status=0
(cd "$home" && isolated "$shell" "$installer" --install-dir relative/ \
    >"$case_dir/stdout" 2>"$case_dir/stderr") || status=$?
expect_installed tui "$version" "$home/relative"
install '--install-dir=~/tilde'
expect_installed tui "$version" "$home/tilde"

begin "no write permission for other users in a new directory"
status=0
(umask 000 && isolated "$shell" "$installer" </dev/null >"$case_dir/stdout" 2>"$case_dir/stderr") ||
    status=$?
expect_installed tui "$version"
for path in "$home/.local" "$bin" "$bin/apiman"; do
    # shellcheck disable=SC2012 # The names in this test are simple.
    case $(ls -ld "$path" | cut -c 1-10) in
    ?????-??-?) ;;
    *) problem "other users can write to $path" ;;
    esac
done

begin "an install directory without write permission"
if [ "$(id -u)" = 0 ]; then
    : >"$home/blocked"
else
    mkdir "$home/blocked"
    chmod 0555 "$home/blocked"
fi
install --install-dir "$home/blocked/bin"
expect_failure "$home/blocked/bin" '--install-dir'

begin "a directory with the name of the program"
mkdir -p "$bin/apiman"
install
expect_failure "$bin/apiman is a directory"

for tool in uname mktemp tar gzip; do
    begin "a missing tool: $tool"
    only_tools "$tool"
    base=http://127.0.0.1:1
    install
    expect_failure "missing" "$tool"
    expect_nothing_installed
done

begin "two missing tools and no download tool"
only_tools curl wget sha256sum shasum tar
install
expect_failure curl wget sha256sum shasum tar

begin "an unknown version"
install --version 9.9.9
expect_failure 'the version 9.9.9 does not exist' 0.1.0
expect_nothing_installed

if has wget; then
    begin "an unknown version with wget"
    only_tools curl
    install --version 9.9.9
    expect_failure 'the version 9.9.9 does not exist' 0.1.0
fi

begin "no release"
rm -rf "$release/latest"
install
expect_failure 'no release is available'

begin "a server that does not answer"
base=http://127.0.0.1:1
install
expect_failure 'cannot download http://127.0.0.1:1/latest/download/SHA256SUMS'

while read -r system machine expected; do
    begin "a platform without a package: $system $machine"
    fake_platform "$system" "$machine"
    # The computer of the test can be an ARM64 Mac.
    fake sysctl 'exit 1'
    # Only the packages of a different platform are in the manifest.
    zeros=0000000000000000000000000000000000000000000000000000000000000000
    echo "$zeros  apiman-$version-tui-other-platform.tar.gz" >"$release/latest/download/SHA256SUMS"
    install
    expect_failure "$expected" 'no package is published yet' \
        'https://github.com/jefersonmombach/tui-apiman#build-from-source'
    expect_nothing_installed
done <<'EOF'
Linux aarch64 aarch64-unknown-linux-musl
Linux arm64 aarch64-unknown-linux-musl
Linux amd64 x86_64-unknown-linux-musl
Linux armv7l armv7l-unknown-linux-musl
Darwin arm64 aarch64-apple-darwin
Darwin x86_64 x86_64-apple-darwin
FreeBSD amd64 x86_64-FreeBSD
EOF

begin "Rosetta on an ARM64 Mac"
fake_platform Darwin x86_64
fake sysctl 'echo 1'
mv "$release/latest/download/SHA256SUMS" "$work/SHA256SUMS"
sed "s/$target/other-platform/" "$work/SHA256SUMS" >"$release/latest/download/SHA256SUMS"
install
expect_failure aarch64-apple-darwin

begin "an Intel Mac"
fake_platform Darwin x86_64
fake sysctl 'exit 1'
mv "$release/latest/download/SHA256SUMS" "$work/SHA256SUMS"
sed "s/$target/other-platform/" "$work/SHA256SUMS" >"$release/latest/download/SHA256SUMS"
install
expect_failure x86_64-apple-darwin

begin "a Unix shell on Windows"
fake_platform MINGW64_NT-10.0-26100 x86_64
base=http://127.0.0.1:1
install
expect_failure 'irm https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.ps1 | iex'

# --- Options (US2) ---------------------------------------------------------------------------

for option in '--preset headless' '--preset=headless'; do
    begin "the headless preset through the pipe: $option"
    status=0
    # shellcheck disable=SC2086 # The option has two words.
    isolated "$shell" -s -- $option <"$installer" \
        >"$case_dir/stdout" 2>"$case_dir/stderr" || status=$?
    expect_installed headless "$version"
done

begin "the headless preset from the environment"
settings='APIMAN_PRESET=headless'
install
expect_installed headless "$version"

begin "an option has priority over the environment"
add_version "$release" 0.0.2
settings="APIMAN_PRESET=headless APIMAN_VERSION=9.9.9 APIMAN_INSTALL_DIR=$home/wrong"
install --preset tui --version 0.0.2 --install-dir "$home/right"
expect_installed tui 0.0.2 "$home/right"
[ ! -e "$home/wrong" ] || problem "the installer used the environment"

begin "all settings from the environment"
add_version "$release" 0.0.2
settings="APIMAN_PRESET=headless APIMAN_VERSION=v0.0.2 APIMAN_INSTALL_DIR=$home/other"
install
expect_installed headless 0.0.2 "$home/other"

begin "an empty setting is the same as no setting"
settings='APIMAN_PRESET= APIMAN_VERSION= APIMAN_INSTALL_DIR='
install
expect_installed tui "$version"
settings=''

# Each line has the options and one part of the error. The server gets no request.
while IFS='|' read -r options text more; do
    begin "refused options: $options"
    [ -z "$server" ] || : >"$work/state/requests"
    # shellcheck disable=SC2086 # The line has more than one option.
    install $options
    expect_failure "$text" "$more"
    expect_nothing_installed
    [ -z "$server" ] || [ ! -s "$work/state/requests" ] || problem "the server got a request"
done <<'EOF'
--preset full|unknown preset: full|tui and headless
--preset=TUI|unknown preset: TUI|tui and headless
--preset|--preset needs a value|--help
--preset=|--preset needs a value|--help
--unknown|unknown option: --unknown|--help
--unknown=1|unknown option: --unknown|--help
headless|unknown option: headless|--help
--version 1.2|invalid version: 1.2|0.1.0
--version 1.2.3.4|invalid version: 1.2.3.4|0.1.0
--version 1.2.3+build|invalid version: 1.2.3+build|0.1.0
--version ../../x|invalid version: ../../x|0.1.0
--version newest|invalid version: newest|0.1.0
--base-url http://example.com|invalid base address: http://example.com|https://
--base-url http://localhost.example.com|invalid base address|https://
--base-url http://127.0.0.1@example.com|invalid base address|https://
--base-url http://127.0.0.1:80@example.com|invalid base address|https://
--base-url ftp://127.0.0.1|invalid base address|https://
--base-url file:///tmp|invalid base address|https://
EOF

begin "the help"
install --help
expect_status 0
for text in --preset --version --install-dir --base-url APIMAN_PRESET headless 0.1.0; do
    expect_output "$text"
done
expect_nothing_installed

begin "a closed standard input"
status=0
isolated "$shell" "$installer" <&- >"$case_dir/stdout" 2>"$case_dir/stderr" || status=$?
expect_installed tui "$version"

if has setsid; then
    begin "no terminal"
    status=0
    isolated "$(command -v setsid)" "$shell" "$installer" --preset headless </dev/null \
        >"$case_dir/stdout" 2>"$case_dir/stderr" || status=$?
    expect_installed headless "$version"
fi

begin "the headless preset, and then the interactive preset"
install --preset headless
expect_installed headless "$version"
if [ -n "${APIMAN_TEST_PACKAGES:-}" ]; then
    isolated "$bin/apiman" --help >"$case_dir/help" 2>&1 || problem "apiman --help fails"
    grep -q 'run' "$case_dir/help" || problem "the help does not show the command run"
    cp "$root/scripts/tests/smoke/server/health.json" "$release/health.json"
    isolated "$bin/apiman" run --var "base_url=$base" "$root/scripts/tests/smoke/collection" \
        >"$case_dir/run" 2>&1 || problem "the collection fails: $(cat "$case_dir/run")"
fi
install
expect_installed tui "$version"

# --- Integrity (US4) -------------------------------------------------------------------------

# Runs one damaged release with an empty directory and with an old program.
damaged() {
    for old in no yes; do
        begin "$1, old program: $old"
        [ "$old" = no ] || old_program
        only_tools
        fake_before tar ": >'$case_dir/extracted'"
        "$2"
        install
        if [ "$old" = yes ]; then expect_old_program; else expect_nothing_installed; fi
        [ ! -e "$case_dir/extracted" ] || problem "the installer started tar"
        expect_failure "$3" "${4:-$3}"
    done
}

change_package() {
    printf 'x' >>"$release/download/v$version/$package"
}
damaged "a changed package" change_package "the checksum of $package is wrong" 'expected: '

change_entry() {
    sed "s/^[0-9a-f]\{8\}/00000000/" "$good/latest/download/SHA256SUMS" >"$release/latest/download/SHA256SUMS"
}
damaged "a different checksum in the manifest" change_entry "the checksum of $package is wrong" 'actual: '

remove_entry() {
    grep -v -- "-tui-$target" "$good/latest/download/SHA256SUMS" >"$release/latest/download/SHA256SUMS"
}
damaged "a manifest without the entry" remove_entry "$package"

remove_manifest() {
    rm "$release/latest/download/SHA256SUMS"
}
damaged "no manifest" remove_manifest 'no release is available'

empty_manifest() {
    : >"$release/latest/download/SHA256SUMS"
}
damaged "an empty manifest" empty_manifest SHA256SUMS malformed

short_sum() {
    sed 's/^.//' "$good/latest/download/SHA256SUMS" >"$release/latest/download/SHA256SUMS"
}
damaged "a manifest with a short checksum" short_sum SHA256SUMS malformed

web_page() {
    {
        cat "$good/latest/download/SHA256SUMS"
        echo '<html>'
    } >"$release/latest/download/SHA256SUMS"
}
damaged "a manifest with one malformed line" web_page SHA256SUMS malformed

twice() {
    cat "$good/latest/download/SHA256SUMS" "$good/latest/download/SHA256SUMS" \
        >"$release/latest/download/SHA256SUMS"
}
damaged "a manifest with a repeated entry" twice SHA256SUMS malformed

cut_manifest() {
    size=$(wc -c <"$good/latest/download/SHA256SUMS")
    head -c $((size - 1)) "$good/latest/download/SHA256SUMS" >"$release/latest/download/SHA256SUMS"
}
damaged "an incomplete manifest" cut_manifest SHA256SUMS malformed

remove_package() {
    rm "$release/download/v$version/$package"
}
damaged "a missing package" remove_package 'cannot download' "$package"

cut_download() {
    base=$url/truncated/case-$number
}
damaged "an incomplete download" cut_download "$package"

begin "a full disk"
old_program
only_tools
# shellcheck disable=SC2016 # The fake program expands the text.
fake cp 'for last in "$@"; do :; done; echo part >"$last"; echo "No space left" >&2; exit 1'
install
expect_status 1
expect_error "cannot write to $bin"
expect_clean
expect_old_program

begin "a wget that does not verify certificates"
only_tools curl
fake wget 'echo "wget: note: TLS certificate validation not implemented" >&2; exit 0'
install
expect_failure 'cannot verify' curl
expect_nothing_installed

begin "an incomplete installer"
size=$(wc -c <"$installer")
# Only the line end is missing in a cut of one byte, so the script is then complete.
cut=2
base=http://127.0.0.1:1
while [ "$cut" -lt "$size" ]; do
    head -c $((size - cut)) "$installer" >"$case_dir/part"
    isolated "$shell" <"$case_dir/part" >"$case_dir/stdout" 2>"$case_dir/stderr" || true
    # A complete script would try to connect.
    if grep -q '^error: ' "$case_dir/stderr" || [ -s "$case_dir/stdout" ]; then
        problem "a cut of $cut bytes starts the installer"
    fi
    if [ "$cut" -lt 200 ]; then cut=$((cut + 1)); else cut=$((cut + size / 50)); fi
done
expect_clean
expect_nothing_installed

signals='HUP 129
TERM 143'
[ -n "${APIMAN_TEST_URL:-}" ] || signals="$signals
INT 130"
while read -r signal code; do
    begin "the signal $signal during a download"
    old_program
    base=$url/slow/case-$number
    # The process number of the installer is in a file, because "$!" is a shell around it.
    # shellcheck disable=SC2016 # The inner shell expands the text.
    record='echo "$$" >"$0"; exec "$@"'
    if [ "$signal" = INT ]; then
        # A shell ignores INT for a program in the background. Python removes that setting.
        isolated /bin/sh -c "$record" "$case_dir/pid" "$(command -v python3)" -c 'import os, signal, sys
signal.signal(signal.SIGINT, signal.SIG_DFL)
os.execvp(sys.argv[1], sys.argv[1:])' "$shell" "$installer" </dev/null \
            >"$case_dir/stdout" 2>"$case_dir/stderr" &
    else
        isolated /bin/sh -c "$record" "$case_dir/pid" "$shell" "$installer" </dev/null \
            >"$case_dir/stdout" 2>"$case_dir/stderr" &
    fi
    running=$!
    tries=0
    while [ -z "$(find "$temp" -name package 2>/dev/null)" ] && [ "$tries" -lt 100 ]; do
        tries=$((tries + 1))
        sleep 0.1
    done
    [ "$tries" -lt 100 ] || problem "the download does not start"
    before=$(date +%s)
    kill "-$signal" "$(cat "$case_dir/pid")"
    status=0
    wait "$running" || status=$?
    expect_status "$code"
    [ $(($(date +%s) - before)) -le 5 ] || problem "the installer waits for the download"
    expect_clean
    expect_old_program
done <<EOF
$signals
EOF

# --- Search path (US5) -----------------------------------------------------------------------

begin "a search path without the directory"
fake sudo ": >'$case_dir/sudo'"
search=$case_dir/tools:$PATH
install
expect_installed tui "$version"
expect_output "The search path does not contain $bin"
expect_output "export PATH='$bin':\"\$PATH\""
[ ! -e "$case_dir/sudo" ] || problem "the installer called sudo"

begin "a search path with the directory"
search=$PATH:$bin/
install
expect_installed tui "$version"
if grep -q 'search path' "$case_dir/stdout"; then problem "the installer shows path instructions"; fi

begin "the fish shell"
settings='SHELL=/usr/bin/fish'
install
settings=''
expect_installed tui "$version"
expect_output "fish_add_path '$bin'"

begin "a different apiman comes first"
fake apiman 'echo other'
search=$case_dir/tools:$bin:$PATH
install
expect_status 0
expect_error "warning: a different apiman comes first in the search path: $case_dir/tools/apiman"
expect_clean

begin "a different apiman comes later"
fake apiman 'echo other'
search=$bin:$case_dir/tools:$PATH
install
expect_installed tui "$version"

# --- Upgrades (US6) --------------------------------------------------------------------------

begin "an upgrade"
old_program
install
expect_installed tui "$version"

begin "an upgrade of a link"
old_program
mv "$bin/apiman" "$home/real"
ln -s "$home/real" "$bin/apiman"
install
expect_installed tui "$version"
[ "$("$home/real")" = 'apiman 0.0.1' ] || problem "the installer changed the file behind the link"

begin "an earlier version after the latest version"
add_version "$release" 0.0.2
install
expect_installed tui "$version"
install --version 0.0.2
expect_installed tui 0.0.2

begin "a test version only after a selection"
add_version "$release" 99.0.0-rc.1
install
expect_installed tui "$version"
install --version v99.0.0-rc.1
expect_installed tui 99.0.0-rc.1

begin "a new program that does not start"
old_program
make_package "$release/download/v$version" "$version" tui "$target" 'echo "missing library" >&2; exit 127'
make_manifest "$release/download/v$version"
set_latest "$release" "$version"
install
expect_failure 'does not start' 'missing library'
expect_old_program

begin "a new program with a wrong version"
old_program
make_package "$release/download/v$version" "$version" tui "$target" 'echo "apiman 5.0.0"'
make_manifest "$release/download/v$version"
set_latest "$release" "$version"
install
expect_failure 'apiman 5.0.0' "$version"
expect_old_program

if [ -n "${APIMAN_TEST_PREVIOUS:-}" ]; then
    begin "an upgrade from the public release"
    candidate=$base
    base=$APIMAN_TEST_PREVIOUS
    install
    expect_status 0
    base=$candidate
    install
    expect_installed tui "$version"
fi

if has xattr; then
    begin "no quarantine mark on macOS"
    install
    expect_installed tui "$version"
    if xattr -p com.apple.quarantine "$bin/apiman" >/dev/null 2>&1; then
        problem "the program has a quarantine mark"
    fi
fi

end_case
echo "$passed passed, $failures failed"
[ "$failures" -eq 0 ]
