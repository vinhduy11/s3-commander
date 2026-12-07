#!/usr/bin/env bash
# Signs the app or the DMG. Usage: sign.sh <path> [identity]. Identity "-" (the default when the argument is
# absent) is an ad-hoc signature, enough to run locally. An identity that is given but empty is an error (a
# missing APPLE_SIGNING_IDENTITY must not silently fall back to ad-hoc).
set -euo pipefail
target=${1:?path}
identity=${2-"-"}
if [ -z "$identity" ]; then
  echo "sign.sh: empty signing identity" >&2
  exit 1
fi
if [ "$identity" = "-" ]; then
  codesign --force --deep --sign - "$target"
else
  codesign --force --deep --options runtime --timestamp --sign "$identity" "$target"
fi
codesign --verify --deep --strict "$target"
