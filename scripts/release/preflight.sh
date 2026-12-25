#!/usr/bin/env bash
# Stop a bad release before anything is built, and print the version. Only a pushed tag is a
# release. A manual run is a dry run, even when it selects a tag: there only a file with a wrong
# version stops it, and every other problem is a notice.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
: "${GITHUB_EVENT_NAME:?}" "${GITHUB_REF_TYPE:?}" "${GITHUB_REF_NAME:?}" "${GITHUB_SHA:?}"
: "${GITHUB_REPOSITORY:?}" "${DEFAULT_BRANCH:?}"
cd "$ROOT"

release=no
if [[ "$GITHUB_EVENT_NAME" == push ]]; then
  [[ "$GITHUB_REF_TYPE" == tag ]] || { echo "::error::Only a tag starts a release" >&2; exit 1; }
  release=yes
fi
stopped=no
problem() {
  if [[ "$release" == yes ]]; then
    echo "::error::$1" >&2
    stopped=yes
  else
    echo "::notice::Dry run: $1" >&2
  fi
}

scripts/release/version.py check >&2 || { echo "::error::The files do not agree on the version" >&2; exit 1; }
version="$(scripts/release/version.py)"

number='(0|[1-9][0-9]*)'
if [[ ! "$GITHUB_REF_NAME" =~ ^v$number\.$number\.$number$ ]]; then
  problem "$GITHUB_REF_NAME is not a tag of the form v1.2.3"
elif [[ "$GITHUB_REF_NAME" != "v$version" ]]; then
  problem "The tag $GITHUB_REF_NAME does not match version $version"
fi
git merge-base --is-ancestor "$GITHUB_SHA" "refs/remotes/origin/$DEFAULT_BRANCH" ||
  problem "The commit is not on $DEFAULT_BRANCH"
scripts/release/changelog.sh "$version" >/dev/null || problem "CHANGELOG.md has no section for $version"
if newest="$(scripts/release/newest.sh)"; then
  # The higher of the two sorts last; the same version is not higher.
  if [[ -n "$newest" ]] &&
    [[ "$newest" == "v$version" || "$(printf '%s\n' "$newest" "v$version" | sort -V | tail -n 1)" == "$newest" ]]; then
    problem "Version $version is not higher than the published $newest"
  fi
else
  problem "GitHub did not list the published releases"
fi

[[ "$stopped" == no ]] || exit 1
printf '%s\n' "$version"
