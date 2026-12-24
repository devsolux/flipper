#!/usr/bin/env bash
# Check the finished files of one target: the right files, and for each package, unpacked again, its
# content, architecture, version and signature. PLAN is the answer of choose-signing.sh: a file that
# is signed in another way than planned is an error. Every program is started once.
set -euo pipefail
SCRIPTS="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
(( $# == 4 )) || { echo "Usage: $0 TARGET VERSION PLAN DIST_DIR" >&2; exit 2; }
target="$1" version="$2" plan="$3" dist="$4"
APP="Flipper MCP.app"
IDENTIFIER="com.devsolux.flipper"
TEAM="BJN7MCFNM8"
work="$(mktemp -d)"
mounted=no
finish() {
  if [[ "$mounted" == yes ]]; then hdiutil detach -quiet -force "$work/image"; fi
  rm -rf -- "$work"
}
trap finish EXIT

fail() { echo "::error::$1" >&2; exit 1; }

same() { [[ "$2" == "$3" ]] || fail "$1 is ${2:-missing}, expected $3"; }

# start PROGRAM: the program reports its version on its own architecture.
start() {
  local cpu
  cpu="$(uname -m)"
  if [[ "${cpu/arm64/aarch64}" != "${target#*-}" ]]; then
    [[ -z "${GITHUB_ACTIONS:-}" ]] || fail "$target must be started on its own architecture, not on $cpu"
    echo "NOT STARTED: a $target program does not run on this $cpu machine"
    return
  fi
  same "The version of $(basename -- "$1")" "$("$1" --version)" "flipper-mcp-relay $version"
}

# signature FILE: the file is signed as planned.
signature() {
  local name details flags
  name="$(basename -- "$1")"
  codesign --verify --deep --strict "$1" || fail "The signature of $name is not valid"
  details="$(codesign --display --verbose=4 "$1" 2>&1)"
  flags="$(sed -nE 's/^CodeDirectory .*flags=[^(]*\(([^)]*)\).*$/\1/p' <<<"$details")"
  same "The identifier of $name" "$(sed -n 's/^Identifier=//p' <<<"$details")" "$IDENTIFIER"
  if [[ "$plan" == adhoc ]]; then
    grep -q '^Signature=adhoc$' <<<"$details" || fail "$name is not signed without a name as planned"
    [[ "$flags" != *runtime* ]] || fail "$name has the hardened runtime without a Developer ID"
    return
  fi
  grep -q '^Authority=Developer ID Application: ' <<<"$details" || fail "$name has no Developer ID signature"
  same "The team of $name" "$(sed -n 's/^TeamIdentifier=//p' <<<"$details")" "$TEAM"
  grep -q '^Timestamp=' <<<"$details" || fail "The signature of $name has no timestamp"
  [[ "$name" == *.dmg || "$flags" == *runtime* ]] || fail "$name does not have the hardened runtime"
}

check_linux() {
  local name="flipper-mcp-relay-$version-$target"
  tar -xzf "$dist/$name.tar.gz" -C "$work"
  [[ -s "$work/$name/LICENSE" && -s "$work/$name/README.md" ]] || fail "$name lacks LICENSE or README.md"
  start "$work/$name/flipper-mcp-relay"
}

check_macos() {
  local archive="$dist/Flipper-MCP-$version-$target.app.tar.gz" image="$dist/Flipper-MCP-$version-$target.dmg"
  local name="flipper-mcp-relay-$version-$target" app="$work/app/$APP" info program minimum cpu="${target#macos-}"
  python3 "$SCRIPTS/check_app.py" "$archive" "$APP"
  mkdir "$work/app" "$work/image"
  tar -xzf "$archive" -C "$work/app"
  info="$app/Contents/Info.plist"
  same "The bundle ID" "$(plutil -extract CFBundleIdentifier raw "$info")" "$IDENTIFIER"
  same "The app's version" "$(plutil -extract CFBundleShortVersionString raw "$info")" "$version"
  same "LSUIElement" "$(plutil -extract LSUIElement raw "$info")" true
  minimum="$(plutil -extract LSMinimumSystemVersion raw "$info")"
  same "The higher of the app's minimum macOS version and 14.4" \
    "$(printf '%s\n' "$minimum" 14.4 | sort -V | tail -n 1)" 14.4
  signature "$app"

  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/image" "$image"
  mounted=yes
  diff -r "$app" "$work/image/$APP" || fail "The disk image holds another app than the archive"
  hdiutil detach -quiet "$work/image"
  mounted=no

  ditto -x -k "$dist/$name.zip" "$work"
  [[ -s "$work/$name/LICENSE" && -s "$work/$name/README.md" ]] || fail "$name lacks LICENSE or README.md"

  # The app holds one program and nothing else that could need its own signature.
  same "The list of programs in the app" \
    "$(find "$app" -type f -exec file {} + | sed -n 's|^.*/Contents/\(.*\): *Mach-O.*$|\1|p')" MacOS/flipper-mcp-relay
  for program in "$app/Contents/MacOS/flipper-mcp-relay" "$work/$name/flipper-mcp-relay"; do
    same "The architecture of $program" "$(lipo -archs "$program")" "${cpu/aarch64/arm64}"
    start "$program"
  done

  signature "$image"
  signature "$work/$name/flipper-mcp-relay"
  if [[ "$plan" == notarized ]]; then
    xcrun stapler validate "$app"
    xcrun stapler validate "$image"
    spctl --assess --type execute --verbose=2 "$app"
    spctl --assess --type open --context context:primary-signature --verbose=2 "$image"
    # A plain program holds no ticket; this asks Apple for it.
    codesign --verify --strict --check-notarization -R=notarized "$work/$name/flipper-mcp-relay"
  fi
}

python3 "$SCRIPTS/check_files.py" "$dist" "$version" --target "$target"
case "$target" in
  linux-*) check_linux ;;
  macos-*) check_macos ;;
esac
echo "The files for $target passed"
