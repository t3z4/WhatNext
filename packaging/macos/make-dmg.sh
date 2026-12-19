#!/usr/bin/env bash
# Builds the drag-install DMG: WhatNext.app plus a symlink to
# /Applications, so the mounted image shows the standard
# "drag the app onto Applications" layout. No background image or
# window geometry scripting; that polish needs a real Mac to
# verify and is listed as an open question in the item record.
#
# Usage: make-dmg.sh <app-dir> <output-dmg> [volume-name]
# Example: make-dmg.sh build/WhatNext.app dist/whatnext-macos-arm64.dmg
# The volume name defaults to WhatNext for the shipped app;
# the GPUI rehearsal lane passes its own so a mounted
# rehearsal image never wears the shipped name.
#
# Runs only on macOS (hdiutil). Called by the macos-arm64 job in
# build.yml after assemble-app.sh and after the signing step, so
# the DMG wraps the signed and stapled bundle when secrets exist,
# and the unsigned bundle when they do not.
set -euo pipefail

app="${1:?usage: make-dmg.sh <app-dir> <output-dmg> [volume-name]}"
out="${2:?usage: make-dmg.sh <app-dir> <output-dmg> [volume-name]}"
volname="${3:-WhatNext}"

if [ "$(uname -s)" != "Darwin" ]; then
  echo "make-dmg.sh: hdiutil only exists on macOS; skipping on $(uname -s)" >&2
  exit 1
fi
# A trailing slash would make cp -R copy the bundle
# contents instead of the bundle itself, and the mounted
# image would show loose Contents folders with nothing
# draggable. Normalize it away, then require an actual
# bundle: a plain directory must not ship as the app.
app="${app%/}"
test -d "$app"
test -f "$app/Contents/Info.plist"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
stage="$tmp/dmg"
mkdir -p "$stage" "$(dirname "$out")"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"

rm -f "$out"
hdiutil create -volname "$volname" -srcfolder "$stage" \
  -ov -format UDZO "$out"
ls -la "$out"
