#!/usr/bin/env bash
# Notarizes and staples. Usage: notarize.sh app <app>   (zips it, submits, staples the .app)
#                                notarize.sh dmg <dmg>   (submits, staples, validates)
# Credentials: a notarytool keychain profile. If NOTARY_PROFILE is unset, a temporary profile named
# s3c-notary is stored from APPLE_ID, APPLE_TEAM_ID and APPLE_PASSWORD, the password read from stdin and
# never put in an argument list. Nothing is printed. UNVERIFIED on a real Apple account.
set -euo pipefail
mode=${1:?app or dmg}
path=${2:?path}
profile=${NOTARY_PROFILE:-}
if [ -z "$profile" ]; then
  : "${APPLE_ID:?}" "${APPLE_PASSWORD:?}" "${APPLE_TEAM_ID:?}"
  profile=s3c-notary
  printf '%s' "$APPLE_PASSWORD" | xcrun notarytool store-credentials "$profile" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" >/dev/null
fi
case "$mode" in
  app)
    zip=$(mktemp -d)/app.zip
    ditto -c -k --keepParent "$path" "$zip"
    xcrun notarytool submit "$zip" --keychain-profile "$profile" --wait
    xcrun stapler staple "$path"
    xcrun stapler validate "$path"
    ;;
  dmg)
    xcrun notarytool submit "$path" --keychain-profile "$profile" --wait
    xcrun stapler staple "$path"
    xcrun stapler validate "$path"
    ;;
  *) echo "mode must be app or dmg" >&2; exit 2 ;;
esac
