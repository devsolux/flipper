#!/usr/bin/env bash
# Print the "## VERSION" section of CHANGELOG.md, up to the next "## " heading and without
# surrounding blank lines. A missing or empty section is an error.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 1 )) || { echo "Usage: $0 VERSION" >&2; exit 2; }
changes="$(awk -v version="$1" '
  /^## / { if (found) exit; found = ($0 == "## " version || index($0, "## " version " ") == 1); next }
  found { lines[++n] = $0 }
  END {
    first = 1; while (first <= n && lines[first] ~ /^[[:space:]]*$/) first++
    last = n; while (last >= first && lines[last] ~ /^[[:space:]]*$/) last--
    for (i = first; i <= last; i++) print lines[i]
  }
' "$ROOT/CHANGELOG.md")"
[[ -n "$changes" ]] || { echo "CHANGELOG.md has no '## $1' section" >&2; exit 1; }
printf '%s\n' "$changes"
