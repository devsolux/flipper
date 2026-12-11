#!/usr/bin/env bash
# Print the release notes (Markdown) for TAG/VERSION from the assets in DIST and the VERSION
# section of CHANGELOG.md. A missing changelog section fails the release: notes are never empty.
# Used by draft.sh; run it locally to preview or to refresh a release's notes.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
(( $# == 1 )) || { echo "Usage: TAG=v1.2.3 VERSION=1.2.3 GITHUB_REPOSITORY=owner/repo SIGNER_IDENTITY=... $0 DIST_DIR" >&2; exit 2; }
: "${TAG:?}" "${VERSION:?}" "${GITHUB_REPOSITORY:?}" "${SIGNER_IDENTITY:?}"
dist="$(cd -- "$1" && pwd)"
repo_url="https://github.com/$GITHUB_REPOSITORY"
shopt -s nullglob
archives=("$dist"/*.tar.gz "$dist"/*.zip)
(( ${#archives[@]} > 0 )) || { echo "No release archives in $dist" >&2; exit 1; }

# The "## VERSION" section up to the next "## " heading, without surrounding blank lines.
changes="$(awk -v version="$VERSION" '
  /^## / { if (found) exit; found = ($0 == "## " version || index($0, "## " version " ") == 1); next }
  found { lines[++n] = $0 }
  END {
    first = 1; while (first <= n && lines[first] ~ /^[[:space:]]*$/) first++
    last = n; while (last >= first && lines[last] ~ /^[[:space:]]*$/) last--
    for (i = first; i <= last; i++) print lines[i]
  }
' "$ROOT/CHANGELOG.md")"
[[ -n "$changes" ]] || { echo "CHANGELOG.md has no '## $VERSION' section" >&2; exit 1; }

# Markdown code spans for a list of names, comma-separated (\x60 is a backtick).
codes() {
  local item sep=""
  for item in "$@"; do printf '%s\x60%s\x60' "$sep" "$item"; sep=", "; done
}

platform() {
  case "$1" in
    *-x86_64-unknown-linux-musl.tar.gz) echo "Linux x86_64 | static, headless server" ;;
    *-aarch64-unknown-linux-musl.tar.gz) echo "Linux arm64 | static, headless server" ;;
    *-aarch64-apple-darwin.zip) echo "macOS Apple silicon | relay plus menu-bar tray (\`--tray\`)" ;;
    *) echo "${1#flipper-mcp-relay-"$VERSION"-} | " ;;
  esac
}

echo "Flipper MCP $VERSION: the authenticated single-device relay for remote MCP clients, with an optional desktop tray (status, Restart, Quit)."
echo
echo "> [!NOTE]"
echo "> These archives contain the **relay** only. Build the ESP32-S2 firmware and the Flipper companion app from this tag's source; see [VALIDATION.md]($repo_url/blob/$TAG/VALIDATION.md) for the hardware gates that are still open."
echo
echo "## Downloads"
echo
echo "| Archive | Platform | Contents |"
echo "|---|---|---|"
for archive in "${archives[@]}"; do
  name="$(basename "$archive")"
  echo "| [\`$name\`]($repo_url/releases/download/$TAG/$name) | $(platform "$name") |"
done
echo
echo "## Changes"
echo
printf '%s\n' "$changes"
echo
echo "**Full changelog:** [CHANGELOG.md]($repo_url/blob/main/CHANGELOG.md)"
echo
echo "## Verify"
echo
echo "Check the signed checksum list, then the archives against it:"
echo
echo '```bash'
echo "cosign verify-blob --bundle SHA256SUMS.sigstore.json \\"
echo "  --certificate-identity '$SIGNER_IDENTITY' \\"
echo "  --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS"
echo "sha256sum --check --ignore-missing SHA256SUMS"
echo '```'
echo
cosigned=() notarized=()
for archive in "${archives[@]}"; do
  if [[ -f "$archive.sigstore.json" ]]; then
    cosigned+=("$(basename "$archive")")
  else
    notarized+=("$(basename "$archive")")
  fi
done
if (( ${#cosigned[@]} > 0 )); then
  echo "To verify an archive on its own, run the same \`cosign verify-blob\` command with its \`<archive>.sigstore.json\` bundle. Archives with a bundle: $(codes "${cosigned[@]}")."
fi
if (( ${#notarized[@]} > 0 )); then
  echo
  echo "Apple Developer ID signed and notarized (check with \`codesign --verify --strict --verbose=2 flipper-mcp-relay\` after unzipping): $(codes "${notarized[@]}")."
fi
