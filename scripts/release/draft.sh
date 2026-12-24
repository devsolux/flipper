#!/usr/bin/env bash
# Create (or refresh) the DRAFT GitHub release for TAG from DIST, with notes from notes.sh
# (CHANGELOG.md section, downloads, verification). Every file needs its Sigstore bundle. Never
# publishes and never touches a release that is already published; a maintainer publishes the draft
# manually.
set -euo pipefail
(( $# == 1 )) || { echo "Usage: $0 DIST_DIR" >&2; exit 2; }
: "${TAG:?}" "${VERSION:?}" "${GITHUB_REPOSITORY:?}" "${SIGNER_IDENTITY:?}"
dist="$(cd -- "$1" && pwd)"
shopt -s nullglob
assets=("$dist"/*)
(( ${#assets[@]} > 0 )) || { echo "No assets in $dist" >&2; exit 1; }
for asset in "${assets[@]}"; do
  [[ "$asset" == *.sigstore.json || -s "$asset.sigstore.json" ]] ||
    { echo "$(basename -- "$asset") has no Sigstore bundle" >&2; exit 1; }
done
[[ -s "$dist/SHA256SUMS" ]] || { echo "No SHA256SUMS in $dist" >&2; exit 1; }
notes="$(mktemp)"
trap 'rm -f -- "$notes"' EXIT
"$(dirname -- "${BASH_SOURCE[0]}")/notes.sh" "$dist" > "$notes"
if draft="$(gh release view "$TAG" --repo "$GITHUB_REPOSITORY" --json isDraft --jq .isDraft 2>/dev/null)"; then
  [[ "$draft" == true ]] || { echo "Release $TAG is already published; refusing to modify it." >&2; exit 1; }
  gh release upload "$TAG" --repo "$GITHUB_REPOSITORY" --clobber "${assets[@]}"
  gh release edit "$TAG" --repo "$GITHUB_REPOSITORY" --notes-file "$notes"
else
  gh release create "$TAG" --repo "$GITHUB_REPOSITORY" --draft --verify-tag \
    --title "Flipper MCP $VERSION" --notes-file "$notes" "${assets[@]}"
fi
