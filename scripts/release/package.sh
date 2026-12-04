#!/usr/bin/env bash
# Package the relay binary with LICENSE and README.md: .tar.gz for Linux, .zip for macOS
# (notarytool accepts zip). Prints the archive path.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 4 )) || { echo "Usage: $0 BINARY TARGET_TRIPLE VERSION OUT_DIR" >&2; exit 2; }
binary="$1" target="$2" version="$3"
mkdir -p "$4"
out="$(cd -- "$4" && pwd)"
name="flipper-mcp-relay-$version-$target"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/$name"
cp "$binary" "$ROOT/LICENSE" "$ROOT/README.md" "$work/$name/"
case "$target" in
  *-apple-darwin)
    archive="$out/$name.zip"
    ditto -c -k --norsrc --noextattr --noacl --keepParent "$work/$name" "$archive"
    ;;
  *-linux-*)
    archive="$out/$name.tar.gz"
    epoch="${SOURCE_DATE_EPOCH:-$(git -C "$ROOT" log -1 --format=%ct)}"
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" -C "$work" -cf - "$name" |
      gzip -n -9 > "$archive"
    ;;
  *) echo "Unsupported target: $target" >&2; exit 2 ;;
esac
printf '%s\n' "$archive"
