#!/usr/bin/env bash
# Report which pinned GitHub Actions, and tools pinned in a workflow's `env:`, have a newer stable
# release. An outdated version is only reported; a version that cannot be looked up is an error.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
command -v gh >/dev/null || { echo "error: gh is required for $0" >&2; exit 1; }

report() {
  local name="$1" used="$2" latest
  latest="$(gh api "repos/$name/releases/latest" --jq .tag_name)"
  if [[ "${used#v}" == "${latest#v}" ]]; then
    echo "$name $used: current"
  else
    echo "$name $used: OUTDATED, the latest release is $latest"
  fi
}

shopt -s nullglob
workflows=(.github/workflows/*.yml .github/workflows/*.yaml)
(( ${#workflows[@]} > 0 )) || { echo "No workflows"; exit 0; }
# "uses: owner/repo/path@<commit> # v1.2.3" becomes "owner/repo v1.2.3".
pinned="$(sed -nE 's|^.*uses: *([^/ ]+/[^/@ ]+)[^@]*@[0-9a-f]{40} # (v[0-9.]+).*$|\1 \2|p' "${workflows[@]}" | sort -u)"
while read -r name used; do
  report "$name" "$used"
done <<<"$pinned"
report sigstore/cosign "$(sed -nE 's/^ *COSIGN_RELEASE: "(.*)"$/\1/p' "${workflows[@]}")"
report rust-lang/rust "$(sed -nE 's/^ *RUST_TOOLCHAIN: "(.*)"$/\1/p' "${workflows[@]}")"
