# whatsapp-rust integration notes

WhatNext's live mode is built on
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust),
pinned to a reviewed git revision in
`crates/backend/Cargo.toml` (pre-1.0 library: the pin is
bumped deliberately, never floated). This page records how
the integration follows the library's documented guidance
([docs](https://whatsapp-rust.jlucaso.com/introduction),
[Client API](https://whatsapp-rust.jlucaso.com/api/client))
and where WhatNext deliberately differs. It is the public
record for contributors; per-feature status lives in
[FEATURE-MATRIX.md](FEATURE-MATRIX.md).

## Adopted from the documented guidance

- **Bot builder, ordered bounded events.** The session is a
  `Bot` with `EventDelivery::Ordered { capacity: 4096 }`
  instead of the concurrent default, so receipts cannot
  overtake the message upserts they refer to. Overflow is
  lossy by the library's documented contract; the capacity
  is headroom for reconnect bursts, not a guarantee.
- **Device props override.** Pairing presents the app name
  in the phone's Linked devices list through the documented
  `DevicePropsOverride`, instead of the library defaults.
- **Subscribed channels from the library.** Followed and
  owned channels come from `newsletter().list_subscribed()`
  on connect, which also renames channels from their
  newsletter metadata.
- **Graceful shutdown flush.** Exit runs the library's
  shutdown with a bounded budget so the device snapshot,
  buffered receipts, and message secrets flush; a dead
  connection cannot hold exit hostage.
- **Saver policy left at the Bot default.** No
  `ClientOptions` literal is constructed and
  `with_client_options` is not called, so the documented
  30-second periodic saver stays in effect. Applying
  `ClientOptions::default()` would silently disable it.
- **Storage through the documented hooks.** The session
  store is the library's SQLite backend; the app keys it
  through the connection-init hook the library provides.
- **Calls assembled from opt-in features.** Voice and video
  use the library's MLow and relay features; capture,
  playout, and H.264 stay with the app, as the library's
  codec-neutral design intends.
- **Passkey linking** uses the library's passkey feature
  behind the app's own ceremony UI.

## Deliberate differences

These are intentional. Changing any of them is a design
decision, not a bug fix.

- **No inbound durability or history-capture hook.** The
  library offers opt-in hooks that defer transport and
  history receipts until the host commits. WhatNext does
  not register them: inbound handling stays at-most-once at
  the protocol layer, and durability comes from the app's
  own archive, written through on every upsert and loaded
  at start. Registering the hooks would change receipt
  timing for every message and history chunk, so it needs
  its own evaluation against the archive's write path.
- **No retry or history-sync admission policy.** Admission
  hooks can reject work before it queues. WhatNext accepts
  the default path and bounds work in its own queues
  (ordered event mailbox, per-chat send queues, history
  page size and timeouts).
- **Connected callback instead of `wait_for_session_ready`.**
  Session readiness is observed through the Bot's
  connected callback and the event stream; fetches that
  need a live session run as their own tasks so they never
  stall ordered delivery.
- **Pause is not used.** The app has no background-pause
  state: a session is connected, reconnecting under the
  library's supervision, or shut down. Shutdown is final,
  per the library contract, and a new session builds a new
  client.
- **Observability is app-owned.** The library's opt-in
  tracing spans, metrics facade, and WAM telemetry are not
  enabled. WhatNext logs through its own redacted tracing
  setup and reports errors through its bug center, so no
  telemetry leaves the machine by default.
- **No native plugins.** Features are compiled-in crates
  (`crates/features/`), not build-time plugins behind the
  library's `plugins` feature.
- **Codegen defaults.** Protobuf codegen flags stay at the
  library defaults for the pinned revision.
- **Own archive beside the session store.** The library's
  optional chat-store crate is not used; chats and messages
  live in the app's own encrypted SQLite archive
  (`crates/store/`), separate from protocol state.
- **Some surfaces are read through raw MEX requests.**
  Where the typed facade drops data the UI needs (for
  example numeric follower counts from `fetch_newsletter`),
  or has no typed facade for the operation (the business
  category directory through `biz_get_categories_v2`), the
  backend issues the operation through the library's raw
  request path and parses the reply itself. Each such site
  is commented in `crates/backend/src/whatsapp/`. The
  channel directory is one of these surfaces: the
  newsletter facade has no directory method, so the
  backend issues `fetch_newsletter_directory_list` (or
  `fetch_newsletter_directory_search_results` while a
  search text stands) through the raw MEX path and parses
  the page itself, behind the contract's
  `FetchChannelDirectory` command. The input semantics
  (view, country codes, cursor) and the server response
  shapes are not yet verified live, the categories
  preview and recommended operations stay unused, and
  the egui shell has no Find Channels page. Business
  payments have no such path: of the library's 200
  generated MEX operations the only payment ones are
  `br_resolve_payment_account_link` (resolving a Brazil
  payment link code to an account) and
  `payments_passkey_has_credential` (whether a payments
  passkey exists), neither of which lists payment
  methods or history or adds a method, so the payments
  surface stays unavailable with its reason stated.

## Checking a feature against the library

Before building a surface, check the library docs for the
operation first: if the library does not expose it, the
feature matrix records that backing honestly and the UI
omits the surface instead of inventing one.
