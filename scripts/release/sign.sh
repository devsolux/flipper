#!/usr/bin/env bash
# Write SHA256SUMS for every file in DIST, then sign each of them and SHA256SUMS with cosign
# (Sigstore keyless) and verify the new bundle against this workflow run. This happens in every
# run: Apple's signature on a Mac program does not replace it, because SoluxHub asks for the bundle.
# SIGN_ATTEMPTS and SIGN_BACKOFF_SECONDS tune the retry below (defaults 4 and 15).
set -euo pipefail
: "${GITHUB_SERVER_URL:?}" "${GITHUB_WORKFLOW_REF:?}"
identity="$GITHUB_SERVER_URL/$GITHUB_WORKFLOW_REF"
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
    if cosign sign-blob --yes --bundle "$file.sigstore.json" "$file" &&
      cosign verify-blob --bundle "$file.sigstore.json" --certificate-identity "$identity" \
        --certificate-oidc-issuer https://token.actions.githubusercontent.com "$file"; then
      return 0
    fi
    if (( attempt < attempts )); then
      echo "::warning::cosign could not sign $file (attempt $attempt of $attempts); retrying in $(( attempt * backoff ))s" >&2
      sleep $(( attempt * backoff ))
    fi
  done
  rm -f -- "$file.sigstore.json"
  echo "cosign could not sign $file after $attempts attempts" >&2
  return 1
}

(( $# == 1 )) || { echo "Usage: $0 DIST_DIR" >&2; exit 2; }
cd -- "$1"
shopt -s nullglob
rm -f -- SHA256SUMS ./*.sigstore.json
files=(*)
(( ${#files[@]} > 0 )) || { echo "No release files in $1" >&2; exit 1; }
if command -v sha256sum >/dev/null; then
  sums="$(sha256sum -- "${files[@]}")"
else
  sums="$(shasum -a 256 -- "${files[@]}")"
fi
printf '%s\n' "$sums" > SHA256SUMS
for file in "${files[@]}" SHA256SUMS; do
  sign_blob "$file"
done
