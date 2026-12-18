# GPUI release path and egui replacement checklist

Status, stated plainly: the GPUI app is not shipped. The
installers and release assets contain the egui app (binary
`whatnext`, crate `app`), and that stays true until every
promotion item below is checked with evidence. This file is
the path to that day, not a claim that it has arrived.

## What exists today

- Binary name: `whatnext-gpui` (declared in
  `crates/gpui/Cargo.toml`). The product display name is
  WhatNext; release asset names stay lowercase `whatnext`
  based, as they are for the egui build.
- The crate is a workspace member but not a default member,
  so plain `cargo build` still builds only the shipping
  egui app. The GPUI app builds explicitly with
  `-p gpui-app`.
- The real WhatsApp session is behind the `whatsapp`
  feature, which also turns on `archive` (the encrypted
  chat archive and its search). A release-profile build
  without that feature is a demo and surface build: its
  default live launch refuses on the failed-start panel,
  and demo data stays behind the explicit `--demo` flag.
  No shipping GPUI binary may be built without
  `--features whatsapp`.
- The tag workflow (`.github/workflows/build.yml`) builds
  and publishes the egui app only: Linux through the PGO
  script, Windows and macOS with `cargo build --locked
  --release -p app`, then packaging, signed `SHA256SUMS`,
  and the GitHub Release. Nothing in it builds `gpui-app`.
- The manual workflow `.github/workflows/gpui-release.yml`
  is the rehearsal lane: `workflow_dispatch` only, never a
  tag, never a published release. It builds
  `whatnext-gpui` in the release profile with
  `--features whatsapp` on Linux x86_64, Linux arm64,
  Windows x86_64, and macOS arm64, verifies the binary
  name each job produced, and uploads each binary with a
  per-artifact
  `SHA256SUMS` as a workflow artifact. Artifacts from it
  are for verification, not distribution.
- The release profile in the root `Cargo.toml` applies to
  the GPUI crate as written (size-optimised codegen, fat
  LTO, stripped). The per-crate opt-level 3 overrides name
  the egui hot crates and `app`; `gpui-app` has no override
  because no measurement justifies one yet. Adding one is
  a measured change, not a checklist edit.
- Packaging (`packaging/`, the desktop entry, the Windows
  installer, the macOS bundle, the updater asset names in
  `crates/core/src/update.rs`) all name the egui binary
  and its assets. None of it packages `whatnext-gpui`.

## Build the release candidate by hand

```sh
cargo build --locked --release -p gpui-app --features whatsapp
# binary: target/release/whatnext-gpui
#         target/release/whatnext-gpui.exe on Windows
```

A build that omits `--features whatsapp` must never be
handed out as a usable client, however it is labelled.

## Promotion inventory, measured on the tree (batch 124)

These are the concrete surfaces the checklist below has
to move, named so the promotion change set cannot miss
one quietly. Nothing here is done.

- Account and archive migration is the sharpest gap.
  The egui app stores its first account in the
  historical `default` slot with its archive at the
  top-level `archive.db` in the data directory, and
  added accounts under `accounts/<id>/` with their own
  `archive.db`. The GPUI app only discovers its own
  slots, `gpui` and `gpui-<n>` under `accounts/`
  (`is_gpui_slot` in `crates/gpui/src/backend.rs`), and
  keeps its archive inside the slot. As the tree
  stands, a promoted GPUI build does not adopt an egui
  session: the user pairs again and the egui archive
  is not read. Promotion needs an explicit decision,
  adopt the egui slots and archive in place, copy
  them into GPUI slots, or document a fresh pairing,
  plus a tested upgrade from a real egui data
  directory for whichever path is chosen. That
  decision belongs to the owner; this file records
  that it is still open.
- Packaging names the egui binary everywhere:
  `packaging/whatnext.desktop` (`Exec=whatnext`),
  `packaging/windows/whatnext.iss` (stages
  `whatnext.exe`, output `whatnext-Setup`),
  `packaging/macos/` (bundle assembly and DMG),
  `packaging/whatnext.spec` and the Debian tree, and
  `scripts/ci/package-linux.sh` with
  `package-appimage.sh` and `package-windows.ps1`.
  All of it keeps working unchanged only if the GPUI
  binary takes the `whatnext` name; any other name
  means editing every one of these.
- Updater continuity is an asset-name contract.
  `scripts/ci/release-assets.txt` is the canonical
  publish order: `install.sh`, the Linux x86_64 binary,
  RPM, .deb and AppImage, the Linux arm64 binary
  (`whatnext-linux-arm64`, built by the linux-arm64 job
  in build.yml on an arm64 runner), `whatnext-Setup.exe`,
  the macOS binary and DMG, then the legacy `whatNext-*`
  aliases that clients at 0.2.0 and older look up.
  `crates/core/src/update.rs` resolves the same
  lowercase names per platform, including
  (linux, aarch64) to `whatnext-linux-arm64`, so every
  name the updater can resolve is a published name. Promotion must keep
  every name byte-identical or installed clients stop
  seeing updates, and the legacy aliases stay until
  their retirement is its own decision.
- The rehearsal lane rehearses the egui release by
  default. `scripts/release-rehearsal.sh` builds
  `-p app`, stages the canonical asset set, signs
  `SHA256SUMS` with a throwaway key, verifies the 88
  character / 64 byte signature shape and the
  installer verification path, and runs tamper and
  wrong-key negative controls. Naming the GPUI binary
  (`--binary target/release/whatnext-gpui`) stages it
  under the canonical `whatnext-*` host asset with the
  staged source recorded in the report, which is the
  promotion rehearsal path for the binary, signing,
  and updater legs. Its packaging leg still assumes
  the egui layout (`--package` refuses `--binary`),
  so GPUI packaging is not proven by a rehearsal
  today. The manual `gpui-release.yml` workflow
  proves the four platform builds and per-artifact
  checksums, nothing about packaging, signing, or
  the updater.
- `scripts/check-gpui-promotion.sh` is the measured
  dry run of this inventory: binary names and default
  members, every packaging surface naming `whatnext`
  and never `whatnext-gpui`, updater asset names
  against `release-assets.txt` including the legacy
  aliases, both release lanes, and the rehearsal
  contract. It builds and stages nothing and runs
  inside the CI parity check. The gap it once reported
  as a warning is closed: `whatnext-linux-arm64`, the
  asset the updater resolves for (linux, aarch64), is
  in the canonical publish list with its legacy alias
  and build.yml publishes it from its linux-arm64 job,
  and the checker now fails if any updater-resolved
  name leaves the publish list. Promotion keeps that
  name byte-identical like the rest.

## Promotion checklist: replacing egui

Promotion is one deliberate change set, ordered so no step
ships a half-swapped product. Nothing here is done until
its evidence exists; PARITY.md is the ledger for the
surface and live items.

Daily use first:

- [ ] Core surfaces proven 1:1 against the native
      reference at the same framing, per PARITY.md, not
      by internal capture alone.
- [ ] Live daily chat on a linked account without falling
      back to egui: pairing, roster, send and receive
      text and media, receipts, presence and typing,
      reconnect, and session persistence across restart.
- [ ] No mock or dummy data on the main path: default
      launch is the live shell, demo only behind
      `--demo`.
- [ ] Real GPU window proof (frame time on a named
      adapter) plus Windows and macOS runs, not only
      headless capture.

Then the release swap, in one change set:

- [ ] Rename the GPUI binary to `whatnext` and retire or
      rename the egui binary so exactly one crate builds
      the product name; update
      `scripts/ci/verify-binary-name.sh` expectations if
      the crate it checks changes.
- [ ] Make `crates/gpui` a default workspace member and
      remove the egui crate from the default set, or
      delete it, in the same change.
- [ ] Point every release build at the GPUI crate with
      `--features whatsapp`: the Linux PGO script
      (`scripts/pgo-release-build.sh`, retrained and
      re-measured for the GPUI binary), the Windows and
      macOS jobs in `.github/workflows/build.yml`, and
      `scripts/release-rehearsal.sh`.
- [ ] Retire `.github/workflows/gpui-release.yml` or fold
      its checks into the tag workflow; two release lanes
      must not drift apart.
- [ ] Packaging verified against the GPUI binary: Linux
      binary, RPM, .deb, and AppImage, the Windows
      installer, the macOS binary and .app bundle and
      DMG, the desktop entry, icons, and license texts.
- [ ] Updater continuity: asset names stay the lowercase
      `whatnext-*` names installed clients look up
      (including the legacy aliases while they are still
      staged), and an update from the last egui release
      to the first GPUI release is proven end to end.
- [ ] Account and archive migration: the GPUI account
      slot and encrypted archive either adopt the egui
      session and data or the upgrade path is documented
      and tested, so nobody re-pairs or loses history by
      surprise.
- [ ] Docs in the same change: README status, this file,
      `crates/gpui/README.md`, install and development
      docs, and the release notes say GPUI ships, with
      known limits named.
- [ ] Release rehearsal passes on the GPUI binary, then
      a version tag builds all four platforms and the
      published `SHA256SUMS` verifies against the
      downloaded assets.

Until the last box is checked, the honest sentence is the
one in the README: the GPUI rewrite is not shipped yet and
is not what the installers contain.
