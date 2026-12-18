#!/bin/sh
# GPUI packaging rehearsal for Linux: packages the
# whatnext-gpui binary side by side with the shipped egui
# app, under its own name everywhere, so a rehearsal install
# can never replace or shadow `whatnext`. Called only by
# the manual gpui-release.yml lane and runnable by hand for
# a local rehearsal; the tag lane (build.yml) and
# package-linux.sh keep packaging the egui binary and never
# call this script. Nothing here publishes anything.
#
# Usage: scripts/ci/package-gpui-linux.sh [binary] [out-dir]
# Defaults: target/release/whatnext-gpui and dist-gpui/.
# The binary basename must be whatnext-gpui: staging any
# other binary under the rehearsal name would rehearse a
# lie, so the script refuses it.
#
# Produces, in the output directory (arch is the host
# architecture, x86_64 or aarch64; the manual lane runs
# x86_64, a worker box rehearsal runs its own arch and
# proves the packaging shape, not the shipped bytes):
#   whatnext-gpui-linux-<arch>              the raw binary
#   whatnext-gpui-linux-<arch>.tar.gz       usr/ tree tarball
#   whatnext-gpui_<version>_<deb-arch>.deb  Debian package
#   whatnext-gpui-linux-<arch>.AppImage     AppImage
# Every package installs usr/bin/whatnext-gpui, the
# whatnext-gpui desktop entry (no whatNext:// scheme claim:
# that stays with the shipped app), the plate icon set as
# whatnext-gpui.png, and the dictionary license texts the
# embedded spell dictionaries require. The .deb package
# name is whatnext-gpui with no Conflicts or Replaces on
# whatnext, so both install at once.
#
# The .deb Depends list is the egui package list carried
# over as the rehearsal starting point. It has not been
# re-measured against the GPUI binary's linked and
# dlopened sonames, so it is a rehearsal claim, not a
# shipping one; RELEASE.md keeps that item open.
set -eu
cd "$(dirname "$0")/../.."

binary="${1:-target/release/whatnext-gpui}"
out="${2:-dist-gpui}"
[ "$(basename "$binary")" = "whatnext-gpui" ] || {
    echo "package-gpui-linux: refusing to package $binary; the rehearsal binary must be named whatnext-gpui" >&2
    exit 1
}
[ -f "$binary" ] || { echo "package-gpui-linux: binary not found: $binary" >&2; exit 1; }
arch="$(uname -m)"
case "$arch" in
    x86_64)
        deb_arch="amd64"
        tool_sha256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0" ;;
    aarch64)
        deb_arch="arm64"
        tool_sha256="f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158" ;;
    *) echo "package-gpui-linux: no rehearsal packaging for $arch" >&2; exit 1 ;;
esac

version="$(grep -m1 '^version = ' Cargo.toml | sed 's/.*\"\(.*\)\".*/\1/')"
deb_version="$(printf '%s' "$version" | tr '-' '~')"
mkdir -p "$out"
install -m 0755 "$binary" "$out/whatnext-gpui-linux-$arch"

# One staging tree feeds the tarball, the .deb, and the
# AppImage AppDir, so the three formats cannot drift apart
# in layout.
workdir="$(mktemp -d)"
trap 'rm -rf "$workdir"' EXIT INT TERM
stage="$workdir/stage"
mkdir -p "$stage/usr/bin" "$stage/usr/share/applications" \
    "$stage/usr/share/licenses/whatnext-gpui/dicts"
for size in 16 24 32 48 64 128 256 512; do
    mkdir -p "$stage/usr/share/icons/hicolor/${size}x${size}/apps"
    install -m 0644 "packaging/icons/whatnext-plate-${size}.png" \
        "$stage/usr/share/icons/hicolor/${size}x${size}/apps/whatnext-gpui.png"
done
install -m 0755 "$binary" "$stage/usr/bin/whatnext-gpui"
install -m 0644 packaging/whatnext-gpui.desktop \
    "$stage/usr/share/applications/whatnext-gpui.desktop"
for f in NOTICE.md README-en_US.txt LICENSE-id_ID; do
    install -m 0644 "crates/spell/assets/dicts/$f" \
        "$stage/usr/share/licenses/whatnext-gpui/dicts/$f"
done

# Tarball of the usr/ tree, rooted so it extracts over a
# prefix: tar -xzf ... -C /usr/local --strip-components=1,
# or over / for the packaged layout.
tar -czf "$out/whatnext-gpui-linux-$arch.tar.gz" -C "$stage" usr

# Debian package from the same tree.
mkdir -p "$stage/DEBIAN"
cat > "$stage/DEBIAN/control" <<EOF
Package: whatnext-gpui
Version: $deb_version
Architecture: $deb_arch
Maintainer: t3z4 <334409533+t3z4@users.noreply.github.com>
Depends: libasound2, libc6, libdbus-1-3, libegl1, libgcc-s1, libgl1, libssl3, libstdc++6, libudev1, libwayland-client0, libwayland-egl1, libxcb1, libxkbcommon0, libxkbcommon-x11-0
Homepage: https://github.com/t3z4/WhatNext
Section: net
Priority: optional
Description: WhatNext GPUI rehearsal build, not the shipped app
 A rehearsal package of the GPUI rewrite of WhatNext,
 installed side by side with the shipped whatnext package
 under its own binary and desktop entry names. Not a
 release: see crates/gpui/RELEASE.md.
EOF
chmod 0644 "$stage/DEBIAN/control"
dpkg-deb --build --root-owner-group "$stage" \
    "$out/whatnext-gpui_${version}_${deb_arch}.deb"
rm -rf "$stage/DEBIAN"

# AppImage: the same tree as an AppDir, packed with the
# pinned appimagetool. The pin and download rules mirror
# package-appimage.sh; APPIMAGETOOL skips the download for
# offline maintainer runs, as there.
appdir="$workdir/whatnext-gpui.AppDir"
cp -R "$stage" "$appdir"
install -m 0644 packaging/whatnext-gpui.desktop "$appdir/whatnext-gpui.desktop"
install -m 0644 packaging/icons/whatnext-plate-512.png "$appdir/whatnext-gpui.png"
ln -s whatnext-gpui.png "$appdir/.DirIcon"
cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
exec "$here/usr/bin/whatnext-gpui" "$@"
EOF
chmod +x "$appdir/AppRun"

if [ -n "${APPIMAGETOOL:-}" ]; then
    tool="$APPIMAGETOOL"
    [ -x "$tool" ] || { echo "package-gpui-linux: APPIMAGETOOL is not executable: $tool" >&2; exit 1; }
    echo "package-gpui-linux: using APPIMAGETOOL=$tool (pinned download skipped)"
else
    tool="$workdir/appimagetool-$arch.AppImage"
    url="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage"
    echo "package-gpui-linux: downloading appimagetool 1.9.1 ($arch)"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL -o "$tool" "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$tool" "$url"
    else
        echo "package-gpui-linux: curl or wget is required to fetch appimagetool" >&2
        exit 1
    fi
    actual="$(sha256sum "$tool" | awk '{ print $1 }')"
    if [ "$actual" != "$tool_sha256" ]; then
        echo "package-gpui-linux: appimagetool sha256 mismatch: got $actual, pinned $tool_sha256; refusing to run it" >&2
        exit 1
    fi
    chmod +x "$tool"
    echo "package-gpui-linux: appimagetool sha256 verified against the pin"
fi
ARCH="$arch" "$tool" --appimage-extract-and-run "$appdir" \
    "$out/whatnext-gpui-linux-$arch.AppImage"
chmod +x "$out/whatnext-gpui-linux-$arch.AppImage"

ls -la "$out"
