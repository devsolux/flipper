#!/usr/bin/env bash
# Write SHA256SUMS for every archive in DIST, then sign with cosign (Sigstore keyless) every
# archive that has no platform signature, plus SHA256SUMS itself. An archive marked
# <archive>.apple-notarized was Developer ID signed and notarized; the marker is consumed here.
# SIGN_ATTEMPTS and SIGN_BACKOFF_SECONDS tune the retry below (defaults 4 and 15).
set -euo pipefail
attempts="${SIGN_ATTEMPTS:-4}" backoff="${SIGN_BACKOFF_SECONDS:-15}"
[[ "$attempts" =~ ^[1-9][0-9]?$ && "$backoff" =~ ^[0-9]{1,3}$ ]] || {
  echo "SIGN_ATTEMPTS must be 1-99 and SIGN_BACKOFF_SECONDS 0-999" >&2; exit 2;
}

# The public Sigstore services (Fulcio, Rekor) sometimes answer 5xx, and cosign gives up after
# two quick attempts. Keyless signing is safe to repeat: a retry only adds another
# transparency-log entry, and the bundle is written only on success. Back off linearly.
sign_blob() {
  local file="$1" attempt
  for (( attempt = 1; attempt <= attempts; attempt++ )); do
    rm -f -- "$file.sigstore.json"
    if cosign sign-blob --yes --bundle "$file.sigstore.json" "$file"; then
      return 0
    fi
    if (( attempt < attempts )); then
      echo "::warning::cosign could not sign $file (attempt $attempt of $attempts); retrying in $(( attempt * backoff ))s" >&2
      sleep $(( attempt * backoff ))
    fi
  done
  echo "cosign could not sign $file after $attempts attempts" >&2
  return 1
}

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
    sign_blob "$archive"
  fi
done
sign_blob SHA256SUMS
