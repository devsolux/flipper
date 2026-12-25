#!/usr/bin/env bash
# Assemble the menu bar app "Flipper MCP.app" in OUT_DIR from a relay built with the `tray` feature:
# the program, Info.plist, the app icon and LICENSE. Replaces an earlier copy in OUT_DIR. The app
# is unsigned until apple.sh signs it. Prints its path.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 3 )) || { echo "Usage: $0 BINARY VERSION OUT_DIR" >&2; exit 2; }
binary="$1" version="$2"
mkdir -p "$3"
app="$(cd -- "$3" && pwd)/Flipper MCP.app"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT

# The oldest macOS the program was built for, so the app never promises more.
minimum="$(vtool -show-build "$binary" | awk '$1 == "minos" { found = $2 } END { print found }')"
[[ "$minimum" =~ ^[0-9]+(\.[0-9]+)+$ ]] || { echo "No minimum macOS version in $binary" >&2; exit 1; }

rm -rf -- "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$binary" "$app/Contents/MacOS/flipper-mcp-relay"
install -m 644 "$ROOT/LICENSE" "$app/Contents/Resources/LICENSE"
sed -e "s/@VERSION@/$version/" -e "s/@MINIMUM_SYSTEM@/$minimum/" \
  "$ROOT/scripts/release/Info.plist.in" > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"

# From one 1024-pixel image in the shape of Apple's icon grid. macOS makes the sizes below 64 pixels
# itself: it puts a gray frame around smaller images whose shape differs by a pixel.
iconset="$work/AppIcon.iconset"
mkdir "$iconset"
for image in 64:32x32@2x 128:128x128 256:128x128@2x 256:256x256 512:256x256@2x 512:512x512 \
  1024:512x512@2x; do
  pixels="${image%%:*}"
  sips -z "$pixels" "$pixels" "$ROOT/assets/app-icon.png" --out "$iconset/icon_${image#*:}.png" >/dev/null
done
iconutil --convert icns --output "$app/Contents/Resources/AppIcon.icns" "$iconset"
printf '%s\n' "$app"
