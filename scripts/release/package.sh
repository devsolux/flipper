#!/usr/bin/env bash
# Pack one finished program for a release and print the path of the package.
#   app  the Mac app alone in the .app.tar.gz that SoluxHub installs
#   dmg  the Mac app in a disk image for a download by hand
#   cli  the command line program with LICENSE and README.md: .tar.gz for Linux, .zip for macOS
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 5 )) || { echo "Usage: $0 app|dmg|cli PROGRAM TARGET VERSION OUT_DIR" >&2; exit 2; }
kind="$1" program="$2" target="$3" version="$4"
mkdir -p "$5"
out="$(cd -- "$5" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
name="flipper-mcp-relay-$version-$target"

case "$kind:$target" in
  app:macos-*)
    package="$out/Flipper-MCP-$version-$target.app.tar.gz"
    # Without COPYFILE_DISABLE, macOS adds hidden ._ files that break the app's signature.
    COPYFILE_DISABLE=1 tar -czf "$package" -C "$(dirname -- "$program")" "$(basename -- "$program")"
    ;;
  dmg:macos-*)
    package="$out/Flipper-MCP-$version-$target.dmg"
    mkdir "$work/image"
    ditto "$program" "$work/image/$(basename -- "$program")"
    ln -s /Applications "$work/image/Applications"
    # hdiutil sometimes finds the new volume busy; trying again helps.
    for attempt in 1 2 3; do
      if hdiutil create -quiet -ov -volname "Flipper MCP" -fs HFS+ -format UDZO \
        -srcfolder "$work/image" "$package"; then
        break
      fi
      (( attempt < 3 )) || { echo "hdiutil could not create $package" >&2; exit 1; }
      sleep 5
    done
    ;;
  cli:macos-* | cli:linux-*)
    mkdir "$work/$name"
    install -m 755 "$program" "$work/$name/flipper-mcp-relay"
    install -m 644 "$ROOT/LICENSE" "$ROOT/README.md" "$work/$name/"
    if [[ "$target" == macos-* ]]; then
      package="$out/$name.zip"
      ditto -c -k --norsrc --noextattr --noacl --keepParent "$work/$name" "$package"
    else
      package="$out/$name.tar.gz"
      epoch="${SOURCE_DATE_EPOCH:-$(git -C "$ROOT" log -1 --format=%ct)}"
      tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" -C "$work" -cf - "$name" |
        gzip -n -9 > "$package"
    fi
    ;;
  *) echo "Cannot pack $kind for $target" >&2; exit 2 ;;
esac
printf '%s\n' "$package"
