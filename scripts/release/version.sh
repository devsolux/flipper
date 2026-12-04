#!/usr/bin/env bash
# Print the workspace version. On tag builds (REF_TYPE=tag) the tag must be exactly v<version>.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
version="$(python3 -c 'import sys, tomllib
with open(sys.argv[1], "rb") as manifest:
    print(tomllib.load(manifest)["workspace"]["package"]["version"])' "$ROOT/Cargo.toml")"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Unexpected workspace version: $version" >&2; exit 1; }
if [[ "${REF_TYPE:-}" == tag && "${REF_NAME:-}" != "v$version" ]]; then
  echo "Tag ${REF_NAME:-} does not match workspace version v$version" >&2
  exit 1
fi
printf '%s\n' "$version"
