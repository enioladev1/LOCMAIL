#!/bin/sh
# LOC MAIL installer for macOS and Linux.
#
# Downloads a release, checks the archive against its checksum, installs `locmail`
# into your home directory and runs it as a per-user background service. It never
# asks for administrator rights.
#
# Options:
#   --version <tag>   install a specific release instead of the latest
#   --no-service      install the programs only
#   --help
#
# Environment:
#   LOCMAIL_INSTALL_DIR      where to put the programs  (default: ~/.local/bin)
#   LOCMAIL_DOWNLOAD_BASE    https:// or file:// directory holding the assets
#   LOCMAIL_REPOSITORY       GitHub "owner/name" to download from, for forks
#   LOCMAIL_KEEP_DOWNLOADS   set to 1 to keep the temporary download directory

set -eu

DEFAULT_REPOSITORY="enioladev1/LOCMAIL"

work=""

say() { printf '%s\n' "$*"; }
die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}
need() { command -v "$1" >/dev/null 2>&1 || die "'$1' is required but was not found"; }

cleanup() {
    if [ "${LOCMAIL_KEEP_DOWNLOADS:-0}" = "1" ]; then
        [ -z "$work" ] || say "Downloads kept in $work"
    elif [ -n "$work" ] && [ -d "$work" ]; then
        rm -rf -- "$work"
    fi
}

detect_target() {
    os=$(uname -s)
    arch=$(uname -m)
    case "$arch" in
    x86_64 | amd64) arch="x86_64" ;;
    arm64 | aarch64) arch="aarch64" ;;
    *) die "unsupported processor architecture: $arch" ;;
    esac
    case "$os" in
    Darwin)
        # A shell running under Rosetta reports x86_64 on Apple silicon.
        if [ "$arch" = "x86_64" ] &&
            [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = "1" ]; then
            arch="aarch64"
        fi
        say "$arch-apple-darwin"
        ;;
    Linux)
        if ldd --version 2>&1 | grep -qi musl; then
            die "musl-based systems are not supported yet; build from source instead"
        fi
        say "$arch-unknown-linux-gnu"
        ;;
    MINGW* | MSYS* | CYGWIN*) die "on Windows, use install.ps1 in PowerShell instead" ;;
    *) die "unsupported operating system: $os" ;;
    esac
}

fetch() {
    # $1: file name; $2: destination
    curl --proto "$protocol" --tlsv1.2 --fail --silent --show-error --location \
        --retry 3 --output "$2" "$base/$1" || die "could not download $base/$1"
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        die "'sha256sum' or 'shasum' is required"
    fi
}

verify_checksum() {
    expected=$(awk -v name="$asset" '$2 == name || $2 == "*" name { print $1 }' "$work/SHA256SUMS")
    [ "${#expected}" -eq 64 ] || die "the checksum list has no single entry for $asset"
    actual=$(sha256_of "$work/$asset")
    [ "$actual" = "$expected" ] || die "checksum mismatch for $asset; nothing was installed"
}

extract() {
    # Refuse archives containing anything unexpected, including paths.
    listing=$(tar -tzf "$work/$asset") || die "cannot read $asset"
    for entry in $listing; do
        case "$entry" in
        locmail | locmaild | LICENSE-MIT | LICENSE-APACHE | README.md) ;;
        *) die "unexpected file in the archive: $entry" ;;
        esac
    done
    mkdir "$work/contents"
    tar -xzf "$work/$asset" -C "$work/contents"
    for program in locmail locmaild; do
        if [ ! -f "$work/contents/$program" ] || [ -L "$work/contents/$program" ]; then
            die "the archive does not contain the program '$program'"
        fi
    done
}

install_programs() {
    mkdir -p "$install_dir"
    # Stop a running engine before replacing it, so the new one is started.
    if [ "$with_service" = "1" ] && [ -x "$install_dir/locmail" ]; then
        "$install_dir/locmail" stop >/dev/null 2>&1 || true
    fi
    for program in locmail locmaild; do
        # Copy beside the destination, then rename: the swap is atomic.
        cp "$work/contents/$program" "$install_dir/.$program.new"
        chmod 755 "$install_dir/.$program.new"
        mv -f "$install_dir/.$program.new" "$install_dir/$program"
    done
}

usage() {
    say "usage: install.sh [--version <tag>] [--no-service]"
}

main() {
    version="${LOCMAIL_VERSION:-latest}"
    with_service=1
    while [ "$#" -gt 0 ]; do
        case "$1" in
        --version)
            [ "$#" -ge 2 ] || die "--version needs a value"
            version="$2"
            shift
            ;;
        --no-service) with_service=0 ;;
        --help | -h)
            usage
            return 0
            ;;
        *) die "unknown option: $1" ;;
        esac
        shift
    done
    case "$version" in
    *[!A-Za-z0-9._-]*) die "invalid version: $version" ;;
    esac

    need uname
    need curl
    need tar
    need awk

    if [ -n "${LOCMAIL_DOWNLOAD_BASE:-}" ]; then
        base="${LOCMAIL_DOWNLOAD_BASE%/}"
    else
        repository="${LOCMAIL_REPOSITORY:-$DEFAULT_REPOSITORY}"
        if [ "$version" = "latest" ]; then
            base="https://github.com/$repository/releases/latest/download"
        else
            base="https://github.com/$repository/releases/download/$version"
        fi
    fi
    case "$base" in
    https://*) protocol="=https" ;;
    file://*) protocol="=file" ;;
    *) die "refusing to download over an insecure connection: $base" ;;
    esac

    target=$(detect_target)
    asset="locmail-$target.tar.gz"
    install_dir="${LOCMAIL_INSTALL_DIR:-${HOME:?HOME is not set}/.local/bin}"

    work=$(mktemp -d "${TMPDIR:-/tmp}/locmail-install.XXXXXX") || die "cannot create a temporary directory"
    trap cleanup EXIT
    trap 'exit 130' INT TERM

    say "Downloading LOC MAIL ($version) for $target"
    fetch SHA256SUMS "$work/SHA256SUMS"
    fetch "$asset" "$work/$asset"
    verify_checksum
    say "Checksum verified"
    extract
    install_programs
    say "Installed locmail and locmaild in $install_dir"

    if [ "$with_service" = "1" ]; then
        if "$install_dir/locmail" service install; then
            say ""
            say "Dashboard: http://localhost:8025"
            say "Open it:   $install_dir/locmail open"
        else
            say ""
            say "The background service could not be set up. You can still run the engine with:"
            say "  $install_dir/locmail serve"
        fi
    else
        say "Start the engine with: $install_dir/locmail serve"
    fi

    case ":$PATH:" in
    *":$install_dir:"*) ;;
    *) say "Add $install_dir to your PATH to run 'locmail' from anywhere." ;;
    esac
}

# Nothing runs until the whole script has been received.
main "$@"
