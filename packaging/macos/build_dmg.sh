#!/usr/bin/env bash
# Builds a compressed DMG holding the app and an Applications shortcut.
# Usage: build_dmg.sh <app> <output dmg>
set -euo pipefail
app=${1:?app path}
dmg=${2:?output dmg}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
rm -f "$dmg"
hdiutil create -volname "S3 Commander" -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$dmg" >/dev/null
echo "$dmg"
