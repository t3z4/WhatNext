#!/usr/bin/env bash
# Assembles WhatNext.app from the release binary, the
# Info.plist in this folder, and the generated icon. Called by
# the macos-arm64 job in build.yml after
# cargo build --locked --release -p gpui-app --features whatsapp.
#
# Usage: assemble-app.sh <binary> <version> <app-dir>
# Example: assemble-app.sh target/release/whatnext 0.3.0 build/WhatNext.app
#
# The bundle layout is the standard one:
#   WhatNext.app/Contents/MacOS/whatnext   (the binary)
#   WhatNext.app/Contents/Resources/AppIcon.icns
#   WhatNext.app/Contents/Info.plist
# No Frameworks or PlugIns are bundled today; the app is a single
# static-ish Rust binary, matching how the Linux and Windows jobs
# ship one binary. If a future dependency needs a dylib, it lands
# in Contents/Frameworks and this script gains a copy step then.
set -euo pipefail

binary="${1:?usage: assemble-app.sh <binary> <version> <app-dir>}"
version="${2:?usage: assemble-app.sh <binary> <version> <app-dir>}"
app="${3:?usage: assemble-app.sh <binary> <version> <app-dir>}"

# Runs only on macOS, like make-icns.sh and make-dmg.sh: it
# needs plutil for the plist lint and sips plus iconutil via
# make-icns.sh. Fail before touching anything instead of
# leaving a half-assembled bundle behind on other systems.
if [ "$(uname -s)" != "Darwin" ]; then
  echo "assemble-app.sh: plutil, sips and iconutil only exist on macOS; skipping on $(uname -s)" >&2
  exit 1
fi

# The version lands in the bundle through a sed replacement
# below, so keep it to the characters a release version can
# carry. Anything else (a slash, an ampersand, whitespace)
# would corrupt the substituted Info.plist instead of
# failing here with the bad value in sight.
case "$version" in
  ''|*[!0-9A-Za-z.+-]*)
    echo "assemble-app.sh: refusing version '$version': expected digits, letters, dot, plus or hyphen" >&2
    exit 1
    ;;
esac

# The next step deletes the target path recursively. Only
# ever do that to a bundle directory: a mistyped argument
# must not turn into deleting a file or a plain folder.
case "$app" in
  *.app) ;;
  *)
    echo "assemble-app.sh: refusing app dir '$app': expected a path ending in .app" >&2
    exit 1
    ;;
esac
if [ "$(basename "$app")" = ".app" ] || { [ -e "$app" ] && [ ! -d "$app" ]; }; then
  echo "assemble-app.sh: refusing app dir '$app': expected a named .app directory" >&2
  exit 1
fi

test -f "$binary"
test -f packaging/macos/Info.plist
test -f packaging/macos/entitlements.plist

# Fail loudly if either plist is malformed, before deleting
# the previous bundle; a broken Info.plist makes macOS
# refuse the bundle at first launch, and a broken
# entitlements file makes the signing step fail later,
# which is exactly the class of error this script exists
# to catch early. The template placeholders are plain
# strings, so the unsubstituted Info.plist lints as-is.
plutil -lint packaging/macos/Info.plist \
  packaging/macos/entitlements.plist

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

install -m 0755 "$binary" "$app/Contents/MacOS/whatnext"

# Same placeholder style as the RPM spec: @VERSION@ for the short
# version string, @BUILD@ for the build string. Both take the
# workspace version today; the build string can gain a commit
# suffix later without touching the plist keys.
sed -e "s/@VERSION@/$version/g" -e "s/@BUILD@/$version/g" \
  packaging/macos/Info.plist > "$app/Contents/Info.plist"

# No placeholder may survive into the shipped bundle: the
# version keys would read as literal template text and the
# bundle would report a nonsense version to macOS.
if grep -q '@VERSION@\|@BUILD@' "$app/Contents/Info.plist"; then
  echo "assemble-app.sh: version placeholder left in $app/Contents/Info.plist" >&2
  exit 1
fi

bash packaging/macos/make-icns.sh packaging/icon.png \
  "$app/Contents/Resources/AppIcon.icns"

# The bundled spell-check dictionaries carry license terms that
# must ship with the binary (see crates/spell/assets/dicts/
# NOTICE.md). The raw binary and the Linux and Windows packages
# carry the texts beside the binary; inside the bundle they
# belong in Contents/Resources, so a drag-installed app from
# the DMG carries them too.
mkdir -p "$app/Contents/Resources/dict-licenses"
for f in NOTICE.md README-en_US.txt LICENSE-id_ID; do
  install -m 0644 "crates/spell/assets/dicts/$f" \
    "$app/Contents/Resources/dict-licenses/$f"
done

# The substituted plist still has to lint, and the two
# payloads the plist names, the executable and the icon,
# have to stand in the bundle non-empty and runnable. The
# workflow re-checks the same facts from outside; catching
# them here keeps a local assembly honest too.
plutil -lint "$app/Contents/Info.plist"
test -x "$app/Contents/MacOS/whatnext"
test -s "$app/Contents/Resources/AppIcon.icns"
find "$app" -type f -print
