#!/bin/sh
# Installs apiman on Linux and macOS.
#
#   curl -fsSL https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.sh | sh
#
# "sh -s -- --help" shows the options. The script has only functions before its last line, so
# an incomplete download does nothing.

RELEASES='https://github.com/jefersonmombach/tui-apiman/releases'
SOURCE_BUILD='https://github.com/jefersonmombach/tui-apiman#build-from-source'

say() {
    printf '%s\n' "$1"
}

warn() {
    printf 'warning: %s\n' "$1" >&2
}

fail() {
    printf 'error: %s\n' "$1" >&2
    exit 1
}

usage() {
    # shellcheck disable=SC2016 # The text shows the name of the variable.
    say 'Installs apiman on Linux and macOS.

Usage: install.sh [options]

Options:
  --preset <tui|headless>   The preset to install. Default: tui
  --version <version>       The version to install, for example 0.1.0. Default: latest
  --install-dir <path>      The install directory. Default: $HOME/.local/bin
  --base-url <url>          The address of the releases, for a mirror or a test
  --help                    Show this text

These environment settings give the same choices. An option has priority:
  APIMAN_PRESET, APIMAN_VERSION, APIMAN_INSTALL_DIR, APIMAN_BASE_URL'
}

cleanup() {
    trap '' HUP INT TERM
    if [ -n "$child" ]; then
        kill "$child" 2>/dev/null || true
        wait "$child" 2>/dev/null || true
    fi
    [ -z "$staged" ] || rm -f "$staged"
    [ -z "$work" ] || rm -rf "$work"
}

# --- Options ---------------------------------------------------------------------------------

is_version() {
    case $1 in
    '' | *[!0-9A-Za-z.-]*) return 1 ;;
    *-) return 1 ;;
    esac
    case ${1%%-*} in
    *[!0-9.]* | .* | *. | *..* | *.*.*.*) return 1 ;;
    *.*.*) return 0 ;;
    *) return 1 ;;
    esac
}

# Permits https, and http only for this computer.
is_base_url() {
    case $1 in
    *[[:space:][:cntrl:]]*) return 1 ;;
    https://[!/]*) return 0 ;;
    http://*) ;;
    *) return 1 ;;
    esac
    host=${1#http://}
    host=${host%%/*}
    case $host in
    127.0.0.1 | localhost | '[::1]') return 0 ;;
    127.0.0.1:* | localhost:* | '[::1]:'*) ;;
    *) return 1 ;;
    esac
    case ${host##*:} in
    '' | *[!0-9]*) return 1 ;;
    *) return 0 ;;
    esac
}

read_options() {
    preset=${APIMAN_PRESET:-tui}
    version=${APIMAN_VERSION:-latest}
    install_dir=${APIMAN_INSTALL_DIR:-}
    base_url=${APIMAN_BASE_URL:-$RELEASES}

    while [ $# -gt 0 ]; do
        case $1 in
        --help | -h)
            usage
            exit 0
            ;;
        --*=*)
            name=${1%%=*}
            value=${1#*=}
            shift
            ;;
        --preset | --version | --install-dir | --base-url)
            [ $# -ge 2 ] || fail "the option $1 needs a value; --help shows an example"
            name=$1
            value=$2
            shift 2
            ;;
        *) fail "unknown option: $1; --help shows the options" ;;
        esac
        case $name in
        --preset | --version | --install-dir | --base-url)
            [ -n "$value" ] || fail "the option $name needs a value; --help shows an example"
            ;;
        *) fail "unknown option: $name; --help shows the options" ;;
        esac
        case $name in
        --preset) preset=$value ;;
        --version) version=$value ;;
        --install-dir) install_dir=$value ;;
        --base-url) base_url=$value ;;
        esac
    done

    case $preset in
    tui | headless) ;;
    *) fail "unknown preset: $preset; the valid values are tui and headless" ;;
    esac

    if [ "$version" != latest ]; then
        is_version "${version#v}" ||
            fail "invalid version: $version; use latest or a version such as 0.1.0"
        version=${version#v}
    fi

    is_base_url "$base_url" ||
        fail "invalid base address: $base_url; use an address such as $RELEASES"
    base_url=${base_url%/}

    if [ -z "$install_dir" ]; then
        [ -n "${HOME:-}" ] || fail 'HOME has no value; select a directory with --install-dir'
        install_dir=$HOME/.local/bin
    fi
    # The shell does not expand the tilde in --install-dir=~/bin.
    # shellcheck disable=SC2088 # The pattern looks for the character itself.
    case $install_dir in
    '~/'*) install_dir=${HOME:-}/${install_dir#??} ;;
    esac
    case $install_dir in
    /*) ;;
    *) install_dir=$PWD/$install_dir ;;
    esac
    while :; do
        case $install_dir in
        ?*/) install_dir=${install_dir%/} ;;
        *) break ;;
        esac
    done
}

# --- Platform and tools ----------------------------------------------------------------------

has() {
    command -v "$1" >/dev/null 2>&1
}

fail_platform() {
    fail "no package is published yet for this platform: $target
You can build apiman from the source: $SOURCE_BUILD"
}

detect_platform() {
    has uname || fail 'a necessary tool is missing: uname'
    system=$(uname -s) || fail 'uname cannot show the operating system'
    processor=$(uname -m) || fail 'uname cannot show the processor'

    case $processor in
    x86_64 | amd64) processor=x86_64 ;;
    aarch64 | arm64) processor=aarch64 ;;
    esac

    case $system in
    Linux) target=$processor-unknown-linux-musl ;;
    Darwin)
        # Rosetta shows an x86_64 processor on an ARM64 computer.
        if [ "$processor" = x86_64 ] &&
            [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then
            processor=aarch64
        fi
        target=$processor-apple-darwin
        ;;
    MINGW* | MSYS* | CYGWIN*)
        fail "this script is for Linux and macOS. Run this command in PowerShell:
  irm $RELEASES/latest/download/install.ps1 | iex"
        ;;
    *)
        target=$processor-$system
        fail_platform
        ;;
    esac
}

find_tools() {
    missing=''
    for tool in mktemp tar gzip chmod cp mv mkdir rm; do
        has "$tool" || missing="$missing $tool"
    done
    if has curl; then
        downloader=curl
    elif has wget; then
        downloader=wget
    else
        missing="$missing curl (or wget)"
    fi
    if has sha256sum; then
        hasher=sha256sum
    elif has shasum; then
        hasher=shasum
    else
        missing="$missing sha256sum (or shasum)"
    fi
    [ -z "$missing" ] || fail "necessary tools are missing:$missing"
}

# --- Downloads -------------------------------------------------------------------------------

# Waits for the program in the background. A signal then stops the installer immediately.
await() {
    child=$!
    code=0
    wait "$child" || code=$?
    child=''
}

# Downloads the address $1 to the file $2. The result is in $download: ok, missing, or failed.
download() {
    download=failed
    case $downloader in
    curl)
        protocol='=https'
        case $1 in http://*) protocol='=http' ;; esac
        curl -fsSL --globoff --proto "$protocol" --proto-redir '=https' --tlsv1.2 \
            --connect-timeout 30 --retry 3 -o "$2" -w '%{http_code}' "$1" \
            >"$work/status" 2>"$work/messages" &
        await
        status=''
        read -r status <"$work/status" || true
        if [ "$code" -eq 0 ]; then
            download=ok
        elif [ "$status" = 404 ]; then
            download=missing
        fi
        ;;
    wget)
        wget -q -O "$2" "$1" >/dev/null 2>"$work/messages" &
        await
        # GNU wget returns 8 for an error of the server. BusyBox prints the status.
        [ "$code" -ne 0 ] || download=ok
        [ "$code" -ne 8 ] || download=missing
        ;;
    esac

    details=''
    while IFS= read -r line || [ -n "$line" ]; do
        case $line in
        *'certificate validation not implemented'*)
            fail 'this wget cannot verify the identity of the server; install curl and try again'
            ;;
        *' 404 '*) [ "$download" = ok ] || download=missing ;;
        esac
        details="$details
$line"
    done <"$work/messages"
}

# Finds the package in the manifest, and sets $package, $expected, and $version.
read_manifest() {
    names=' '
    found_version=''
    while IFS= read -r line; do
        sum=${line%%  *}
        name=${line#*  }
        case $sum in *[!0-9a-f]*) fail_manifest ;; esac
        case $name in '' | *[!0-9A-Za-z._-]*) fail_manifest ;; esac
        if [ "${#sum}" -ne 64 ] || [ "$line" != "$sum  $name" ]; then
            fail_manifest
        fi
        case $names in *" $name "*) fail_manifest ;; esac
        names="$names$name "

        # An entry of the other preset shows that the platform has packages.
        for candidate in tui headless; do
            case $name in
            apiman-*-"$candidate-$target.tar.gz")
                entry=${name#apiman-}
                entry=${entry%-"$candidate-$target.tar.gz"}
                is_version "$entry" || fail_manifest
                [ -z "$found_version" ] || [ "$found_version" = "$entry" ] || fail_manifest
                found_version=$entry
                [ "$candidate" != "$preset" ] || expected=$sum
                ;;
            esac
        done
    done <"$work/SHA256SUMS"
    # Text after the last line end, or no line at all.
    if [ -n "$line" ] || [ "$names" = ' ' ]; then
        fail_manifest
    fi

    [ -n "$found_version" ] || fail_platform
    [ "$version" != latest ] || version=$found_version
    package=apiman-$version-$preset-$target.tar.gz
    if [ -z "$expected" ] || [ "$version" != "$found_version" ]; then
        fail "SHA256SUMS has no entry for the package $package"
    fi
}

fail_manifest() {
    fail 'the checksum file SHA256SUMS is malformed; the installer changed nothing'
}

get_package() {
    if [ "$version" = latest ]; then
        address=$base_url/latest/download/SHA256SUMS
    else
        address=$base_url/download/v$version/SHA256SUMS
    fi
    download "$address" "$work/SHA256SUMS"
    case $download in
    ok) ;;
    missing)
        [ "$version" != latest ] || fail "no release is available at $base_url"
        fail "the version $version does not exist; use latest or a version such as 0.1.0"
        ;;
    *) fail "cannot download $address$details" ;;
    esac
    read_manifest

    say "Downloading $package"
    address=$base_url/download/v$version/$package
    download "$address" "$work/package"
    [ "$download" = ok ] || fail "cannot download $address$details"

    case $hasher in
    sha256sum) actual=$(sha256sum <"$work/package") ;;
    shasum) actual=$(shasum -a 256 <"$work/package") ;;
    esac || fail "cannot calculate the checksum of $package"
    actual=${actual%% *}
    if [ "$actual" != "$expected" ]; then
        fail "the checksum of $package is wrong; the installer changed nothing
  expected: $expected
  actual:   $actual"
    fi
    say 'The checksum is correct'
}

# --- Installation ----------------------------------------------------------------------------

fail_write() {
    fail "cannot write to $install_dir; select a different directory with --install-dir"
}

install_program() {
    program=$install_dir/apiman
    mkdir "$work/content"
    tar -xzf "$work/package" -C "$work/content" apiman </dev/null ||
        fail "cannot extract $package"
    [ -f "$work/content/apiman" ] || fail "$package does not contain apiman"

    mkdir -p "$install_dir" 2>/dev/null || fail_write
    [ ! -d "$program" ] || fail "$program is a directory"
    staged=$(mktemp "$install_dir/.apiman-install.XXXXXX" 2>/dev/null) || fail_write
    cp "$work/content/apiman" "$staged" || fail_write
    chmod 0755 "$staged" || fail_write

    output=$("$staged" --version </dev/null 2>&1) ||
        fail "the new program does not start; the installer did not replace $program
$output"
    [ "$output" = "apiman $version" ] ||
        fail "the new program shows a wrong version: $output; the expected version is $version"

    mv -f "$staged" "$program" || fail_write
    staged=''
    say "Installed apiman $version ($preset): $program"
}

# --- Search path -----------------------------------------------------------------------------

# Puts $1 between single quotes for a shell.
quote() {
    rest=$1
    quoted=''
    while :; do
        case $rest in
        *\'*)
            quoted="$quoted${rest%%\'*}'\\''"
            rest=${rest#*\'}
            ;;
        *) break ;;
        esac
    done
    quoted="'$quoted$rest'"
}

# Prints the directory $1 without symbolic links.
real_directory() {
    (CDPATH='' cd -P "$1" 2>/dev/null && pwd -P)
}

examine_path() {
    installed=$(real_directory "$install_dir") || installed=$install_dir
    present=no
    first=''
    set -f
    IFS=:
    for directory in ${PATH:-}; do
        [ -n "$directory" ] || directory=.
        if [ "$(real_directory "$directory" || true)" = "$installed" ]; then
            present=yes
            break
        fi
        if [ -z "$first" ] && [ -f "$directory/apiman" ] && [ -x "$directory/apiman" ]; then
            first=$directory/apiman
        fi
    done
    unset IFS
    set +f

    if [ -n "$first" ]; then
        warn "a different apiman comes first in the search path: $first"
    fi
    if [ "$present" = yes ]; then
        say 'Run apiman --help to start'
        return
    fi
    quote "$install_dir"
    say "The search path does not contain $install_dir. For this terminal, run:"
    case ${SHELL:-} in
    */fish)
        say "  set -gx PATH $quoted \$PATH"
        say 'For all new terminals, run:'
        say "  fish_add_path $quoted"
        ;;
    *)
        say "  export PATH=$quoted:\"\$PATH\""
        say 'For all new terminals, add the same line to the start file of your shell, for example ~/.profile'
        ;;
    esac
}

main() {
    set -eu
    LC_ALL=C
    export LC_ALL
    # Other users get no write permission for new files and directories.
    umask go-w

    child=''
    staged=''
    work=''
    expected=''
    read_options "$@"
    detect_platform
    find_tools

    trap cleanup EXIT
    trap 'exit 129' HUP
    trap 'exit 130' INT
    trap 'exit 143' TERM
    work=$(mktemp -d "${TMPDIR:-/tmp}/apiman-install.XXXXXX") ||
        fail 'cannot create a temporary directory'

    get_package
    install_program
    examine_path
}

{ main "$@"; }
