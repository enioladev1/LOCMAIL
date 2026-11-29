#!/bin/sh
# Exercises install.sh against locally built releases, including the cases that
# must be refused. Nothing is installed outside a new temporary
# directory, no service is registered, and nothing is deleted.
#
# usage: test-installer.sh <directory-with-locmail-and-locmaild>
set -eu

[ "$#" -eq 1 ] || {
    echo "usage: $0 <directory-with-locmail-and-locmaild>" >&2
    exit 2
}
binaries=$(cd "$1" && pwd)
scripts=$(cd "$(dirname "$0")" && pwd)
root=$(mktemp -d "${TMPDIR:-/tmp}/locmail-installer-test.XXXXXX")

case "$(uname -s)-$(uname -m)" in
Darwin-x86_64) target=x86_64-apple-darwin ;;
Darwin-arm64) target=aarch64-apple-darwin ;;
Linux-x86_64) target=x86_64-unknown-linux-gnu ;;
Linux-aarch64) target=aarch64-unknown-linux-gnu ;;
*)
    echo "unsupported test platform" >&2
    exit 2
    ;;
esac
asset="locmail-$target.tar.gz"

write_checksums() {
    # $1: release directory
    (cd "$1" &&
        if command -v sha256sum >/dev/null 2>&1; then
            sha256sum "$asset" >SHA256SUMS
        else
            shasum -a 256 "$asset" >SHA256SUMS
        fi)
}

make_release() {
    # $1: directory name
    sh "$scripts/package-release.sh" "$binaries" "$target" "$root/$1" >/dev/null
    write_checksums "$root/$1"
}

install_from() {
    # $1: release directory; $2: destination name
    env -u LOCMAIL_REPOSITORY -u LOCMAIL_VERSION \
        LOCMAIL_DOWNLOAD_BASE="file://$root/$1" \
        LOCMAIL_INSTALL_DIR="$root/$2" \
        LOCMAIL_KEEP_DOWNLOADS=1 \
        TMPDIR="$root" \
        sh "$installer" --no-service
}

failures=0
expect_refused() {
    # $1: description; $2: destination; $3: expected message; rest: command
    description=$1
    destination=$2
    message=$3
    shift 3
    if output=$("$@" 2>&1); then
        echo "FAIL  $description: the installer accepted it"
        failures=$((failures + 1))
    elif [ -e "$root/$destination/locmail" ]; then
        echo "FAIL  $description: programs were installed anyway"
        failures=$((failures + 1))
    elif ! printf '%s' "$output" | grep -q "$message"; then
        echo "FAIL  $description: unexpected message: $output"
        failures=$((failures + 1))
    else
        echo "ok    $description"
    fi
}

installer="$scripts/install.sh"
make_release good

if install_from good installed >"$root/good.log" 2>&1 &&
    "$root/installed/locmail" --version >/dev/null &&
    [ -x "$root/installed/locmaild" ]; then
    echo "ok    a genuine release installs and runs"
else
    echo "FAIL  a genuine release did not install"
    cat "$root/good.log"
    failures=$((failures + 1))
fi

make_release tampered
printf 'x' >>"$root/tampered/$asset"
expect_refused "a modified archive" a "checksum mismatch" \
    install_from tampered a

make_release unlisted
: >"$root/unlisted/SHA256SUMS"
expect_refused "an archive missing from the checksum list" b "no single entry" \
    install_from unlisted b

expect_refused "a plain HTTP download location" e "insecure connection" \
    env LOCMAIL_DOWNLOAD_BASE="http://localhost/x" LOCMAIL_INSTALL_DIR="$root/e" \
    LOCMAIL_KEEP_DOWNLOADS=1 sh "$installer" --no-service

expect_refused "a hostile version string" f "invalid version" \
    env LOCMAIL_INSTALL_DIR="$root/f" sh "$installer" --version '../../x' --no-service

echo "work directory: $root"
[ "$failures" -eq 0 ] || exit 1
echo "all installer checks passed"
