#!/usr/bin/env bash
# Decides once how the Mac programs are signed. Only whether a secret is set reaches this step,
# never its value.
#   notarized    Apple ID and certificate: Developer ID, notarized by Apple
#   certificate  certificate only: Developer ID, not notarized
#   cosign       no certificate: signed without a name
# Sigstore signs every file in all three cases. Half a set stops the run.
set -euo pipefail
login=$(( HAS_APPLE_ID + HAS_APPLE_PASSWORD + HAS_APPLE_TEAM_ID ))
if (( login != 0 && login != 3 )); then
  echo "::error::Set all of APPLE_ID, APPLE_PASSWORD and APPLE_TEAM_ID, or none of them"
  exit 1
fi
if (( HAS_APPLE_CERTIFICATE != HAS_APPLE_CERTIFICATE_PASSWORD )); then
  echo "::error::Set both APPLE_CERTIFICATE and APPLE_CERTIFICATE_PASSWORD, or none of them"
  exit 1
fi
if (( login == 3 && HAS_APPLE_CERTIFICATE )); then
  macos=notarized
elif (( HAS_APPLE_CERTIFICATE )); then
  macos=certificate
  echo "::warning::APPLE_ID, APPLE_PASSWORD and APPLE_TEAM_ID are not set: the Mac programs are signed with the certificate, but not notarized"
else
  macos=cosign
  echo "::warning::APPLE_CERTIFICATE is not set: the Mac programs are signed without a name, and their Sigstore bundles are the only proof of origin"
  if (( login == 3 )); then
    echo "::warning::APPLE_ID, APPLE_PASSWORD and APPLE_TEAM_ID go unused: Apple notarizes only programs signed with the Developer ID certificate in APPLE_CERTIFICATE"
  fi
fi
echo "macos=$macos" >> "$GITHUB_OUTPUT"
echo "macOS signing: $macos" >> "$GITHUB_STEP_SUMMARY"
