#!/bin/sh
# Linux release packaging: exactly the packaging step of the
# linux-x86_64 job in .github/workflows/build.yml, extracted so
# the release rehearsal and a local maintainer run the same
# commands the workflow runs. Expects the release binary at
# target/release/whatnext and writes dist/ in the repo root.
#
# Produces, in dist/:
#   whatnext-linux-x86_64            the raw binary
#   whatnext-linux-x86_64.rpm        the RPM package
#   whatnext_<version>_amd64.deb     the Debian package
#   whatnext-linux-x86_64.AppImage   the AppImage
# The dictionary license texts are not staged in dist/:
# they ship inside the RPM and .deb (see the staging tree
# below), never as loose files next to the raw binary.
set -eu
cd "$(dirname "$0")/../.."

version="$(grep -m1 '^version = ' Cargo.toml | sed 's/.*\"\(.*\)\".*/\1/')"
# RPM forbids '-' in Version, so a prerelease version stamps
# with the tilde spelling instead.
rpm_version="$(printf '%s' "$version" | tr '-' '~')"
mkdir -p dist
install -m 0755 target/release/whatnext dist/whatnext-linux-x86_64
# The bundled spell-check dictionaries carry license terms
# that must ship with the binary (see
# crates/spell/assets/dicts/NOTICE.md): the notice and both
# license texts go inside the RPM staging tree (and the
# .deb, via build-deb.sh), not next to the raw binary.
stage="$PWD/pkgstage"
mkdir -p "$stage/usr/bin" "$stage/usr/share/applications" \
    "$stage/usr/share/icons/hicolor/512x512/apps" \
    "$stage/usr/share/licenses/whatnext/dicts"
for f in NOTICE.md README-en_US.txt LICENSE-id_ID; do
    install -m 0644 "crates/spell/assets/dicts/$f" "$stage/usr/share/licenses/whatnext/dicts/$f"
done
install -m 0755 target/release/whatnext "$stage/usr/bin/whatnext"
install -m 0644 packaging/whatnext.desktop "$stage/usr/share/applications/whatNext.desktop"
install -m 0644 packaging/icons/whatnext-plate-512.png "$stage/usr/share/icons/hicolor/512x512/apps/whatNext.png"
mkdir -p "$PWD/rpmbuild/SPECS" "$PWD/rpmbuild/RPMS"
sed -e "s/@VERSION@/$rpm_version/" -e "s/@ARCH@/x86_64/" \
    -e "s|@STAGE@|$stage|" packaging/whatnext.spec > "$PWD/rpmbuild/SPECS/whatnext.spec"
rpmbuild -bb --define "_topdir $PWD/rpmbuild" \
    --target x86_64 "$PWD/rpmbuild/SPECS/whatnext.spec"
cp "$PWD/rpmbuild/RPMS/x86_64/"*.rpm dist/whatnext-linux-x86_64.rpm
bash packaging/debian/build-deb.sh target/release/whatnext \
    "$version" "dist/whatnext_${version}_amd64.deb"
scripts/ci/package-appimage.sh target/release/whatnext \
    dist/whatnext-linux-x86_64.AppImage
ls -la dist
