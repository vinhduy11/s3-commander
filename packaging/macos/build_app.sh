#!/usr/bin/env bash
# Builds "S3 Commander.app" from a release binary.
# Usage: build_app.sh <path to s3-commander-app binary> <output dir>
# The version comes from the app crate's Cargo.toml, the single source of truth.
set -euo pipefail
binary=${1:?binary path}
out=${2:?output dir}
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/crates/app/Cargo.toml" | head -n 1)
test -n "$version"

app="$out/S3 Commander.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/s3-commander-app"
cp "$root/packaging/icons/icon.icns" "$app/Contents/Resources/icon.icns"
sed "s/@VERSION@/$version/g" "$here/Info.plist.in" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" >/dev/null
echo "$app"
