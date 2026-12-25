#!/usr/bin/env bash
# Sign the Mac programs and pack them. choose-signing.sh decides the PLAN:
#   adhoc         signed without a name; needs no secret
#   developer-id  Developer ID, hardened runtime and timestamp
#                 (APPLE_CERTIFICATE, APPLE_CERTIFICATE_PASSWORD)
#   notarized     the same, checked by Apple and with its ticket, with either APPLE_ID,
#                 APPLE_PASSWORD and APPLE_TEAM_ID or APPLE_API_KEY, APPLE_API_ISSUER and
#                 APPLE_API_PRIVATE_KEY
# The order is: sign the app, notarize it, staple its ticket, check it. Both packages are then made
# from this same finished app, and the disk image is signed, notarized and stapled as well. The
# command line program goes into its .zip, which cannot hold a ticket; Apple still knows it.
# A problem with a credential stops the run. It never falls back to a weaker signature.
#   apple.sh release PLAN APP PROGRAM TARGET VERSION OUT_DIR
#   apple.sh cleanup     delete the keychain and key files, also after an interrupted run
set -euo pipefail
SCRIPTS="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
IDENTIFIER="com.devsolux.flipper"
TEAM="BJN7MCFNM8"
WORK="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/flipper-mcp-apple"
KEYCHAIN="$WORK/signing.keychain-db"

fail() { echo "::error::$1" >&2; exit 1; }

cleanup() {
  # Also takes the keychain out of the search list again.
  if [[ -f "$KEYCHAIN" ]]; then security delete-keychain "$KEYCHAIN" || true; fi
  rm -rf -- "$WORK"
}

# One argument for `security -i`, which reads commands from standard input. Passwords given this
# way do not appear in the list of processes.
quoted() {
  local value="${1//\\/\\\\}"
  printf '"%s"' "${value//\"/\\\"}"
}

# Sets `identity` to the fingerprint of the one Developer ID in the certificate. Not called in a
# command substitution, where bash would ignore a failed command.
import_certificate() {
  local password line searched=()
  password="$(openssl rand -hex 24)"
  printf '%s' "$APPLE_CERTIFICATE" | base64 --decode > "$WORK/cert.p12" ||
    fail "APPLE_CERTIFICATE is not base64"
  security -i <<<"create-keychain -p $password $(quoted "$KEYCHAIN")"
  security set-keychain-settings -lut 7200 "$KEYCHAIN"
  security -i <<<"unlock-keychain -p $password $(quoted "$KEYCHAIN")"
  security -i >/dev/null <<<"import $(quoted "$WORK/cert.p12") -k $(quoted "$KEYCHAIN") -f pkcs12 -P $(quoted "$APPLE_CERTIFICATE_PASSWORD") -T /usr/bin/codesign" ||
    fail "APPLE_CERTIFICATE cannot be opened with APPLE_CERTIFICATE_PASSWORD"
  security -i >/dev/null <<<"set-key-partition-list -S apple-tool:,apple: -s -k $password $(quoted "$KEYCHAIN")"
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

# sign FILE [OPTION...]: sign with the plan's identity and check the result.
sign() {
  local file="$1" team
  shift
  if [[ "$plan" == adhoc ]]; then
    codesign --force --identifier "$IDENTIFIER" --sign - "$file"
  else
    codesign --force --timestamp --keychain "$KEYCHAIN" --identifier "$IDENTIFIER" \
      --sign "$identity" "$@" "$file"
    team="$(codesign --display --verbose=2 "$file" 2>&1 | sed -n 's/^TeamIdentifier=//p')"
    [[ "$team" == "$TEAM" ]] || fail "$(basename -- "$file") is signed by team ${team:-unknown}, expected $TEAM"
  fi
  codesign --verify --strict --verbose=2 "$file"
}

# Runs notarytool with the credentials that are set. It reads the password from standard input when
# there is no terminal, as in a workflow.
notary() {
  if [[ -n "${APPLE_ID:-}" ]]; then
    xcrun notarytool "$@" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" <<<"$APPLE_PASSWORD"
  else
    xcrun notarytool "$@" --key "$WORK/key.p8" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER"
  fi
}

notarize() {
  local result status id
  # Three files at most 20 minutes each stay below the job's 90 minutes.
  result="$(notary submit "$1" --wait --timeout 20m --output-format json)" || true
  status="$(jq -r '.status // empty' <<<"$result" 2>/dev/null)" || status=""
  id="$(jq -r '.id // empty' <<<"$result" 2>/dev/null)" || id=""
  if [[ "$status" != Accepted ]]; then
    if [[ -n "$id" ]]; then notary log "$id" >&2 || true; fi
    fail "Apple did not notarize $(basename -- "$1"): ${status:-no answer}"
  fi
  echo "$(basename -- "$1"): notarization $id accepted"
}

staple() {
  xcrun stapler staple "$1"
  xcrun stapler validate "$1"
}

release() {
  local plan="$1" app="$2" program="$3" target="$4" version="$5" out="$6" identity=- cli image
  cleanup
  mkdir -m 700 "$WORK"
  trap cleanup EXIT
  case "$plan" in
    adhoc) ;;
    developer-id | notarized)
      : "${APPLE_CERTIFICATE:?}" "${APPLE_CERTIFICATE_PASSWORD:?}"
      if [[ "$plan" == notarized && -n "${APPLE_ID:-}" ]]; then
        : "${APPLE_PASSWORD:?}" "${APPLE_TEAM_ID:?}"
      elif [[ "$plan" == notarized ]]; then
        : "${APPLE_API_KEY:?}" "${APPLE_API_ISSUER:?}" "${APPLE_API_PRIVATE_KEY:?}"
        (umask 077; printf '%s\n' "$APPLE_API_PRIVATE_KEY" > "$WORK/key.p8")
      fi
      import_certificate
      ;;
    *) echo "Unknown plan: $plan" >&2; exit 2 ;;
  esac

  # The app holds one program, which is signed together with it.
  sign "$program" --options runtime
  sign "$app" --options runtime
  if [[ "$plan" == notarized ]]; then
    ditto -c -k --keepParent "$app" "$WORK/app.zip"
    notarize "$WORK/app.zip"
    staple "$app"
  fi
  codesign --verify --deep --strict --verbose=2 "$app"

  "$SCRIPTS/package.sh" app "$app" "$target" "$version" "$out"
  image="$("$SCRIPTS/package.sh" dmg "$app" "$target" "$version" "$out")"
  cli="$("$SCRIPTS/package.sh" cli "$program" "$target" "$version" "$out")"
  sign "$image"
  if [[ "$plan" == notarized ]]; then
    notarize "$image"
    staple "$image"
    notarize "$cli"
  fi
}

case "${1:-}:$#" in
  release:7) shift; release "$@" ;;
  cleanup:1) cleanup ;;
  *) echo "Usage: $0 release PLAN APP PROGRAM TARGET VERSION OUT_DIR | cleanup" >&2; exit 2 ;;
esac
