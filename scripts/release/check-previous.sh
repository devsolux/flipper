#!/usr/bin/env bash
# Compare the planned signature with the Mac app of the newest published stable release for the same
# architecture. SoluxHub refuses an update that is signed more weakly, so such a release stops here.
set -euo pipefail
(( $# == 2 )) || { echo "Usage: $0 macos-aarch64|macos-x86_64 PLAN" >&2; exit 2; }
target="$1" plan="$2"
: "${GITHUB_REPOSITORY:?}"

rank() {
  case "$1" in
    notarized) echo 3 ;;
    developer-id) echo 2 ;;
    adhoc) echo 1 ;;
    none) echo 0 ;;
    *) echo "Unknown signature: $1" >&2; exit 2 ;;
  esac
}
planned="$(rank "$plan")"

newest="$("$(dirname -- "${BASH_SOURCE[0]}")/newest.sh")"
[[ -n "$newest" ]] || { echo "There is no published release to compare with"; exit 0; }
# No release before 1.0.1 had a Mac app, so there is no older file name to look for.
package="$(gh api "repos/$GITHUB_REPOSITORY/releases/tags/$newest" --jq '.assets[].name' |
  awk -v end="-$target.app.tar.gz" 'substr($0, length($0) - length(end) + 1) == end')"
[[ -n "$package" ]] || { echo "$newest has no Mac app for $target to compare with"; exit 0; }

work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
gh release download "$newest" --repo "$GITHUB_REPOSITORY" --pattern "$package" --dir "$work"
mkdir "$work/app"
tar -xzf "$work/$package" -C "$work/app"
apps=("$work"/app/*.app)
[[ ${#apps[@]} == 1 && -d "${apps[0]}" ]] || { echo "::error::$package does not hold one app" >&2; exit 1; }
app="${apps[0]}"

details="$(codesign --display --verbose=2 "$app" 2>&1)" || details=""
if grep -q '^Authority=Developer ID Application: ' <<<"$details"; then
  before=developer-id
  if xcrun stapler validate "$app" >/dev/null 2>&1; then before=notarized; fi
elif grep -q '^Signature=adhoc$' <<<"$details"; then
  before=adhoc
else
  before=none
fi
if (( planned < $(rank "$before") )); then
  echo "::error::The Mac app of $newest is signed as $before, this release only as $plan. SoluxHub would refuse the update" >&2
  exit 1
fi
echo "Signature of $newest: $before; planned now: $plan"
