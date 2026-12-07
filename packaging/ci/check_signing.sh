#!/usr/bin/env bash
# Fails when the Apple signing secrets are missing or half set, unless ALLOW_UNSIGNED=true.
# Reads APPLE_CERTIFICATE, APPLE_CERTIFICATE_PASSWORD, APPLE_SIGNING_IDENTITY, APPLE_ID, APPLE_PASSWORD,
# APPLE_TEAM_ID from the environment; prints only which names are empty, never a value.
set -euo pipefail
missing=()
for name in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
  [ -n "${!name:-}" ] || missing+=("$name")
done
if [ "${#missing[@]}" -eq 0 ]; then
  echo "signing secrets present"
  exit 0
fi
if [ "${ALLOW_UNSIGNED:-false}" = "true" ]; then
  echo "::warning::unsigned release allowed; empty secrets: ${missing[*]}"
  exit 0
fi
echo "::error::missing signing secrets: ${missing[*]} (set them, or run manually with allow_unsigned)"
exit 1
