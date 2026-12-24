#!/usr/bin/env bash
# Decide once how each platform is signed and write the plan into the job summary. This step learns
# only whether a secret is set ("true" or "false"), never its value.
#   macos=notarized     Developer ID and notarized, with the credentials that `notary` names:
#                       notary=apple-id or notary=api-key
#   macos=developer-id  Developer ID, not notarized
#   macos=adhoc         no certificate: signed without a name
# Half a set of secrets stops the run.
set -euo pipefail

# all_set NAME...: whether all of these secrets are set. Some without the others is an error.
all_set() {
  local name flag set=0 missing=()
  for name in "$@"; do
    flag="HAS_$name"
    if [[ "${!flag:?}" == true ]]; then set=$(( set + 1 )); else missing+=("$name"); fi
  done
  if (( set > 0 && set < $# )); then
    echo "::error::Not set: ${missing[*]}. Set all of $*, or none of them" >&2
    exit 1
  fi
  (( set == $# ))
}

certificate=no apple_id=no api_key=no
if all_set APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD; then certificate=yes; fi
if all_set APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; then apple_id=yes; fi
if all_set APPLE_API_KEY APPLE_API_ISSUER APPLE_API_PRIVATE_KEY; then api_key=yes; fi

notary=none
if [[ "$certificate" == no ]]; then
  macos=adhoc
  how="signed without a name (no APPLE_CERTIFICATE)"
  echo "::warning::APPLE_CERTIFICATE is not set: the Mac programs are signed without a name"
  if [[ "$apple_id" == yes || "$api_key" == yes ]]; then
    echo "::warning::The credentials for Apple's notary service go unused: Apple notarizes only programs signed with a Developer ID certificate"
  fi
elif [[ "$apple_id" == yes || "$api_key" == yes ]]; then
  macos=notarized
  notary=api-key
  if [[ "$apple_id" == yes ]]; then notary=apple-id; fi
  how="Developer ID, notarized by Apple ($notary), ticket stapled"
else
  macos=developer-id
  how="Developer ID, not notarized"
  echo "::warning::No credentials for Apple's notary service are set: the Mac programs are signed with the certificate, but not notarized"
fi

{
  echo "macos=$macos"
  echo "notary=$notary"
} >> "$GITHUB_OUTPUT"
{
  echo "| Files | Signature |"
  echo "|---|---|"
  echo "| macOS | $how, and Sigstore |"
  echo "| Linux | Sigstore |"
} >> "$GITHUB_STEP_SUMMARY"
