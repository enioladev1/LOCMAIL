#!/bin/sh
# Packs the engine programs for one target into a release archive.
#
# usage: package-release.sh <directory-with-binaries> <target-triple> <output-directory>
set -eu

[ "$#" -eq 3 ] || {
    echo "usage: $0 <directory-with-binaries> <target-triple> <output-directory>" >&2
    exit 2
}
binaries=$(cd "$1" && pwd)
target=$2
mkdir -p "$3"
output=$(cd "$3" && pwd)
repository=$(cd "$(dirname "$0")/.." && pwd)

case "$target" in
*windows*)
    archive="$output/locmail-$target.zip"
    (cd "$binaries" && 7z a -tzip "$archive" locmail.exe locmaild.exe >/dev/null)
    (cd "$repository" && 7z a -tzip "$archive" LICENSE-MIT LICENSE-APACHE README.md >/dev/null)
    ;;
*)
    archive="$output/locmail-$target.tar.gz"
    tar -czf "$archive" \
        -C "$binaries" locmail locmaild \
        -C "$repository" LICENSE-MIT LICENSE-APACHE README.md
    ;;
esac
echo "$archive"
