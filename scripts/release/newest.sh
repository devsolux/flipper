#!/usr/bin/env bash
# Print the tag of the highest published stable release of GITHUB_REPOSITORY, or nothing when there
# is none. Drafts, prereleases and tags other than vMAJOR.MINOR.PATCH do not count.
set -euo pipefail
: "${GITHUB_REPOSITORY:?}"
gh api --paginate "repos/$GITHUB_REPOSITORY/releases?per_page=100" \
  --jq '.[] | select((.draft or .prerelease) | not) | .tag_name' |
  sed -nE '/^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/p' | sort -V | tail -n 1
