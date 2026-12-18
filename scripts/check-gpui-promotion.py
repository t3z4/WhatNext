#!/usr/bin/env python3
"""GPUI promotion contract dry run: read only, builds nothing.

Promotion (crates/gpui/RELEASE.md) is one deliberate change
set that renames the GPUI binary to `whatnext`, makes the
crate a default member, and points packaging, the updater
asset names, and the rehearsal at it. Until that day this
checker pins the pre-promotion contract so none of those
surfaces can drift silently in either direction:

  1. Binary names. The shipping egui crate builds `whatnext`
     and the GPUI crate builds `whatnext-gpui`; the egui
     crate is a default workspace member and the GPUI crate
     is not.
  2. Packaging. Every packaging surface (desktop entry,
     Windows installer, macOS bundle, RPM spec, Debian and
     Arch packaging, and the shared package scripts) names
     the `whatnext` binary and never `whatnext-gpui`, which
     is exactly why promotion can keep them unchanged only
     by taking the `whatnext` name.
  3. Updater asset contract. The asset names the updater
     resolves in crates/core/src/update.rs are published
     names in scripts/ci/release-assets.txt, and every
     canonical `whatnext-*` asset except the .deb keeps its
     legacy `whatNext-*` alias for clients at 0.2.0 and
     older. That includes `whatnext-linux-arm64`, the
     asset the updater resolves for (linux, aarch64):
     build.yml publishes it from its linux-arm64 job, so
     every name the updater can resolve is a published
     name, with no measured exception.
  4. Release lanes. build.yml (the tag lane) builds the egui
     crate and never gpui-app; gpui-release.yml is manual
     dispatch only, read only, builds gpui-app with the
     whatsapp feature on the four release platforms, and
     stages only `whatnext-gpui-*` rehearsal artifacts.
  5. Rehearsal. scripts/release-rehearsal.sh accepts a named
     `--binary` (the GPUI rehearsal path), its dry run
     reports the binary it would stage instead of always
     claiming an egui build, and its report records the
     staged binary source.
  6. Packaging rehearsal. The manual lane packages the
     GPUI binary side by side under the whatnext-gpui name
     only (Linux tarball, .deb, and AppImage; the Windows
     Inno Setup rehearsal installer; the macOS bundle and
     DMG), the rehearsal packaging surfaces claim neither
     the whatNext:// scheme nor the shipped install
     identity, and every dictionary license path the
     packaging scripts name exists on the tree.

This is a dry run of the contract, not a promotion and not
evidence that GPUI ships. Exit code 0 means the contract
holds as measured; the summary line counts every check so
a shrinking surface is visible.

Usage: check-gpui-promotion.py [--root DIR]
"""

import argparse
import re
import sys
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--root", default=".")
args = parser.parse_args()
ROOT = Path(args.root)

checks = 0
failures = []


def read(rel):
    path = ROOT / rel
    if not path.is_file():
        failures.append(f"{rel} is missing")
        return ""
    return path.read_text()


def check(ok, label):
    global checks
    checks += 1
    if not ok:
        failures.append(label)


def bin_name(rel):
    text = read(rel)
    m = re.search(r"\[\[bin\]\]\s*\nname = \"([^\"]+)\"", text)
    return m.group(1) if m else None


# --- 1. binary names and default members ----------------------

check(bin_name("crates/app/Cargo.toml") == "whatnext",
      "crates/app must build the whatnext binary before promotion")
check(bin_name("crates/gpui/Cargo.toml") == "whatnext-gpui",
      "crates/gpui must build whatnext-gpui before promotion "
      "(the rename is the promotion change, not a drift)")

root_toml = read("Cargo.toml")
m = re.search(r"default-members = \[(.*?)\]", root_toml, re.S)
defaults = re.findall(r'"([^"]+)"', m.group(1)) if m else []
check("crates/app" in defaults,
      "crates/app must stay a default workspace member")
check("crates/gpui" not in defaults,
      "crates/gpui must not be a default member before promotion")
check('"crates/gpui"' in root_toml,
      "crates/gpui must stay a workspace member")

# --- 2. packaging surfaces ------------------------------------
# Each surface must name the shipping binary the way its
# format spells it, and none may name the GPUI binary yet.

PACKAGING = [
    ("packaging/whatnext.desktop", ["Exec=whatnext %u"]),
    ("packaging/windows/whatnext.iss",
     ['Source: "whatnext.exe"', "OutputBaseFilename=whatnext-Setup"]),
    ("packaging/macos/assemble-app.sh",
     ['Contents/MacOS/whatnext']),
    ("packaging/macos/Info.plist",
     ["<key>CFBundleExecutable</key>", "<string>whatnext</string>"]),
    ("packaging/whatnext.spec", ["/usr/bin/whatnext"]),
    ("packaging/debian/build-deb.sh", ["usr/bin/whatnext"]),
    ("packaging/arch/PKGBUILD",
     ["target/release/whatnext", "/usr/bin/whatnext",
      "cargo build --release --locked -p app"]),
    ("scripts/ci/package-linux.sh",
     ["target/release/whatnext", "dist/whatnext-linux-x86_64"]),
    ("scripts/ci/package-appimage.sh",
     ['usr/bin/whatnext', "whatnext-linux-x86_64.AppImage"]),
    ("scripts/ci/package-windows.ps1",
     ["target/release/whatnext.exe", "dist/whatnext-Setup.exe"]),
]
for rel, needles in PACKAGING:
    text = read(rel)
    for needle in needles:
        check(needle in text, f"{rel} must contain {needle!r}")
    check("whatnext-gpui" not in text,
          f"{rel} names whatnext-gpui before promotion")

# --- 3. updater asset contract --------------------------------

assets = []
for line in read("scripts/ci/release-assets.txt").splitlines():
    line = line.strip()
    if line and not line.startswith("#"):
        assets.append(line)
check(len(assets) == len(set(assets)),
      "release-assets.txt must not list an asset twice")

update = read("crates/core/src/update.rs")
updater_assets = set(re.findall(r'"(whatnext-[^"]+)"', update))
for name in sorted(updater_assets):
    check(name in assets,
          f"updater asset {name} is not in release-assets.txt")

for name in assets:
    if name.startswith("whatnext-"):
        alias = "whatNext-" + name[len("whatnext-"):]
        check(alias in assets,
              f"canonical asset {name} lost its legacy alias {alias}")
    check(not name.startswith("whatnext-gpui"),
          f"release asset {name} uses the rehearsal GPUI name")

# --- 4. release lanes ------------------------------------------

build = read(".github/workflows/build.yml")
check("whatnext-linux-arm64" in build
      and "ubuntu-24.04-arm" in build,
      "build.yml must publish whatnext-linux-arm64 from an "
      "arm64 runner, the asset the updater resolves for "
      "(linux, aarch64)")
check("gpui-app" not in build,
      "build.yml must not build gpui-app before promotion")
check("-p app" in build,
      "build.yml must keep building the egui app crate")

gpui_release = read(".github/workflows/gpui-release.yml")
check("workflow_dispatch:" in gpui_release,
      "gpui-release.yml must stay manual dispatch")
for bad in ("push:", "pull_request:", "schedule:",
            "tags:", "branches:", "contents: write",
            "write-all", "gh release",
            "softprops/action-gh-release"):
    check(bad not in gpui_release,
          f"gpui-release.yml must not contain {bad!r}")
check("permissions:\n  contents: read\n" in gpui_release,
      "gpui-release.yml permissions must be exactly "
      "contents: read")
check(gpui_release.count("persist-credentials: false") == 4,
      "gpui-release.yml checkouts must not persist "
      "credentials on any of the four legs")
check("default: all" in gpui_release
      and gpui_release.count("inputs.platform == 'all'") == 4,
      "gpui-release.yml dispatch defaults to all four "
      "platforms; a single leg is triage only")
check(gpui_release.count("if-no-files-found: error") == 4,
      "gpui-release.yml uploads must fail on an empty dist")
check(gpui_release.count(
    "cargo build --locked --release -p gpui-app "
    "--features whatsapp") == 4,
    "gpui-release.yml must build gpui-app with whatsapp on "
    "all four platforms")
for artifact in ("whatnext-gpui-linux-x86_64",
                 "whatnext-gpui-linux-arm64",
                 "whatnext-gpui-windows-x86_64.exe",
                 "whatnext-gpui-macos-arm64"):
    check(artifact in gpui_release,
          f"gpui-release.yml must stage {artifact}")

# --- 5. rehearsal ----------------------------------------------

rehearsal = read("scripts/release-rehearsal.sh")
for needle in ("--binary", "--dry-run", "Staged binary source"):
    check(needle in rehearsal,
          f"release-rehearsal.sh must contain {needle!r}")
check("whatnext-gpui" in rehearsal,
      "release-rehearsal.sh must recognise a whatnext-gpui "
      "binary so its dry run and report stay honest")

# --- 6. packaging rehearsal ------------------------------------
# The manual lane packages whatnext-gpui side by side with
# the shipped app. These surfaces are the only packaging
# allowed to name the GPUI binary before promotion, and
# only under its own name and identity.

REHEARSAL_PACKAGING = [
    ("scripts/ci/package-gpui-linux.sh",
     ["whatnext-gpui-linux-$arch.tar.gz",
      "whatnext-gpui_${version}_${deb_arch}.deb",
      "whatnext-gpui-linux-$arch.AppImage",
      "usr/bin/whatnext-gpui",
      "Package: whatnext-gpui"]),
    ("packaging/whatnext-gpui.desktop",
     ["Exec=whatnext-gpui %u", "Icon=whatnext-gpui"]),
    ("packaging/macos/assemble-gpui-app.sh",
     ["Contents/MacOS/whatnext-gpui", "Info-gpui.plist"]),
    ("packaging/macos/Info-gpui.plist",
     ["dev.rifan.whatNext.gpui", "<string>whatnext-gpui</string>"]),
    ("packaging/windows/whatnext-gpui.iss",
     ['Source: "whatnext-gpui.exe"',
      "OutputBaseFilename=whatnext-gpui-Setup",
      "Programs\\WhatNextGPUI"]),
]
for rel, needles in REHEARSAL_PACKAGING:
    text = read(rel)
    for needle in needles:
        check(needle in text, f"{rel} must contain {needle!r}")
    check("x-scheme-handler/whatNext" not in text
          and "Software\\Classes\\whatNext" not in text
          and "<string>whatNext</string>" not in text,
          f"{rel} claims the whatNext:// scheme before promotion")
check("[Registry]" not in read("packaging/windows/whatnext-gpui.iss"),
      "the rehearsal installer must not write registry keys")
check("Conflicts:" not in read("scripts/ci/package-gpui-linux.sh")
      and "Replaces:" not in read("scripts/ci/package-gpui-linux.sh"),
      "the rehearsal .deb must install beside whatnext, "
      "never replace it")
for needle in ("scripts/ci/package-gpui-linux.sh",
               "packaging/windows/whatnext-gpui.iss",
               "packaging/macos/assemble-gpui-app.sh",
               "whatnext-gpui-macos-arm64.dmg"):
    check(needle in gpui_release,
          f"gpui-release.yml must run the packaging rehearsal: {needle}")
check("package-gpui" not in build
      and "whatnext-gpui" not in build,
      "build.yml must not package the GPUI binary before promotion")

# Every dictionary license path a packaging surface names
# must exist. The dictionaries moved from crates/app to
# crates/spell once and every packaging script kept naming
# the old path, which broke each package build at the
# license copy step; pin the paths to the tree so that
# drift fails here instead of on a release runner.
for rel, _ in PACKAGING + REHEARSAL_PACKAGING + [
        (".github/workflows/build.yml", []),
        (".github/workflows/gpui-release.yml", [])]:
    for named in re.findall(r"crates/[\w/]+/assets/dicts", read(rel)):
        check((ROOT / named).is_dir(),
              f"{rel} names {named}, which does not exist")


if failures:
    for msg in failures:
        print(f"PROMOTION CONTRACT FAILURE: {msg}")
    print(f"gpui promotion contract: {checks} checks, "
          f"{len(failures)} failures")
    sys.exit(1)
print(f"gpui promotion contract: ok, {checks} checks, "
      f"{len(PACKAGING)} packaging surfaces, "
      f"{len(assets)} canonical assets; GPUI is not shipped "
      f"and nothing was built, staged, or published")
