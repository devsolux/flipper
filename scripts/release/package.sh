#!/usr/bin/env bash
# Package a finished program and print the archive path. The relay binary goes with LICENSE and
# README.md into a .tar.gz for Linux or a .zip for macOS (notarytool accepts zip). The signed Mac app
# alone goes into the .app.tar.gz that SoluxHub installs.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 4 )) || { echo "Usage: $0 BINARY|APP TARGET_TRIPLE VERSION OUT_DIR" >&2; exit 2; }
program="$1" target="$2" version="$3"
mkdir -p "$4"
out="$(cd -- "$4" && pwd)"
if [[ "$program" == *.app ]]; then
  [[ "$target" == aarch64-apple-darwin ]] || { echo "Unsupported app target: $target" >&2; exit 2; }
  archive="$out/Flipper-MCP-$version-macos-arm64.app.tar.gz"
  # Without COPYFILE_DISABLE, macOS adds hidden ._ files that break the app's signature.
  COPYFILE_DISABLE=1 tar -czf "$archive" -C "$(dirname -- "$program")" "$(basename -- "$program")"
  printf '%s\n' "$archive"
  exit
fi
name="flipper-mcp-relay-$version-$target"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/$name"
cp "$program" "$ROOT/LICENSE" "$ROOT/README.md" "$work/$name/"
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
