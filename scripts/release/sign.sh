#!/usr/bin/env bash
# Write SHA256SUMS for every archive in DIST, then sign with cosign (Sigstore keyless) every
# archive that has no platform signature, plus SHA256SUMS itself. An archive marked
# <archive>.apple-notarized was Developer ID signed and notarized; the marker is consumed here.
set -euo pipefail
(( $# == 1 )) || { echo "Usage: $0 DIST_DIR" >&2; exit 2; }
cd -- "$1"
shopt -s nullglob
archives=(*.tar.gz *.zip)
(( ${#archives[@]} > 0 )) || { echo "No release archives in $1" >&2; exit 1; }
if command -v sha256sum >/dev/null; then
  sha256sum -- "${archives[@]}" > SHA256SUMS
else
  shasum -a 256 -- "${archives[@]}" > SHA256SUMS
fi
for archive in "${archives[@]}"; do
  if [[ -f "$archive.apple-notarized" ]]; then
    rm -- "$archive.apple-notarized"
    echo "$archive: Apple Developer ID signed and notarized"
  else
    cosign sign-blob --yes --bundle "$archive.sigstore.json" "$archive"
  fi
done
cosign sign-blob --yes --bundle SHA256SUMS.sigstore.json SHA256SUMS
