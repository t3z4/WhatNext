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
  the egui shell has no Find Channels page.

## Doors with no wire behind them

Seven surfaces paint in the shell with no command the
pinned library can carry. Each was audited against the
typed facades, the 212 generated and retained MEX
operations, the app-state verbs, and the spam-report
flows at the pin, not assumed from the facade alone.
Near-miss operations are named so the next audit does
not re-litigate them. Every door states its reason up
front (a notice card, a disabled Save, or a refusal at
the row) instead of offering a flow that refuses at
the end, and no local stand-in pretends to be a server
write.

- **Payments.** The only payment MEX operations are
  `br_resolve_payment_account_link` (resolving a Brazil
  payment link code to an account) and
  `payments_passkey_has_credential` (whether a payments
  passkey exists; no variables, one `has_passkey` boolean
  back). Neither lists payment methods or history or adds
  a method, and no native payments row paints a passkey
  credential state, so wiring that read would invent a
  surface. The payments page stays unavailable with its
  reason stated.
- **Catalog write.** The business facade reads catalogs,
  collections, and orders and writes the profile; the
  catalog MEX operations are queries, plus
  `report_product`, which reports a product and edits
  nothing. Placing an order has a mutation,
  `biz_create_order`, but its `products` variable is an
  opaque string whose encoding no capture in the repo
  establishes; the sibling reads do not disclose it
  either (`biz_graph_ql_refresh_cart` takes an equally
  opaque `request` string, and `biz_query_order`, the
  read behind order details, only returns products as
  typed rows). No MEX operation updates an order status.
  Placing, accepting, and declining orders stay
  unavailable rather than guessed.
- **Away and greeting messages.** No facade, MEX
  operation, or app-state verb carries an automatic
  message; the quick-reply feature is manual replies
  only. The pages paint their reason and rest Save.
- **Broadcast list write.** No create, edit, delete, or
  send stands in the contract, and the app-state verbs
  name business broadcast campaigns, not list writes.
  Live lists read from the roster; the New broadcast
  row refuses at the tap. The demo applies writes
  locally, labelled as demo.
- **Channel report.** The newsletter facade has no
  report, and the spam-report flows cover group,
  message, contact, and status reports only.
  `fetch_newsletter_reports` reads reports and appeals
  against channels the account owns,
  `fetch_newsletter_enforcements` reads the
  enforcement standing of one owned channel, and
  `create_report_appeal` and
  `create_enforcement_appeal` appeal what already
  stands; none submits a report against another
  channel. The shapes confirm the direction:
  `fetch_newsletter_reports` takes only a locale and
  returns reports against owned channels, and
  `create_report_appeal` takes a `report_id` that must
  already exist. No native admin surface in the frozen
  reference paints those reports, so they stay unwired
  rather than given an invented page. The report page
  paints its reason and offers block, unfollow, and
  Close.
- **Account doors.** Two-step verification, change
  number, request account info, and delete account
  have no facade, MEX operation, IQ namespace, or
  app-state schema at the pin; the mobile
  registration code is the primary device's own and
  a linked device must not drive it. Two near misses
  stay named: `get_dsb_info` takes an undocumented
  `entity_id` and returns only a `reference_number`,
  which establishes neither that it requests the
  account report nor what entity a linked device would
  name, and `get_account_nonce` mints a nonce for some
  other flow and opens none of the four doors. Each
  row states its phone recourse. Security notifications are
  the exception that could be wired honestly: the
  library raises an identity-change event when a
  contact's key rotates, but the phone's switch
  never syncs to a linked device (its initial-sync
  protocol message has no library parser and no
  app-state schema carries it), so WhatNext owns a
  local switch, off at rest, and says the two stand
  apart. The own username reads through the MEX
  get-username facade; setting a username or its
  key stays unwired, following the library's own
  line that the server does not undo them.
- **Chat backup.** The retained MEX operations name a
  labyrinth backup (`create_labyrinth_backup` and its
  upload and epoch siblings), an encrypted-backup
  subsystem with no facade, key ceremony, or restore
  path in the library. Wiring the mutation alone would
  claim a backup nothing can restore, so the backup
  door states that chats stay in the encrypted archive
  on this device.

## Checking a feature against the library

Before building a surface, check the library docs for the
operation first: if the library does not expose it, the
feature matrix records that backing honestly and the UI
omits the surface instead of inventing one.
