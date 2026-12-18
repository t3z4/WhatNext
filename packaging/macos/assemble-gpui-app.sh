#!/usr/bin/env bash
# Assembles the WhatNext GPUI rehearsal bundle from the
# whatnext-gpui binary, Info-gpui.plist, and the generated
# icon. Called only by the manual gpui-release.yml lane;
# assemble-app.sh keeps building the shipped bundle and
# never calls this script. The rehearsal bundle installs
# side by side with the shipped app: its own bundle id and
# executable name, and no whatNext:// scheme claim.
#
# Usage: assemble-gpui-app.sh <binary> <version> <app-dir>
# Example: assemble-gpui-app.sh target/release/whatnext-gpui \
#     0.2.0 build/WhatNextGPUI.app
# The binary basename must be whatnext-gpui.
set -euo pipefail

binary="${1:?usage: assemble-gpui-app.sh <binary> <version> <app-dir>}"
version="${2:?usage: assemble-gpui-app.sh <binary> <version> <app-dir>}"
app="${3:?usage: assemble-gpui-app.sh <binary> <version> <app-dir>}"

[ "$(basename "$binary")" = "whatnext-gpui" ] || {
  echo "assemble-gpui-app: refusing to bundle $binary; the rehearsal binary must be named whatnext-gpui" >&2
  exit 1
}
test -f "$binary"
test -f packaging/macos/Info-gpui.plist

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 0755 "$binary" "$app/Contents/MacOS/whatnext-gpui"
sed -e "s/@VERSION@/$version/g" -e "s/@BUILD@/$version/g" \
  packaging/macos/Info-gpui.plist > "$app/Contents/Info.plist"
bash packaging/macos/make-icns.sh packaging/icon.png \
  "$app/Contents/Resources/AppIcon.icns"
mkdir -p "$app/Contents/Resources/dict-licenses"
for f in NOTICE.md README-en_US.txt LICENSE-id_ID; do
  install -m 0644 "crates/spell/assets/dicts/$f" \
    "$app/Contents/Resources/dict-licenses/$f"
done
plutil -lint "$app/Contents/Info.plist"
find "$app" -type f -print
