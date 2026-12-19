# GPUI release contract and known limits

Status, stated plainly: since 0.3.0 the GPUI app ships. The
interface migrated from egui to GPUI, every installer and
release asset contains the GPUI build under the lowercase
`whatnext` name, and the egui shell is retired. The
migration shipped before parity is complete: work continues
after the release, and this file names what is still open
instead of claiming it is done. PARITY.md is the ledger for
surface and live items; FINAL-AUDIT.md is the closing audit
protocol for the open ones.

## What ships

- Binary name: `whatnext`, declared in
  `crates/gpui/Cargo.toml` (package `gpui-app`). The product
  display name is WhatNext; release asset names are
  lowercase `whatnext` based. No legacy `whatNext-*`
  aliases are published: GitHub release asset names are
  unique case-insensitively, so an alias differing only
  in case from its asset is refused at upload. The
  updater asset contract in `crates/core/src/update.rs`
  and `scripts/ci/release-assets.txt` names the
  lowercase set.
- `crates/gpui` is a default workspace member. The retired
  egui crate (`crates/app`, binary `whatnext-egui`) stays a
  workspace member for reference, outside the default
  members, and no release build compiles it. Exactly one
  crate builds the product name.
- The real WhatsApp session is behind the `whatsapp`
  feature, which also turns on `archive` (the encrypted
  chat archive and its search). A release-profile build
  without that feature is a demo and surface build: its
  default live launch refuses on the failed-start panel,
  and demo data stays behind the explicit `--demo` flag.
  No shipping binary is built without
  `--features whatsapp`, and the promotion checker pins
  that on every release leg.
- The tag workflow (`.github/workflows/build.yml`) is the
  one release lane. Linux x86_64 builds through the PGO
  script, Linux arm64, Windows, and macOS build
  `cargo build --locked --release -p gpui-app
  --features whatsapp`, then packaging, signed
  `SHA256SUMS`, and the GitHub Release. The manual
  rehearsal workflow and the side-by-side rehearsal
  packages retired at promotion and stay absent, so two
  lanes cannot drift apart; `scripts/check-ci-parity.sh`
  and `scripts/check-gpui-promotion.sh` pin the contract.
- Shipping packaging (`packaging/`, the desktop entry, the
  Windows installer, the macOS bundle, the RPM spec, the
  Debian and Arch packaging) names the `whatnext` binary,
  which the GPUI build now provides, so the formats carry
  over unchanged. The .deb Depends list is the egui-era
  list carried over, not yet re-measured against the GPUI
  binary.
- The release profile in the root `Cargo.toml` applies as
  written (size-optimised codegen, fat LTO, stripped). The
  per-crate opt-level 3 overrides name the shared hot
  crates; `gpui-app` has no override because no measurement
  on the GPUI binary justifies one yet. The PGO profile
  still trains on the shared store and core benches; it has
  not been re-measured end to end on the GPUI binary.

## Known limits

- Fresh pairing on upgrade. The GPUI app discovers only
  its own account slots, `gpui` and `gpui-<n>` under
  `accounts/`, and keeps its archive inside the slot. It
  does not adopt an egui session and does not read the
  egui archive: upgrading from an egui release means
  linking the account again with the QR code or pairing
  code on first launch. That is the documented upgrade
  path for 0.3.0, chosen over a silent half-migration;
  adopting egui data in place stays open work, and nobody
  should discover the re-pair by surprise because the
  README, the install guide, and the release notes all
  say it up front.
- Unsigned packages where no signing secrets are
  configured: no Authenticode on Windows (the SmartScreen
  prompt on first launch) and no macOS signing or
  notarization (the Gatekeeper bypass). The workflow
  signing steps stay gated on secrets and hard-fail on a
  half-configured set instead of degrading silently.
- Parity is not complete. Checked items, open items, and
  the desktop, light, and GPU variant gaps stand in
  PARITY.md and OWNER-CAPTURE.md; device proofs that no
  worker box can stand (GPU cadence on a named adapter,
  IME, microphone, tray, live call media) stand in
  DEVICE-TEST.md. A green release build proves the build
  and packaging legs only, not daily live use on every
  platform.
- The first GPUI tag still has to prove the four platform
  legs on the real binary end to end: tag build, published
  `SHA256SUMS` verified against the downloaded assets, and
  an update from the last egui release to the first GPUI
  release through the in-app updater.

## Build the release binary by hand

```sh
cargo build --locked --release -p gpui-app --features whatsapp
# binary: target/release/whatnext
#         target/release/whatnext.exe on Windows
```

A build that omits `--features whatsapp` must never be
handed out as a usable client, however it is labelled.
`scripts/release-rehearsal.sh` runs the stable-release flow
locally with a throwaway signing key, stopping before
anything real.
