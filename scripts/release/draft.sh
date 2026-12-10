#!/usr/bin/env bash
# Create (or refresh) the DRAFT GitHub release for TAG from DIST. Never publishes and never
# touches a release that is already published; a maintainer publishes the draft manually.
set -euo pipefail
(( $# == 1 )) || { echo "Usage: $0 DIST_DIR" >&2; exit 2; }
: "${TAG:?}" "${VERSION:?}" "${GITHUB_REPOSITORY:?}" "${SIGNER_IDENTITY:?}"
dist="$(cd -- "$1" && pwd)"
shopt -s nullglob
assets=("$dist"/*)
(( ${#assets[@]} > 0 )) || { echo "No assets in $dist" >&2; exit 1; }
notes="$(mktemp)"
trap 'rm -f -- "$notes"' EXIT
{
  echo "Flipper MCP relay $VERSION. **Draft:** review the assets, then publish manually."
  echo
  echo "- Linux (x86_64, aarch64): static, headless \`flipper-mcp-relay\`."
  echo "- macOS (Apple silicon): the same relay plus a menu-bar tray (\`--tray\`: status, Restart, Quit)."
  echo
  echo "Firmware and the Flipper companion app are not part of this release; see VALIDATION.md for hardware gates."
  echo
  echo "## Verify"
  echo
  echo '```bash'
  echo "sha256sum --check --ignore-missing SHA256SUMS"
  for bundle in "$dist"/*.sigstore.json; do
    file="$(basename "${bundle%.sigstore.json}")"
    echo "cosign verify-blob --bundle $file.sigstore.json \\"
    echo "  --certificate-identity '$SIGNER_IDENTITY' \\"
    echo "  --certificate-oidc-issuer https://token.actions.githubusercontent.com $file"
  done
  for archive in "$dist"/*.zip; do
    [[ -f "$archive.sigstore.json" ]] && continue
    echo "# $(basename "$archive"): Developer ID signed and notarized; after unzipping:"
    echo "codesign --verify --strict --verbose=2 flipper-mcp-relay"
  done
  echo '```'
} > "$notes"
if draft="$(gh release view "$TAG" --repo "$GITHUB_REPOSITORY" --json isDraft --jq .isDraft 2>/dev/null)"; then
  [[ "$draft" == true ]] || { echo "Release $TAG is already published; refusing to modify it." >&2; exit 1; }
  gh release upload "$TAG" --repo "$GITHUB_REPOSITORY" --clobber "${assets[@]}"
  gh release edit "$TAG" --repo "$GITHUB_REPOSITORY" --notes-file "$notes"
else
  gh release create "$TAG" --repo "$GITHUB_REPOSITORY" --draft --verify-tag \
    --title "Flipper MCP $VERSION" --notes-file "$notes" "${assets[@]}"
fi
