#!/usr/bin/env bash
# Ties the full local checks to one commit. `make release-check` and `make release-tag` call it.
#   begin  forget the last result; every file must be committed
#   pass   check version and changelog, then record that all checks passed for this commit
#   tag    create the tag v<version>, only for the commit that passed
# The result stays inside the Git folder, so it is never committed. Nothing is pushed.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
RESULT="$(git rev-parse --git-path release-check)"
BRANCH="${DEFAULT_BRANCH:-main}"

fail() { echo "error: $1" >&2; exit 1; }

require_committed() {
  local changed
  changed="$(git status --porcelain)"
  [[ -z "$changed" ]] || fail "commit or remove these files first:"$'\n'"$changed"
}

begin() {
  rm -f -- "$RESULT"
  require_committed
  echo "running $(git rev-parse HEAD)" > "$RESULT"
}

pass() {
  local commit version
  commit="$(git rev-parse HEAD)"
  [[ -f "$RESULT" && "$(cat "$RESULT")" == "running $commit" ]] ||
    fail "the commit changed during the checks; run make release-check again"
  require_committed
  scripts/release/version.py check
  version="$(scripts/release/version.py)"
  scripts/release/changelog.sh "$version" >/dev/null
  echo "passed $commit" > "$RESULT"
  echo "All release checks passed for $version at $commit. Next: make release-tag"
}

tag() {
  local commit version
  commit="$(git rev-parse HEAD)"
  version="$(scripts/release/version.py)"
  require_committed
  [[ -f "$RESULT" && "$(cat "$RESULT")" == "passed $commit" ]] ||
    fail "make release-check has not passed for this commit ($commit)"
  git merge-base --is-ancestor "$commit" "refs/heads/$BRANCH" ||
    fail "this commit is not on $BRANCH; a release starts only from there"
  # A tag is never moved or used again.
  if git rev-parse --quiet --verify "refs/tags/v$version" >/dev/null; then
    fail "the tag v$version exists already; use the next higher version"
  fi
  git tag --annotate "v$version" --message "Flipper MCP $version" "$commit"
  echo "Created the tag v$version. Push the branch first, then only this tag:"
  echo "  git push origin $BRANCH"
  echo "  git push origin v$version"
}

case "${1:-}" in
  begin | pass | tag) (( $# == 1 )) && "$1" ;;
  *) echo "Usage: $0 begin|pass|tag" >&2; exit 2 ;;
esac
