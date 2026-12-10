#!/usr/bin/env bash
# Apple Developer ID signing and notarization for the macOS relay.
#   mode              prints "apple" when every APPLE_* variable is set, "none" when all are
#                     empty (cosign fallback); fails on a partial set so a missing secret never
#                     silently downgrades signing. Reports variable NAMES only, never values.
#   sign BINARY       hardened-runtime codesign (identifier com.devsolux.flipper) from a
#                     throwaway keychain
#   notarize ARCHIVE  notarytool submit --wait with an App Store Connect API key
set -euo pipefail
IDENTIFIER="com.devsolux.flipper"
REQUIRED=(APPLE_CERTIFICATE_P12_BASE64 APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY
  APPLE_API_KEY_ID APPLE_API_ISSUER_ID APPLE_API_KEY_P8_BASE64)
WORK="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/flipper-mcp-apple.XXXXXX")"
KEYCHAIN="$WORK/signing.keychain-db"
cleanup() {
  if [[ -f "$KEYCHAIN" ]]; then security delete-keychain "$KEYCHAIN" 2>/dev/null || true; fi
  rm -rf -- "$WORK"
}
trap cleanup EXIT

usage() { echo "Usage: $0 mode | sign BINARY | notarize ARCHIVE" >&2; exit 2; }

mode() {
  local name missing=()
  for name in "${REQUIRED[@]}"; do [[ -n "${!name:-}" ]] || missing+=("$name"); done
  if (( ${#missing[@]} == 0 )); then
    echo apple
  elif (( ${#missing[@]} == ${#REQUIRED[@]} )); then
    echo none
  else
    echo "Apple signing is partially configured; missing: ${missing[*]}" >&2
    return 1
  fi
}

sign() {
  local password
  password="$(openssl rand -hex 24)"
  printf '%s' "$APPLE_CERTIFICATE_P12_BASE64" | base64 --decode > "$WORK/cert.p12"
  security create-keychain -p "$password" "$KEYCHAIN"
  security set-keychain-settings -lut 3600 "$KEYCHAIN"
  security unlock-keychain -p "$password" "$KEYCHAIN"
  security import "$WORK/cert.p12" -k "$KEYCHAIN" -P "$APPLE_CERTIFICATE_PASSWORD" \
    -T /usr/bin/codesign >/dev/null
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$KEYCHAIN" >/dev/null
  codesign --force --options runtime --timestamp --keychain "$KEYCHAIN" \
    --identifier "$IDENTIFIER" --sign "$APPLE_SIGNING_IDENTITY" "$1"
  codesign --verify --strict --verbose=2 "$1"
}

notarize() {
  local result status id
  printf '%s' "$APPLE_API_KEY_P8_BASE64" | base64 --decode > "$WORK/notary.p8"
  result="$(xcrun notarytool submit "$1" --key "$WORK/notary.p8" --key-id "$APPLE_API_KEY_ID" \
    --issuer "$APPLE_API_ISSUER_ID" --wait --output-format json)"
  status="$(jq -r '.status' <<<"$result")"
  id="$(jq -r '.id' <<<"$result")"
  if [[ "$status" != Accepted ]]; then
    echo "Notarization $id finished with status: $status" >&2
    xcrun notarytool log "$id" --key "$WORK/notary.p8" --key-id "$APPLE_API_KEY_ID" \
      --issuer "$APPLE_API_ISSUER_ID" >&2 || true
    return 1
  fi
  echo "Notarization $id accepted"
}

case "${1:-}" in
  mode)
    (( $# == 1 )) || usage
    mode
    ;;
  sign | notarize)
    (( $# == 2 )) || usage
    current="$(mode)"
    [[ "$current" == apple ]] || { echo "Apple signing is not configured (mode: $current)" >&2; exit 1; }
    "$1" "$2"
    ;;
  *) usage ;;
esac
