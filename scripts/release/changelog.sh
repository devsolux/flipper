#!/usr/bin/env bash
# Print the section "## [VERSION] - YYYY-MM-DD" of CHANGELOG.md, up to the next "## " heading and
# without surrounding blank lines. The date may be missing. A missing or empty section is an error.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 1 )) || { echo "Usage: $0 VERSION" >&2; exit 2; }
changes="$(awk -v version="$1" '
  /^## / { if (found) exit; found = (index($0, "## [" version "]") == 1); next }
  found { lines[++n] = $0 }
  END {
    first = 1; while (first <= n && lines[first] ~ /^[[:space:]]*$/) first++
    last = n; while (last >= first && lines[last] ~ /^[[:space:]]*$/) last--
    for (i = first; i <= last; i++) print lines[i]
  }
' "$ROOT/CHANGELOG.md")"
[[ -n "$changes" ]] || { echo "CHANGELOG.md has no '## [$1]' section" >&2; exit 1; }
printf '%s\n' "$changes"
