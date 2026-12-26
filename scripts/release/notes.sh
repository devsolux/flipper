#!/usr/bin/env bash
# Print the release notes (Markdown) for VERSION: downloads, the VERSION section of CHANGELOG.md, how
# to install and update, how each platform is signed and how to check a file. MACOS_SIGNING is the
# answer of choose-signing.sh. Run it locally to preview the notes.
set -euo pipefail
SCRIPTS="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
(( $# == 0 )) || { echo "Usage: VERSION=1.2.3 GITHUB_REPOSITORY=owner/repo MACOS_SIGNING=notarized|developer-id|adhoc $0" >&2; exit 2; }
: "${VERSION:?}" "${GITHUB_REPOSITORY:?}" "${MACOS_SIGNING:?}"
repo_url="https://github.com/$GITHUB_REPOSITORY"
tag="v$VERSION"
changes="$("$SCRIPTS/changelog.sh" "$VERSION")"

case "$MACOS_SIGNING" in
  notarized) macos="signed with the DevSolux Developer ID and notarized by Apple" ;;
  developer-id) macos="signed with the DevSolux Developer ID, but not notarized by Apple" ;;
  adhoc) macos="signed without a name, because this release has no Apple certificate" ;;
  *) echo "Unknown MACOS_SIGNING: $MACOS_SIGNING" >&2; exit 2 ;;
esac

row() { echo "| [\`$1\`]($repo_url/releases/download/$tag/$1) | $2 |"; }

cat <<NOTES
Flipper MCP $VERSION: the authenticated single-device relay for remote MCP clients, as a Mac app for the menu bar and as a command line program.

> [!NOTE]
> These files contain the **relay** only. Build the ESP32-S2 firmware and the Flipper companion app from this tag's source; see [VALIDATION.md]($repo_url/blob/$tag/VALIDATION.md) for the hardware gates that are still open.

## Downloads

| File | For |
|---|---|
$(row "Flipper-MCP-$VERSION-macos-aarch64.dmg" "Mac app, Apple silicon")
$(row "Flipper-MCP-$VERSION-macos-x86_64.dmg" "Mac app, Intel")
$(row "flipper-mcp-relay-$VERSION-macos-aarch64.zip" "Command line program with the tray, Mac with Apple silicon")
$(row "flipper-mcp-relay-$VERSION-macos-x86_64.zip" "Command line program with the tray, Mac with Intel")
$(row "flipper-mcp-relay-$VERSION-linux-x86_64.tar.gz" "Command line program, Linux x86_64, static, without a tray")
$(row "flipper-mcp-relay-$VERSION-linux-aarch64.tar.gz" "Command line program, Linux arm64, static, without a tray")

The two \`.app.tar.gz\` files are for SoluxHub.

## Changes

$changes

**Full changelog:** [CHANGELOG.md]($repo_url/blob/$tag/CHANGELOG.md)

## Install and update

- **Mac app:** download the disk image for your Mac and drag the app into **Applications**. For an update, choose **Quit** in its menu first, then replace the app. The settings stay. SoluxHub, once you have it, installs and updates the app for you; the app itself never looks for a new version.
- **Command line program, on macOS and Linux:** download the archive and unpack it. For an update, replace the program.
NOTES

if [[ "$MACOS_SIGNING" != notarized ]]; then
  cat <<'NOTES'

## First start of a downloaded Mac program

Apple has not notarized this release, so macOS blocks a copy downloaded with a browser. SoluxHub is not affected.

1. Check the file as described below.
2. Open the app once and close the warning.
3. Open **System Settings > Privacy & Security**, choose **Open Anyway** next to the app's name and confirm.

For the command line program, run `xattr -d com.apple.quarantine flipper-mcp-relay` in its folder instead.
NOTES
fi

cat <<NOTES

## Signatures

- **macOS:** the programs and disk images are $macos.
- **Linux:** the archives have a Sigstore signature.
- **Every file** has a Sigstore signature in \`<file>.sigstore.json\`. It proves that this repository's release workflow made the file for this tag.

Check a file with [cosign](https://docs.sigstore.dev/cosign/system_config/installation/). For example, for \`SHA256SUMS\`:

\`\`\`bash
cosign verify-blob --bundle SHA256SUMS.sigstore.json \\
  --certificate-identity '$repo_url/.github/workflows/release.yml@refs/tags/$tag' \\
  --certificate-oidc-issuer https://token.actions.githubusercontent.com SHA256SUMS
\`\`\`

Then compare the downloads with that list: \`sha256sum --check --ignore-missing SHA256SUMS\`. Or run the first command with a download and its own \`.sigstore.json\` file.
NOTES
