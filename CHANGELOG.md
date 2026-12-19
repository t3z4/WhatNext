# Changelog

All notable changes to WhatNext are recorded here. The format
follows Keep a Changelog, and the project uses semantic
versioning.

## [Unreleased]

### Fixed

- Pairing by code no longer dead-ends when WhatsApp
  retires the outstanding code: the backend re-requests a
  fresh code for the same number (a bounded number of
  times per attempt) and says so visibly when it cannot,
  instead of leaving a dead code on screen. Session
  events that used to drop silently now land: a pushed
  reachout restriction, a status-audience change made on
  another device, the account's own name change, a
  contact's number change and About change, a business
  rename, the LID pairing a device-list stanza names,
  and the server's retirement deadline for this build

- Building on Windows no longer needs Perl, vcpkg, or an
  OpenSSL install: the SQLCipher crypto provider now runs
  over Windows CNG (bcrypt) behind the small OpenSSL API
  surface SQLCipher calls, instead of compiling a vendored
  OpenSSL whose Configure step required Strawberry Perl.
  Existing encrypted archives open unchanged, and database
  files stay interchangeable with the Linux and macOS builds.
  The provider also carries honest link stubs for the
  OpenSSL symbols the openssl-sys bindings reference but
  nothing calls, so the MSVC link resolves instead of
  failing with unresolved externals

- Session failures the protocol library reports only as
  events no longer vanish: a connect failure, a session
  replaced by another, a stream error (including the rate
  limit), and a client version the server no longer accepts
  now surface as a lost connection whose reason states
  whether a reconnect follows, and a pairing verification
  failure surfaces as a visible pairing error instead of
  leaving the scanned code on screen. Receipt kinds fold
  honestly: an inactive-device receipt counts as delivered,
  a sender receipt as sent, and a server-error receipt
  fails the named send instead of leaving it at one tick

- A message the server refuses after accepting the stanza
  for writing (a server nack) now fails visibly as a failed
  send instead of sitting at one tick forever: every queued
  chat send is registered under its protocol ID and the
  nack settles that exact send, once. Non-media chat sends
  also ride a two-minute budget like media's ten, so a
  silent connection cannot wedge a chat's send queue, a
  comment send to an invalid address answers with the typed
  send failure instead of a generic error that stranded its
  echo, and a read/played receipt or reaction naming an
  unparseable sender is refused out loud instead of being
  sent without its group participant

## [0.3.2] - 2026-12-19

### Fixed

- Pairing no longer spins forever when no QR payload
  arrives: a watchdog respawns the session after 35
  seconds without a payload, at most twice with
  backoff, then settles on the failed phase with a
  visible retry. An expired QR respawns a fresh
  pairing session under the same budget instead of
  ending the attempt, and a disconnect during pairing
  schedules the same respawn
- Logging out removes only the session store
  (`session.db` and its sidecars), verified gone
  before the fresh pairing starts; the archive and
  settings document are no longer deleted with it,
  and a store that cannot be cleared refuses visibly
  instead of pairing over a stale identity
- The connect screen no longer crops in fullscreen
  or short windows: height tiers compact the card,
  QR slot and padding below 820 and 680 points, the
  card caps at a share of the available height and
  scrolls inside itself, and toasts stand 20 points
  off the bottom edge with scroll reserve under the
  footer
- Windows: whatnext.exe now embeds the application
  icon and version metadata (ProductName and
  FileDescription WhatNext, CompanyName t3z4), and
  the release workflow verifies the icon resource
  and version fields before packaging

## [0.3.1] - 2026-12-19

### Fixed

- Windows: the 0.3.0 installer shipped an exe that imported
  `libcrypto-3-x64.dll` and `VCRUNTIME140.dll`, neither of
  which it bundled, so WhatNext failed to start on a clean
  Windows install. The Windows build now links OpenSSL and
  the C runtime statically, the exe imports Windows system
  DLLs only, and the release workflow verifies the import
  list before packaging
- Windows: a terminal window opened next to the app,
  because the GPUI entry point was a console-subsystem
  binary. Release builds are GUI-subsystem again, as the
  egui shell was

## [0.3.0] - 2026-12-19

### Changed

- The interface has migrated from egui to GPUI. The GPUI app
  is now the shipped WhatNext on Linux, Windows, and macOS,
  under the same lowercase `whatnext` binary and asset names,
  rebuilt surface by surface against the native WhatsApp
  reference behind the same backend and archive contracts
- The egui shell is retired: it stays in the tree as
  `whatnext-egui` for reference, outside the default build
  and outside every release package
- One release lane: the tag workflow builds the GPUI app
  with the real WhatsApp session on all four platforms, and
  the manual rehearsal workflow and side-by-side rehearsal
  packages are removed

### Known limits

- Upgrading needs a fresh pairing: the GPUI app keeps its
  own account slots and does not adopt an egui session or
  read the egui archive, so link the account again on first
  launch
- The migration ships before it is finished; remaining
  surface and platform work continues after this release,
  with the open items named in crates/gpui/RELEASE.md
- Packages are unsigned where no signing secrets are
  configured: Windows shows the SmartScreen prompt and
  macOS needs the Gatekeeper bypass on first launch

## [0.2.0] - 2026-12-10

### Added

- Headless agent test runner: named scenarios and a JSON
  repl drive the backend contract against the deterministic
  fake backend, with counts-only reports and no window
- Dev protocol test actions in debug builds: navigate,
  search, archive, send on demo or fake sessions, and
  assert state fields over a local file channel
- Live test harness safety: real-device pairing is opt-in,
  owner-present, and refuses numbers outside the owner-set
  allowlist, in an isolated account slot
- A fuller README screenshot gallery covering new chat,
  search, group info, the media gallery, the emoji
  picker, privacy, archived chats, and About

### Changed

- The country picker is a keyboard combobox: opening it
  focuses the search field, arrow keys move the
  highlighted match, and Enter picks it
- All-caps section labels carry overline tracking, and
  the search clear disc and password reveal eye answer
  on a wider hit target without moving their layout

- The Custom Theme radius scale slider wears the
  native track and thumb anatomy
- The frame failure surface retries from the shared
  primary button
- In-chat search shows its match count as plain text
  beside the step arrows, and the field width follows
  the count shown instead of a fixed reserve
- In-chat search marks the matched term inside visible
  bubbles and captions while the search strip is open
- Help and About links read as native accent actions
  at the row title size, without the toolkit underline
- The channel, list and about emoji popups answer the
  pointer like the composer emoji grid
- The business hours editor picks each day mode from
  the native menu and edits times in the shared field
- The event form steppers and calendar wear the native
  icon buttons, date row and selected-day disc
- The media gallery item menu wears the native context
  menu rows, with icons and a danger Delete row
- Update checks run in the background with toast results;
  the dialog is reserved for the update offer and restart
- Avatar glyphs are centered on their ink in the disc
- Album cards carry their caption and the last item's time
  and ticks, and media captions paint at the measured
  leading in display order
- Bubble labels (forwarded, edited, not sent, view-once
  receipts, pinned and kept strips) and the scroll to
  bottom button follow the interface language
- Rendering does less repeated work per frame: the chat
  list, message stream, selection, theme and label paths
  reuse shared tables instead of copying them each frame
- Attachment, call, link, error, and media notices now follow
  the app language in English and Indonesian
- Dialogs, menus and the toast share one scrim, hairline
  and pill anatomy that reads in both color schemes
- The location picker stacks its footer hint above the
  actions on narrow windows instead of squeezing them
- The search field keeps one exact height with or without a
  query, and the in-chat search uses the same field as the
  list panels
- Muted text and the light accent step up in contrast,
  reaching WCAG AA (4.5:1) for primary and secondary text
  on every surface, for faint text on the panel and
  incoming bubble, and for the accent on the panel, app
  ground and incoming bubble; faint text
  on the remaining tinted surfaces (3:1 floor) and the
  accent on the chat ground, search, chip and outgoing
  bubble (4:1 floor) remain below AA for small text

### Fixed

- In-chat search: Enter steps to older matches from the
  newest match typing lands on, and the current match
  keeps its message when the conversation changes under
  the same query

- Indonesian copy addresses the user as Anda throughout, with
  Pengaturan for Settings and a distinct log-out label
- English copy uses one spelling for Favorites and the
  ellipsis character in progress messages

## [0.1.0] - 2026-12-09

The first public release of WhatNext, an unofficial WhatsApp
client for desktop, written in Rust. WhatNext is not
affiliated with WhatsApp or Meta.

### Added

- Chats, groups, communities, and the channels you follow
  and own, with archive, favorites, lists, labels, starred
  and locked chats
- Status: post text, photo and video with a full-screen
  composer, view, reply, and react, with privacy and
  exclusion pickers
- Voice and video calls, voice notes, media, documents,
  stickers, polls, reactions, replies, and forwards
- Location sharing with an OpenStreetMap map pin and place
  search; tiles and search happen only while the picker is
  open, with attribution on the map
- Multiple accounts: add an account without touching the
  one already linked, and switch from the profile menu
- A demo session behind a quiet entry on the link screen:
  sample chats with no pairing, marked as demo
- Complete English and Indonesian interface languages
  (1,314 strings each), using WhatsApp's own Indonesian
  wording, with an App language choice in Advanced
  settings that applies live
- Dark and light themes, chat wallpaper, and an opt-in
  Custom Theme that is off by default, so the default
  appearance matches WhatsApp native
- Profile, privacy, notification, and business
  information settings in their native places, with
  WhatNext's own settings (renderer, resolution quality,
  animations, debug, app lock) in Advanced settings
- App lock: a local code gates the window at launch and
  from the account menu. It is a casual-access gate on
  this device, not encryption, and the settings copy
  says so
- Bug center with diagnostic bundles and exact-origin
  error notices
- Packages for Windows, macOS, Debian, Fedora, and
  AppImage, plus an Arch Linux PKGBUILD that builds from
  source

### Fixed

- Update check: one loading indicator per surface, the
  update dialog content stays visible while it opens, and
  a failed update worker reports the failure instead of
  closing the app
- Menus, popups, and dialogs carry a readable edge border
  in light and dark themes
- Modal dialogs receive clicks again; the dim backdrop no
  longer sits over the card
- Channel profile photos load in the channel list, chat
  list, and conversation header
- Statuses that already exist when the session links
  appear in the Status feed
- The Status, Channels, and Communities destination panes
  and the Share status pane carry WhatsApp's own plain
  gray filled glyphs, replacing generated green
  illustrations where WhatsApp has the original; the
  Channels panel gains an empty state in the same anatomy
- Default avatar glyphs fill their disc at native scale,
  and photo avatars center-crop instead of squeezing
- The Communities empty-state glyph paints at its measured
  width instead of overflowing its slot, and the Lists
  intro illustration keeps its native aspect
- The outgoing sticker timestamp pill wears the outgoing
  bubble color
- Reset to native sits in a card row like the other
  settings actions
- Loading waits use the shared timed-wake spinner, so a
  slow fetch no longer repaints the whole window at
  display rate
