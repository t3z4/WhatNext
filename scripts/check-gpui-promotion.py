#!/usr/bin/env python3
"""GPUI promotion contract: read only, builds nothing.

Since 0.3.0 the GPUI app is the shipped WhatNext: crate
gpui-app builds the `whatnext` binary, is a default workspace
member, and every release leg builds it with the whatsapp
feature. The egui crate stays in the workspace for reference
as `whatnext-egui`, outside the default members and outside
every release build. This checker pins that post-promotion
contract so the swap cannot drift or silently revert:

  1. Binary names and default members, as above; exactly one
     crate builds the product name.
  2. Packaging. Every shipping packaging surface names the
     `whatnext` binary and never a rehearsal or egui name,
     and the Arch build compiles gpui-app with whatsapp.
  3. Updater asset contract. The asset names the updater
     resolves in crates/core/src/update.rs are published
     names in scripts/ci/release-assets.txt, and no two
     published names differ only in case: GitHub release
     asset names are unique case-insensitively, so a legacy
     `whatNext-*` alias beside its `whatnext-*` asset fails
     the publish. That includes `whatnext-linux-arm64`,
     the asset the updater resolves for (linux, aarch64).
  4. One release lane. build.yml builds gpui-app with the
     whatsapp feature on Linux arm64, Windows, and macOS,
     and its Linux x86_64 leg runs the PGO script, which
     builds the same crate and feature. The manual rehearsal
     workflow and the side-by-side rehearsal packaging are
     retired and must stay absent, so two lanes cannot drift.
  5. Rehearsal. scripts/release-rehearsal.sh builds gpui-app
     with whatsapp by default, accepts a named `--binary`,
     and records the staged binary source in its report.
  6. Docs status. README.md announces the egui to GPUI
     migration and crates/gpui/RELEASE.md states the fresh
     pairing limit, so the shipped claim and its known
     limits move together.
  7. Every dictionary license path the packaging surfaces
     name exists on the tree.

Exit code 0 means the contract holds as measured; the
summary line counts every check so a shrinking surface is
visible.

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

check(bin_name("crates/gpui/Cargo.toml") == "whatnext",
      "crates/gpui must build the whatnext binary")
check(bin_name("crates/app/Cargo.toml") == "whatnext-egui",
      "the retired egui crate must build whatnext-egui, so "
      "exactly one crate builds the product name")

root_toml = read("Cargo.toml")
m = re.search(r"default-members = \[(.*?)\]", root_toml, re.S)
defaults = re.findall(r'"([^"]+)"', m.group(1)) if m else []
check("crates/gpui" in defaults,
      "crates/gpui must be a default workspace member")
check("crates/app" not in defaults,
      "the retired egui crate must not be a default member")
check('"crates/app"' in root_toml and '"crates/gpui"' in root_toml,
      "both shells stay workspace members")

# --- 2. packaging surfaces ------------------------------------

PACKAGING = [
    ("packaging/whatnext.desktop", ["Exec=whatnext %u"]),
    ("packaging/windows/whatnext.iss",
     ['Source: "whatnext.exe"', "OutputBaseFilename=whatnext-Setup"]),
    ("packaging/macos/assemble-app.sh",
     ["Contents/MacOS/whatnext"]),
    ("packaging/macos/Info.plist",
     ["<key>CFBundleExecutable</key>", "<string>whatnext</string>"]),
    ("packaging/whatnext.spec", ["/usr/bin/whatnext"]),
    ("packaging/debian/build-deb.sh", ["usr/bin/whatnext"]),
    ("packaging/arch/PKGBUILD",
     ["target/release/whatnext", "/usr/bin/whatnext",
      "cargo build --release --locked -p gpui-app "
      "--features whatsapp"]),
    ("scripts/ci/package-linux.sh",
     ["target/release/whatnext", "dist/whatnext-linux-x86_64"]),
    ("scripts/ci/package-appimage.sh",
     ["usr/bin/whatnext", "whatnext-linux-x86_64.AppImage"]),
    ("scripts/ci/package-windows.ps1",
     ["target/release/whatnext.exe", "dist/whatnext-Setup.exe"]),
]
for rel, needles in PACKAGING:
    text = read(rel)
    for needle in needles:
        check(needle in text, f"{rel} must contain {needle!r}")
    check("whatnext-gpui" not in text and "whatnext-egui" not in text,
          f"{rel} names a non-shipping binary")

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

lowered = [name.lower() for name in assets]
check(len(lowered) == len(set(lowered)),
      "release-assets.txt lists two names differing only in "
      "case, which GitHub refuses to publish together")
for name in assets:
    check(not name.startswith(("whatnext-gpui", "whatnext-egui")),
          f"release asset {name} uses a non-shipping name")

# --- 4. one release lane ---------------------------------------

build = read(".github/workflows/build.yml")
check("whatnext-linux-arm64" in build
      and "ubuntu-24.04-arm" in build,
      "build.yml must publish whatnext-linux-arm64 from an "
      "arm64 runner, the asset the updater resolves for "
      "(linux, aarch64)")
check(build.count("cargo build --locked --release -p gpui-app "
                  "--features whatsapp") == 3,
      "build.yml must build gpui-app with whatsapp on the "
      "Linux arm64, Windows, and macOS legs")
check("scripts/pgo-release-build.sh" in build,
      "build.yml Linux x86_64 leg must run the PGO script")
pgo = read("scripts/pgo-release-build.sh")
check("cargo build --locked --release -p gpui-app "
      "--features whatsapp" in pgo,
      "the PGO script must build gpui-app with whatsapp")
check("-p app" not in build and "-p app" not in pgo,
      "no release leg may build the retired egui crate")
check("whatnext-gpui" not in build and "whatnext-egui" not in build,
      "build.yml must stage only the whatnext name")

for rel in (".github/workflows/gpui-release.yml",
            "scripts/ci/package-gpui-linux.sh",
            "packaging/whatnext-gpui.desktop",
            "packaging/windows/whatnext-gpui.iss",
            "packaging/macos/assemble-gpui-app.sh",
            "packaging/macos/Info-gpui.plist"):
    check(not (ROOT / rel).exists(),
          f"{rel} is retired rehearsal packaging and must "
          "stay absent after promotion")

# --- 5. rehearsal ----------------------------------------------

rehearsal = read("scripts/release-rehearsal.sh")
for needle in ("--binary", "--dry-run", "Staged binary source",
               "cargo build --locked --release -p gpui-app "
               "--features whatsapp"):
    check(needle in rehearsal,
          f"release-rehearsal.sh must contain {needle!r}")
check("-p app" not in rehearsal,
      "release-rehearsal.sh must not build the egui crate")

# --- 6. docs status --------------------------------------------

readme = read("README.md")
check("GPUI" in readme and "egui" in readme,
      "README.md must announce the egui to GPUI migration")
release = read("crates/gpui/RELEASE.md")
check("fresh pairing" in release.lower(),
      "RELEASE.md must state the fresh pairing limit")
check("unsigned" in release.lower(),
      "RELEASE.md must state the unsigned packages limit")

# --- 7. dictionary license paths -------------------------------
# The dictionaries moved from crates/app to crates/spell once
# and every packaging script kept naming the old path, which
# broke each package build at the license copy step; pin the
# paths to the tree so that drift fails here instead of on a
# release runner.
for rel, _ in PACKAGING + [(".github/workflows/build.yml", [])]:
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
      f"{len(assets)} canonical assets; GPUI ships as "
      f"whatnext and nothing was built, staged, or published")
