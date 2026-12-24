#!/usr/bin/env bash
# Signs the Mac programs: the plain relay binary and "Flipper MCP.app", whose only program is the
# relay. choose-signing.sh decides which of these commands a release uses.
#   adhoc PROGRAM...       sign without a name; nothing here needs a secret
#   sign PROGRAM...        Developer ID, hardened runtime and timestamp, from a throwaway keychain
#                          (APPLE_CERTIFICATE, APPLE_CERTIFICATE_PASSWORD)
#   notarize ARCHIVE APP   have Apple check the packed binary and the app, then staple the app's
#                          ticket (APPLE_ID, APPLE_PASSWORD, APPLE_TEAM_ID)
# A problem with a credential stops the run. It never falls back to a weaker signature.
set -euo pipefail
IDENTIFIER="com.devsolux.flipper"
TEAM="BJN7MCFNM8"
WORK="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/flipper-mcp-apple.XXXXXX")"
KEYCHAIN="$WORK/signing.keychain-db"
cleanup() {
  # Also takes the keychain out of the search list again.
  if [[ -f "$KEYCHAIN" ]]; then security delete-keychain "$KEYCHAIN" 2>/dev/null || true; fi
  rm -rf -- "$WORK"
}
trap cleanup EXIT

usage() { echo "Usage: $0 adhoc PROGRAM... | sign PROGRAM... | notarize ARCHIVE APP" >&2; exit 2; }

fail() { echo "::error::$1" >&2; exit 1; }

adhoc() {
  local program
  for program in "$@"; do
    codesign --force --identifier "$IDENTIFIER" --sign - "$program"
    codesign --verify --deep --strict --verbose=2 "$program"
  done
}

# Sets `identity` to the fingerprint of the one Developer ID in the certificate. Not called in a
# command substitution, where bash would ignore a failed command.
import_certificate() {
  local password line searched=()
  password="$(openssl rand -hex 24)"
  printf '%s' "$APPLE_CERTIFICATE" | base64 --decode > "$WORK/cert.p12"
  security create-keychain -p "$password" "$KEYCHAIN"
  security set-keychain-settings -lut 3600 "$KEYCHAIN"
  security unlock-keychain -p "$password" "$KEYCHAIN"
  security import "$WORK/cert.p12" -k "$KEYCHAIN" -f pkcs12 -P "$APPLE_CERTIFICATE_PASSWORD" \
    -T /usr/bin/codesign >/dev/null
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$KEYCHAIN" >/dev/null
  # codesign looks for Apple's intermediate certificates only in the search list.
  while IFS= read -r line; do
    line="${line#*\"}"
    searched+=("${line%\"*}")
  done < <(security list-keychains -d user)
  security list-keychains -d user -s "$KEYCHAIN" ${searched[@]+"${searched[@]}"}
  identity="$(security find-identity -v -p codesigning "$KEYCHAIN" |
    awk '/"Developer ID Application: / { print $2 }')"
  [[ "$identity" =~ ^[0-9A-F]{40}$ ]] ||
    fail "APPLE_CERTIFICATE must hold exactly one valid Developer ID Application certificate with its key"
}

sign() {
  local identity program team
  : "${APPLE_CERTIFICATE:?}" "${APPLE_CERTIFICATE_PASSWORD:?}"
  import_certificate
  for program in "$@"; do
    codesign --force --options runtime --timestamp --keychain "$KEYCHAIN" \
      --identifier "$IDENTIFIER" --sign "$identity" "$program"
    codesign --verify --deep --strict --verbose=2 "$program"
    team="$(codesign --display --verbose=2 "$program" 2>&1 | sed -n 's/^TeamIdentifier=//p')"
    [[ "$team" == "$TEAM" ]] || fail "$program is signed by team ${team:-unknown}, expected $TEAM"
  done
}

submit() {
  local result status id
  result="$(xcrun notarytool submit "$1" "${login[@]}" --wait --output-format json)" || true
  status="$(jq -r '.status // empty' <<<"$result")"
  id="$(jq -r '.id // empty' <<<"$result")"
  if [[ "$status" != Accepted ]]; then
    [[ -z "$id" ]] || xcrun notarytool log "$id" "${login[@]}" >&2 || true
    fail "Apple did not notarize $(basename -- "$1"): ${status:-no answer}"
  fi
  echo "$(basename -- "$1"): notarization $id accepted"
}

notarize() {
  local archive="$1" app="$2" login
  : "${APPLE_ID:?}" "${APPLE_PASSWORD:?}" "${APPLE_TEAM_ID:?}"
  login=(--apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID")
  submit "$archive"
  ditto -c -k --keepParent "$app" "$WORK/app.zip"
  submit "$WORK/app.zip"
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
  spctl --assess --type execute --verbose=2 "$app"
}

command="${1:-}"
case "$command" in
  adhoc | sign) (( $# >= 2 )) || usage ;;
  notarize) (( $# == 3 )) || usage ;;
  *) usage ;;
esac
shift
"$command" "$@"
