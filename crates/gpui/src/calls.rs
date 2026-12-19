//! Calls surfaces for the GPUI rewrite, sliced in the
//! WhatsApp native anatomy the settled egui shell already
//! carries (`crates/app/src/panels/calls*.rs` for the panel,
//! `crates/app/src/call_ui.rs` plus its overlay parts for the
//! stage): the 440pt Calls panel (title, kebab with the two
//! call-link doors, the green new-call circle, the search
//! pill, a Favorites section collapsed to three rows over a
//! green outline See all pill, then Recent with grouped
//! rows), the full Favorites page, the portrait slice (big
//! title, search icon unfolding the pill, the All / Missed
//! chip strip, the New call pill), the new-call picker, the
//! call-a-number dialpad dialog, the create and join
//! call-link dialogs with the send-link picker behind them,
//! one peer's history detail page, and the full-window call
//! stage: incoming prompt, outgoing ringing, connecting,
//! the active video grid with the local preview, roster,
//! waiting room, reactions, and the unlabeled control discs
//! (mute, speaker, camera, end, plus hand and add-people on
//! group calls).
//!
//! Discipline, following `media`, `business` and
//! `settings_deep`: pure state the caller entity owns
//! ([`CallsState`], including the one live call), caller
//! data in [`CallsProps`], stateless render helpers that
//! build a fresh element tree each frame, and one
//! [`CallsAction`] per tap through a plain function pointer
//! wired with `Context::listener`. [`CallsState::apply`]
//! settles what this module can settle itself (navigation,
//! search focus, filters, dialpad keys, picker selection,
//! link-kind and approval choices, optimistic control
//! flips) and returns `false` for what only the caller can
//! run (placing or answering a call, backend lookups, link
//! creation and preview, clipboard, sends, deletes), so no
//! tap is silently swallowed. Two cases deserve care:
//!
//! * An optimistic control flip settles the display here
//!   and still returns `false`: the caller sends it, then
//!   settles or fails the queued backup through
//!   [`ActiveCall::settle_control`] /
//!   [`ActiveCall::fail_control`], the egui shell's
//!   per-kind queue discipline.
//! * A guarded submit (link create, link preview, dial
//!   lookup, accept / decline / end while one is already
//!   pending) returns `true` when the guard itself ate the
//!   tap, so a double tap never double-sends.
//!
//! Text entry belongs to the caller's text field: search
//! pills and link fields paint the caller's value and ask
//! for focus with [`CallsAction::FocusField`], they never
//! edit. The dialpad is the one exception, because its
//! keys are buttons this module owns; a pasted number still
//! arrives through the caller writing
//! [`DialState::number`].
//!
//! Wording ports the settled locale catalogs
//! (`crates/app/locales/calls.toml` and its Indonesian
//! twin, plus the handful of shared keys the panel reads).
//! Keys the central i18n catalog already carries resolve
//! through [`crate::i18n`]; the rest are copied verbatim
//! into the local tables below until the catalog grows,
//! never re-translated here. Row order, grouping (same
//! peer, kind, direction and outcome fold into one counted
//! row), the missed subtitle (red Missed label, then the
//! day, relative inside the past week and the calendar
//! date beyond it, never a date at the title line), search matching
//! (name, leading `@`, phone digits), the favorites rule
//! (favorite, unlocked, not a channel), the picker rule
//! (row tap selects, trailing discs dial, Enter dials
//! voice) and the dialpad rules (leading `+` only, fifteen
//! digit ceiling, seven to fifteen to submit) all port the
//! egui surfaces rule for rule.
//!
//! No fake final data anywhere: history, contacts,
//! participants and video frames are caller-supplied, an
//! empty log renders its native empty state with the three
//! action tiles, a fetch in flight renders loading rows
//! and never the empty text, a failure says so with its
//! retry, and a participant with no frame keeps the avatar
//! tile. Favorite, picker and detail rows always carry the
//! video action beside the voice action, the native row
//! anatomy; [`CallsProps::camera_available`] gates only the
//! in-call stage camera disc, and a video tap the caller
//! cannot serve stops honestly there, never as a fake call.
//!
//! Theme, icons, i18n and a11y ride the shared facades:
//! every color is a [`Theme`] token (the only raw values
//! are the stage's white-on-video caption ink, which sits
//! on caller video, not on a themed surface), every glyph
//! is an [`Icon`] through `icons::element` (selected means
//! filled, resting means outline), every string resolves
//! through the locale, and every control carries an
//! [`crate::a11y`] node (toggle discs announce their
//! pressed state, chips and radios their selected state,
//! rows their position in the set). Hit targets keep the
//! 40pt floor even where the painted disc is smaller.
//!
//! Wiring: `lib.rs` declares the module and the shell
//! holds the state beside the model, feeds it backend
//! events, renders it in place of the old generic Calls
//! panel, and runs its actions against the backend.
//!
//! UNVERIFIED, stated plainly: pixel parity on a real
//! GPU window and the Material glyph family resolution the
//! icons module already flags, and the stage grid
//! against native. The history detail page has
//! no egui counterpart (the egui row click calls back and
//! the opened chat carries the info); it follows the
//! native phone call-info anatomy instead: a Call info
//! header over the identity, voice / video / message
//! actions, then that peer's entries newest first, or
//! the honest no-calls line when the peer has none.
//! That page is UNVERIFIED against a native frame. The
//! in-call discs carry no hover text yet (the egui stage
//! paints the label on hover); their labels stand in the
//! a11y nodes alone until a tooltip seat exists, and no
//! screen-share or switch-camera disc is drawn, because
//! no backend send stands behind either: an unavailable
//! control is absent, never a disc that eats its tap.

use std::time::{Duration, Instant};

use std::rc::Rc;

use gpui::{
    div, img, prelude::*, px, uniform_list, AnyElement, Context, Div, FontWeight, ImageSource,
    ObjectFit, Stateful, StyledImage,
};

use crate::a11y;
use crate::i18n::{self, Locale};
use crate::icons::{self, Icon};
use crate::primitives::contains_lowercased;
use crate::theme::{Color, Theme};

// ----------------------------------------------------------------
// Geometry
// ----------------------------------------------------------------

/// Panel width in points: the native list width
/// (`Layout::chat_list`), the panel these pages replace.
/// The caller places the panel; this module never positions
/// itself.
pub const WIDTH: f32 = 440.0;

/// The painted panel width for a caller width: the
/// native panel measure, yielding to a narrower
/// portrait pane instead of overflowing it, and
/// never past the native measure on a wide pane.
/// A non-finite caller width rests at the native
/// measure, the communities panel rule.
fn panel_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(0.0, WIDTH)
    } else {
        WIDTH
    }
}

/// The dialog card width inside a panel of `width`:
/// the native 392 pt card, yielding to the panel
/// with a 16 pt scrim margin on each side so a
/// narrow portrait pane never clips the card.
fn sheet_card_width(width: f32) -> f32 {
    (panel_width(width) - 32.0).clamp(0.0, 392.0)
}

/// History and favorite row height (the egui list row).
pub const ROW_H: f32 = 64.0;
/// Picker row height (the egui new-call picker).
pub const PICKER_ROW_H: f32 = 44.0;
/// Favorites rows shown before See all (egui
/// `FAVORITES_COLLAPSED`).
pub const FAVORITES_COLLAPSED: usize = 3;
/// Trailing call actions on a favorite row, in native
/// order: video beside voice, never voice alone.
pub const FAVORITE_CALL_KINDS: [CallKind; 2] = [CallKind::Video, CallKind::Voice];
/// In-call control disc diameter (egui `CALL_DISC`).
pub const DISC: f32 = 56.0;
/// Reaction disc diameter as painted (the egui reaction
/// seat); its hit seat keeps the 40pt floor below.
pub const REACTION_DISC: f32 = 36.0;
/// Reaction hit seat: the house touch-target floor,
/// wider than the painted disc it centers.
pub const REACTION_SEAT: f32 = 40.0;
/// Hover groups for the six reaction seats, one per
/// reaction, so the wash paints the disc inside the seat
/// the pointer stands on and never its square corners.
const REACTION_GROUPS: [&str; 6] = [
    "calls-reaction-0",
    "calls-reaction-1",
    "calls-reaction-2",
    "calls-reaction-3",
    "calls-reaction-4",
    "calls-reaction-5",
];
/// Stage identity avatar diameter (egui
/// `STAGE_AVATAR_RADIUS` doubled).
pub const STAGE_AVATAR: f32 = 96.0;
/// Widest the stage column grows (egui `STAGE_MAX_WIDTH`).
pub const STAGE_MAX_WIDTH: f32 = 720.0;
/// Empty-state action tile edge at full scale (the measured
/// 120pt tile; narrower panes shrink it, never clip it).
pub const TILE: f32 = 120.0;
/// The E.164 ceiling in digits: the dialpad stops taking
/// digits there, and a pasted number past it cannot submit.
pub const MAX_PHONE_DIGITS: usize = 15;
/// Roster rows painted before the more line (the egui
/// stage shows six).
pub const ROSTER_SHOWN: usize = 6;
/// Video tiles painted before the overflow tile. The grid
/// shape table covers up to this many; past it the last
/// tile counts the rest instead of shrinking every face.
pub const GRID_TILES: usize = 12;
/// The six call reactions, in the native order (egui
/// `REACTIONS`).
pub const REACTIONS: [&str; 6] =
    ["\u{1f44d}", "\u{2764}\u{fe0f}", "\u{1f602}", "\u{1f62e}", "\u{1f622}", "\u{1f64f}"];

// ----------------------------------------------------------------
// Strings
// ----------------------------------------------------------------

/// One interface string in `locale`: the central i18n catalog
/// first, then this module's verbatim catalog copies, then
/// the key itself (visible in development, never a panic),
/// the same contract as [`i18n::t`].
#[must_use]
pub fn s(key: &str, locale: Locale) -> &str {
    if let Some(value) = i18n::try_t(key, locale) {
        return value;
    }
    let table = match locale {
        Locale::En => EN,
        Locale::Id => ID,
    };
    lookup(table, key).or_else(|| lookup(EN, key)).unwrap_or(key)
}

fn lookup(table: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table.binary_search_by(|(candidate, _)| (*candidate).cmp(key)).ok().map(|i| table[i].1)
}

/// [`s`] with one named placeholder filled, the catalogs'
/// `{name}` form. A placeholder with no value supplied is
/// left standing, visible rather than silently dropped.
#[must_use]
pub fn sf(key: &str, locale: Locale, name: &str, value: &str) -> String {
    s(key, locale).replace(&format!("{{{name}}}"), value)
}

/// English copies from `crates/app/locales/`, for the keys
/// the central catalog has not copied yet, plus the detail
/// foot label the catalog has not grown. Sorted by key. When
/// the central catalog grows a key, delete the copy here; the parity
/// test below fails while a key lives in both places.
pub const EN: &[(&str, &str)] = &[
    ("call.admit", "Admit"),
    ("call.answered_elsewhere", "Answered on another device"),
    ("call.camera_preview_waiting", "Waiting for camera preview\u{2026}"),
    ("call.copy_link", "Copy link"),
    ("call.create_link", "Create a call link"),
    ("call.declined_elsewhere", "Declined on another device"),
    ("call.deny", "Deny"),
    ("call.ended", "Call ended"),
    ("call.everyone_here", "Everyone in the group is already in this call."),
    ("call.incoming", "Incoming call"),
    ("call.incoming_group", "Incoming group call"),
    ("call.incoming_video", "Incoming video call"),
    ("call.incoming_voice", "Incoming voice call"),
    ("call.is_sharing_screen", "is sharing their screen"),
    ("call.join_call", "Join call"),
    ("call.join_link", "Join with a link"),
    ("call.link_created_note", "Anyone with this link can ask to join the call."),
    ("call.link_error_empty", "Paste a call link first."),
    ("call.link_error_failed", "This call link couldn't be opened. Check the link and try again."),
    ("call.link_kind_audio", "Voice call link"),
    ("call.link_kind_video", "Video call link"),
    ("call.link_paste_hint", "Paste a call link"),
    ("call.link_resolving", "Checking link\u{2026}"),
    ("call.link_title", "Call link"),
    ("call.link_waiting_note", "The host will need to let you in."),
    ("call.live_mode_only", "Calls work in live mode and test mode, not in the offline demo."),
    ("call.lower_hand", "Lower hand"),
    ("call.more_people", "more"),
    ("call.open_chat_first", "Open a real chat to start a call."),
    ("call.raise_hand", "Raise hand"),
    ("call.require_approval", "Require approval to join"),
    ("call.ringing", "Ringing\u{2026}"),
    ("call.send_link_via_whatsapp", "Send link via WhatsApp"),
    ("call.share_link", "Share link"),
    ("call.speaker", "Speaker"),
    ("call.unknown_caller", "No caller ID"),
    ("call.video", "Video"),
    ("call.video_waiting", "Waiting for video\u{2026}"),
    ("call.waiting_for_host", "Waiting for the host to let you in\u{2026}"),
    ("call.waiting_room", "Waiting room"),
    ("calls.clear_history", "Delete call history?"),
    ("calls.clear_history_action", "Delete call history"),
    ("calls.clear_history_body", "This peer's calls will be removed from your call history."),
    ("calls.history_detail", "Call info"),
    ("calls.no_match", "No calls match this filter."),
    ("calls.picker_empty", "No contacts match this search."),
    ("chats.checking_number", "Checking the number..."),
    ("chats.enter_phone_start", "Enter a phone number to start a chat"),
    ("e2ee.calls_prefix", "Your personal calls are "),
    ("e2ee.phrase", "end-to-end encrypted"),
    ("empty.calls_dial", "Call a number"),
    ("empty.calls_link", "New call link"),
    ("empty.calls_start", "Start a call"),
];

/// Indonesian copies from `crates/app/locales/id/`, the
/// same keys in the same order.
pub const ID: &[(&str, &str)] = &[
    ("call.admit", "Izinkan masuk"),
    ("call.answered_elsewhere", "Dijawab di perangkat lain"),
    ("call.camera_preview_waiting", "Menunggu pratinjau kamera\u{2026}"),
    ("call.copy_link", "Salin tautan"),
    ("call.create_link", "Buat tautan panggilan"),
    ("call.declined_elsewhere", "Ditolak di perangkat lain"),
    ("call.deny", "Tolak"),
    ("call.ended", "Panggilan berakhir"),
    ("call.everyone_here", "Semua orang dalam grup sudah ada dalam panggilan ini."),
    ("call.incoming", "Panggilan masuk"),
    ("call.incoming_group", "Panggilan grup masuk"),
    ("call.incoming_video", "Panggilan video masuk"),
    ("call.incoming_voice", "Panggilan suara masuk"),
    ("call.is_sharing_screen", "sedang membagikan layarnya"),
    ("call.join_call", "Gabung panggilan"),
    ("call.join_link", "Gabung dengan tautan"),
    (
        "call.link_created_note",
        "Siapa pun yang memiliki tautan ini dapat meminta untuk bergabung dalam panggilan.",
    ),
    ("call.link_error_empty", "Tempel tautan panggilan terlebih dahulu."),
    (
        "call.link_error_failed",
        "Tautan panggilan ini tidak dapat dibuka. Periksa tautannya dan coba lagi.",
    ),
    ("call.link_kind_audio", "Tautan panggilan suara"),
    ("call.link_kind_video", "Tautan panggilan video"),
    ("call.link_paste_hint", "Tempel tautan panggilan"),
    ("call.link_resolving", "Memeriksa tautan\u{2026}"),
    ("call.link_title", "Tautan panggilan"),
    ("call.link_waiting_note", "Penyelenggara perlu mengizinkan Anda masuk."),
    (
        "call.live_mode_only",
        "Panggilan hanya berfungsi dalam mode live dan mode pengujian, bukan dalam demo offline.",
    ),
    ("call.lower_hand", "Turunkan tangan"),
    ("call.more_people", "lainnya"),
    ("call.open_chat_first", "Buka chat sebenarnya untuk memulai panggilan."),
    ("call.raise_hand", "Angkat tangan"),
    ("call.require_approval", "Perlu persetujuan untuk bergabung"),
    ("call.ringing", "Berdering\u{2026}"),
    ("call.send_link_via_whatsapp", "Kirim tautan via WhatsApp"),
    ("call.share_link", "Bagikan tautan"),
    ("call.speaker", "Speaker"),
    ("call.unknown_caller", "Tidak ada ID penelepon"),
    ("call.video", "Video"),
    ("call.video_waiting", "Menunggu video\u{2026}"),
    ("call.waiting_for_host", "Menunggu penyelenggara mengizinkan Anda masuk\u{2026}"),
    ("call.waiting_room", "Ruang tunggu"),
    ("calls.clear_history", "Hapus riwayat panggilan?"),
    ("calls.clear_history_action", "Hapus riwayat panggilan"),
    (
        "calls.clear_history_body",
        "Panggilan dari kontak ini akan dihapus dari riwayat panggilan Anda.",
    ),
    ("calls.history_detail", "Info panggilan"),
    ("calls.no_match", "Tidak ada panggilan yang cocok dengan filter ini."),
    ("calls.picker_empty", "Tidak ada kontak yang cocok dengan pencarian ini."),
    ("chats.checking_number", "Memeriksa nomor..."),
    ("chats.enter_phone_start", "Masukkan nomor telepon untuk memulai chat"),
    ("e2ee.calls_prefix", "Panggilan pribadi Anda "),
    ("e2ee.phrase", "terenkripsi secara end-to-end"),
    ("empty.calls_dial", "Telepon nomor"),
    ("empty.calls_link", "Tautan panggilan baru"),
    ("empty.calls_start", "Mulai panggilan"),
];

// ----------------------------------------------------------------
// Core types
// ----------------------------------------------------------------

/// Which kind of call an entry, a link or a tap names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CallKind {
    /// Voice only.
    #[default]
    Voice,
    /// Voice and video.
    Video,
}

impl CallKind {
    /// Whether this kind carries video.
    #[must_use]
    pub const fn is_video(self) -> bool {
        matches!(self, Self::Video)
    }

    /// The kind a video flag names, the backend's spelling.
    #[must_use]
    pub const fn from_video(video: bool) -> Self {
        if video {
            Self::Video
        } else {
            Self::Voice
        }
    }

    /// The trailing action glyph: camera for video, handset
    /// for voice, so the action restarts the recorded kind.
    #[must_use]
    pub const fn icon(self) -> Icon {
        match self {
            Self::Voice => Icon::Phone,
            Self::Video => Icon::Video,
        }
    }

    /// Locale key naming a call of this kind.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Voice => "calls.voice",
            Self::Video => "calls.video",
        }
    }
}

/// Who placed a history entry. Missed is not a direction:
/// an incoming call can be missed, and the outcome rides
/// beside the direction exactly as the egui log carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// The peer called here.
    Incoming,
    /// This device called the peer.
    Outgoing,
}

/// One call-history record, caller-supplied newest first.
/// The panel never invents an entry; a peer the roster no
/// longer carries keeps `peer_name: None` and paints the
/// no-caller-ID line, never a raw address as a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Stable record id, unique in the log.
    pub id: String,
    /// The peer chat's id, the grouping and detail key.
    pub peer_id: String,
    /// Display name, when the roster still carries the peer.
    pub peer_name: Option<String>,
    /// The peer chat's avatar tint seed, so the history
    /// disc wears the chat list tint for that peer.
    pub peer_avatar_seed: u8,
    /// Phone address for search matching, when known. A
    /// saved contact's name carries no digits, so without
    /// this its number could never match the search hint.
    pub address: Option<String>,
    /// Voice or video.
    pub kind: CallKind,
    /// Who placed it.
    pub direction: Direction,
    /// It rang here and nobody answered (incoming only in
    /// practice; the flag is what paints, as in egui).
    pub missed: bool,
    /// Unix second it started.
    pub started_at: i64,
    /// Talk seconds; zero for a call that never connected.
    pub duration_secs: u32,
    /// A group call: the peer is the group.
    pub group: bool,
}

impl HistoryEntry {
    /// The name line: the peer's name, or the no-caller-ID
    /// wording. A blank name is no name.
    #[must_use]
    pub fn display_name(&self, locale: Locale) -> &str {
        match self.peer_name.as_deref() {
            Some(name) if !name.trim().is_empty() => name,
            _ => s("call.unknown_caller", locale),
        }
    }

    /// Direction glyph: missed whatever its direction, else
    /// the made / received glyphs for connected calls.
    #[must_use]
    pub const fn direction_icon(&self) -> Icon {
        if self.missed {
            Icon::CallMissed
        } else if matches!(self.direction, Direction::Outgoing) {
            Icon::CallMade
        } else {
            Icon::CallReceived
        }
    }
}

/// One roster contact the favorites section, the picker and
/// the send-link list draw from.
#[derive(Clone)]
pub struct Contact {
    /// Stable chat id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Phone address for search matching, when known.
    pub address: Option<String>,
    /// About or member-summary line, when the caller has
    /// one; the picker paints the name alone without it.
    pub subtitle: Option<String>,
    /// A favorite chat: the Favorites section's roster.
    pub favorite: bool,
    /// A locked chat: never a favorite row, the egui rule.
    pub locked: bool,
    /// A group: calling it is a group call.
    pub group: bool,
    /// A channel: never a favorite row, the egui rule.
    pub channel: bool,
    /// The chat's avatar tint seed, so the default form
    /// wears the chat list tint for that identity.
    pub avatar_seed: u8,
    /// Profile photo once the caller fetched its bytes;
    /// `None` keeps the native default form, never a fake photo.
    pub avatar: Option<ImageSource>,
    /// The roster chat's picture fetch stands in
    /// flight: no photo yet paints the loading disc,
    /// never the silhouette standing in.
    pub avatar_loading: bool,
}

impl std::fmt::Debug for Contact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Contact")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("favorite", &self.favorite)
            .field("group", &self.group)
            .finish_non_exhaustive()
    }
}

/// Where the history load stands. Content already on screen
/// wins over every later failure; a fetch in flight reads
/// as loading and never as the empty text; a failure with
/// nothing to show says so with its retry. The catalog
/// honesty rule, applied to the log.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LoadState {
    /// Loaded; the list in props is the truth, empty or not.
    #[default]
    Ready,
    /// A fetch is in flight.
    Loading,
    /// The fetch failed, in user words.
    Failed(String),
}

/// The All / Missed filter. The chip strip is the portrait
/// slice's own; the wide panel carries no chips (N20), but
/// the state is shared so rotating keeps the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CallFilter {
    /// Every entry.
    #[default]
    All,
    /// Missed entries only; the Favorites section hides,
    /// because it is not part of the log.
    Missed,
}

impl CallFilter {
    /// Both chips in native order.
    pub const ALL: [Self; 2] = [Self::All, Self::Missed];

    /// Locale key naming the chip.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::All => "calls.all",
            Self::Missed => "calls.missed",
        }
    }

    /// Whether an entry passes.
    #[must_use]
    pub const fn admits(self, entry: &HistoryEntry) -> bool {
        match self {
            Self::All => true,
            Self::Missed => entry.missed,
        }
    }
}

// ----------------------------------------------------------------
// Pure helpers: durations, dates, grouping, search, grid
// ----------------------------------------------------------------

/// Talk time the way the reference status lines write it:
/// "2 min 11 s", "45 s", "2 min", "1 h 5 min". Ported from
/// the egui log row.
#[must_use]
pub fn format_duration_label(secs: u32) -> String {
    let (h, m, sec) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else if m > 0 {
        if sec > 0 {
            format!("{m} min {sec} s")
        } else {
            format!("{m} min")
        }
    } else {
        format!("{sec} s")
    }
}

/// The active call's clock: m:ss, or h:mm:ss past an hour.
/// Ported from the egui stage.
#[must_use]
pub fn format_clock(seconds: u32) -> String {
    let (h, m, sec) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// Local day number for a unix second at a fixed offset:
/// whole days since the epoch on the caller's day grid.
/// The caller resolves its zone to an offset; this module
/// never guesses one.
#[must_use]
pub fn local_day(unix: i64, tz_offset_minutes: i32) -> i64 {
    unix.saturating_add(i64::from(tz_offset_minutes) * 60).div_euclid(86_400)
}

/// Civil date for a day number (Howard Hinnant's
/// algorithm): year, month 1..=12, day 1..=31.
#[must_use]
pub fn civil_from_days(day: i64) -> (i64, u32, u32) {
    let z = day.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe.saturating_add(era.saturating_mul(400));
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y.saturating_add(1) } else { y }, m, d)
}

/// dd/mm/yyyy on the local day grid, the detail page's
/// older dates and the missed row's day beyond the week.
#[must_use]
pub fn date_label(unix: i64, tz_offset_minutes: i32) -> String {
    let (y, m, d) = civil_from_days(local_day(unix, tz_offset_minutes));
    format!("{d:02}/{m:02}/{y}")
}

/// HH:MM on the local day grid, 24-hour as the reference
/// rows write it.
#[must_use]
pub fn time_label(unix: i64, tz_offset_minutes: i32) -> String {
    let secs = unix.saturating_add(i64::from(tz_offset_minutes) * 60).rem_euclid(86_400);
    format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60)
}

/// The row's day: Today / Yesterday, the weekday inside
/// the past week, the calendar date beyond it, in the
/// active locale. Decided on the local day grid, never by
/// matching a formatter's words. Ported from the egui log.
#[must_use]
pub fn relative_day(unix: i64, now_unix: i64, tz_offset_minutes: i32, locale: Locale) -> String {
    let day = local_day(unix, tz_offset_minutes);
    let today = local_day(now_unix, tz_offset_minutes);
    match day.saturating_sub(today) {
        0 => s("time.today", locale).to_owned(),
        -1 => s("time.yesterday", locale).to_owned(),
        // Epoch day 0 was a Thursday; names index from Sunday.
        -6..=-2 => i18n::weekday_name(locale, day.saturating_add(4).rem_euclid(7) as u32).to_owned(),
        _ => date_label(unix, tz_offset_minutes),
    }
}

/// A connected row's second line: day and clock time
/// ("Yesterday, 18:47"), talk time appended when recorded.
/// Missed rows use the red Missed label and day instead.
#[must_use]
pub fn day_time_line(
    entry: &HistoryEntry,
    now_unix: i64,
    tz_offset_minutes: i32,
    locale: Locale,
) -> String {
    let mut line = format!(
        "{}, {}",
        relative_day(entry.started_at, now_unix, tz_offset_minutes, locale),
        time_label(entry.started_at, tz_offset_minutes)
    );
    if !entry.missed && entry.duration_secs > 0 {
        line.push_str(&format!(" \u{00b7} {}", format_duration_label(entry.duration_secs)));
    }
    line
}

/// A missed row's second line: the red Missed label, then
/// the day on the same relative grid connected rows use
/// (Today, Yesterday, the weekday inside the past week,
/// the calendar date beyond it). The batch 8 capture
/// printed the demo epoch (03/01/1970) because this line
/// formatted an absolute date from demo-clock minutes
/// mapped straight to unix seconds; the relative day
/// reads the demo data as the Yesterday it stands for,
/// and a real old missed call still earns its date.
#[must_use]
pub fn missed_subtitle(
    entry: &HistoryEntry,
    now_unix: i64,
    tz_offset_minutes: i32,
    locale: Locale,
) -> String {
    format!(
        "{} \u{00b7} {}",
        s("calls.missed", locale),
        relative_day(entry.started_at, now_unix, tz_offset_minutes, locale)
    )
}

/// One display row: the newest entry of a run for the same
/// peer, kind, direction and outcome, plus the run's count
/// (the reference writes "Name (2)"); status and date are
/// the newest entry's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupedRow {
    /// The run's newest entry.
    pub entry: HistoryEntry,
    /// Entries folded into this row, at least one.
    pub count: usize,
}

impl GroupedRow {
    /// The grouped count suffix, empty for a single call.
    #[must_use]
    pub fn count_suffix(&self) -> String {
        if self.count > 1 {
            format!(" ({})", self.count)
        } else {
            String::new()
        }
    }
}

/// Folds a newest-first entry list into display rows,
/// merging consecutive entries that share peer, kind,
/// direction and outcome: a voice call and a video call
/// are different calls with different call-back actions,
/// so they never fold into one counted row. Entries for
/// the same peer separated by another peer's entry stay
/// separate rows, exactly like the reference log.
#[must_use]
pub fn group_calls(entries: &[HistoryEntry]) -> Vec<GroupedRow> {
    let mut rows: Vec<GroupedRow> = Vec::with_capacity(entries.len());
    for entry in entries {
        match rows.last_mut() {
            Some(last)
                if last.entry.peer_id == entry.peer_id
                    && last.entry.kind == entry.kind
                    && last.entry.direction == entry.direction
                    && last.entry.missed == entry.missed =>
            {
                last.count = last.count.saturating_add(1);
            }
            _ => rows.push(GroupedRow { entry: entry.clone(), count: 1 }),
        }
    }
    rows
}

/// Whether a name and address match the Calls search: the
/// name case-insensitively (a leading `@` is the username
/// form the hint names, and matches the same name), or the
/// phone number by its digits, so a number typed with
/// spaces, dashes or a leading `+` still finds the peer
/// whose name or address carries it. Fewer than three
/// digits never match by number: two digits would match
/// half the log. Ported from the egui panel.
#[must_use]
pub fn search_matches(name: &str, address: Option<&str>, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    let query = query.strip_prefix('@').unwrap_or(&query);
    if query.is_empty() {
        return true;
    }
    if contains_lowercased(name, query) {
        return true;
    }
    let digits: String = query.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 3 {
        return false;
    }
    let carries = |text: &str| {
        text.chars().filter(char::is_ascii_digit).collect::<String>().contains(&digits)
    };
    carries(name) || address.is_some_and(carries)
}

/// The log's display rows under the current filter and
/// search, grouped the reference way. The matching peers
/// resolve once: scanning the roster and lowercasing a
/// name again for every log entry is the cost the egui
/// panel already removed.
#[must_use]
pub fn visible_rows(
    history: &[HistoryEntry],
    contacts: &[Contact],
    filter: CallFilter,
    query: &str,
) -> Vec<GroupedRow> {
    let needle = query.trim();
    let matching: Option<std::collections::HashSet<&str>> = if needle.is_empty() {
        None
    } else {
        Some(
            contacts
                .iter()
                .filter(|c| search_matches(&c.name, c.address.as_deref(), needle))
                .map(|c| c.id.as_str())
                .collect(),
        )
    };
    let visible: Vec<HistoryEntry> = history
        .iter()
        .filter(|e| filter.admits(e))
        .filter(|e| match &matching {
            // A peer the roster dropped still matches on the
            // entry's own name and address: the log must not
            // hide a call because its chat was deleted.
            Some(ids) => {
                ids.contains(e.peer_id.as_str())
                    || search_matches(
                        e.peer_name.as_deref().unwrap_or_default(),
                        e.address.as_deref(),
                        needle,
                    )
            }
            None => true,
        })
        .cloned()
        .collect();
    group_calls(&visible)
}

/// The Favorites section's roster: favorite, unlocked, not
/// a channel, narrowed by the panel search. Roster order
/// stands; the section never re-sorts what the caller
/// ordered.
#[must_use]
pub fn favorite_contacts<'a>(contacts: &'a [Contact], query: &str) -> Vec<&'a Contact> {
    contacts
        .iter()
        .filter(|c| c.favorite && !c.locked && !c.channel)
        .filter(|c| search_matches(&c.name, c.address.as_deref(), query))
        .collect()
}

/// The new-call picker's targets under its own search:
/// every callable chat, channels excluded (a channel has
/// no call), roster order standing.
#[must_use]
pub fn picker_targets<'a>(contacts: &'a [Contact], query: &str) -> Vec<&'a Contact> {
    contacts
        .iter()
        .filter(|c| !c.channel)
        .filter(|c| search_matches(&c.name, c.address.as_deref(), query))
        .collect()
}

/// One peer's entries for the history detail page, newest
/// first as the log already orders them, ungrouped: the
/// detail page is where the folded runs unfold.
#[must_use]
pub fn peer_entries<'a>(history: &'a [HistoryEntry], peer_id: &str) -> Vec<&'a HistoryEntry> {
    history.iter().filter(|e| e.peer_id == peer_id).collect()
}

/// Missed calls in the log, the rail badge's count.
#[must_use]
pub fn missed_count(history: &[HistoryEntry]) -> usize {
    history.iter().filter(|e| e.missed).count()
}

/// The video grid's shape for `tiles` faces: columns and
/// rows, near-square with a landscape lean, the native
/// group-call arrangement. One face fills the stage; two
/// stack side by side on a wide stage; the table tops out
/// at [`GRID_TILES`] and the caller folds the rest into an
/// overflow tile.
#[must_use]
pub fn grid_shape(tiles: usize) -> (usize, usize) {
    match tiles {
        0 => (0, 0),
        1 => (1, 1),
        2 => (2, 1),
        3..=4 => (2, 2),
        5..=6 => (3, 2),
        7..=9 => (3, 3),
        _ => (4, 3),
    }
}

/// How many faces the grid paints and how many the overflow
/// tile counts: `(painted, overflow)`.
#[must_use]
pub fn grid_split(participants: usize) -> (usize, usize) {
    if participants <= GRID_TILES {
        (participants, 0)
    } else {
        // The last painted tile is the overflow counter, so
        // it counts itself among the hidden faces.
        (GRID_TILES - 1, participants - (GRID_TILES - 1))
    }
}

/// The largest rect of aspect `frame_w:frame_h` that fits
/// the available box: the stage shows the whole frame,
/// letterboxed by its own ground, never cropped or
/// stretched. A degenerate frame or box rests at zero
/// instead of painting NaN geometry.
#[must_use]
pub fn fit_stage(frame_w: f32, frame_h: f32, avail_w: f32, avail_h: f32) -> (f32, f32) {
    if !(frame_w > 0.0 && frame_h > 0.0 && avail_w > 0.0 && avail_h > 0.0)
        || !frame_w.is_finite()
        || !frame_h.is_finite()
        || !avail_w.is_finite()
        || !avail_h.is_finite()
    {
        return (0.0, 0.0);
    }
    let scale = (avail_w / frame_w).min(avail_h / frame_h);
    (frame_w * scale, frame_h * scale)
}

/// Empty-state tile edge for a pane width: the measured
/// 120pt tile, shrinking as one piece inside a narrower
/// pane instead of clipping the outer tiles, never growing
/// past the measured size in a wide one.
#[must_use]
pub fn tile_edge(pane_width: f32) -> f32 {
    if !pane_width.is_finite() || pane_width <= 0.0 {
        return 0.0;
    }
    TILE * ((pane_width - 32.0) / 330.0).clamp(0.0, 1.0)
}

/// Whether a call link text is shaped like one this client
/// can preview: an https URL on a WhatsApp host carrying a
/// call path. Shape only; the backend's preview is the
/// truth, and a shaped-but-dead link fails there with the
/// inline error, never here with a guess.
#[must_use]
pub fn link_shaped(text: &str) -> bool {
    let text = text.trim();
    let Some(rest) = text.strip_prefix("https://") else {
        return false;
    };
    let (host, path) = match rest.split_once('/') {
        Some((host, path)) => (host, path),
        None => return false,
    };
    (host == "call.whatsapp.com" || host.ends_with(".whatsapp.com") || host == "wa.me")
        && !path.trim_matches('/').is_empty()
        && !text.chars().any(char::is_whitespace)
}

/// The creator line for a link preview: the resolved chat's
/// title when it is a real name, else the generic unknown
/// label. A raw address is never displayed as a name.
#[must_use]
pub fn link_creator_name(title: Option<&str>, locale: Locale) -> String {
    match title {
        Some(title) if !title.trim().is_empty() && !title.contains('@') => title.trim().to_owned(),
        _ => s("call.unknown", locale).to_owned(),
    }
}

// ----------------------------------------------------------------
// The live call
// ----------------------------------------------------------------

/// Phases the stage renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallPhase {
    /// Ringing here, waiting for accept or decline.
    Incoming,
    /// Outgoing, ringing at the peer.
    Ringing,
    /// Accepted, media path being set up (a link join waits
    /// for the host here).
    Connecting,
    /// Media flowing; the clock runs.
    Active,
    /// Over; the stage dismisses, the log carries what
    /// happened, no summary card stands behind.
    Ended,
}

impl CallPhase {
    /// Whether the control discs answer in this phase.
    /// Ended answers nothing; Incoming answers accept and
    /// decline only, which the disc row itself enforces.
    #[must_use]
    pub const fn is_live(self) -> bool {
        !matches!(self, Self::Ended)
    }
}

/// How a call ended, derived from the answer flags. The
/// one derivation the log record and any ended wording
/// both read, so two surfaces can never disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallOutcome {
    /// It reached Active: it has a talk duration.
    Connected,
    /// An incoming call this device declined.
    Declined,
    /// Another device answered or declined while it rang.
    AnsweredElsewhere,
    /// An incoming call nobody answered.
    Missed,
    /// An outgoing call the peer never answered.
    NoAnswer,
}

/// One participant on the roster and in the grid.
#[derive(Clone)]
pub struct Participant {
    /// Stable participant id (the backend's JID spelling;
    /// never painted as a name).
    pub id: String,
    /// Display name, resolved by the caller.
    pub name: String,
    /// This device.
    pub is_self: bool,
    /// Their microphone is off. The roster snapshot
    /// carries no mute standing, so the live path never
    /// sets this; the mark paints only where a caller
    /// truly knows (recorded unavailable in PARITY.md).
    pub muted: bool,
    /// Their camera is sending, proven by a decoded
    /// frame from them; the roster snapshot carries no
    /// camera standing either, so frames are the only
    /// live proof and clearing them clears this.
    pub video_on: bool,
    /// Their hand is raised.
    pub hand_raised: bool,
    /// They are sharing their screen: their tile takes the
    /// stage and the caption names them.
    pub sharing: bool,
    /// Connection word from the backend snapshot
    /// ("connected" paints nothing; anything else paints
    /// verbatim under the name, as the egui roster does).
    pub state: String,
    /// Current reaction, transient display state the roster
    /// snapshots do not carry.
    pub reaction: Option<String>,
    /// Latest video frame once the caller decoded one;
    /// `None` keeps the avatar tile, never a fake face.
    pub frame: Option<ImageSource>,
    /// When the standing frame decoded. A frame older than
    /// the caller's stale bound is a camera that stopped,
    /// not a face: expiry clears it back to the avatar.
    pub frame_at: Option<Instant>,
    /// Profile photo for the avatar tile, when fetched.
    pub avatar: Option<ImageSource>,
}

impl std::fmt::Debug for Participant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Participant")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("is_self", &self.is_self)
            .field("video_on", &self.video_on)
            .finish_non_exhaustive()
    }
}

impl Participant {
    /// A participant at rest: connected, camera off, no
    /// marks. Snapshots overwrite the fields they carry.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            is_self: false,
            muted: false,
            video_on: false,
            hand_raised: false,
            sharing: false,
            state: "connected".to_owned(),
            reaction: None,
            frame: None,
            frame_at: None,
            avatar: None,
        }
    }
}

/// One person waiting for the host to let them in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingUser {
    /// Stable participant id.
    pub id: String,
    /// Display name, resolved by the caller.
    pub name: String,
}

/// The call's waiting room as the backend last reported it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WaitingRoom {
    /// This device hosts and may admit or deny.
    pub is_admin: bool,
    /// Joining currently requires the host's approval.
    pub approval_required: bool,
    /// The people waiting.
    pub users: Vec<WaitingUser>,
}

/// One kind of in-call control send that can still be
/// answered by a failure event. The failure names the
/// command that failed, and only that kind's oldest queued
/// backup rolls back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlKind {
    /// Microphone mute.
    Mute,
    /// Speaker route.
    Speaker,
    /// Camera on or off.
    Camera,
    /// Hand raised or lowered.
    Hand,
    /// My reaction.
    Reaction,
    /// Waiting-room approval toggle.
    Approval,
    /// Admit or deny one waiting user.
    WaitingAdmit,
    /// Invite one participant.
    Invite,
}

/// What a failed send's pop means for the displayed value:
/// a newer send of the same kind still unsettled drops the
/// entry without touching the display (its backup splices
/// into the next entry, whose answer decides); the last
/// unsettled entry restores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FailOutcome<T> {
    /// A newer send still decides; display untouched.
    Dropped,
    /// Restore this value.
    Restore(T),
}

/// Pops the oldest unsettled boolean send as failed: the
/// backend answers in send order, so the failure belongs
/// to that send.
fn fail_bool_send(queue: &mut Vec<bool>) -> Option<FailOutcome<bool>> {
    if queue.is_empty() {
        return None;
    }
    let backup = queue.remove(0);
    Some(if queue.is_empty() {
        FailOutcome::Restore(backup)
    } else {
        queue[0] = backup;
        FailOutcome::Dropped
    })
}

/// How a call sits in the world: who started it, and
/// whether a group or a link stands behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CallShape {
    /// This device placed the call.
    pub outgoing: bool,
    /// A group or call-link call: roster, hand and
    /// add-people apply.
    pub group: bool,
    /// A call-link call: no chat stands behind it, so it
    /// leaves no chat-bound history record.
    pub link: bool,
}

/// UI state for the one live call. One call at a time,
/// matching the backend's contract; an incoming call that
/// rings while another holds the stage waits in
/// [`CallsState::pending_incoming`].
#[derive(Clone)]
pub struct ActiveCall {
    /// Backend call id.
    pub call_id: String,
    /// The peer chat's id; empty for a link call.
    pub peer_id: String,
    /// Stage title: peer or group name, caller-resolved.
    pub title: String,
    /// The peer chat's avatar tint seed for the stage
    /// disc; a link call keeps the name seed `fresh`
    /// stands until the caller stamps the chat seed.
    pub peer_avatar_seed: u8,
    /// Voice or video as placed or offered.
    pub kind: CallKind,
    /// Where the call stands.
    pub phase: CallPhase,
    /// Talk seconds while Active; the caller ticks it.
    pub seconds: u32,
    /// Displayed mute state, optimistic while sends settle.
    pub muted: bool,
    /// Displayed speaker route, optimistic likewise.
    pub speaker: bool,
    /// My camera is sending, as last confirmed or flipped.
    pub camera_on: bool,
    /// The other side's video is on, as last confirmed.
    pub remote_video_on: bool,
    /// My hand is raised.
    pub hand_raised: bool,
    /// My current reaction; tapping it again clears it.
    pub my_reaction: Option<String>,
    /// Why local video cannot run, when the backend said so
    /// (no camera, the camera would not open): painted
    /// under the status line, never swallowed.
    pub video_note: Option<String>,
    /// Ended reason in user words, when the backend gave
    /// one. The stage still dismisses; this is for the
    /// caller's notice, not a summary card.
    pub reason: Option<String>,
    /// Who started it and what stands behind it.
    pub shape: CallShape,
    /// Unix second it started: the history timestamp.
    pub started_at: i64,
    /// It reached Active at some point.
    pub connected: bool,
    /// The user declined this incoming call.
    pub declined: bool,
    /// Another device answered or declined it.
    pub ended_elsewhere: bool,
    /// An accept, decline or end send is unconfirmed: the
    /// discs rest dimmed and ignore taps, so a double tap
    /// never sends a second command the backend rejects.
    pub action_pending: bool,
    /// The roster, as snapshots report it.
    pub participants: Vec<Participant>,
    /// The waiting room, when the backend reports one.
    pub waiting: Option<WaitingRoom>,
    /// Local preview frame while my camera sends.
    pub preview: Option<ImageSource>,
    /// Stage frame while remote video flows: the 1:1
    /// peer's picture, or a group sender the roster does
    /// not name yet.
    pub stage_frame: Option<ImageSource>,
    /// When the standing stage frame decoded, the tile
    /// frames' stale bound applied to the stage slot.
    pub stage_frame_at: Option<Instant>,
    /// Participant id whose frames hold the stage, the
    /// egui stage-sender stamp; `None` on a 1:1 call,
    /// where the sender is the peer by definition.
    pub stage_sender: Option<String>,
    /// Participant id whose tile holds the stage in a group
    /// call; a screen share overrides it.
    pub stage_participant: Option<String>,
    // Optimistic-send queues, one pre-flip backup per
    // unsettled send, oldest first.
    mute_queue: Vec<bool>,
    speaker_queue: Vec<bool>,
    camera_queue: Vec<bool>,
    hand_queue: Vec<bool>,
    reaction_queue: Vec<Option<String>>,
    waiting_queue: Vec<String>,
    approval_sent: Option<bool>,
    invite_pending: Option<String>,
    control_pending: Vec<ControlKind>,
}

impl std::fmt::Debug for ActiveCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActiveCall")
            .field("call_id", &self.call_id)
            .field("title", &self.title)
            .field("kind", &self.kind)
            .field("phase", &self.phase)
            .field("seconds", &self.seconds)
            .field("participants", &self.participants.len())
            .finish_non_exhaustive()
    }
}

impl ActiveCall {
    /// A call in its first phase, every control at rest.
    /// Incoming starts Incoming; outgoing starts Ringing,
    /// except a link join, whose first event is Connecting.
    #[must_use]
    pub fn fresh(
        call_id: impl Into<String>,
        peer_id: impl Into<String>,
        title: impl Into<String>,
        kind: CallKind,
        shape: CallShape,
        started_at: i64,
    ) -> Self {
        let phase = if !shape.outgoing {
            CallPhase::Incoming
        } else if shape.link {
            CallPhase::Connecting
        } else {
            CallPhase::Ringing
        };
        let title = title.into();
        let peer_avatar_seed = crate::avatar::seed_for(&title);
        Self {
            call_id: call_id.into(),
            peer_id: peer_id.into(),
            title,
            peer_avatar_seed,
            kind,
            phase,
            seconds: 0,
            muted: false,
            speaker: false,
            camera_on: false,
            remote_video_on: false,
            hand_raised: false,
            my_reaction: None,
            video_note: None,
            reason: None,
            shape,
            started_at,
            connected: false,
            declined: false,
            ended_elsewhere: false,
            action_pending: false,
            participants: Vec::new(),
            waiting: None,
            preview: None,
            stage_frame: None,
            stage_frame_at: None,
            stage_sender: None,
            stage_participant: None,
            mute_queue: Vec::new(),
            speaker_queue: Vec::new(),
            camera_queue: Vec::new(),
            hand_queue: Vec::new(),
            reaction_queue: Vec::new(),
            waiting_queue: Vec::new(),
            approval_sent: None,
            invite_pending: None,
            control_pending: Vec::new(),
        }
    }

    /// The status line under the title: incoming kind,
    /// ringing, connecting (waiting-for-host on a link),
    /// the running clock, or ended.
    #[must_use]
    pub fn status_line(&self, locale: Locale) -> String {
        match self.phase {
            CallPhase::Incoming => {
                if self.kind.is_video() {
                    s("call.incoming_video", locale).to_owned()
                } else if self.shape.group {
                    s("call.incoming_group", locale).to_owned()
                } else {
                    s("call.incoming_voice", locale).to_owned()
                }
            }
            CallPhase::Ringing => s("call.ringing", locale).to_owned(),
            CallPhase::Connecting => {
                if self.shape.link {
                    s("call.waiting_for_host", locale).to_owned()
                } else {
                    s("connect.status_connecting", locale).to_owned()
                }
            }
            CallPhase::Active => format_clock(self.seconds),
            CallPhase::Ended => s("call.ended", locale).to_owned(),
        }
    }

    /// The honest media line under the status pill, when
    /// a media path is claimed but no frame proves it yet:
    /// the peer's video is on with no decoded frame
    /// standing anywhere, or my camera is on with no
    /// preview frame. A standing frame needs no line, a
    /// camera that is simply off claims nothing, and the
    /// incoming prompt and the ended stage say nothing
    /// about media at all. The backend's own video note
    /// outranks this line where both stand.
    #[must_use]
    pub fn media_note(&self, locale: Locale) -> Option<String> {
        if matches!(self.phase, CallPhase::Incoming | CallPhase::Ended) {
            return None;
        }
        let frame_standing =
            self.stage_frame.is_some() || self.participants.iter().any(|p| p.frame.is_some());
        if self.remote_video_on && !frame_standing {
            return Some(s("call.video_waiting", locale).to_owned());
        }
        if self.camera_on && self.preview.is_none() {
            return Some(s("call.camera_preview_waiting", locale).to_owned());
        }
        None
    }

    /// How this call ended, from the answer flags.
    #[must_use]
    pub fn outcome(&self) -> CallOutcome {
        if self.connected {
            CallOutcome::Connected
        } else if self.declined {
            CallOutcome::Declined
        } else if self.ended_elsewhere {
            CallOutcome::AnsweredElsewhere
        } else if !self.shape.outgoing {
            CallOutcome::Missed
        } else {
            CallOutcome::NoAnswer
        }
    }

    /// The history record this call leaves, built when its
    /// Ended event lands. `None` for a link call, which has
    /// no chat to bind to. Talk seconds count only for a
    /// call that connected.
    #[must_use]
    pub fn history_record(&self, seconds: u32) -> Option<HistoryEntry> {
        if self.shape.link || self.peer_id.is_empty() {
            return None;
        }
        Some(HistoryEntry {
            id: self.call_id.clone(),
            peer_id: self.peer_id.clone(),
            peer_name: Some(self.title.clone()),
            peer_avatar_seed: self.peer_avatar_seed,
            address: None,
            kind: self.kind,
            direction: if self.shape.outgoing { Direction::Outgoing } else { Direction::Incoming },
            missed: self.outcome() == CallOutcome::Missed,
            started_at: self.started_at,
            duration_secs: if self.connected { seconds } else { 0 },
            group: self.shape.group,
        })
    }

    /// Whether the video stage stands: not while incoming
    /// (the prompt is identity and discs), and only when
    /// video is in play or a frame already landed.
    #[must_use]
    pub fn stage_on(&self) -> bool {
        self.phase != CallPhase::Incoming
            && self.phase != CallPhase::Ended
            && (self.kind.is_video()
                || self.remote_video_on
                || self.stage_frame.is_some()
                || self.preview.is_some()
                || self.participants.iter().any(|p| p.frame.is_some()))
    }

    /// The participant holding the stage: a screen share
    /// first, then the caller's pinned sender, then the
    /// first remote participant with video, then the first
    /// remote participant.
    #[must_use]
    pub fn stage_holder(&self) -> Option<&Participant> {
        self.participants
            .iter()
            .find(|p| p.sharing)
            .or_else(|| {
                self.stage_participant
                    .as_deref()
                    .and_then(|id| self.participants.iter().find(|p| p.id == id))
            })
            .or_else(|| self.participants.iter().find(|p| !p.is_self && p.video_on))
            .or_else(|| self.participants.iter().find(|p| !p.is_self))
    }

    /// The stage caption: who is sharing, or whose picture
    /// this is in a group call. A 1:1 call needs no caption;
    /// the title already names the peer.
    #[must_use]
    pub fn stage_caption(&self, locale: Locale) -> Option<String> {
        if let Some(sharing) = self.participants.iter().find(|p| p.sharing) {
            return Some(format!("{} {}", sharing.name, s("call.is_sharing_screen", locale)));
        }
        if self.shape.group {
            // The caption names whose picture stands on the
            // stage: the decoded frame's sender first, the
            // egui rule, never the holder whose tile may
            // paint a different face. The holder names the
            // caption only while no sender stands.
            if self.stage_frame.is_some() {
                if let Some(sender) = &self.stage_sender {
                    return Some(
                        self.participants
                            .iter()
                            .find(|p| &p.id == sender)
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| s("call.unknown", locale).to_owned()),
                    );
                }
            }
            // The holder names the caption only while
            // their frame actually stands: an avatar tile
            // is not a picture, and captioning it as one
            // claims media the backend has not delivered.
            return self
                .stage_holder()
                .filter(|p| p.frame.is_some())
                .map(|p| p.name.clone());
        }
        None
    }

    /// Kinds with at least one unsettled send, oldest
    /// first, one entry per kind.
    #[must_use]
    pub fn pending_controls(&self) -> &[ControlKind] {
        &self.control_pending
    }

    fn note_control_send(&mut self, kind: ControlKind) {
        self.control_pending.retain(|k| *k != kind);
        self.control_pending.push(kind);
    }

    fn settle_kind(&mut self, kind: ControlKind) {
        self.control_pending.retain(|k| *k != kind);
    }

    fn bool_queue_mut(&mut self, kind: ControlKind) -> Option<&mut Vec<bool>> {
        match kind {
            ControlKind::Mute => Some(&mut self.mute_queue),
            ControlKind::Speaker => Some(&mut self.speaker_queue),
            ControlKind::Camera => Some(&mut self.camera_queue),
            ControlKind::Hand => Some(&mut self.hand_queue),
            _ => None,
        }
    }

    /// Flips one boolean control optimistically and queues
    /// its backup. Returns the value to send, or `None`
    /// when the phase cannot perform it (a control the
    /// state cannot perform is not drawn, and a tap that
    /// races a phase change is eaten here).
    pub fn flip_control(&mut self, kind: ControlKind) -> Option<bool> {
        // The discs stand from the outgoing ring on, the
        // native stage: mute, speaker and camera answer
        // while the peer still rings, so the flip must too,
        // or a drawn disc eats its tap in silence. The hand
        // disc stands only on the group row (connecting or
        // active), and its guard matches its drawing. While
        // an accept, decline or end send stands latched,
        // every disc rests, the pending row's rule.
        let drawn = match kind {
            ControlKind::Hand => {
                self.shape.group && matches!(self.phase, CallPhase::Connecting | CallPhase::Active)
            }
            _ => {
                matches!(self.phase, CallPhase::Ringing | CallPhase::Connecting | CallPhase::Active)
            }
        };
        if self.action_pending || !drawn {
            return None;
        }
        let (current, queue) = match kind {
            ControlKind::Mute => (self.muted, &mut self.mute_queue),
            ControlKind::Speaker => (self.speaker, &mut self.speaker_queue),
            ControlKind::Camera => (self.camera_on, &mut self.camera_queue),
            ControlKind::Hand => (self.hand_raised, &mut self.hand_queue),
            _ => return None,
        };
        queue.push(current);
        let next = !current;
        match kind {
            ControlKind::Mute => self.muted = next,
            ControlKind::Speaker => self.speaker = next,
            ControlKind::Camera => self.camera_on = next,
            ControlKind::Hand => self.hand_raised = next,
            _ => unreachable!("queue match already filtered the kind"),
        }
        self.note_control_send(kind);
        Some(next)
    }

    /// Settles the oldest unsettled send of one kind: a
    /// confirmation accounts for one send, in send order.
    pub fn settle_control(&mut self, kind: ControlKind) {
        match kind {
            ControlKind::Reaction => {
                if !self.reaction_queue.is_empty() {
                    self.reaction_queue.remove(0);
                }
                if self.reaction_queue.is_empty() {
                    self.settle_kind(kind);
                }
            }
            ControlKind::Approval => {
                self.approval_sent = None;
                self.settle_kind(kind);
            }
            ControlKind::Invite => {
                self.invite_pending = None;
                self.settle_kind(kind);
            }
            ControlKind::WaitingAdmit => {
                if !self.waiting_queue.is_empty() {
                    self.waiting_queue.remove(0);
                }
                if self.waiting_queue.is_empty() {
                    self.settle_kind(kind);
                }
            }
            _ => {
                if let Some(queue) = self.bool_queue_mut(kind) {
                    if !queue.is_empty() {
                        queue.remove(0);
                    }
                    if queue.is_empty() {
                        self.settle_kind(kind);
                    }
                }
            }
        }
    }

    /// Fails the oldest unsettled send of one kind and
    /// rolls the display back when it was the last one.
    /// Returns what the pop meant, for the caller's notice.
    pub fn fail_control(&mut self, kind: ControlKind) -> Option<FailOutcome<bool>> {
        match kind {
            ControlKind::Reaction => {
                if self.reaction_queue.is_empty() {
                    return None;
                }
                let backup = self.reaction_queue.remove(0);
                let outcome = if self.reaction_queue.is_empty() {
                    self.my_reaction = backup;
                    FailOutcome::Restore(self.my_reaction.is_some())
                } else {
                    self.reaction_queue[0] = backup;
                    FailOutcome::Dropped
                };
                if self.reaction_queue.is_empty() {
                    self.settle_kind(kind);
                }
                Some(outcome)
            }
            ControlKind::Approval => {
                let sent = self.approval_sent.take()?;
                self.settle_kind(kind);
                Some(FailOutcome::Restore(!sent))
            }
            ControlKind::Invite => {
                self.invite_pending.take()?;
                self.settle_kind(kind);
                Some(FailOutcome::Dropped)
            }
            ControlKind::WaitingAdmit => {
                if self.waiting_queue.is_empty() {
                    return None;
                }
                self.waiting_queue.remove(0);
                if self.waiting_queue.is_empty() {
                    self.settle_kind(kind);
                }
                Some(FailOutcome::Dropped)
            }
            _ => {
                let outcome = fail_bool_send(self.bool_queue_mut(kind)?)?;
                if let FailOutcome::Restore(value) = outcome {
                    match kind {
                        ControlKind::Mute => self.muted = value,
                        ControlKind::Speaker => self.speaker = value,
                        ControlKind::Camera => self.camera_on = value,
                        ControlKind::Hand => self.hand_raised = value,
                        _ => {}
                    }
                }
                let empty = self.bool_queue_mut(kind).is_some_and(|q| q.is_empty());
                if empty {
                    self.settle_kind(kind);
                }
                Some(outcome)
            }
        }
    }

    /// Sends or clears my reaction optimistically. Tapping
    /// the standing reaction clears it. Returns the value
    /// to send (`None` inside clears), or `None` outside
    /// when the phase cannot perform it.
    pub fn send_reaction(&mut self, emoji: &str) -> Option<Option<String>> {
        if self.action_pending || self.phase != CallPhase::Active {
            return None;
        }
        let next = if self
            .my_reaction
            .as_deref()
            .is_some_and(|mine| crate::model::same_reaction(mine, emoji))
        {
            None
        } else {
            Some(emoji.to_owned())
        };
        self.reaction_queue.push(self.my_reaction.clone());
        self.my_reaction = next.clone();
        self.note_control_send(ControlKind::Reaction);
        Some(next)
    }

    /// Records an admit or deny send: only that user's
    /// latch releases on failure, the egui waiting queue.
    pub fn note_waiting_send(&mut self, user_id: &str) {
        self.waiting_queue.push(user_id.to_owned());
        self.note_control_send(ControlKind::WaitingAdmit);
    }

    /// Whether an admit or deny for this user is unsettled:
    /// their buttons rest while it is.
    #[must_use]
    pub fn waiting_pending(&self, user_id: &str) -> bool {
        self.waiting_queue.iter().any(|id| id == user_id)
    }

    /// Records the approval toggle's sent value; a snapshot
    /// settles it only when it reports this value.
    pub fn note_approval_send(&mut self, required: bool) {
        self.approval_sent = Some(required);
        self.note_control_send(ControlKind::Approval);
    }

    /// Records an invite send; a roster snapshot carrying
    /// the invitee settles it.
    pub fn note_invite_send(&mut self, user_id: &str) {
        self.invite_pending = Some(user_id.to_owned());
        self.note_control_send(ControlKind::Invite);
    }

    /// Re-keys the standing invite send to the identity
    /// the roster snapshot will carry. The picker names
    /// a roster row; the backend answers the invitee's
    /// wire address, and settlement matches that.
    pub fn retarget_invite(&mut self, user_id: &str) {
        if self.invite_pending.is_some() {
            self.invite_pending = Some(user_id.to_owned());
        }
    }

    /// The value the oldest unsettled boolean send of
    /// one kind set, when one stands: a confirmation
    /// carrying exactly this value settles that send,
    /// in send order, and a snapshot that disagrees (or
    /// is stale) settles nothing. The egui hand and
    /// video settlement rule.
    #[must_use]
    pub fn oldest_control_target(&self, kind: ControlKind) -> Option<bool> {
        let queue = match kind {
            ControlKind::Mute => &self.mute_queue,
            ControlKind::Speaker => &self.speaker_queue,
            ControlKind::Camera => &self.camera_queue,
            ControlKind::Hand => &self.hand_queue,
            _ => return None,
        };
        queue.first().map(|backup| !backup)
    }

    /// Applies a roster snapshot: participants replace,
    /// reactions and decoded frames survive by participant
    /// id (snapshots carry neither; a held frame is also
    /// the honest proof that participant's camera sends,
    /// so `video_on` survives with it), a settled invite
    /// and waiting sends the snapshot accounts for drop,
    /// and the stage pin clears when its participant
    /// left. Frames of participants the snapshot no
    /// longer lists come back for the caller to retire
    /// from the atlas, never just dropped.
    pub fn apply_roster(&mut self, mut participants: Vec<Participant>) -> Vec<ImageSource> {
        for participant in &mut participants {
            if let Some(old) = self.participants.iter().find(|old| old.id == participant.id) {
                if participant.reaction.is_none() {
                    participant.reaction = old.reaction.clone();
                }
                if participant.frame.is_none() && old.frame.is_some() {
                    participant.frame = old.frame.clone();
                    participant.frame_at = old.frame_at;
                    participant.video_on = true;
                }
            }
        }
        let mut orphaned: Vec<ImageSource> = self
            .participants
            .iter()
            .filter(|old| !participants.iter().any(|p| p.id == old.id))
            .filter_map(|old| old.frame.clone())
            .collect();
        // A stage frame whose sender the snapshot no longer
        // lists orphans with the tiles: the sender left, so
        // their picture must not stand on the stage, and it
        // retires through the same queue exactly once.
        if let Some(sender) = &self.stage_sender {
            if !participants.iter().any(|p| &p.id == sender) {
                if let Some(old) = self.stage_frame.take() {
                    orphaned.push(old);
                }
                self.stage_frame_at = None;
                self.stage_sender = None;
            }
        }
        if let Some(invitee) = &self.invite_pending {
            if participants.iter().any(|p| &p.id == invitee) {
                self.invite_pending = None;
                self.settle_kind(ControlKind::Invite);
            }
        }
        if let Some(pin) = &self.stage_participant {
            if !participants.iter().any(|p| &p.id == pin) {
                self.stage_participant = None;
            }
        }
        self.participants = participants;
        orphaned
    }

    /// Lands one decoded remote frame on the stage: a
    /// sender the roster names paints their tile (and
    /// their camera standing turns honest `video_on`,
    /// proven by the frame itself), any other sender
    /// paints the stage frame. One slot owns the frame,
    /// never two, so retirement can never double-evict
    /// it. Replaced frames come back for the caller to
    /// retire from the atlas.
    pub fn apply_remote_frame(
        &mut self,
        sender: Option<&str>,
        source: ImageSource,
    ) -> Vec<ImageSource> {
        self.remote_video_on = true;
        if self.kind == CallKind::Voice {
            self.kind = CallKind::Video;
        }
        let mut replaced = Vec::new();
        match sender.and_then(|id| self.participants.iter_mut().find(|p| p.id == id)) {
            Some(participant) => {
                participant.video_on = true;
                participant.frame_at = Some(Instant::now());
                if let Some(old) = participant.frame.replace(source) {
                    replaced.push(old);
                }
                // The stage frame was this sender's picture
                // before the roster named them; the tile
                // owns it now.
                if self.stage_sender.as_deref() == sender {
                    if let Some(old) = self.stage_frame.take() {
                        replaced.push(old);
                    }
                    self.stage_frame_at = None;
                    self.stage_sender = None;
                }
            }
            None => {
                self.stage_sender = sender.map(str::to_owned);
                self.stage_frame_at = Some(Instant::now());
                if let Some(old) = self.stage_frame.replace(source) {
                    replaced.push(old);
                }
            }
        }
        replaced
    }

    /// Remote video stopped (the peer's camera went off,
    /// or the call ended): every remote frame leaves the
    /// stage and the tiles, camera standings fall back to
    /// what the roster can prove (nothing), and the
    /// frames come back for atlas retirement. The local
    /// preview is not remote video and stays.
    pub fn clear_remote_frames(&mut self) -> Vec<ImageSource> {
        self.remote_video_on = false;
        self.stage_sender = None;
        self.stage_frame_at = None;
        let mut cleared = Vec::new();
        if let Some(old) = self.stage_frame.take() {
            cleared.push(old);
        }
        for participant in &mut self.participants {
            participant.video_on = false;
            participant.frame_at = None;
            if let Some(old) = participant.frame.take() {
                cleared.push(old);
            }
        }
        cleared
    }

    /// Clears every remote frame older than `stale` at
    /// `now`: a sender whose units stopped (their camera
    /// went off inside a group call, where the aggregate
    /// remote-on word never falls) must not freeze on the
    /// tile or the stage with a `video_on` standing the
    /// frame no longer proves. The avatar returns, the
    /// standing falls, and the frames come back for atlas
    /// retirement with the senders whose decoder sessions
    /// the caller should drop, so a resumed stream resyncs
    /// at its next keyframe instead of decoding against a
    /// chain with a hole in it.
    pub fn expire_stale_frames(
        &mut self,
        now: Instant,
        stale: Duration,
    ) -> (Vec<ImageSource>, Vec<Option<String>>) {
        let mut cleared = Vec::new();
        let mut senders = Vec::new();
        if self.stage_frame.is_some()
            && self.stage_frame_at.is_some_and(|at| now.duration_since(at) >= stale)
        {
            if let Some(old) = self.stage_frame.take() {
                cleared.push(old);
            }
            self.stage_frame_at = None;
            senders.push(self.stage_sender.take());
        }
        for participant in &mut self.participants {
            if participant.frame.is_some()
                && participant.frame_at.is_some_and(|at| now.duration_since(at) >= stale)
            {
                if let Some(old) = participant.frame.take() {
                    cleared.push(old);
                }
                participant.frame_at = None;
                participant.video_on = false;
                senders.push(Some(participant.id.clone()));
            }
        }
        if !cleared.is_empty() {
            self.remote_video_on =
                self.stage_frame.is_some() || self.participants.iter().any(|p| p.frame.is_some());
        }
        (cleared, senders)
    }

    /// Every frame the call holds, remote and preview,
    /// for teardown retirement when the call ends. Each
    /// frame stands in exactly one slot, so the caller
    /// evicts each atlas tile exactly once.
    pub fn take_frames(&mut self) -> Vec<ImageSource> {
        let mut frames = self.clear_remote_frames();
        if let Some(preview) = self.preview.take() {
            frames.push(preview);
        }
        frames
    }

    /// Applies a waiting-room snapshot: users replace, the
    /// approval toggle settles when the snapshot reports
    /// the sent value, and waiting sends for users the
    /// snapshot no longer lists settle.
    pub fn apply_waiting(&mut self, waiting: WaitingRoom) {
        if self.approval_sent == Some(waiting.approval_required) {
            self.approval_sent = None;
            self.settle_kind(ControlKind::Approval);
        }
        let listed: std::collections::HashSet<&str> =
            waiting.users.iter().map(|u| u.id.as_str()).collect();
        self.waiting_queue.retain(|id| listed.contains(id.as_str()));
        if self.waiting_queue.is_empty() {
            self.settle_kind(ControlKind::WaitingAdmit);
        }
        self.waiting = Some(waiting);
    }
}

/// An incoming call that rang while another call held the
/// stage, waiting to be presented when the stage clears.
/// Only the first is kept, the backend's ringing-slot rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingIncoming {
    /// Backend call id.
    pub call_id: String,
    /// The peer chat's id.
    pub peer_id: String,
    /// Stage title, caller-resolved.
    pub title: String,
    /// The peer chat's avatar tint seed.
    pub peer_avatar_seed: u8,
    /// Voice or video as offered.
    pub kind: CallKind,
    /// A group call.
    pub group: bool,
    /// Unix second the offer arrived.
    pub started_at: i64,
}

impl PendingIncoming {
    /// Presents it as the live call, incoming phase.
    #[must_use]
    pub fn present(self) -> ActiveCall {
        let mut call = ActiveCall::fresh(
            self.call_id,
            self.peer_id,
            self.title,
            self.kind,
            CallShape { outgoing: false, group: self.group, link: false },
            self.started_at,
        );
        call.peer_avatar_seed = self.peer_avatar_seed;
        call
    }
}

/// A created call link, as the backend answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedLink {
    /// The link URL, painted verbatim.
    pub url: String,
    /// Video or voice link.
    pub kind: CallKind,
    /// The approval choice its dialog carried. The library
    /// exposes approval only through the live call handle,
    /// so the choice rides to the join and is armed there,
    /// never at creation (the egui rule).
    pub approval: bool,
}

/// A call link's facts as its preview reported them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPreview {
    /// The link's canonical URL.
    pub url: String,
    /// Creator display name, already resolved through
    /// [`link_creator_name`] by the caller.
    pub creator: String,
    /// Video or voice link.
    pub kind: CallKind,
    /// Joining waits for the host to admit this device.
    pub waiting_room: bool,
}

// ----------------------------------------------------------------
// Pages, sheets, fields
// ----------------------------------------------------------------

/// Which panel page stands open. The stage and the dialogs
/// ride above whichever page this is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CallsPage {
    /// The Calls list: favorites over recent.
    #[default]
    List,
    /// The full Favorites list, See all's destination.
    FavoritesAll,
    /// One peer's history detail.
    HistoryDetail {
        /// The peer whose entries unfold.
        peer_id: String,
    },
}

impl CallsPage {
    /// Where the header back arrow steps; `None` at the
    /// list, whose header carries no back control.
    #[must_use]
    pub const fn parent(&self) -> Option<Self> {
        match self {
            Self::List => None,
            _ => Some(Self::List),
        }
    }
}

/// Which dialog or menu stands above the panel. One at a
/// time, the native modal rule; the send-link picker
/// remembers whether closing returns to the join dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Sheet {
    /// Nothing above the panel.
    #[default]
    None,
    /// The header kebab menu: the two call-link doors.
    Kebab,
    /// The new-call contact picker.
    NewCallPicker,
    /// The call-a-number dialpad.
    Dialpad,
    /// The create call-link dialog.
    LinkCreate,
    /// The join with a link dialog.
    LinkJoin,
    /// The send-link destination picker.
    LinkSend {
        /// Opened from the join dialog's Share action:
        /// closing without sending returns there.
        from_join: bool,
    },
    /// The in-call add-people picker.
    InvitePicker,
    /// Confirm clearing this peer's history from the
    /// detail page. Confirmation is the caller's delete;
    /// this sheet only asks.
    ClearPeerHistory,
}

/// A text field the caller's editor owns. Taps ask for
/// focus; the value paints as the caller holds it in
/// [`CallsState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    /// Panel search.
    PanelSearch,
    /// New-call picker search.
    PickerSearch,
    /// Join dialog link text.
    LinkInput,
    /// Send-link picker search.
    LinkSendSearch,
    /// Invite picker search.
    InviteSearch,
}

/// The call-a-number dial sheet's state. The lookup's
/// three outcomes stay distinct in the state itself: a
/// check in flight, a definitive not-on-WhatsApp answer,
/// and a failed lookup (an error, never reported as not
/// found).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DialState {
    /// The number as typed, any formatting; the backend
    /// boundary normalizes it.
    pub number: String,
    /// The number whose lookup is in flight, as typed. An
    /// outcome moves the sheet only for this exact input.
    pub checking: Option<String>,
    /// The number the server answered is not on WhatsApp.
    pub not_found: Option<String>,
    /// The lookup failed, in user words, shown on the sheet.
    pub error: Option<String>,
}

impl DialState {
    /// One keypad press: a digit appends until the ceiling,
    /// `+` leads only, `<` backspaces. Anything else is
    /// eaten. Editing clears the standing outcome: it was
    /// about a different number.
    pub fn press(&mut self, key: &str) {
        let before = self.number.clone();
        match key {
            "<" => {
                self.number.pop();
            }
            "+" => {
                if self.number.is_empty() {
                    self.number.push('+');
                }
            }
            digit
                if digit.len() == 1
                    && digit.bytes().all(|b| b.is_ascii_digit())
                    && self.digit_count() < MAX_PHONE_DIGITS =>
            {
                self.number.push_str(digit);
            }
            _ => {}
        }
        if self.number != before {
            self.not_found = None;
            self.error = None;
        }
    }

    /// Digits typed, formatting aside.
    #[must_use]
    pub fn digit_count(&self) -> usize {
        self.number.chars().filter(char::is_ascii_digit).count()
    }

    /// Whether the typed number may submit: seven to
    /// fifteen digits, and no lookup already in flight.
    #[must_use]
    pub fn can_submit(&self) -> bool {
        (7..=MAX_PHONE_DIGITS).contains(&self.digit_count()) && self.checking.is_none()
    }

    /// The not-on-WhatsApp line for the standing outcome,
    /// formatted with the number that earned it.
    #[must_use]
    pub fn not_found_line(&self, locale: Locale) -> Option<String> {
        self.not_found.as_deref().map(|phone| sf("chats.not_on_whatsapp", locale, "phone", phone))
    }
}

// ----------------------------------------------------------------
// Actions
// ----------------------------------------------------------------

/// Everything these surfaces can ask the caller to do.
/// State mutations [`CallsState::apply`] can settle are
/// reported the same way as the ones only the caller can
/// run, so render stays stateless and ownership stays in
/// one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallsAction {
    /// Header back arrow.
    Back,
    /// Open the full Favorites page (See all).
    SeeAllFavorites,
    /// Open one peer's history detail (the row's info
    /// affordance, long-press or trailing chevron target).
    OpenHistoryDetail(String),
    /// A text field asks for focus and editing.
    FocusField(Field),
    /// Clear one search field.
    ClearSearch(Field),
    /// Portrait search icon: unfold or fold the pill.
    ToggleSearch,
    /// Pick the All / Missed chip.
    SetFilter(CallFilter),
    /// Retry the history fetch (the failed view).
    RetryHistory,
    /// Header kebab.
    OpenKebab,
    /// Close whatever sheet stands (X, Escape, backdrop).
    CloseSheet,
    /// Green new-call circle, portrait New call pill, or
    /// the empty state's Start a call tile.
    OpenNewCallPicker,
    /// Empty state's Call a number tile.
    OpenDialpad,
    /// Kebab or empty-state tile: create a call link.
    OpenLinkCreate,
    /// Kebab: join with a link.
    OpenLinkJoin,
    /// Open a peer's chat (favorite row body, detail
    /// message action). Calling is a separate tap.
    OpenChat(String),
    /// Start a call to a peer in this kind (call-back,
    /// favorite discs, picker discs, detail actions).
    StartCall {
        /// The peer chat's id.
        peer_id: String,
        /// Voice or video.
        kind: CallKind,
    },
    /// Picker row tap: select, dial nothing. Enter on the
    /// selection dials voice through [`Self::PickerEnter`].
    SelectPickerContact(String),
    /// Enter in the picker: dial the selected row, voice.
    PickerEnter,
    /// One dialpad key.
    DialKey(&'static str),
    /// Dialpad confirm: look the number up, then call it.
    DialSubmit,
    /// Pick the link kind in the create dialog.
    SetLinkKind(CallKind),
    /// Flip Require approval to join in the create dialog.
    ToggleLinkApproval,
    /// Create the link with the standing choices.
    CreateLink,
    /// Copy the created or previewed link.
    CopyLink(String),
    /// Share the previewed link through the OS share sheet.
    ShareLink(String),
    /// Open the send-link picker for this URL.
    OpenLinkSend {
        /// The link to send.
        url: String,
        /// From the join dialog rather than the create one.
        from_join: bool,
    },
    /// Send the standing link to this chat as a message.
    SendLinkTo(String),
    /// Preview the typed join link. Fires as the field
    /// settles; the state dedupes repeat dispatches.
    PreviewLink,
    /// Join the previewed link call.
    JoinLink,
    /// Accept the incoming call.
    AcceptCall,
    /// Decline the incoming call.
    DeclineCall,
    /// End the live call.
    EndCall,
    /// Flip mute, speaker, camera or hand.
    /// [`CallsState::apply`] flips the display and queues
    /// the backup; the caller reads the value to send off
    /// the active call and settles or fails the queue.
    ToggleControl(ControlKind),
    /// Send this reaction, or clear it when it already
    /// stands. `apply` settles the display; the caller
    /// sends [`ActiveCall::my_reaction`].
    SendReaction(String),
    /// Open the add-people picker from the stage.
    OpenInvitePicker,
    /// Invite this contact into the live call.
    InviteParticipant(String),
    /// Admit one waiting user.
    AdmitWaiting(String),
    /// Deny one waiting user.
    DenyWaiting(String),
    /// Flip waiting-room approval on the live call.
    ToggleApproval(bool),
    /// Pin a participant's tile to the stage.
    PinStageParticipant(String),
    /// Ask to clear this peer's history (detail page).
    AskClearPeerHistory,
    /// Confirmed: delete this peer's history entries.
    ClearPeerHistory(String),
}

/// Callback into the caller entity, one action per tap. A
/// plain function pointer, like `business::BusinessHandler`.
pub type CallsHandler<T> = fn(&mut T, CallsAction, &mut Context<T>);

// ----------------------------------------------------------------
// State
// ----------------------------------------------------------------

/// Calls state the caller entity owns: the open page and
/// sheet, searches and filter, picker selection, the dial
/// sheet, both link dialogs, and the one live call.
/// History and contacts stay with the caller and arrive
/// per frame in [`CallsProps`], so they can be rebuilt
/// without stale copies.
#[derive(Debug, Clone, Default)]
pub struct CallsState {
    /// The open panel page.
    pub page: CallsPage,
    /// The dialog or menu above the panel, if any.
    pub sheet: Sheet,
    /// Panel search text as typed.
    pub search: String,
    /// Portrait search pill unfolded. The wide panel's pill
    /// is always open and ignores this.
    pub search_open: bool,
    /// All / Missed filter.
    pub filter: CallFilter,
    /// New-call picker search text.
    pub picker_search: String,
    /// Picker selection: a row tap selects and nothing
    /// else; no row is selected at rest.
    pub picker_selected: Option<String>,
    /// The dial sheet.
    pub dial: DialState,
    /// Create dialog: the kind the link will be. Video at
    /// rest, the egui default.
    pub link_create_kind: CallKind,
    /// Create dialog: Require approval to join.
    pub link_create_approval: bool,
    /// The created link, once the backend answers. Its
    /// approval choice rides to the join.
    pub link_created: Option<CreatedLink>,
    /// Join dialog link text as typed or pasted.
    pub link_input: String,
    /// Join preview, once the backend answers. It counts
    /// as the field's preview only while the field holds
    /// the attempted text or the canonical URL.
    pub link_preview: Option<LinkPreview>,
    /// The trimmed text the standing resolution was
    /// dispatched for; a repeat dispatch is not repeated.
    pub link_attempt: String,
    /// Join dialog inline error, in user words, shown
    /// inside the dialog under the field, never only as a
    /// toast.
    pub link_error: Option<String>,
    /// A link create or preview is in flight.
    pub link_busy: bool,
    /// Send-link picker: the URL it will send.
    pub link_send_url: String,
    /// Send-link picker search text.
    pub link_send_search: String,
    /// Invite picker search text.
    pub invite_search: String,
    /// The field the caller's editor is editing, for the
    /// accent edge.
    pub focused: Option<Field>,
    /// The one live call, if any.
    pub active: Option<ActiveCall>,
    /// An incoming call waiting for the stage to clear.
    pub pending_incoming: Option<PendingIncoming>,
    /// Scroll positions of the virtualized history and
    /// favorites lists, kept across frames.
    pub history_scroll: crate::r#virtual::ListScroll,
    /// The favorites page list's scroll position.
    pub favorites_scroll: crate::r#virtual::ListScroll,
    /// Sheet scroll, keyed by the standing sheet, so
    /// a Tab landing on a sheet row or control
    /// reveals it and another sheet opens at the top.
    pub sheet_scroll: crate::r#virtual::StandingScroll,
    /// Standing panel scroll below the virtualization
    /// line, keyed by the standing page, its subject,
    /// filter and search, so a Tab landing on a
    /// standing row or control reveals it and another
    /// page opens at the top.
    pub standing_scroll: crate::r#virtual::StandingScroll,
    /// Stage sections scroll, keyed by the standing
    /// call, so a Tab landing on a waiting-room
    /// control reveals it and another call opens at
    /// the top.
    pub stage_scroll: crate::r#virtual::StandingScroll,
}

impl CallsState {
    /// Fresh state with the egui defaults: video link kind,
    /// approval off, All filter, list page, no sheet.
    #[must_use]
    pub fn new() -> Self {
        Self { link_create_kind: CallKind::Video, ..Self::default() }
    }

    /// Whether a call holds the stage. A second call start
    /// is refused by the caller with the already-in-progress
    /// wording; this is the fact it checks.
    #[must_use]
    pub fn call_in_progress(&self) -> bool {
        self.active.as_ref().is_some_and(|call| call.phase.is_live())
    }

    /// The join preview that still belongs to the field:
    /// the field holds the attempted text or the canonical
    /// URL. Editing the field past either orphans it, and
    /// an orphaned preview never paints as this link's.
    #[must_use]
    pub fn standing_preview(&self) -> Option<&LinkPreview> {
        let preview = self.link_preview.as_ref()?;
        let field = self.link_input.trim();
        (field == self.link_attempt || field == preview.url).then_some(preview)
    }

    /// The approval choice armed for a join of `url`: the
    /// created link's choice when the joined URL is the one
    /// this device created, else `None`. Applied once the
    /// link call goes Active, never at creation.
    #[must_use]
    pub fn join_approval_for(&self, url: &str) -> Option<bool> {
        self.link_created
            .as_ref()
            .filter(|created| created.url == url)
            .map(|created| created.approval)
    }

    // -- backend event intake -----------------------------------

    /// An incoming call arrived. It takes the stage when
    /// free; while another call holds it, the first such
    /// call waits and later ones are dropped, the backend's
    /// ringing-slot rule. Returns whether it was kept.
    pub fn note_incoming(&mut self, incoming: PendingIncoming) -> bool {
        if !self.call_in_progress() {
            self.active = Some(incoming.present());
            true
        } else if self.pending_incoming.is_none() {
            self.pending_incoming = Some(incoming);
            true
        } else {
            false
        }
    }

    /// This device placed a call: it takes the stage in
    /// Ringing, or Connecting for a link join. Refused
    /// while another call stands; the caller says so.
    pub fn note_outgoing(&mut self, call: ActiveCall) -> bool {
        if self.call_in_progress() {
            return false;
        }
        self.active = Some(call);
        true
    }

    /// The live call moved phase. Active stamps connected;
    /// Ended clears the stage and presents a waiting
    /// incoming call. Returns the ended call so the caller
    /// can write its history record, or `None`.
    pub fn note_phase(&mut self, phase: CallPhase) -> Option<ActiveCall> {
        let call = self.active.as_mut()?;
        call.phase = phase;
        call.action_pending = false;
        if phase == CallPhase::Active {
            call.connected = true;
        }
        if phase != CallPhase::Ended {
            return None;
        }
        let ended = self.active.take()?;
        if let Some(waiting) = self.pending_incoming.take() {
            self.active = Some(waiting.present());
        }
        Some(ended)
    }

    /// Another device answered or declined the ringing
    /// call: it ends as AnsweredElsewhere, never as missed.
    pub fn note_ended_elsewhere(&mut self) -> Option<ActiveCall> {
        if let Some(call) = self.active.as_mut() {
            call.ended_elsewhere = true;
        }
        self.note_phase(CallPhase::Ended)
    }

    /// One second of talk time. Only Active counts; a tick
    /// racing a phase change is eaten.
    pub fn tick(&mut self) {
        if let Some(call) = self.active.as_mut() {
            if call.phase == CallPhase::Active {
                call.seconds = call.seconds.saturating_add(1);
            }
        }
    }

    /// The backend answered a link creation.
    pub fn note_link_created(&mut self, created: CreatedLink) {
        self.link_busy = false;
        self.link_created = Some(created);
    }

    /// The backend answered a link preview for the
    /// attempted text. A preview for text the field no
    /// longer holds is dropped, never painted.
    pub fn note_link_preview(&mut self, preview: LinkPreview) {
        self.link_busy = false;
        if self.link_input.trim() == self.link_attempt || self.link_input.trim() == preview.url {
            self.link_preview = Some(preview);
            self.link_error = None;
        }
    }

    /// A link create or preview failed, in user words.
    pub fn note_link_failed(&mut self, message: String) {
        self.link_busy = false;
        self.link_error = Some(message);
    }

    /// The dial lookup answered not-on-WhatsApp, for the
    /// exact number dispatched. A stale answer is dropped.
    pub fn note_dial_not_found(&mut self, phone: &str) {
        if self.dial.checking.as_deref() == Some(phone) {
            self.dial.checking = None;
            self.dial.not_found = Some(phone.to_owned());
            self.dial.error = None;
        }
    }

    /// The dial lookup failed, in user words. A failure is
    /// an error line, never a not-found line.
    pub fn note_dial_failed(&mut self, message: String) {
        self.dial.checking = None;
        self.dial.error = Some(message);
    }

    /// The dial lookup resolved: the sheet closes and the
    /// caller places the voice call to the resolved peer.
    pub fn note_dial_resolved(&mut self) {
        self.dial.checking = None;
        self.dial.not_found = None;
        self.dial.error = None;
        if self.sheet == Sheet::Dialpad {
            self.sheet = Sheet::None;
        }
    }

    fn close_sheet(&mut self) {
        self.sheet = match self.sheet {
            // Closing the send picker without sending returns
            // to the join dialog it was opened from.
            Sheet::LinkSend { from_join: true } => Sheet::LinkJoin,
            _ => Sheet::None,
        };
        self.picker_selected = None;
        self.focused = None;
    }

    /// Fold one tap into the state. Returns `true` when the
    /// action settled here; `false` hands it back to the
    /// caller, which owns the account, the sends and the OS.
    /// Optimistic flips settle the display and still return
    /// `false` (the caller sends); guarded submits return
    /// `true` when the guard ate the tap. See the module
    /// note.
    pub fn apply(&mut self, action: CallsAction) -> bool {
        match action {
            CallsAction::Back => match self.page.parent() {
                Some(parent) => {
                    self.page = parent;
                    true
                }
                None => false,
            },
            CallsAction::SeeAllFavorites => {
                self.page = CallsPage::FavoritesAll;
                true
            }
            CallsAction::OpenHistoryDetail(peer_id) => {
                self.page = CallsPage::HistoryDetail { peer_id };
                true
            }
            CallsAction::FocusField(field) => {
                self.focused = Some(field);
                true
            }
            CallsAction::ClearSearch(field) => {
                match field {
                    Field::PanelSearch => self.search.clear(),
                    Field::PickerSearch => self.picker_search.clear(),
                    Field::LinkInput => {
                        self.link_input.clear();
                        self.link_preview = None;
                        self.link_attempt.clear();
                        self.link_error = None;
                    }
                    Field::LinkSendSearch => self.link_send_search.clear(),
                    Field::InviteSearch => self.invite_search.clear(),
                }
                true
            }
            CallsAction::ToggleSearch => {
                self.search_open = !self.search_open;
                if !self.search_open {
                    self.search.clear();
                }
                true
            }
            CallsAction::SetFilter(filter) => {
                self.filter = filter;
                true
            }
            CallsAction::OpenKebab => {
                self.sheet = Sheet::Kebab;
                true
            }
            CallsAction::CloseSheet => {
                self.close_sheet();
                true
            }
            CallsAction::OpenNewCallPicker => {
                self.picker_search.clear();
                self.picker_selected = None;
                self.sheet = Sheet::NewCallPicker;
                true
            }
            CallsAction::OpenDialpad => {
                self.dial = DialState::default();
                self.sheet = Sheet::Dialpad;
                true
            }
            CallsAction::OpenLinkCreate => {
                self.link_created = None;
                self.link_error = None;
                self.sheet = Sheet::LinkCreate;
                true
            }
            CallsAction::OpenLinkJoin => {
                self.link_preview = None;
                self.link_attempt.clear();
                self.link_error = None;
                self.sheet = Sheet::LinkJoin;
                true
            }
            CallsAction::SelectPickerContact(id) => {
                self.picker_selected = Some(id);
                true
            }
            CallsAction::DialKey(key) => {
                self.dial.press(key);
                true
            }
            CallsAction::DialSubmit => {
                if !self.dial.can_submit() {
                    return true;
                }
                self.dial.not_found = None;
                self.dial.error = None;
                self.dial.checking = Some(self.dial.number.trim().to_owned());
                false
            }
            CallsAction::SetLinkKind(kind) => {
                self.link_create_kind = kind;
                true
            }
            CallsAction::ToggleLinkApproval => {
                self.link_create_approval = !self.link_create_approval;
                true
            }
            CallsAction::CreateLink => {
                if self.link_busy || self.link_created.is_some() {
                    return true;
                }
                self.link_busy = true;
                self.link_error = None;
                false
            }
            CallsAction::OpenLinkSend { url, from_join } => {
                self.link_send_url = url;
                self.link_send_search.clear();
                self.sheet = Sheet::LinkSend { from_join };
                true
            }
            CallsAction::PreviewLink => {
                let link = self.link_input.trim().to_owned();
                if link.is_empty() {
                    // The empty error is the state's to paint;
                    // its wording resolves at render so a locale
                    // switch rewords it. Stored as the key.
                    self.link_error = Some("call.link_error_empty".to_owned());
                    return true;
                }
                if self.link_busy || link == self.link_attempt {
                    return true;
                }
                self.link_preview = None;
                self.link_error = None;
                self.link_attempt = link;
                self.link_busy = true;
                false
            }
            CallsAction::OpenInvitePicker => {
                // The add-people disc stands only on the
                // group row, connecting or active, and rests
                // while an accept, decline or end send is
                // latched; a tap outside that drawing is
                // eaten, never a sheet over a ringing or
                // ending stage.
                let drawn = self.active.as_ref().is_some_and(|call| {
                    call.shape.group
                        && !call.action_pending
                        && matches!(call.phase, CallPhase::Connecting | CallPhase::Active)
                });
                if drawn {
                    self.invite_search.clear();
                    self.sheet = Sheet::InvitePicker;
                }
                true
            }
            CallsAction::AskClearPeerHistory => {
                self.sheet = Sheet::ClearPeerHistory;
                true
            }
            CallsAction::AcceptCall | CallsAction::DeclineCall | CallsAction::EndCall => {
                let Some(call) = self.active.as_mut() else {
                    return true;
                };
                if call.action_pending || !call.phase.is_live() {
                    return true;
                }
                if matches!(action, CallsAction::DeclineCall) {
                    call.declined = true;
                }
                call.action_pending = true;
                false
            }
            CallsAction::ToggleControl(kind) => {
                // The flip settles the display here; returning
                // false hands the send to the caller. A phase
                // that cannot perform it eats the tap.
                match self.active.as_mut() {
                    Some(call) => call.flip_control(kind).is_none(),
                    None => true,
                }
            }
            CallsAction::SendReaction(emoji) => match self.active.as_mut() {
                Some(call) => call.send_reaction(&emoji).is_none(),
                None => true,
            },
            CallsAction::AdmitWaiting(id) | CallsAction::DenyWaiting(id) => {
                let Some(call) = self.active.as_mut() else {
                    return true;
                };
                if call.waiting_pending(&id) {
                    return true;
                }
                call.note_waiting_send(&id);
                false
            }
            CallsAction::ToggleApproval(required) => {
                let Some(call) = self.active.as_mut() else {
                    return true;
                };
                call.note_approval_send(required);
                if let Some(waiting) = call.waiting.as_mut() {
                    waiting.approval_required = required;
                }
                false
            }
            CallsAction::InviteParticipant(id) => {
                let Some(call) = self.active.as_mut() else {
                    return true;
                };
                call.note_invite_send(&id);
                self.sheet = Sheet::None;
                false
            }
            CallsAction::PinStageParticipant(id) => {
                if let Some(call) = self.active.as_mut() {
                    call.stage_participant = Some(id);
                }
                true
            }
            CallsAction::SendLinkTo(_) => {
                self.sheet = Sheet::None;
                false
            }
            CallsAction::ClearPeerHistory(_) => {
                self.sheet = Sheet::None;
                self.page = CallsPage::List;
                false
            }
            // The caller's: fetches, chat opens, call starts,
            // picker Enter, clipboard, share, join.
            CallsAction::RetryHistory
            | CallsAction::OpenChat(_)
            | CallsAction::StartCall { .. }
            | CallsAction::PickerEnter
            | CallsAction::CopyLink(_)
            | CallsAction::ShareLink(_)
            | CallsAction::JoinLink => false,
        }
    }
}

// ----------------------------------------------------------------
// Props
// ----------------------------------------------------------------

/// Everything one frame of the Calls surfaces paints.
/// Every list is the caller's; an empty list renders its
/// empty state, never invented calls or contacts.
#[derive(Debug, Clone, Copy)]
pub struct CallsProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Interface locale.
    pub locale: Locale,
    /// Caller-owned calls state.
    pub state: &'a CallsState,
    /// The roster: favorites, picker and send-link draw
    /// from it; history rows resolve names and photos
    /// through it.
    pub contacts: &'a [Contact],
    /// Call history, newest first.
    pub history: &'a [HistoryEntry],
    /// Where the history load stands.
    pub history_load: &'a LoadState,
    /// Portrait slice: big title, search icon, chip strip,
    /// New call pill. The wide panel is the default.
    pub portrait: bool,
    /// Live mode: calls can start. In the offline demo a
    /// call tap opens the chat instead, never a fake call;
    /// the caller enforces it, the surfaces paint the same.
    pub live_mode: bool,
    /// A camera can open on this machine. While false the
    /// camera disc leaves the in-call stage row; the video
    /// call action on list rows stands regardless, as
    /// native paints it.
    pub camera_available: bool,
    /// Caller's clock, unix seconds, for relative days.
    pub now_unix: i64,
    /// Caller's zone offset in minutes east of UTC.
    pub tz_offset_minutes: i32,
    /// Paint the encryption footer under the panel. The
    /// single-pane slice drops it, as the egui panel does.
    pub e2ee_footer: bool,
    /// Content width the empty-state tiles size off,
    /// padding excluded.
    pub width: f32,
}

impl<'a> CallsProps<'a> {
    /// The roster contact behind an id, when it stands.
    #[must_use]
    pub fn contact(&self, id: &str) -> Option<&'a Contact> {
        self.contacts.iter().find(|c| c.id == id)
    }
}

/// Each Recent row's contact seat, resolved for the
/// whole run at once. The per-row roster scan this
/// replaces stood rows-times-roster in front of the
/// harvest cache, on the virtual list and the short
/// list alike, so a repaint paid the product before
/// the key walk could replay anything. A short run
/// over a short roster keeps the plain scan and pays
/// no hashing; past both lines one hash index over
/// the roster answers every row, the first contact
/// under a repeated id standing exactly as the
/// scan's first match did.
fn resolve_contacts<'a>(
    contacts: &'a [Contact],
    rows: &[GroupedRow],
) -> Vec<Option<&'a Contact>> {
    if rows.len() <= 8 || contacts.len() <= 32 {
        return rows
            .iter()
            .map(|row| contacts.iter().find(|contact| contact.id == row.entry.peer_id))
            .collect();
    }
    let mut by_id: std::collections::HashMap<&str, &Contact> =
        std::collections::HashMap::with_capacity(contacts.len());
    for contact in contacts {
        by_id.entry(contact.id.as_str()).or_insert(contact);
    }
    rows.iter()
        .map(|row| by_id.get(row.entry.peer_id.as_str()).copied())
        .collect()
}

// ----------------------------------------------------------------
// Keyboard focus stops
// ----------------------------------------------------------------

/// One keyboard focus stop on a calls sheet: the painted
/// control's stable id, its accessible name, and the
/// action Enter and Space dispatch, the same action its
/// click fires. The sheet paints inside the panel (the
/// invite sheet over the call stage), so its stops
/// collect apart from the panel around them and the
/// shell traps Tab on them in its dialog group, the
/// channels sheet pattern. Panel and stage controls
/// sharing the sheet helpers register into the outer
/// collection the shell opens to carry the ring in,
/// and the shell drops those stops: only the parked
/// sheet stops enter the registry, so the panel paint
/// and its virtualized rows stay exactly as they
/// stood.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusStop {
    /// Stable control id, the element id it paints with,
    /// interned so a replayed stop registers by sharing
    /// its allocation instead of cloning the string
    /// into the standing collection or the registry
    /// each frame.
    pub id: std::rc::Rc<str>,
    /// Accessible name, the control's own label,
    /// interned the same way.
    pub label: std::rc::Rc<str>,
    /// The click action, dispatched whole on activation.
    pub action: CallsAction,
}

thread_local! {
    static FOCUS_COLLECT: std::cell::RefCell<
        Option<(Option<String>, Vec<FocusStop>, crate::primitives::FocusIdIndex)>,
    > =
        const { std::cell::RefCell::new(None) };
    static SHEET_FOCUS_STOPS: std::cell::RefCell<Vec<FocusStop>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Paint `render` while collecting the focus stops its
/// controls register, in painted order, with
/// `focused_stop` naming the shell's standing ring so
/// the focused control paints its ring. Outside a
/// collection registration is a no-op and no ring
/// paints, so a panel, stage or screenshot paint that
/// stands outside the sheet trap stays exact. A nested
/// collection (the sheet inside the panel render)
/// carries the ring in through
/// [`collecting_focused_stop`] and restores the outer
/// collection whole.
pub fn collect_focus_stops<R>(
    focused_stop: Option<&str>,
    render: impl FnOnce() -> R,
) -> (R, Vec<FocusStop>) {
    let previous = FOCUS_COLLECT.with(|slot| {
        slot.replace(Some((
            focused_stop.map(str::to_owned),
            Vec::new(),
            crate::primitives::FocusIdIndex::new(),
        )))
    });
    let painted = render();
    let stops = FOCUS_COLLECT.with(|slot| {
        let collected = slot.replace(previous);
        collected.map(|(_, stops, _)| stops).unwrap_or_default()
    });
    (painted, stops)
}

/// Register one painted control as a focus stop and
/// answer whether the shell ring stands on it, so the
/// caller paints the ring in the same breath. A second
/// registration under one id keeps the first, the
/// settings registry rule: one id, one stop, painted
/// order preserved.
fn register_focus_stop(id: &str, label: &str, action: CallsAction) -> bool {
    FOCUS_COLLECT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some((focused, stops, index)) = slot.as_mut() else {
            return false;
        };
        if index.admits_at(id, stops.len(), |seat| &*stops[seat].id) {
            // Intern only once the stop stands admitted,
            // so an overlay paint collecting nothing and
            // a duplicate id allocate nothing, and a
            // blank label shares the id allocation.
            let id: std::rc::Rc<str> = id.into();
            let label: std::rc::Rc<str> =
                if label.trim().is_empty() { id.clone() } else { label.into() };
            stops.push(FocusStop { id, label, action });
        }
        focused.as_deref() == Some(id)
    })
}

/// The shell ring the standing collection paints, for
/// the sheet collection nested inside the panel or
/// stage render to carry in. `None` outside a
/// collection or with no ring standing.
fn collecting_focused_stop() -> Option<String> {
    FOCUS_COLLECT.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|(focused, _, _)| focused.clone())
    })
}

/// The identity of the stop the shell ring stands
/// on in the standing collection, hashed whole over
/// its id, its name and its action, so the reveal
/// latch names the piece by the stop inside it: a
/// piece swapped under the same index (a query
/// reordering the rows, a post landing above the
/// ring) and another stop inside the same piece (a
/// reaction pill, a confirm button, a dialpad key)
/// each queue their reveal again. Zero while no
/// ring stands in the collection or its stop has
/// not registered yet, the index alone naming the
/// landing then.
fn collecting_focused_name() -> u64 {
    FOCUS_COLLECT.with(|slot| {
        let slot = slot.borrow();
        let Some((focused, stops, _)) = slot.as_ref() else {
            return 0;
        };
        let Some(focused) = focused.as_deref() else {
            return 0;
        };
        stops
            .iter()
            .find(|stop| &*stop.id == focused)
            .map_or(0, |stop| {
                crate::r#virtual::key_hash(&(
                    &*stop.id,
                    &*stop.label,
                    format!("{:?}", stop.action),
                ))
            })
    })
}

/// Register one stop whose id and label already stand
/// interned, a replay's shape: the standing
/// collection shares the harvested allocations, so a
/// repaint clones no string however long the list
/// stands. A blank label names its id, sharing that
/// allocation, the registry rule whole.
fn register_interned_stop(
    id: std::rc::Rc<str>,
    label: std::rc::Rc<str>,
    action: CallsAction,
) -> bool {
    FOCUS_COLLECT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some((focused, stops, index)) = slot.as_mut() else {
            return false;
        };
        if index.admits_at(&id, stops.len(), |seat| &*stops[seat].id) {
            let label = if label.trim().is_empty() { id.clone() } else { label };
            stops.push(FocusStop { id: id.clone(), label, action });
        }
        focused.as_deref() == Some(&*id)
    })
}

/// Whether a focus collection stands open, so a
/// virtualized body harvests its row stops only for
/// the shell registry, never for a screenshot paint.
fn focus_collection_active() -> bool {
    FOCUS_COLLECT.with(|slot| slot.borrow().is_some())
}

/// Build one virtualized row inside a ring-only
/// collection naming the captured shell ring, so the
/// focused row and its discs paint their ring in the
/// window paint. The stops it registers drop: the
/// standing collection already harvested every row
/// in painted order before the list closure was
/// built, off-screen rows included.
fn collect_closure_ring<R>(focused_stop: Option<&str>, build: impl FnOnce() -> R) -> R {
    collect_focus_stops(focused_stop, build).0
}

/// Build one direct child of a sheet scroll body
/// inside its own collection, replay its stops into
/// the standing collection in painted order, and
/// answer whether the shell ring stands on a stop
/// inside it, so the caller reveals that child once
/// per Tab landing. The child builds once and paints
/// its ring under the captured ring exactly as a
/// direct build does; a stop an earlier child already
/// registered keeps its first place through the one
/// registry rule. Outside a collection the child
/// builds directly and rings nothing, the overlay
/// and screenshot rule.
fn standing_child<R>(build: impl FnOnce() -> R) -> (R, bool) {
    if !focus_collection_active() {
        return (build(), false);
    }
    let focused = collecting_focused_stop();
    let (painted, stops) = collect_focus_stops(focused.as_deref(), build);
    let mut ring = false;
    for stop in stops {
        if focused.as_deref() == Some(&*stop.id) {
            ring = true;
        }
        register_interned_stop(stop.id, stop.label, stop.action);
    }
    (painted, ring)
}

/// Append one sheet child, naming the first child
/// the Tab ring stands on: a later child registering
/// the same stop id keeps the first child's place,
/// the registry's first registration rule.
fn push_standing_child(
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
    child: AnyElement,
    ring: bool,
) {
    if ring && focused_child.is_none() {
        *focused_child = Some(children.len());
    }
    children.push(child);
}

/// Build one piece of a sheet body as a direct child
/// of the sheet scroll and append it, so a Tab
/// landing on a stop inside it reveals that piece
/// below the fold.
fn push_standing_piece(
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
    build: impl FnOnce() -> AnyElement,
) {
    let (child, ring) = standing_child(build);
    push_standing_child(children, focused_child, child, ring);
}

/// [`push_standing_piece`] for a sheet body that
/// stood as one column with a gap between its
/// pieces: each piece carries the gap above it, so
/// the pieces stand direct in the sheet scroll at
/// the same offsets the one column painted them.
fn push_spaced_piece(
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
    gap: f32,
    build: impl FnOnce() -> AnyElement,
) {
    let first = children.is_empty();
    push_standing_piece(children, focused_child, move || {
        div().pt(px(if first { 0.0 } else { gap })).child(build()).into_any_element()
    });
}

/// Register one favorite row's own stop, ahead of
/// its call discs in painted order, and answer
/// whether the ring stands on it. The action is the
/// row tap whole: open the chat. The standing paint
/// and the virtual harvest register through here.
fn register_favorite_row_stop(position: usize, contact: &Contact, locale: Locale) -> bool {
    register_focus_stop(
        &format!("calls-favorite-{position}"),
        &favorite_name(contact, locale),
        CallsAction::OpenChat(contact.id.clone()),
    )
}

/// The Recent row label, the row aria name whole:
/// the peer name with its grouped count, then the
/// subtitle line under it.
fn history_row_label(
    row: &GroupedRow,
    contact: Option<&Contact>,
    locale: Locale,
    now_unix: i64,
    tz_offset_minutes: i32,
) -> String {
    let name = history_name(contact, Some(&row.entry), locale);
    let subtitle = if row.entry.missed {
        missed_subtitle(&row.entry, now_unix, tz_offset_minutes, locale)
    } else {
        day_time_line(&row.entry, now_unix, tz_offset_minutes, locale)
    };
    format!("{}{}, {}", name, row.count_suffix(), subtitle)
}

/// Register one Recent row's own stop, ahead of its
/// info and call-back discs in painted order, and
/// answer whether the ring stands on it. The action
/// is the row tap whole: call the peer back in the
/// entry's kind.
fn register_history_row_stop(
    position: usize,
    row: &GroupedRow,
    contact: Option<&Contact>,
    locale: Locale,
    now_unix: i64,
    tz_offset_minutes: i32,
) -> bool {
    register_focus_stop(
        &format!("calls-recent-{position}"),
        &history_row_label(row, contact, locale, now_unix, tz_offset_minutes),
        CallsAction::StartCall { peer_id: row.entry.peer_id.clone(), kind: row.entry.kind },
    )
}

/// One call disc's label: the kind word, then who
/// it calls, the row paint and the harvest reading
/// the one derivation.
fn call_disc_label(kind: CallKind, name: &str, locale: Locale) -> String {
    format!("{}, {}", s(kind.label_key(), locale), name)
}

/// The Recent info disc's label, the call disc
/// label's history twin.
fn history_info_label(name: &str, locale: Locale) -> String {
    format!("{}, {}", s("calls.history_detail", locale), name)
}

/// The Recent call-back disc's label.
fn history_back_label(name: &str, locale: Locale) -> String {
    format!("{}, {}", s("calls.call_back", locale), name)
}

/// Register one favorite row's call disc stops in
/// painted order, the harvest twin of the discs the
/// row paint builds through [`call_disc_button`]:
/// same ids, labels and actions, no element built.
fn register_favorite_disc_stops(position: usize, contact: &Contact, locale: Locale) {
    let name = favorite_name(contact, locale);
    for kind in FAVORITE_CALL_KINDS {
        register_focus_stop(
            &format!("calls-favorite-call-{}", position * 2 + usize::from(kind.is_video())),
            &call_disc_label(kind, &name, locale),
            CallsAction::StartCall { peer_id: contact.id.clone(), kind },
        );
    }
}

/// Register one Recent row's info and call-back disc
/// stops in painted order, the harvest twin of the
/// discs the row paint builds.
fn register_history_disc_stops(
    position: usize,
    row: &GroupedRow,
    contact: Option<&Contact>,
    locale: Locale,
) {
    let name = history_name(contact, Some(&row.entry), locale);
    register_focus_stop(
        &format!("calls-recent-info-{position}"),
        &history_info_label(&name, locale),
        CallsAction::OpenHistoryDetail(row.entry.peer_id.clone()),
    );
    register_focus_stop(
        &format!("calls-recent-back-{position}"),
        &history_back_label(&name, locale),
        CallsAction::StartCall { peer_id: row.entry.peer_id.clone(), kind: row.entry.kind },
    );
}

/// The raw name leg a favorite stop label reads: the
/// contact name whole, or empty when it stands blank,
/// so the label falls to the no-caller-ID wording
/// under the locale and a blank-to-whitespace move
/// never invalidates a standing harvest.
fn favorite_name_leg(contact: &Contact) -> &str {
    if contact.name.trim().is_empty() {
        ""
    } else {
        &contact.name
    }
}

/// The duration leg a Recent row label reads: the
/// talk time stands only on a connected row, so a
/// missed row's recorded seconds never invalidate.
fn recent_duration_leg(row: &GroupedRow) -> u32 {
    if row.entry.missed {
        0
    } else {
        row.entry.duration_secs
    }
}

/// The count leg a Recent row label reads: the
/// grouped suffix stands only past one call, so a
/// single row's count never invalidates.
fn recent_count_leg(row: &GroupedRow) -> usize {
    if row.count > 1 {
        row.count
    } else {
        0
    }
}

/// The calls harvest cache key: every input a
/// virtualized calls row's stops read, one variant
/// per list shape, in painted order. A Recent row
/// reads its position (the order here), the peer id
/// and kind (its actions), and the row label: the
/// resolved name leg, the grouped count leg, the
/// missed flag, the start second and the duration
/// leg under the locale, the zone offset and the
/// standing local day, the one leg the clock feeds
/// the relative day, so a repaint inside the day
/// replays and midnight rebuilds once. A favorite
/// row reads its position, the contact id (its
/// actions) and the name leg under the locale, the
/// disc kinds standing constant. Paint-only legs
/// (avatars, addresses, subtitles, direction, the
/// group flag, the entry id) never invalidate. The
/// key stands whole and compares whole, never
/// hashed, so a hit replays exactly the stops the
/// standing rows would register. Each shape answers
/// the standing key through a borrowed match, cheap
/// legs first, and builds its owned key only on a
/// miss, only past the virtualization line inside a
/// collection, so a repaint clones no string and a
/// short list or a sheet paint clones nothing.
#[derive(Debug, Clone, PartialEq)]
enum CallsHarvestKey {
    Recent {
        locale: Locale,
        today: i64,
        tz_offset_minutes: i32,
        rows: Vec<RecentHarvestRow>,
    },
    Favorites {
        locale: Locale,
        contacts: Vec<FavoriteHarvestContact>,
    },
}

/// One Recent row as the harvest cache key reads it.
#[derive(Debug, Clone, PartialEq)]
struct RecentHarvestRow {
    peer_id: String,
    name: String,
    kind: CallKind,
    missed: bool,
    started_at: i64,
    duration_secs: u32,
    count: usize,
}

/// One favorite contact as the harvest cache key
/// reads it.
#[derive(Debug, Clone, PartialEq)]
struct FavoriteHarvestContact {
    id: String,
    name: String,
}

thread_local! {
    /// The last calls harvest: one list shape's key
    /// and its stops, so a frame that repaints the
    /// standing list (scroll, hover, ring move)
    /// replays the stops instead of deriving every
    /// row and disc label again beside the window
    /// paint. One entry bounds it; the other shape
    /// or a moved key leg evicts and rebuilds once,
    /// the gallery harvest's rule.
    static CALLS_HARVEST: std::cell::RefCell<
        Option<(CallsHarvestKey, std::rc::Rc<[(FocusStop, usize)]>)>,
    > = const { std::cell::RefCell::new(None) };
}

fn recent_harvest_key(
    locale: Locale,
    now_unix: i64,
    tz_offset_minutes: i32,
    rows: &[GroupedRow],
    resolved: &[Option<&Contact>],
) -> CallsHarvestKey {
    CallsHarvestKey::Recent {
        locale,
        today: local_day(now_unix, tz_offset_minutes),
        tz_offset_minutes,
        rows: rows
            .iter()
            .zip(resolved.iter())
            .map(|(row, contact)| RecentHarvestRow {
                peer_id: row.entry.peer_id.clone(),
                name: history_avatar_name(*contact, Some(&row.entry)).to_owned(),
                kind: row.entry.kind,
                missed: row.entry.missed,
                started_at: row.entry.started_at,
                duration_secs: recent_duration_leg(row),
                count: recent_count_leg(row),
            })
            .collect(),
    }
}

fn favorites_harvest_key(locale: Locale, favorites: &[&Contact]) -> CallsHarvestKey {
    CallsHarvestKey::Favorites {
        locale,
        contacts: favorites
            .iter()
            .map(|contact| FavoriteHarvestContact {
                id: contact.id.clone(),
                name: favorite_name_leg(contact).to_owned(),
            })
            .collect(),
    }
}

fn recent_harvest_matches(
    key: &CallsHarvestKey,
    locale: Locale,
    now_unix: i64,
    tz_offset_minutes: i32,
    rows: &[GroupedRow],
    resolved: &[Option<&Contact>],
) -> bool {
    let CallsHarvestKey::Recent {
        locale: key_locale,
        today,
        tz_offset_minutes: key_tz,
        rows: cached,
    } = key
    else {
        return false;
    };
    // Cheap legs first, whole list: locale, the
    // standing local day, the zone, length, the
    // scalar legs and the string lengths answer
    // before any string content compares, so a moved
    // kind or start misses without walking a name.
    // The string pass then compares whole, never
    // hashed.
    *key_locale == locale
        && *today == local_day(now_unix, tz_offset_minutes)
        && *key_tz == tz_offset_minutes
        && cached.len() == rows.len()
        && resolved.len() == rows.len()
        && cached
            .iter()
            .zip(rows.iter().zip(resolved.iter()))
            .all(|(cached, (row, contact))| {
                cached.kind == row.entry.kind
                    && cached.missed == row.entry.missed
                    && cached.started_at == row.entry.started_at
                    && cached.duration_secs == recent_duration_leg(row)
                    && cached.count == recent_count_leg(row)
                    && cached.peer_id.len() == row.entry.peer_id.len()
                    && cached.name.len()
                        == history_avatar_name(*contact, Some(&row.entry)).len()
            })
        && cached
            .iter()
            .zip(rows.iter().zip(resolved.iter()))
            .all(|(cached, (row, contact))| {
                cached.peer_id == row.entry.peer_id
                    && cached.name == history_avatar_name(*contact, Some(&row.entry))
            })
}

fn favorites_harvest_matches(
    key: &CallsHarvestKey,
    locale: Locale,
    favorites: &[&Contact],
) -> bool {
    let CallsHarvestKey::Favorites { locale: key_locale, contacts } = key else {
        return false;
    };
    // Cheap legs first, whole list, the Recent
    // match's shape over the favorite legs: locale,
    // length and the string lengths before any
    // string content.
    *key_locale == locale
        && contacts.len() == favorites.len()
        && contacts.iter().zip(favorites.iter()).all(|(cached, contact)| {
            cached.id.len() == contact.id.len()
                && cached.name.len() == favorite_name_leg(contact).len()
        })
        && contacts.iter().zip(favorites.iter()).all(|(cached, contact)| {
            cached.id == contact.id && cached.name == favorite_name_leg(contact)
        })
}

/// Harvest one virtualized calls list's stops into
/// the standing collection, building each of the
/// `items` items through `build` only when the cache
/// key moved, the gallery harvest whole: `matches`
/// answers the standing key against the borrowed
/// item legs, cheap legs first, so a repaint builds
/// no owned key and clones no string; `key` builds
/// the owned key only on a miss. A miss harvests
/// inside a nested collection and replays, so the
/// standing collection sees the same sequence
/// either way and a stop the chrome already
/// registered keeps its first place. Each stop
/// carries its item index, so the caller reveals
/// the row a Tab landing rings however far
/// off-screen it stands.
fn harvest_calls_stops(
    matches: impl Fn(&CallsHarvestKey) -> bool,
    key: impl FnOnce() -> CallsHarvestKey,
    items: usize,
    build: impl FnMut(usize),
) -> std::rc::Rc<[(FocusStop, usize)]> {
    let cached = CALLS_HARVEST.with(|slot| {
        let slot = slot.borrow();
        match &*slot {
            Some((standing, stops)) if matches(standing) => Some(stops.clone()),
            _ => None,
        }
    });
    let stops = match cached {
        Some(stops) => stops,
        None => {
            let mut build = build;
            let mut harvested = Vec::new();
            for index in 0..items {
                let (_, item_stops) = collect_focus_stops(None, || build(index));
                harvested.extend(item_stops.into_iter().map(|stop| (stop, index)));
            }
            let stops: std::rc::Rc<[(FocusStop, usize)]> = harvested.into();
            CALLS_HARVEST.with(|slot| {
                *slot.borrow_mut() = Some((key(), stops.clone()));
            });
            stops
        }
    };
    for (stop, _) in stops.iter() {
        register_interned_stop(stop.id.clone(), stop.label.clone(), stop.action.clone());
    }
    stops
}

/// Register one portrait filter chip as a focus
/// stop and answer whether the ring stands on it.
/// The position is the chip's one-based place in
/// the strip, the element id's flat spelling, and
/// the action is the tap action: pick the filter.
fn register_filter_chip_stop(filter: CallFilter, position: usize, label: &str) -> bool {
    register_focus_stop(
        &format!("calls-filter-{position}"),
        label,
        CallsAction::SetFilter(filter),
    )
}

/// Register the Favorites See all pill as a focus
/// stop, ahead of the favorite rows it expands
/// past in painted order.
fn register_see_all_stop(label: &str) -> bool {
    register_focus_stop("calls-see-all", label, CallsAction::SeeAllFavorites)
}

/// Register the wide header's green new-call
/// circle as a focus stop. The portrait New call
/// pill registers through the pill button under
/// the same id and action, one door at a time.
fn register_new_call_stop(label: &str) -> bool {
    register_focus_stop("calls-new-call", label, CallsAction::OpenNewCallPicker)
}

/// Register one empty-state action tile as a
/// focus stop, the tile's own id, label and tap
/// action whole.
fn register_action_tile_stop(id: &str, label: &str, action: CallsAction) -> bool {
    register_focus_stop(id, label, action)
}

/// Park the sheet stops the last sheet render painted,
/// so the shell can trap Tab on the sheet standing
/// over its panel or the call stage. A render painting
/// no sheet parks none, so no stale stop stands for a
/// sheet already gone.
fn store_sheet_focus_stops(stops: Vec<FocusStop>) {
    SHEET_FOCUS_STOPS.with(|slot| *slot.borrow_mut() = stops);
}

/// Take the sheet stops the last sheet render parked,
/// draining them so a later frame that paints no sheet
/// reads none instead of the last sheet's rows.
pub fn take_sheet_focus_stops() -> Vec<FocusStop> {
    SHEET_FOCUS_STOPS.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

// ----------------------------------------------------------------
// Render helpers
// ----------------------------------------------------------------

/// A round icon control: hit target, hover wash, one
/// action, an a11y button node naming the action. Icon
/// controls nest inside pressable rows (the favorite and
/// picker call discs, the history info and call-back
/// discs): the tap stops here so the row under it never
/// also fires, which on a history row would place the
/// call-back behind a tap meant only to open call info.
#[allow(clippy::too_many_arguments)]
fn icon_button<T: 'static>(
    theme: Theme,
    id: impl Into<String>,
    icon: Icon,
    label: String,
    color: Color,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let id = id.into();
    let focused = register_focus_stop(&id, &label, action.clone());
    let node = a11y::button(label);
    let button = div()
        .id(id)
        .size(px(40.0))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .when(focused, |button| {
            button.border_2().border_color(theme.colors.focus_ring.gpui())
        })
        .child(icons::element(icon, icons::SIZE_MENU, color, false))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            cx.stop_propagation();
            on_action(this, action.clone(), cx);
        }));
    node.apply(button)
}

/// A pill action button; disabled rests in the search rung
/// and answers no click, so a blocked submit looks blocked.
#[allow(clippy::too_many_arguments)]
fn pill_button<T: 'static>(
    theme: Theme,
    id: impl Into<String>,
    label: String,
    enabled: bool,
    primary: bool,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    pill_button_named(theme, id, label.clone(), label, enabled, primary, action, cx, on_action)
}

/// [`pill_button`] whose stop and accessible name
/// carry more than the painted word, the waiting
/// room's Admit and Deny naming who they act on
/// while the pill paints the short native word.
#[allow(clippy::too_many_arguments)]
fn pill_button_named<T: 'static>(
    theme: Theme,
    id: impl Into<String>,
    label: String,
    stop_label: String,
    enabled: bool,
    primary: bool,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let id = id.into();
    let focused = enabled && register_focus_stop(&id, &stop_label, action.clone());
    let node = a11y::button(stop_label).with_disabled(!enabled);
    let button = div()
        .id(id)
        .min_h(px(40.0))
        .px(px(theme.spacing.s5))
        .py(px(theme.spacing.s2_5))
        .rounded(px(theme.radius.button_medium))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s2))
        .when(focused, |button| button.border_2().border_color(colors.focus_ring.gpui()))
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::MEDIUM)
        .child(label);
    let button = if !enabled {
        button.bg(colors.bg_search.gpui()).text_color(colors.text_faint.gpui())
    } else if primary {
        button
            .bg(colors.accent.gpui())
            .text_color(colors.on_accent.gpui())
            .cursor_pointer()
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action.clone(), cx);
            }))
    } else {
        button
            .text_color(colors.accent.gpui())
            .cursor_pointer()
            .hover(|style| style.bg(colors.bg_search.gpui()))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action.clone(), cx);
            }))
    };
    node.apply(button)
}

/// The green outline See all pill: accent ring, accent
/// label, panel fill that washes on hover.
fn see_all_pill<T: 'static>(
    theme: Theme,
    locale: Locale,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let label = s("calls.see_all", locale).to_owned();
    let focused = register_see_all_stop(&label);
    let node = a11y::button(label.clone());
    let pill = div()
        .id("calls-see-all")
        .flex_none()
        .h(px(28.0))
        .px(px(theme.spacing.s3))
        .rounded_full()
        .border_1()
        .border_color(colors.accent.gpui())
        .when(focused, |pill| pill.border_2().border_color(colors.focus_ring.gpui()))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(theme.type_scale.body2))
        .text_color(colors.accent.gpui())
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .child(label)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::SeeAllFavorites, cx);
        }));
    node.apply(pill)
}

/// Avatar through the shared facade: the caller's photo
/// when fetched, else the native default form. Never a
/// fake photo, and the mark is decorative to assistive
/// tech (the row names the person).
fn avatar(
    theme: Theme,
    name: &str,
    seed: u8,
    photo: Option<&ImageSource>,
    size: f32,
) -> AnyElement {
    crate::avatar::seeded(theme, name, crate::avatar::AvatarKind::Person, photo, size, seed)
}

fn avatar_kind(
    theme: Theme,
    name: &str,
    kind: crate::avatar::AvatarKind,
    seed: u8,
    photo: Option<&ImageSource>,
    photo_loading: bool,
    size: f32,
) -> AnyElement {
    // The three-state rule whole: the landed photo,
    // the loading disc while the roster fetch stands,
    // or the default form only for an identity known
    // to have no picture.
    crate::avatar::seeded_state(
        theme,
        name,
        kind,
        crate::avatar::avatar_photo_source_state(photo, photo_loading),
        size,
        seed,
    )
}

/// The default form a calls identity wears without a
/// photo: a group peer the group glyph, a direct peer the
/// person form, the egui `paint_chat_avatar_state`
/// dispatch. A delivered photo still wins over either
/// form in the avatar facade.
fn peer_avatar_kind(group: bool) -> crate::avatar::AvatarKind {
    if group {
        crate::avatar::AvatarKind::Group
    } else {
        crate::avatar::AvatarKind::Person
    }
}

/// A roster contact's default form, from its own group
/// fact: the favorite, picker and pick rows' rule.
fn contact_avatar_kind(contact: &Contact) -> crate::avatar::AvatarKind {
    peer_avatar_kind(contact.group)
}

/// A history peer's default form. The entry's own group
/// fact stands beside the roster contact's, so a group
/// the roster no longer carries keeps the group glyph on
/// its Recent row instead of painting as a person.
fn history_avatar_kind(
    entry: &HistoryEntry,
    contact: Option<&Contact>,
) -> crate::avatar::AvatarKind {
    peer_avatar_kind(entry.group || contact.is_some_and(|contact| contact.group))
}

/// A search pill: glyph, query or placeholder, clear
/// control while a query stands. Editing is the caller's
/// text field; the pill asks for focus.
#[allow(clippy::too_many_arguments)]
fn search_field<T: 'static>(
    theme: Theme,
    locale: Locale,
    id: &'static str,
    query: &str,
    placeholder: &str,
    field: Field,
    focused: Option<Field>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let empty = query.is_empty();
    let ring_focused = register_focus_stop(id, placeholder, CallsAction::FocusField(field));
    let node = a11y::search_input(placeholder.to_owned(), query.to_owned(), placeholder.to_owned());
    let mut row = div()
        .id(id)
        .h(px(theme.layout.search_pill))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.small))
        .bg(colors.bg_search.gpui())
        .border_1()
        .border_color(if focused == Some(field) { colors.accent } else { colors.bg_search }.gpui())
        .when(ring_focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .cursor_pointer()
        .child(icons::element(Icon::Search, icons::SIZE_MENU, colors.text_secondary, false))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body2))
                .text_color(if empty { colors.text_secondary } else { colors.text_primary }.gpui())
                .child(if empty { placeholder.to_owned() } else { query.to_owned() }),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::FocusField(field), cx);
        }));
    if !empty {
        let clear_label = s("search.clear", locale).to_owned();
        let clear_id = format!("{id}-clear");
        let clear_focused =
            register_focus_stop(&clear_id, &clear_label, CallsAction::ClearSearch(field));
        let clear_node = a11y::button(clear_label);
        let clear = div()
            .id(clear_id)
            .size(px(40.0))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|style| style.bg(colors.bg_tile.gpui()))
            .when(clear_focused, |disc| disc.border_2().border_color(colors.focus_ring.gpui()))
            .child(icons::element(Icon::X, icons::SIZE_ROW, colors.text_secondary, false))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                // The clear disc nests in the focusable
                // pill: clearing must not also refocus it.
                cx.stop_propagation();
                on_action(this, CallsAction::ClearSearch(field), cx);
            }));
        row = row.child(clear_node.apply(clear));
    }
    node.apply(row)
}

/// Section header: semibold label, optional See all pill
/// at the right edge. The label ellipsizes into the width
/// the pill and the gap beside it leave, so a long locale
/// label never pushes the pill out of the panel or runs
/// into it.
fn section_header<T: 'static>(
    theme: Theme,
    locale: Locale,
    label: &str,
    see_all: bool,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let mut row = div()
        .px(px(theme.spacing.s4))
        .pt(px(theme.spacing.s3_5))
        .pb(px(theme.spacing.s1))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme.spacing.s3))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.colors.text_primary.gpui())
                .child(label.to_owned()),
        );
    if see_all {
        row = row.child(see_all_pill(theme, locale, cx, on_action));
    }
    row
}

/// One filter chip: selected rests in the active chip
/// fill with the accent label, the shared chip shape.
fn filter_chip<T: 'static>(
    theme: Theme,
    locale: Locale,
    filter: CallFilter,
    selected: bool,
    position: usize,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let label = s(filter.label_key(), locale).to_owned();
    let focused = register_filter_chip_stop(filter, position, &label);
    let node = a11y::tab(label.clone(), selected, position, CallFilter::ALL.len());
    let chip = div()
        .id(format!("calls-filter-{position}"))
        .when(focused, |chip| chip.border_2().border_color(colors.focus_ring.gpui()))
        .min_h(px(32.0))
        .px(px(theme.spacing.s3))
        .py(px(theme.spacing.s1_5))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(if selected { colors.chip_active } else { colors.bg_search }.gpui())
        .text_color(if selected { colors.accent } else { colors.text_secondary }.gpui())
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .child(label)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::SetFilter(filter), cx);
        }));
    node.apply(chip)
}

/// The switch itself, shared by every toggle row.
fn switch(theme: Theme, on: bool) -> Div {
    let colors = theme.colors;
    div()
        .w(px(40.0))
        .h(px(24.0))
        .flex_none()
        .relative()
        .rounded_full()
        .bg(if on { colors.accent } else { colors.bg_search }.gpui())
        .child(
            div()
                .absolute()
                .top(px(2.0))
                .left(px(if on { 18.0 } else { 2.0 }))
                .size(px(20.0))
                .rounded_full()
                .bg(colors.popup.gpui())
                .border_1()
                .border_color(colors.hairline.gpui()),
        )
}

/// A toggle row: label and optional caption left, switch
/// right, whole row tappable, switch state announced.
#[allow(clippy::too_many_arguments)]
fn toggle_row<T: 'static>(
    theme: Theme,
    id: &'static str,
    label: String,
    caption: Option<String>,
    on: bool,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let focused = register_focus_stop(id, &label, action.clone());
    let node = a11y::switch(label.clone(), on);
    let row = div()
        .id(id)
        .min_h(px(52.0))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2_5))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.half))
                .child(
                    div()
                        .text_size(px(theme.type_scale.body))
                        .text_color(colors.text_primary.gpui())
                        .child(label),
                )
                .when_some(caption, |col, caption| {
                    col.child(
                        div()
                            .text_size(px(theme.type_scale.caption))
                            .text_color(colors.text_secondary.gpui())
                            .child(caption),
                    )
                }),
        )
        .child(switch(theme, on))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }));
    node.apply(row)
}

/// A radio row: label left, the standing choice checked
/// at the right, the native picker anatomy.
#[allow(clippy::too_many_arguments)]
fn radio_row<T: 'static>(
    theme: Theme,
    id: &'static str,
    label: String,
    selected: bool,
    position: usize,
    size: usize,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let focused = register_focus_stop(id, &label, action.clone());
    let node = a11y::radio(label.clone(), selected, position, size);
    let ring = div()
        .size(px(20.0))
        .flex_none()
        .rounded_full()
        .border_1()
        .border_color(if selected { colors.accent } else { colors.text_faint }.gpui())
        .flex()
        .items_center()
        .justify_center()
        .when(selected, |ring| {
            ring.child(div().size(px(10.0)).rounded_full().bg(colors.accent.gpui()))
        });
    let row = div()
        .id(id)
        .min_h(px(52.0))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2_5))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(
            div()
                .flex_1()
                .text_size(px(theme.type_scale.body))
                .text_color(colors.text_primary.gpui())
                .child(label),
        )
        .child(ring)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }));
    node.apply(row)
}

/// A dialog sheet over the panel: scrim, centered card at
/// the dialog radius, title row with the close control.
/// The X closes; Escape and backdrop dismissal are the
/// shell's, through the same CloseSheet action. The
/// body pieces stand direct in the tracked sheet
/// scroll, keyed by the standing sheet, so a Tab
/// landing on a sheet row or control reveals it
/// below the fold once per landing and another sheet
/// opens at the top; a ring on the close control
/// clears the landing.
fn sheet<T: 'static>(
    width: f32,
    theme: Theme,
    locale: Locale,
    title: String,
    body: (Vec<AnyElement>, Option<usize>),
    scroll: &crate::r#virtual::StandingScroll,
    identity: &Sheet,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let colors = theme.colors;
    let (body, focused_child) = body;
    scroll.reset_for(identity);
    if focus_collection_active() {
        scroll.reveal_focused_child_named(focused_child, collecting_focused_name());
    }
    let node = a11y::dialog(title.clone());
    let card = div()
        .id("calls-sheet-card")
        .w(px(sheet_card_width(width)))
        .max_h(px(640.0))
        .flex()
        .flex_col()
        .rounded(px(theme.radius.dialog))
        .bg(colors.popup.gpui())
        .shadow_lg()
        .child(
            div()
                .px(px(theme.spacing.s6))
                .pt(px(theme.spacing.s6))
                .pb(px(theme.spacing.s2))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(theme.type_scale.dialog_title))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text_primary.gpui())
                        .child(title),
                )
                .child(icon_button(
                    theme,
                    "calls-sheet-close",
                    Icon::X,
                    s("common.close", locale).to_owned(),
                    colors.text_secondary,
                    CallsAction::CloseSheet,
                    cx,
                    on_action,
                )),
        )
        .child(
            div()
                .id("calls-sheet-scroll")
                .overflow_y_scroll()
                .track_scroll(scroll.handle())
                .px(px(theme.spacing.s6))
                .pb(px(theme.spacing.s6))
                .flex()
                .flex_col()
                .children(body),
        );
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(colors.modal_backdrop.gpui())
        .child(node.apply(card))
}

/// The inline error line under a dialog field, danger ink
/// at caption size. A stored locale key resolves here so a
/// locale switch rewords it; a backend message paints
/// verbatim.
fn error_line(theme: Theme, locale: Locale, error: &str) -> Div {
    let text = if error.starts_with("call.") || error.starts_with("calls.") {
        s(error, locale).to_owned()
    } else {
        error.to_owned()
    };
    div()
        .pt(px(theme.spacing.s2))
        .text_size(px(theme.type_scale.caption))
        .line_height(px(theme.type_scale.leading_caption))
        .text_color(theme.colors.danger.gpui())
        .child(text)
}

/// Loading rows: neutral bars at row rhythm, never the
/// empty text while a fetch stands.
fn loading_rows(theme: Theme, count: usize) -> Div {
    let colors = theme.colors;
    div().flex().flex_col().children((0..count).map(|i| {
        div()
            .id(("calls-loading", i))
            .h(px(ROW_H))
            .px(px(theme.spacing.s4))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s3))
            .child(div().size(px(49.0)).flex_none().rounded_full().bg(colors.bg_tile.gpui()))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.s2))
                    .child(
                        div().h(px(12.0)).w(px(140.0)).rounded_full().bg(colors.bg_tile.gpui()),
                    )
                    .child(
                        div().h(px(10.0)).w(px(90.0)).rounded_full().bg(colors.bg_tile.gpui()),
                    ),
            )
    }))
}

// ----------------------------------------------------------------
// Panel render
// ----------------------------------------------------------------

/// The Calls panel: header, search, the open page, the
/// encryption footer, and whichever sheet stands above.
/// The caller places it as the left panel (440pt) or the
/// portrait pane; the stage is [`render_overlay`].
pub fn render<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    // The header builds before the body so its
    // stops register in painted order, header doors
    // and chips ahead of the rows under them.
    let header = panel_header(props, cx, on_action);
    // The standing body stands as direct pieces in
    // the panel scroll, each naming its landing, so
    // a Tab ring on a standing row or control below
    // the fold reveals its piece; a virtualized body
    // stands as one list piece.
    let (body, focused_child): (Vec<AnyElement>, Option<usize>) = match &props.state.page {
        CallsPage::List => list_body(props, cx, on_action),
        CallsPage::FavoritesAll => favorites_page(props, cx, on_action),
        CallsPage::HistoryDetail { peer_id } => history_detail(props, peer_id, cx, on_action),
    };
    // Past the virtualization line the list and favorites
    // bodies own their scroller (the uniform row list);
    // below it every page keeps the standing whole-body
    // scroll, favorites section included.
    let virtualized = match &props.state.page {
        CallsPage::List => crate::r#virtual::virtualizes(
            visible_rows(props.history, props.contacts, props.state.filter, &props.state.search)
                .len(),
        ),
        CallsPage::FavoritesAll => crate::r#virtual::virtualizes(
            favorite_contacts(props.contacts, &props.state.search).len(),
        ),
        CallsPage::HistoryDetail { .. } => false,
    };
    // Record the standing identity at any count, so
    // a page that virtualized still breaks the
    // standing key: coming back below the line to
    // another page, subject, filter or search opens
    // at the top, never stale.
    props.state.standing_scroll.reset_for((
        match &props.state.page {
            CallsPage::List => "calls-list",
            CallsPage::FavoritesAll => "calls-favorites",
            CallsPage::HistoryDetail { .. } => "calls-detail",
        },
        match &props.state.page {
            CallsPage::HistoryDetail { peer_id } => peer_id.as_str(),
            _ => "",
        },
        props.state.filter,
        props.state.search.as_str(),
    ));
    if !virtualized && focus_collection_active() {
        // Reveal the piece the ring stands on, once
        // per landing; a ring on the header clears
        // the landing, so tabbing back into the body
        // reveals again.
        props
            .state
            .standing_scroll
            .reveal_focused_child_named(focused_child, collecting_focused_name());
    }
    let mut panel = div()
        .relative()
        .w(px(panel_width(props.width)))
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.colors.bg_panel.gpui())
        .text_color(theme.colors.text_primary.gpui())
        .child(header);
    panel = if virtualized {
        panel.children(body)
    } else {
        panel.child(
            div()
                .id("calls-scroll")
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(props.state.standing_scroll.handle())
                .flex()
                .flex_col()
                .pb(px(theme.spacing.s6))
                .children(body),
        )
    };
    if props.e2ee_footer && !props.portrait {
        panel = panel.child(e2ee_footer(props));
    }
    // The sheet paints inside the panel, so its stops
    // collect apart from the panel around them: the
    // nested collection carries the standing ring in,
    // and the parked stops are the shell's dialog trap
    // while the sheet stands over the panel.
    let focused = collecting_focused_stop();
    let (sheet, sheet_stops) = collect_focus_stops(focused.as_deref(), || {
        render_sheet(props, cx, on_action)
    });
    store_sheet_focus_stops(if sheet.is_some() { sheet_stops } else { Vec::new() });
    if let Some(sheet) = sheet {
        panel = panel.child(sheet);
    }
    panel
}

/// Panel header. Wide: title, kebab, green new-call
/// circle, search pill under. Portrait: big title, search
/// icon and New call pill at the right, the pill unfolding
/// under while search stands open, then the chip strip.
/// Detail and favorites pages swap in a back arrow and
/// their own title, the native drill: the detail header
/// names the page, Call info, while the identity block
/// under it carries the peer name, never the name twice.
fn panel_header<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let state = props.state;
    let (title, back) = match &state.page {
        CallsPage::List => (s("nav.calls", locale).to_owned(), false),
        CallsPage::FavoritesAll => (s("calls.favorites", locale).to_owned(), true),
        CallsPage::HistoryDetail { .. } => (s("calls.history_detail", locale).to_owned(), true),
    };
    let mut row = div()
        .px(px(theme.spacing.s4))
        .pt(px(theme.spacing.s4))
        .pb(px(theme.spacing.s2))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2));
    if back {
        row = row.child(icon_button(
            theme,
            "calls-back",
            Icon::ArrowBack,
            s("common.back", locale).to_owned(),
            colors.text_primary,
            CallsAction::Back,
            cx,
            on_action,
        ));
    }
    row = row.child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .truncate()
            .text_size(px(theme.type_scale.heading))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_primary.gpui())
            .child(title),
    );
    if matches!(state.page, CallsPage::List) {
        if props.portrait {
            row = row
                .child(icon_button(
                    theme,
                    "calls-search-toggle",
                    Icon::Search,
                    s("calls.search_hint", locale).to_owned(),
                    colors.text_primary,
                    CallsAction::ToggleSearch,
                    cx,
                    on_action,
                ))
                .child(pill_button(
                    theme,
                    "calls-new-call",
                    s("calls.new_call", locale).to_owned(),
                    true,
                    true,
                    CallsAction::OpenNewCallPicker,
                    cx,
                    on_action,
                ));
        } else {
            row = row
                .child(icon_button(
                    theme,
                    "calls-kebab",
                    Icon::MoreVert,
                    s("conversation.more_options", locale).to_owned(),
                    colors.text_secondary,
                    CallsAction::OpenKebab,
                    cx,
                    on_action,
                ))
                .child(new_call_circle(props, cx, on_action));
        }
    }
    let mut header = div().flex().flex_col().child(row);
    if matches!(state.page, CallsPage::List) && (!props.portrait || state.search_open) {
        header = header.child(div().px(px(theme.spacing.s4)).pb(px(theme.spacing.s2)).child(
            search_field(
                theme,
                locale,
                "calls-search",
                &state.search,
                s("calls.search_hint", locale),
                Field::PanelSearch,
                state.focused,
                cx,
                on_action,
            ),
        ));
    }
    if props.portrait && matches!(state.page, CallsPage::List) {
        header = header.child(
            div()
                .px(px(theme.spacing.s4))
                .pb(px(theme.spacing.s2))
                .flex()
                .gap(px(theme.spacing.s2))
                .children(CallFilter::ALL.into_iter().enumerate().map(|(i, filter)| {
                    filter_chip(theme, locale, filter, state.filter == filter, i + 1, cx, on_action)
                })),
        );
    }
    header
}

/// The full green circle for a new call, AddCall glyph on
/// the accent fill.
fn new_call_circle<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let label = s("calls.new_call", props.locale).to_owned();
    let focused = register_new_call_stop(&label);
    let node = a11y::button(label);
    let circle = div()
        .id("calls-new-call")
        .size(px(40.0))
        .flex_none()
        .rounded_full()
        .when(focused, |circle| {
            circle.border_2().border_color(colors.focus_ring.gpui())
        })
        .bg(colors.accent.gpui())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(icons::element(Icon::AddCall, icons::SIZE_MENU, colors.on_accent, true))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::OpenNewCallPicker, cx);
        }));
    node.apply(circle)
}

/// The encryption line at the panel foot, calls variant:
/// lock glyph, prefix, then the encrypted phrase in the
/// accent, the native footer construction.
fn e2ee_footer(props: &CallsProps<'_>) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    div()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s3))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s1_5))
        .child(icons::element(Icon::Lock, icons::SIZE_BADGE, colors.text_faint, false))
        .child(
            div()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_faint.gpui())
                .child(s("e2ee.calls_prefix", props.locale).to_owned()),
        )
        .child(
            div()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.accent.gpui())
                .child(s("e2ee.phrase", props.locale).to_owned()),
        )
}

/// Whether the Favorites section stands over the list
/// page's states. On the wide panel the section rides
/// inside Recent's content, so it stands only while a
/// Recent row stands under it: an empty log, or a search
/// with no matching row, paints its state alone. In
/// portrait the section rides outside Recent's states
/// and stands above them, the egui construction both
/// ways. No favorites, no section, either way.
fn favorites_section_visible(portrait: bool, favorites: usize, rows: usize) -> bool {
    favorites > 0 && (portrait || rows > 0)
}

/// The list page: Favorites over Recent, with the load
/// states in their precedence. Content on screen wins over
/// a later failure; loading never paints the empty text;
/// an empty log paints the empty state and its tiles; a
/// search or filter with no rows paints the no-match
/// state, and the favorites still stand above it in
/// portrait, where they ride outside Recent's states.
fn list_body<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let locale = props.locale;
    let state = props.state;
    let favorites = if state.filter == CallFilter::Missed {
        Vec::new()
    } else {
        favorite_contacts(props.contacts, &state.search)
    };
    let rows = visible_rows(props.history, props.contacts, state.filter, &state.search);
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    if favorites_section_visible(props.portrait, favorites.len(), rows.len()) {
        favorites_section(props, &favorites, cx, on_action, &mut children, &mut focused_child);
    }
    if props.history.is_empty() {
        match props.history_load {
            LoadState::Loading => {
                push_standing_piece(&mut children, &mut focused_child, || {
                    loading_rows(theme, 6).into_any_element()
                });
            }
            LoadState::Failed(message) => {
                failed_state(props, message, cx, on_action, &mut children, &mut focused_child);
            }
            LoadState::Ready => {
                empty_state(props, cx, on_action, &mut children, &mut focused_child);
            }
        }
        return (children, focused_child);
    }
    if rows.is_empty() {
        push_standing_piece(&mut children, &mut focused_child, || {
            no_match_state(props).into_any_element()
        });
        return (children, focused_child);
    }
    push_standing_piece(&mut children, &mut focused_child, || {
        section_header(theme, locale, s("calls.recent", locale), false, cx, on_action)
            .into_any_element()
    });
    let total = rows.len();
    if crate::r#virtual::virtualizes(total) {
        // Resolve each row's contact seat once, for
        // the whole run: the harvest key, the harvest
        // build and the window snapshot all read the
        // same seat, and no frame scans the roster
        // per row in front of the harvest cache.
        let resolved: Vec<Option<&Contact>> = resolve_contacts(props.contacts, &rows);
        // The list closure runs after the shell
        // collection closes, so harvest every Recent
        // row and disc stop here in painted order,
        // off-screen rows included, and reveal the
        // row a Tab landing rings, its discs included.
        // Registration is data only, no row element
        // builds off-screen. The harvest cache replays
        // the standing rows' stops, so a repaint
        // derives no label again.
        if focus_collection_active() {
            let stops = harvest_calls_stops(
                |key| {
                    recent_harvest_matches(
                        key,
                        locale,
                        props.now_unix,
                        props.tz_offset_minutes,
                        &rows,
                        &resolved,
                    )
                },
                || {
                    recent_harvest_key(
                        locale,
                        props.now_unix,
                        props.tz_offset_minutes,
                        &rows,
                        &resolved,
                    )
                },
                rows.len(),
                |index| {
                    let _ = register_history_row_stop(
                        index + 1,
                        &rows[index],
                        resolved[index],
                        locale,
                        props.now_unix,
                        props.tz_offset_minutes,
                    );
                    register_history_disc_stops(index + 1, &rows[index], resolved[index], locale);
                },
            );
            let focused = collecting_focused_stop();
            let focused_row = focused.as_deref().and_then(|focused| {
                stops
                    .iter()
                    .find(|(stop, _)| &*stop.id == focused)
                    .map(|(_, index)| *index)
            });
            state
                .history_scroll
                .reveal_focused_named(focused_row, total, collecting_focused_name());
        }
        let focused_stop = collecting_focused_stop();
        // The chat list pattern: grouped rows snapshot
        // owned with their contact seat, only the visible
        // window builds; favorites and the Recent header
        // stand pinned while history scrolls under them.
        let snapshot: Rc<[(GroupedRow, Option<Contact>)]> = rows
            .into_iter()
            .zip(resolved)
            .map(|(row, contact)| (row, contact.cloned()))
            .collect::<Vec<_>>()
            .into();
        let (now_unix, tz) = (props.now_unix, props.tz_offset_minutes);
        // The favorites and Recent header pieces
        // stand pinned above the list piece, the
        // standing column's shape whole.
        children.push(
            div().flex_1().min_h(px(0.0)).child(
                uniform_list(
                    "calls-recent-rows",
                    total,
                    cx.processor(move |_this, range: std::ops::Range<usize>, _window, cx| {
                        range
                            .map(|index| {
                                let (row, contact) = &snapshot[index];
                                collect_closure_ring(focused_stop.as_deref(), || {
                                    history_row(
                                        theme,
                                        locale,
                                        now_unix,
                                        tz,
                                        row,
                                        contact.as_ref(),
                                        index + 1,
                                        total,
                                        cx,
                                        on_action,
                                    )
                                })
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(state.history_scroll.handle())
                .size_full(),
            )
            .into_any_element(),
        );
        return (children, focused_child);
    }
    // The short list resolves its seats for the
    // whole run the virtual list's way, so a short
    // Recent over a long roster pays no per-row scan
    // in front of its direct paint either, each row
    // still standing as its own piece.
    let resolved = resolve_contacts(props.contacts, &rows);
    for (i, (row, contact)) in rows.into_iter().zip(resolved).enumerate() {
        push_standing_piece(&mut children, &mut focused_child, || {
            history_row(
                theme,
                locale,
                props.now_unix,
                props.tz_offset_minutes,
                &row,
                contact,
                i + 1,
                total,
                cx,
                on_action,
            )
            .into_any_element()
        });
    }
    (children, focused_child)
}

/// Favorites section as standing pieces: header with
/// See all, then three rows, each naming its landing.
fn favorites_section<T: 'static>(
    props: &CallsProps<'_>,
    favorites: &[&Contact],
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    let total = favorites.len().min(FAVORITES_COLLAPSED);
    push_standing_piece(children, focused_child, || {
        section_header(theme, props.locale, s("calls.favorites", props.locale), true, cx, on_action)
            .into_any_element()
    });
    for (i, contact) in favorites.iter().take(FAVORITES_COLLAPSED).enumerate() {
        push_standing_piece(children, focused_child, || {
            favorite_row(theme, props.locale, contact, i + 1, total, cx, on_action)
                .into_any_element()
        });
    }
}

/// The full Favorites page: every favorite row, same
/// actions as the section.
fn favorites_page<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let favorites = favorite_contacts(props.contacts, &props.state.search);
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    if favorites.is_empty() {
        push_standing_piece(&mut children, &mut focused_child, || {
            no_match_state(props).into_any_element()
        });
        return (children, focused_child);
    }
    let total = favorites.len();
    let (theme, locale) = (props.theme, props.locale);
    if crate::r#virtual::virtualizes(total) {
        // Harvest every favorite row and disc stop in
        // painted order and reveal the row a Tab
        // landing rings, the Recent harvest's twin,
        // cache replay included.
        if focus_collection_active() {
            let stops = harvest_calls_stops(
                |key| favorites_harvest_matches(key, locale, &favorites),
                || favorites_harvest_key(locale, &favorites),
                favorites.len(),
                |index| {
                    let _ = register_favorite_row_stop(index + 1, favorites[index], locale);
                    register_favorite_disc_stops(index + 1, favorites[index], locale);
                },
            );
            let focused = collecting_focused_stop();
            let focused_row = focused.as_deref().and_then(|focused| {
                stops
                    .iter()
                    .find(|(stop, _)| &*stop.id == focused)
                    .map(|(_, index)| *index)
            });
            props.state.favorites_scroll.reveal_focused_named(
                focused_row,
                total,
                collecting_focused_name(),
            );
        }
        let focused_stop = collecting_focused_stop();
        let snapshot: Rc<[Contact]> = favorites.into_iter().cloned().collect::<Vec<_>>().into();
        children.push(
            div().flex_1().min_h(px(0.0)).child(
                uniform_list(
                    "calls-favorites-rows",
                    total,
                    cx.processor(move |_this, range: std::ops::Range<usize>, _window, cx| {
                        range
                            .map(|index| {
                                collect_closure_ring(focused_stop.as_deref(), || {
                                    favorite_row(
                                        theme,
                                        locale,
                                        &snapshot[index],
                                        index + 1,
                                        total,
                                        cx,
                                        on_action,
                                    )
                                })
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(props.state.favorites_scroll.handle())
                .size_full(),
            )
            .into_any_element(),
        );
        return (children, focused_child);
    }
    for (i, contact) in favorites.into_iter().enumerate() {
        push_standing_piece(&mut children, &mut focused_child, || {
            favorite_row(theme, locale, contact, i + 1, total, cx, on_action).into_any_element()
        });
    }
    (children, focused_child)
}

/// The name a favorite row paints: the contact name, or
/// the no-caller-ID wording when the roster carries a
/// blank one, the same rule the Recent rows read by, so
/// a blank favorite never paints an empty row or an
/// empty accessibility label.
fn favorite_name(contact: &Contact, locale: Locale) -> String {
    let name = favorite_name_leg(contact);
    if name.is_empty() {
        s("call.unknown_caller", locale).to_owned()
    } else {
        name.to_owned()
    }
}

/// One favorite row: avatar, name, video and voice discs
/// at the trailing edge. The row body opens the chat; the
/// discs start real calls. The name ellipsizes into the
/// width the two discs leave instead of pushing them
/// out of the row. The avatar reads the raw roster name,
/// so a blank one paints the silhouette while the label
/// and accessibility name read the no-caller-ID wording.
#[allow(clippy::too_many_arguments)]
fn favorite_row<T: 'static>(
    theme: Theme,
    locale: Locale,
    contact: &Contact,
    position: usize,
    total: usize,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let name = favorite_name(contact, locale);
    let focused = register_favorite_row_stop(position, contact, locale);
    let node = a11y::list_item(name.clone(), false, position, total);
    let peer_id = contact.id.clone();
    let mut row = div()
        .id(("calls-favorite", position))
        .h(px(ROW_H))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(avatar_kind(
            theme,
            &contact.name,
            contact_avatar_kind(contact),
            contact.avatar_seed,
            contact.avatar.as_ref(),
            contact.avatar_loading,
            49.0,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(15.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text_primary.gpui())
                .child(name.clone()),
        );
    for kind in FAVORITE_CALL_KINDS {
        row = row.child(call_disc_button(
            theme,
            locale,
            format!("calls-favorite-call-{}", position * 2 + usize::from(kind.is_video())),
            kind,
            &name,
            CallsAction::StartCall { peer_id: peer_id.clone(), kind },
            cx,
            on_action,
        ));
    }
    row = row.on_click(cx.listener(move |this, _event, _window, cx| {
        on_action(this, CallsAction::OpenChat(peer_id.clone()), cx);
    }));
    node.apply(row)
}

/// A trailing voice or video disc on a list row, named
/// "Voice call, Name" for assistive tech.
#[allow(clippy::too_many_arguments)]
fn call_disc_button<T: 'static>(
    theme: Theme,
    locale: Locale,
    id: impl Into<String>,
    kind: CallKind,
    name: &str,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    icon_button(
        theme,
        id,
        kind.icon(),
        call_disc_label(kind, name, locale),
        theme.colors.text_secondary,
        action,
        cx,
        on_action,
    )
}

/// One Recent row: avatar, name with the grouped count in
/// the secondary color, direction glyph with day, time and
/// duration under it (a missed call: the red Missed label,
/// then the day), call-back disc at the trailing edge in
/// the entry's kind, and the info target that opens the
/// history detail. The row body calls back, the egui
/// click rule; the detail is its own target so the two
/// never fight. Every text seat shrinks: the name
/// ellipsizes before its count, the missed day ellipsizes
/// after the red label, and the connected subtitle
/// ellipsizes after the direction glyph, so no line ever
/// pushes the trailing discs out of the row, the egui
/// row's name and subtitle budgets.
#[allow(clippy::too_many_arguments)]
fn history_row<T: 'static>(
    theme: Theme,
    locale: Locale,
    now_unix: i64,
    tz_offset_minutes: i32,
    row: &GroupedRow,
    contact: Option<&Contact>,
    position: usize,
    total: usize,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let entry = &row.entry;
    let name = history_name(contact, Some(entry), locale);
    let subtitle = if entry.missed {
        missed_subtitle(entry, now_unix, tz_offset_minutes, locale)
    } else {
        day_time_line(entry, now_unix, tz_offset_minutes, locale)
    };
    let focused = register_history_row_stop(
        position,
        row,
        contact,
        locale,
        now_unix,
        tz_offset_minutes,
    );
    let node = a11y::list_item(
        history_row_label(row, contact, locale, now_unix, tz_offset_minutes),
        false,
        position,
        total,
    );
    let glyph_color = if entry.missed { colors.danger } else { colors.accent };
    let subtitle_el: AnyElement = if entry.missed {
        div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(theme.spacing.s1))
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.danger.gpui())
                    .child(s("calls.missed", locale).to_owned()),
            )
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .truncate()
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.text_secondary.gpui())
                    .child(format!(
                        "\u{00b7} {}",
                        relative_day(entry.started_at, now_unix, tz_offset_minutes, locale)
                    )),
            )
            .into_any_element()
    } else {
        div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .truncate()
            .text_size(px(theme.type_scale.caption))
            .text_color(colors.text_secondary.gpui())
            .child(subtitle)
            .into_any_element()
    };
    let peer_id = entry.peer_id.clone();
    let kind = entry.kind;
    let element = div()
        .id(("calls-recent", position))
        .h(px(ROW_H))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(avatar_kind(
            theme,
            history_avatar_name(contact, Some(entry)),
            history_avatar_kind(entry, contact),
            contact.map_or(entry.peer_avatar_seed, |c| c.avatar_seed),
            contact.and_then(|c| c.avatar.as_ref()),
            contact.is_some_and(|c| c.avatar_loading),
            49.0,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.half))
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .truncate()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.text_primary.gpui())
                                .child(name.clone()),
                        )
                        .when(row.count > 1, |line| {
                            line.child(
                                div()
                                    .flex_none()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors.text_secondary.gpui())
                                    .child(row.count_suffix()),
                            )
                        }),
                )
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.s1_5))
                        .child(icons::element(
                            entry.direction_icon(),
                            icons::SIZE_ROW,
                            glyph_color,
                            false,
                        ))
                        .child(subtitle_el),
                ),
        )
        .child(icon_button(
            theme,
            format!("calls-recent-info-{position}"),
            Icon::Info,
            history_info_label(&name, locale),
            colors.text_faint,
            CallsAction::OpenHistoryDetail(peer_id.clone()),
            cx,
            on_action,
        ))
        .child(icon_button(
            theme,
            format!("calls-recent-back-{position}"),
            kind.icon(),
            history_back_label(&name, locale),
            colors.text_secondary,
            CallsAction::StartCall { peer_id: peer_id.clone(), kind },
            cx,
            on_action,
        ))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::StartCall { peer_id: peer_id.clone(), kind }, cx);
        }));
    node.apply(element)
}

/// The name a history row and the detail identity paint:
/// the roster contact when it carries a real name, else
/// the entry's own name line, else the no-caller-ID
/// wording. A blank name is no name at every step, the
/// [`HistoryEntry::display_name`] contract, so a blank
/// roster or peer name never paints an empty title or an
/// empty accessibility label.
fn history_name(contact: Option<&Contact>, entry: Option<&HistoryEntry>, locale: Locale) -> String {
    if let Some(contact) = contact.filter(|c| !c.name.trim().is_empty()) {
        return contact.name.clone();
    }
    match entry {
        Some(entry) => entry.display_name(locale).to_owned(),
        None => s("call.unknown_caller", locale).to_owned(),
    }
}

/// The raw name a history row's and the detail identity's
/// avatar reads: the same seat order [`history_name`]
/// paints by, minus the no-caller-ID wording, so a peer
/// with no real name paints the silhouette instead of
/// that wording's initial. The label and accessibility
/// name still read [`history_name`]. No entry at all, the
/// detail page over an empty log, reads the same way.
fn history_avatar_name<'a>(
    contact: Option<&'a Contact>,
    entry: Option<&'a HistoryEntry>,
) -> &'a str {
    if let Some(contact) = contact.filter(|c| !c.name.trim().is_empty()) {
        return &contact.name;
    }
    match entry.and_then(|entry| entry.peer_name.as_deref()) {
        Some(name) if !name.trim().is_empty() => name,
        _ => "",
    }
}

/// Empty log: the call glyph disc, title, hint, and the
/// three action tiles (Start a call, New call link, Call
/// a number) in the measured arrangement, shrinking as one
/// piece in a narrower pane. Title and hint wrap to the
/// pane and centre every line, the native empty label's
/// shape, never reading from the left edge on a wrapped
/// second line.
fn empty_state<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let tile = tile_edge(props.width);
    // The centred column stands as pieces at the
    // same offsets, spacers carrying its gaps, so a
    // Tab landing on a tile reveals its row.
    push_standing_piece(children, focused_child, || {
        div()
            .px(px(theme.spacing.s6))
            .pt(px(theme.spacing.s6))
            .flex()
            .justify_center()
            .child(
                div()
                    .size(px(72.0))
                    .rounded_full()
                    .bg(colors.bg_tile.gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::element(
                        Icon::Phone,
                        icons::SIZE_DISPLAY,
                        colors.accent,
                        false,
                    )),
            )
            .into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div()
            .px(px(theme.spacing.s6))
            .max_w_full()
            .text_center()
            .text_size(px(theme.type_scale.heading))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_primary.gpui())
            .child(s("calls.empty", locale).to_owned())
            .into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div()
            .px(px(theme.spacing.s6))
            .max_w_full()
            .text_center()
            .text_size(px(theme.type_scale.body2))
            .line_height(px(theme.type_scale.leading_body2))
            .text_color(colors.text_secondary.gpui())
            .child(s("calls.empty_hint", locale).to_owned())
            .into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div()
            .px(px(theme.spacing.s6))
            .pt(px(theme.spacing.s4))
            .flex()
            .justify_center()
            .child(
                div()
                    .flex()
                    .gap(px((tile * 0.75).max(16.0)))
                    .child(action_tile(
                        props,
                        "calls-tile-start",
                        Icon::VideoCall,
                        s("empty.calls_start", locale),
                        tile,
                        CallsAction::OpenNewCallPicker,
                        cx,
                        on_action,
                    ))
                    .child(action_tile(
                        props,
                        "calls-tile-link",
                        Icon::Link,
                        s("empty.calls_link", locale),
                        tile,
                        CallsAction::OpenLinkCreate,
                        cx,
                        on_action,
                    )),
            )
            .into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div().h(px(theme.spacing.s5)).into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div()
            .px(px(theme.spacing.s6))
            .flex()
            .justify_center()
            .child(action_tile(
                props,
                "calls-tile-dial",
                Icon::Dialpad,
                s("empty.calls_dial", locale),
                tile,
                CallsAction::OpenDialpad,
                cx,
                on_action,
            ))
            .into_any_element()
    });
}

/// One empty-state action tile: glyph disc over its label.
/// The label wraps to the tile width and centres every
/// line instead of truncating, so a long locale label
/// reads whole.
#[allow(clippy::too_many_arguments)]
fn action_tile<T: 'static>(
    props: &CallsProps<'_>,
    id: &'static str,
    icon: Icon,
    label: &str,
    tile: f32,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let tile = if tile.is_finite() { tile.clamp(0.0, 16_384.0) } else { 0.0 };
    let focused = register_action_tile_stop(id, label, action.clone());
    let node = a11y::button(label.to_owned());
    let element = div()
        .id(id)
        .when(focused, |element| {
            element.border_2().border_color(colors.focus_ring.gpui())
        })
        .w(px(tile.max(72.0)))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s2))
        .cursor_pointer()
        .child(
            div()
                .size(px((tile * 0.55).max(48.0)))
                .rounded_full()
                .bg(colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element(icon, icons::SIZE_LARGE, colors.accent, false)),
        )
        .child(
            div()
                .max_w_full()
                .text_center()
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text_primary.gpui())
                .child(label.to_owned()),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }));
    node.apply(element)
}

/// Search or filter matched nothing: the search glyph,
/// the no-match title and its caption, wrapped and
/// centred like the empty log's lines. Never the empty-log
/// text; the log is not empty, the filter is.
fn no_match_state(props: &CallsProps<'_>) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    div()
        .px(px(theme.spacing.s6))
        .pt(px(theme.spacing.s6))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s3))
        .child(
            div()
                .size(px(72.0))
                .rounded_full()
                .bg(colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element(Icon::Search, icons::SIZE_DISPLAY, colors.text_faint, false)),
        )
        .child(
            div()
                .max_w_full()
                .text_center()
                .text_size(px(theme.type_scale.body))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text_primary.gpui())
                .child(s("calls.no_match", props.locale).to_owned()),
        )
        .child(
            div()
                .max_w_full()
                .text_center()
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(colors.text_secondary.gpui())
                .child(s("chats.no_match_caption", props.locale).to_owned()),
        )
}

/// The history fetch failed with nothing to show: the
/// failure in user words, with its retry.
fn failed_state<T: 'static>(
    props: &CallsProps<'_>,
    message: &str,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    let colors = theme.colors;
    push_standing_piece(children, focused_child, || {
        div()
            .px(px(theme.spacing.s6))
            .pt(px(theme.spacing.s6))
            .flex()
            .justify_center()
            .child(icons::element(Icon::Info, icons::SIZE_DISPLAY, colors.danger, false))
            .into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div()
            .px(px(theme.spacing.s6))
            .max_w_full()
            .text_center()
            .text_size(px(theme.type_scale.body2))
            .line_height(px(theme.type_scale.leading_body2))
            .text_color(colors.text_secondary.gpui())
            .child(message.to_owned())
            .into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(children, focused_child, || {
        div()
            .px(px(theme.spacing.s6))
            .flex()
            .justify_center()
            .child(pill_button(
                theme,
                "calls-retry-history",
                s("notice.retry", props.locale).to_owned(),
                true,
                false,
                CallsAction::RetryHistory,
                cx,
                on_action,
            ))
            .into_any_element()
    });
}

/// One peer's history detail: identity block, voice /
/// video / message actions, then that peer's entries
/// newest first and ungrouped, each with its direction,
/// day, time and duration, and the delete-history door
/// at the foot. The avatar reads the raw peer name, so a
/// blank one paints the silhouette while the identity
/// label reads the no-caller-ID wording, and the name
/// and address ellipsize centred inside the panel. A
/// peer with no entries says so plainly, never the
/// search filter's no-match line. The native phone
/// call-info anatomy; see the module note for its
/// UNVERIFIED standing.
fn history_detail<T: 'static>(
    props: &CallsProps<'_>,
    peer_id: &str,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let contact = props.contact(peer_id);
    let entries = peer_entries(props.history, peer_id);
    let name = history_name(contact, entries.first().copied(), locale);
    let address = contact
        .and_then(|c| c.address.clone())
        .filter(|address| !address.trim().is_empty())
        .or_else(|| {
            entries
                .first()
                .and_then(|e| e.address.clone())
                .filter(|address| !address.trim().is_empty())
        });
    let peer_kind = peer_avatar_kind(
        contact.is_some_and(|contact| contact.group) || entries.iter().any(|entry| entry.group),
    );
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        div()
                .px(px(theme.spacing.s6))
                .pt(px(theme.spacing.s5))
                .pb(px(theme.spacing.s4))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(avatar_kind(
                    theme,
                    history_avatar_name(contact, entries.first().copied()),
                    peer_kind,
                    contact.map_or_else(
                        || {
                            entries.first().map_or_else(
                                || crate::avatar::seed_for(&name),
                                |e| e.peer_avatar_seed,
                            )
                        },
                        |c| c.avatar_seed,
                    ),
                    contact.and_then(|c| c.avatar.as_ref()),
                    contact.is_some_and(|c| c.avatar_loading),
                    80.0,
                ))
                .child(
                    div()
                        .max_w_full()
                        .overflow_hidden()
                        .truncate()
                        .text_center()
                        .text_size(px(theme.type_scale.heading))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text_primary.gpui())
                        .child(name.clone()),
                )
                .when_some(address, |col, address| {
                    col.child(
                        div()
                            .max_w_full()
                            .overflow_hidden()
                            .truncate()
                            .text_center()
                            .text_size(px(theme.type_scale.body2))
                            .text_color(colors.text_secondary.gpui())
                            .child(address),
                    )
                })
            .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        detail_actions(props, peer_id, &name, cx, on_action).into_any_element()
    });
    if entries.is_empty() {
        push_standing_piece(&mut children, &mut focused_child, || {
            detail_empty_state(props).into_any_element()
        });
        return (children, focused_child);
    }
    push_standing_piece(&mut children, &mut focused_child, || {
        section_header(theme, locale, s("calls.recent", locale), false, cx, on_action)
            .into_any_element()
    });
    let total = entries.len();
    for (i, entry) in entries.into_iter().enumerate() {
        push_standing_piece(&mut children, &mut focused_child, || {
            detail_entry_row(props, entry, i + 1, total, cx, on_action).into_any_element()
        });
    }
    push_standing_piece(&mut children, &mut focused_child, || {
        div()
            .px(px(theme.spacing.s4))
            .pt(px(theme.spacing.s5))
            .child(detail_clear_row(props, cx, on_action))
            .into_any_element()
    });
    (children, focused_child)
}

/// The delete-history door at the detail foot: the trash
/// glyph and the full native wording in danger ink, a
/// full-width row like the native destructive rows,
/// never a bare Delete pill. It asks first; the sheet
/// behind it carries the confirmation.
fn detail_clear_row<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let label = s("calls.clear_history_action", props.locale).to_owned();
    let focused =
        register_focus_stop("calls-clear-peer-history", &label, CallsAction::AskClearPeerHistory);
    let node = a11y::button(label.clone());
    let row = div()
        .id("calls-clear-peer-history")
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .min_h(px(48.0))
        .px(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.micro))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .child(icons::element(Icon::Delete, icons::SIZE_MENU, colors.danger, false))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body))
                .text_color(colors.danger.gpui())
                .child(label),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::AskClearPeerHistory, cx);
        }));
    node.apply(row)
}

/// The detail page over a peer with no entries: the call
/// glyph disc and the plain no-calls line, wrapped and
/// centred. Never the no-match filter wording; no filter
/// stands on this page, the log for this peer is empty.
fn detail_empty_state(props: &CallsProps<'_>) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    div()
        .px(px(theme.spacing.s6))
        .pt(px(theme.spacing.s6))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s3))
        .child(
            div()
                .size(px(72.0))
                .rounded_full()
                .bg(colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element(Icon::Phone, icons::SIZE_DISPLAY, colors.accent, false)),
        )
        .child(
            div()
                .max_w_full()
                .text_center()
                .text_size(px(theme.type_scale.body))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text_primary.gpui())
                .child(s("calls.empty", props.locale).to_owned()),
        )
}

/// The detail page's action row: voice, video, message.
/// Discs with labels under in three equal seats, the
/// native identity-action construction, so a long locale
/// label ellipsizes in its own seat instead of pushing
/// the row past the panel edge.
fn detail_actions<T: 'static>(
    props: &CallsProps<'_>,
    peer_id: &str,
    name: &str,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let row = div()
        .px(px(props.theme.spacing.s6))
        .pb(px(props.theme.spacing.s2))
        .flex()
        .child(detail_action(
            props,
            "calls-detail-voice",
            Icon::Phone,
            s("calls.voice", props.locale),
            name,
            CallsAction::StartCall { peer_id: peer_id.to_owned(), kind: CallKind::Voice },
            cx,
            on_action,
        ))
        .child(detail_action(
            props,
            "calls-detail-video",
            Icon::Video,
            s("calls.video", props.locale),
            name,
            CallsAction::StartCall { peer_id: peer_id.to_owned(), kind: CallKind::Video },
            cx,
            on_action,
        ));
    row.child(detail_action(
        props,
        "calls-detail-message",
        Icon::Chat,
        s("profile.message", props.locale),
        name,
        CallsAction::OpenChat(peer_id.to_owned()),
        cx,
        on_action,
    ))
}

/// One labeled action disc on the detail page. The
/// accessibility name carries the peer, the list discs'
/// "Voice call, Name" rule, while the painted label
/// stays the short native word.
#[allow(clippy::too_many_arguments)]
fn detail_action<T: 'static>(
    props: &CallsProps<'_>,
    id: &'static str,
    icon: Icon,
    label: &str,
    name: &str,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let stop_label = format!("{label}, {name}");
    let focused = register_focus_stop(id, &stop_label, action.clone());
    let node = a11y::button(stop_label);
    let element = div()
        .id(id)
        .when(focused, |element| {
            element.border_2().border_color(colors.focus_ring.gpui())
        })
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s1_5))
        .cursor_pointer()
        .child(
            div()
                .size(px(48.0))
                .flex_none()
                .rounded_full()
                .bg(colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element(icon, icons::SIZE_MENU, colors.accent, false)),
        )
        .child(
            div()
                .max_w_full()
                .overflow_hidden()
                .truncate()
                .text_center()
                .px(px(theme.spacing.s1))
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_secondary.gpui())
                .child(label.to_owned()),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }));
    node.apply(element)
}

/// One ungrouped entry on the detail page: direction
/// glyph, kind and outcome line, day and time at the
/// right. The kind line ellipsizes into the width the
/// glyph and the day seat leave, so a long duration
/// never pushes the day out of the panel. Tapping calls
/// back in the entry's kind.
fn detail_entry_row<T: 'static>(
    props: &CallsProps<'_>,
    entry: &HistoryEntry,
    position: usize,
    total: usize,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let kind_label = s(entry.kind.label_key(), locale);
    let outcome = if entry.missed {
        s("calls.missed", locale).to_owned()
    } else if entry.duration_secs > 0 {
        format_duration_label(entry.duration_secs)
    } else {
        String::new()
    };
    let title = if outcome.is_empty() {
        kind_label.to_owned()
    } else {
        format!("{kind_label} \u{00b7} {outcome}")
    };
    let when = format!(
        "{}, {}",
        relative_day(entry.started_at, props.now_unix, props.tz_offset_minutes, locale),
        time_label(entry.started_at, props.tz_offset_minutes)
    );
    let stop_label = format!("{title}, {when}");
    let focused = register_focus_stop(
        &format!("calls-detail-entry-{position}"),
        &stop_label,
        CallsAction::StartCall { peer_id: entry.peer_id.clone(), kind: entry.kind },
    );
    let node = a11y::list_item(stop_label, false, position, total);
    let peer_id = entry.peer_id.clone();
    let kind = entry.kind;
    let element = div()
        .id(("calls-detail-entry", position))
        .when(focused, |element| {
            element.border_2().border_color(colors.focus_ring.gpui())
        })
        .min_h(px(56.0))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .child(icons::element(
            entry.direction_icon(),
            icons::SIZE_MENU,
            if entry.missed { colors.danger } else { colors.accent },
            false,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(15.0))
                .text_color(if entry.missed { colors.danger } else { colors.text_primary }.gpui())
                .child(title),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_secondary.gpui())
                .child(when),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::StartCall { peer_id: peer_id.clone(), kind }, cx);
        }));
    node.apply(element)
}

// ----------------------------------------------------------------
// Sheets: kebab, picker, dialpad, links, invite
// ----------------------------------------------------------------

/// Whichever sheet stands above the panel, if any. The
/// invite picker rides the stage instead and renders from
/// [`render_overlay`]; it is listed here too so a caller
/// that renders only the panel still shows it.
fn render_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Option<Div> {
    match props.state.sheet {
        Sheet::None => {
            props.state.sheet_scroll.reset_top();
            None
        }
        Sheet::Kebab => Some(kebab_sheet(props, cx, on_action)),
        Sheet::NewCallPicker => Some(picker_sheet(props, cx, on_action)),
        Sheet::Dialpad => Some(dialpad_sheet(props, cx, on_action)),
        Sheet::LinkCreate => Some(link_create_sheet(props, cx, on_action)),
        Sheet::LinkJoin => Some(link_join_sheet(props, cx, on_action)),
        Sheet::LinkSend { .. } => Some(link_send_sheet(props, cx, on_action)),
        Sheet::InvitePicker => Some(invite_sheet(props, cx, on_action)),
        Sheet::ClearPeerHistory => Some(clear_history_sheet(props, cx, on_action)),
    }
}

/// One menu row: glyph, label, whole row tappable.
#[allow(clippy::too_many_arguments)]
fn menu_row<T: 'static>(
    props: &CallsProps<'_>,
    id: &'static str,
    icon: Icon,
    label: String,
    danger: bool,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let focused = register_focus_stop(id, &label, action.clone());
    let node = a11y::menu_item(label.clone(), false);
    let ink = if danger { colors.danger } else { colors.text_primary };
    let row = div()
        .id(id)
        .min_h(px(48.0))
        .px(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.micro))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(icons::element(icon, icons::SIZE_MENU, ink, false))
        .child(
            div().flex_1().text_size(px(theme.type_scale.body)).text_color(ink.gpui()).child(label),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }));
    node.apply(row)
}

/// The header kebab: the two call-link doors, plus the
/// dialpad door the empty-state tile also carries, so a
/// non-empty log can still call a number. No New call
/// row; the green circle beside the kebab is that door
/// already. The rows show in demo mode too; choosing one
/// there is refused by the caller with the live-mode
/// notice.
fn kebab_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let locale = props.locale;
    let mut children = Vec::new();
    let mut focused_child = None;
    for (id, icon, label, action) in [
        (
            "calls-kebab-create",
            Icon::Link,
            s("call.create_link", locale).to_owned(),
            CallsAction::OpenLinkCreate,
        ),
        (
            "calls-kebab-join",
            Icon::AddCall,
            s("call.join_link", locale).to_owned(),
            CallsAction::OpenLinkJoin,
        ),
        (
            "calls-kebab-dial",
            Icon::Dialpad,
            s("empty.calls_dial", locale).to_owned(),
            CallsAction::OpenDialpad,
        ),
    ] {
        push_standing_piece(&mut children, &mut focused_child, || {
            menu_row(props, id, icon, label, false, action, cx, on_action).into_any_element()
        });
    }
    sheet(
        props.width,
        theme,
        locale,
        s("conversation.more_options", locale).to_owned(),
        (children, focused_child),
        &props.state.sheet_scroll,
        &props.state.sheet,
        cx,
        on_action,
    )
}

/// The new-call picker: search, then contacts. A row tap
/// selects and nothing else; the trailing voice and video
/// discs start the call; Enter on the selection dials
/// voice (the caller's key handling reports PickerEnter).
fn picker_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let locale = props.locale;
    let state = props.state;
    let targets = picker_targets(props.contacts, &state.picker_search);
    let mut children = Vec::new();
    let mut focused_child = None;
    push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
        search_field(
            theme,
            locale,
            "calls-picker-search",
            &state.picker_search,
            s("calls.search_hint", locale),
            Field::PickerSearch,
            state.focused,
            cx,
            on_action,
        )
        .into_any_element()
    });
    if targets.is_empty() {
        push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
            div()
                .py(px(theme.spacing.s5))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(icons::element(
                    Icon::Phone,
                    icons::SIZE_LARGE,
                    theme.colors.text_faint,
                    false,
                ))
                .child(
                    div()
                        .text_size(px(theme.type_scale.body2))
                        .text_color(theme.colors.text_secondary.gpui())
                        .child(s("calls.picker_empty", locale).to_owned()),
                )
                .into_any_element()
        });
    } else {
        let total = targets.len();
        for (i, contact) in targets.into_iter().enumerate() {
            push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
                picker_row(props, contact, i + 1, total, cx, on_action).into_any_element()
            });
        }
    }
    sheet(
        props.width,
        theme,
        locale,
        s("calls.new_call", locale).to_owned(),
        (children, focused_child),
        &props.state.sheet_scroll,
        &props.state.sheet,
        cx,
        on_action,
    )
}

/// One picker row: avatar, name, trailing discs. Selected
/// rests in the accent wash.
fn picker_row<T: 'static>(
    props: &CallsProps<'_>,
    contact: &Contact,
    position: usize,
    total: usize,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let selected = props.state.picker_selected.as_deref() == Some(contact.id.as_str());
    let peer_id = contact.id.clone();
    let row_id = format!("calls-picker-row-{position}");
    let focused = register_focus_stop(
        &row_id,
        &contact.name,
        CallsAction::SelectPickerContact(peer_id.clone()),
    );
    let node = a11y::list_box_option(contact.name.clone(), selected, selected, position, total);
    let mut row = div()
        .id(row_id)
        .h(px(PICKER_ROW_H))
        .px(px(theme.spacing.s2))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.micro))
        .cursor_pointer()
        .when(selected, |row| row.bg(colors.chip_active.gpui()))
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(avatar_kind(
            theme,
            &contact.name,
            contact_avatar_kind(contact),
            contact.avatar_seed,
            contact.avatar.as_ref(),
            contact.avatar_loading,
            28.0,
        ))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body2))
                .text_color(colors.text_primary.gpui())
                .child(contact.name.clone()),
        );
    row = row.child(call_disc_button(
        props.theme,
        props.locale,
        format!("calls-picker-voice-{position}"),
        CallKind::Voice,
        &contact.name,
        CallsAction::StartCall { peer_id: peer_id.clone(), kind: CallKind::Voice },
        cx,
        on_action,
    ));
    row = row.child(call_disc_button(
        props.theme,
        props.locale,
        format!("calls-picker-video-{position}"),
        CallKind::Video,
        &contact.name,
        CallsAction::StartCall { peer_id: peer_id.clone(), kind: CallKind::Video },
        cx,
        on_action,
    ));
    let row = row.on_click(cx.listener(move |this, _event, _window, cx| {
        on_action(this, CallsAction::SelectPickerContact(peer_id.clone()), cx);
    }));
    node.apply(row)
}

/// The shared dialpad construction's off-ladder steps, the
/// egui ui-kit tokens verbatim (`DIALPAD_FIELD_RADIUS`,
/// `DIALPAD_SUBTITLE_SIZE`, `KEY_SUB_SIZE`): the number
/// field corners at 10, its subtitle at 13, and the key
/// letter groups at 11. The field text itself rides the
/// theme dialog body step, the same 15 the egui field
/// paints. Named here so the sheet cannot drift back onto
/// the neighbouring ladder steps (small radius 12, body2
/// 14, micro text 10, body 16).
const DIAL_FIELD_RADIUS: f32 = 10.0;
const DIAL_SUBTITLE_SIZE: f32 = 13.0;
const DIAL_KEY_SUB_SIZE: f32 = 11.0;
/// The key glyph seats, the egui keypad's fixed centres:
/// the main glyph sits 6 above the key centre and the
/// letter group 14 below it, on every key. A 28 main
/// leading over a 12 sub leading centres the pair on
/// those seats, and the sub seat is reserved even where
/// no letters stand, so `1`, `+` and `0` never ride
/// higher than the lettered digits beside them.
const DIAL_KEY_MAIN_LEADING: f32 = 28.0;
const DIAL_KEY_SUB_LEADING: f32 = 12.0;
/// One keypad row, the egui row height. Rows stand
/// contiguous, no gap between them, the egui columns.
const DIAL_KEY_H: f32 = 64.0;

/// Whether the dialpad confirm may fire: a submittable
/// number in live mode. In the offline demo the pill
/// rests disabled and the sheet says why, instead of
/// painting ready and refusing after the tap.
fn dial_submit_enabled(live_mode: bool, can_submit: bool) -> bool {
    live_mode && can_submit
}

/// Whether the create-link primary may fire: live mode
/// and no create already in flight.
fn link_create_enabled(live_mode: bool, busy: bool) -> bool {
    live_mode && !busy
}

/// Whether the join-link primary may fire: live mode and
/// no call already holding the stage.
fn link_join_enabled(live_mode: bool, call_in_progress: bool) -> bool {
    live_mode && !call_in_progress
}

/// The live-only note a link sheet paints without a live
/// session, in the faint rung under its field or rows:
/// the unavailable state said plainly in the dialog, the
/// communities join sheet's rule, never a ready-looking
/// primary that refuses after the tap.
fn live_only_note(theme: Theme, locale: Locale) -> Div {
    div()
        .pt(px(theme.spacing.s2))
        .max_w_full()
        .text_size(px(theme.type_scale.caption))
        .line_height(px(theme.type_scale.leading_caption))
        .text_color(theme.colors.text_faint.gpui())
        .child(s("call.live_mode_only", locale).to_owned())
}

/// The dialpad keys in native order: digit with its letter
/// group, then plus, zero, backspace.
const DIAL_KEYS: [(&str, &str); 12] = [
    ("1", ""),
    ("2", "ABC"),
    ("3", "DEF"),
    ("4", "GHI"),
    ("5", "JKL"),
    ("6", "MNO"),
    ("7", "PQRS"),
    ("8", "TUV"),
    ("9", "WXYZ"),
    ("+", ""),
    ("0", ""),
    ("<", ""),
];

/// The call-a-number dialog: the shared dialpad
/// construction. Number field with the accent outline,
/// its number ellipsizing inside the field instead of
/// widening it, the subtitle, the lookup's reserved
/// state slot so checking, not-found and error lines
/// never shift the keys, the keypad, and the call
/// confirm resting disabled until the number may submit
/// in live mode. Without a live session the slot carries
/// the live-only note and the confirm never arms.
fn dialpad_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let dial = &props.state.dial;
    // The lookup's line in its reserved slot, centred and
    // wrapped to the sheet so a long not-found number or
    // backend error never paints past the card. Checking
    // carries its glyph beside the words, the egui
    // loading row. Without a live session the slot says
    // so instead of standing empty over a ready pill.
    let state_line: AnyElement = if dial.checking.is_some() {
        let label = s("chats.checking_number", locale).to_owned();
        let node = a11y::status(label.clone());
        node.apply(
            div()
                .id("calls-dial-checking")
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(icons::element(
                    Icon::Update,
                    icons::SIZE_ROW,
                    colors.text_secondary,
                    false,
                ))
                .child(
                    div()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(colors.text_secondary.gpui())
                        .child(label),
                ),
        )
        .into_any_element()
    } else if let Some(line) = dial.not_found_line(locale) {
        div()
            .max_w_full()
            .text_center()
            .text_size(px(theme.type_scale.caption))
            .line_height(px(theme.type_scale.leading_caption))
            .text_color(colors.text_secondary.gpui())
            .child(line)
            .into_any_element()
    } else if let Some(error) = &dial.error {
        div()
            .max_w_full()
            .text_center()
            .text_size(px(theme.type_scale.caption))
            .line_height(px(theme.type_scale.leading_caption))
            .text_color(colors.danger.gpui())
            .child(error.clone())
            .into_any_element()
    } else if !props.live_mode {
        div()
            .max_w_full()
            .text_center()
            .text_size(px(theme.type_scale.caption))
            .line_height(px(theme.type_scale.leading_caption))
            .text_color(colors.text_faint.gpui())
            .child(s("call.live_mode_only", locale).to_owned())
            .into_any_element()
    } else {
        div().into_any_element()
    };
    let mut children = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
            div()
                .min_h(px(48.0))
                .px(px(theme.spacing.s3))
                .flex()
                .items_center()
                .rounded(px(DIAL_FIELD_RADIUS))
                .border_1()
                .border_color(colors.accent.gpui())
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.dialog_body))
                        .text_color(
                            if dial.number.is_empty() {
                                colors.text_secondary
                            } else {
                                colors.text_primary
                            }
                            .gpui(),
                        )
                        .child(if dial.number.is_empty() {
                            s("chats.phone_number", locale).to_owned()
                        } else {
                            dial.number.clone()
                        }),
                )
                .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
            div().pt(px(theme.spacing.s2)).flex().justify_center().child(
                div()
                    .max_w_full()
                    .text_center()
                    .text_size(px(DIAL_SUBTITLE_SIZE))
                    .text_color(colors.text_secondary.gpui())
                    .child(s("chats.enter_phone_start", locale).to_owned()),
            )
            .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
            div()
                .min_h(px(20.0))
                .pt(px(theme.spacing.s1))
                .flex()
                .items_center()
                .justify_center()
                .child(state_line)
                .into_any_element()
    });
    let (keys, keys_focused) = dialpad_keys(props, cx, on_action);
    if let Some(index) = keys_focused {
        focused_child = Some(children.len().saturating_add(index));
    }
    children.extend(keys);
    push_standing_piece(&mut children, &mut focused_child, || {
        div().pt(px(theme.spacing.s4)).flex().justify_center().child(pill_button(
            theme,
            "calls-dial-submit",
            s("calls.voice", locale).to_owned(),
            dial_submit_enabled(props.live_mode, dial.can_submit()),
            true,
            CallsAction::DialSubmit,
            cx,
            on_action,
        ))
        .into_any_element()
    });
    sheet(
        props.width,
        theme,
        locale,
        s("empty.calls_dial", locale).to_owned(),
        (children, focused_child),
        &props.state.sheet_scroll,
        &props.state.sheet,
        cx,
        on_action,
    )
}

/// The keypad: three columns, digits carrying their letter
/// groups. Keys are buttons; the number they build lives
/// in [`DialState`]. Each row stands as its own sheet
/// piece, the first carrying the pad above the keypad,
/// so a Tab landing on a key reveals its row.
fn dialpad_keys<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children = Vec::new();
    let mut focused_child = None;
    for (row_i, keys) in DIAL_KEYS.chunks(3).enumerate() {
        push_standing_piece(&mut children, &mut focused_child, || {
            div()
                .when(row_i == 0, |row| row.pt(px(theme.spacing.s2)))
                .flex()
                .children(keys.iter().enumerate().map(|(col_i, (main, sub))| {
                    dial_key(props, row_i * 3 + col_i, main, sub, cx, on_action)
                }))
                .into_any_element()
        });
    }
    (children, focused_child)
}

/// One dialpad key.
fn dial_key<T: 'static>(
    props: &CallsProps<'_>,
    index: usize,
    main: &'static str,
    sub: &'static str,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let label =
        if main == "<" { s("common.delete", props.locale).to_owned() } else { main.to_owned() };
    let key_id = format!("calls-dial-key-{index}");
    let focused = register_focus_stop(&key_id, &label, CallsAction::DialKey(main));
    let node = a11y::button(label);
    let content: AnyElement = if main == "<" {
        icons::element(Icon::Backspace, 26.0, colors.text_primary, false)
    } else {
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .text_size(px(theme.type_scale.headline1))
                    .line_height(px(DIAL_KEY_MAIN_LEADING))
                    .text_color(colors.text_primary.gpui())
                    .child(main),
            )
            .child(
                div()
                    .h(px(DIAL_KEY_SUB_LEADING))
                    .text_size(px(DIAL_KEY_SUB_SIZE))
                    .line_height(px(DIAL_KEY_SUB_LEADING))
                    .text_color(colors.text_secondary.gpui())
                    .child(sub),
            )
            .into_any_element()
    };
    let key = div()
        .id(key_id)
        .flex_1()
        .min_w(px(0.0))
        .h(px(DIAL_KEY_H))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme.radius.micro))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |key| key.border_2().border_color(colors.focus_ring.gpui()))
        .child(content)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::DialKey(main), cx);
        }));
    node.apply(key)
}

#[cfg(test)]
mod dialpad_metrics_tests {
    use super::{
        DIAL_FIELD_RADIUS, DIAL_KEY_H, DIAL_KEY_MAIN_LEADING, DIAL_KEY_SUB_LEADING,
        DIAL_KEY_SUB_SIZE, DIAL_SUBTITLE_SIZE,
    };
    use crate::theme::Theme;

    #[test]
    fn dialpad_metrics_hold_the_shared_construction_steps() {
        // The egui ui-kit dialpad tokens, literal for
        // literal, off the neighbouring ladder steps.
        assert_eq!(DIAL_FIELD_RADIUS, 10.0);
        assert_eq!(DIAL_SUBTITLE_SIZE, 13.0);
        assert_eq!(DIAL_KEY_SUB_SIZE, 11.0);
        assert_eq!(DIAL_KEY_H, 64.0);
        // The glyph seats: the main and sub leadings
        // centre the pair on the egui fixed centres, the
        // main 6 above the key centre and the letters 14
        // below it, on lettered and unlettered keys alike.
        assert_eq!(DIAL_KEY_MAIN_LEADING, 28.0);
        assert_eq!(DIAL_KEY_SUB_LEADING, 12.0);
        let pair = DIAL_KEY_MAIN_LEADING + DIAL_KEY_SUB_LEADING;
        assert_eq!(pair / 2.0 - DIAL_KEY_MAIN_LEADING / 2.0, 6.0);
        assert_eq!(pair / 2.0 - DIAL_KEY_SUB_LEADING / 2.0, 14.0);
        let theme = Theme::dark();
        assert_ne!(DIAL_FIELD_RADIUS, theme.radius.small);
        assert_ne!(DIAL_SUBTITLE_SIZE, theme.type_scale.body2);
        assert_eq!(theme.type_scale.dialog_body, 15.0);
    }
}

/// The create call-link dialog. Before creation: the kind
/// radios (video at rest), the approval switch, the create
/// button resting while a create stands in flight or
/// without a live session, the live-only note said in the
/// dialog. After: the kind line, the URL ellipsizing
/// inside the card, the anyone-with-the-link note, copy
/// and send-via-WhatsApp.
fn link_create_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let state = props.state;
    let mut children = Vec::new();
    let mut focused_child = None;
    match &state.link_created {
        Some(created) => {
            push_standing_piece(&mut children, &mut focused_child, || {
                div()
                    .max_w_full()
                    .overflow_hidden()
                    .truncate()
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.text_secondary.gpui())
                    .child(
                        s(
                            if created.kind.is_video() {
                                "call.link_kind_video"
                            } else {
                                "call.link_kind_audio"
                            },
                            locale,
                        )
                        .to_owned(),
                    )
                    .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                div()
                    .pt(px(theme.spacing.s2))
                    .max_w_full()
                    .overflow_hidden()
                    .truncate()
                    .text_size(px(15.0))
                    .text_color(colors.text_primary.gpui())
                    .child(created.url.clone())
                    .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                div()
                    .pt(px(theme.spacing.s2))
                    .text_size(px(theme.type_scale.caption))
                    .line_height(px(theme.type_scale.leading_caption))
                    .text_color(colors.text_secondary.gpui())
                    .child(s("call.link_created_note", locale).to_owned())
                    .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                div()
                    .pt(px(theme.spacing.s6))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(theme.spacing.s2))
                    .child(pill_button(
                        theme,
                        "calls-link-copy",
                        s("call.copy_link", locale).to_owned(),
                        true,
                        false,
                        CallsAction::CopyLink(created.url.clone()),
                        cx,
                        on_action,
                    ))
                    .child(pill_button(
                        theme,
                        "calls-link-send-open",
                        s("call.send_link_via_whatsapp", locale).to_owned(),
                        true,
                        true,
                        CallsAction::OpenLinkSend { url: created.url.clone(), from_join: false },
                        cx,
                        on_action,
                    ))
                    .into_any_element()
            });
        }
        None => {
            push_standing_piece(&mut children, &mut focused_child, || {
                radio_row(
                    theme,
                    "calls-link-kind-video",
                    s("call.link_kind_video", locale).to_owned(),
                    state.link_create_kind == CallKind::Video,
                    1,
                    2,
                    CallsAction::SetLinkKind(CallKind::Video),
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                radio_row(
                    theme,
                    "calls-link-kind-audio",
                    s("call.link_kind_audio", locale).to_owned(),
                    state.link_create_kind == CallKind::Voice,
                    2,
                    2,
                    CallsAction::SetLinkKind(CallKind::Voice),
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                toggle_row(
                    theme,
                    "calls-link-approval",
                    s("call.require_approval", locale).to_owned(),
                    None,
                    state.link_create_approval,
                    CallsAction::ToggleLinkApproval,
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            if !props.live_mode {
                push_standing_piece(&mut children, &mut focused_child, || {
                    live_only_note(theme, locale).into_any_element()
                });
            }
            if let Some(error) = &state.link_error {
                push_standing_piece(&mut children, &mut focused_child, || {
                    error_line(theme, locale, error).into_any_element()
                });
            }
            push_standing_piece(&mut children, &mut focused_child, || {
                div()
                    .pt(px(theme.spacing.s5))
                    .flex()
                    .justify_end()
                    .child(pill_button(
                        theme,
                        "calls-link-create",
                        s("call.create_link", locale).to_owned(),
                        link_create_enabled(props.live_mode, state.link_busy),
                        true,
                        CallsAction::CreateLink,
                        cx,
                        on_action,
                    ))
                    .into_any_element()
            });
        }
    }
    sheet(
        props.width,
        theme,
        locale,
        s("call.create_link", locale).to_owned(),
        (children, focused_child),
        &props.state.sheet_scroll,
        &props.state.sheet,
        cx,
        on_action,
    )
}

/// The join with a link dialog: the paste field, its
/// link ellipsizing between the glyph and the clear
/// disc, then as the preview lands, the creator, the
/// kind, the waiting note when the host must admit, and
/// Share / Join. A resolving line stands while the
/// backend checks; an error paints inside the dialog
/// under the field. Without a live session the live-only
/// note stands under the field and Join never arms.
fn link_join_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let state = props.state;
    let mut children = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        link_field(props, cx, on_action).into_any_element()
    });
    if !props.live_mode {
        push_standing_piece(&mut children, &mut focused_child, || {
            live_only_note(theme, locale).into_any_element()
        });
    }
    if state.link_busy {
        let label = s("call.link_resolving", locale).to_owned();
        let node = a11y::status(label.clone());
        push_standing_piece(&mut children, &mut focused_child, || {
            node.apply(
                div()
                    .id("calls-link-resolving")
                    .pt(px(theme.spacing.s3))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s2))
                    .child(icons::element(
                        Icon::Update,
                        icons::SIZE_ROW,
                        colors.text_secondary,
                        false,
                    ))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .truncate()
                            .text_size(px(theme.type_scale.caption))
                            .text_color(colors.text_secondary.gpui())
                            .child(label),
                    ),
            )
            .into_any_element()
        });
    }
    if let Some(error) = &state.link_error {
        push_standing_piece(&mut children, &mut focused_child, || {
            error_line(theme, locale, error).into_any_element()
        });
    }
    if let Some(preview) = state.standing_preview() {
        push_standing_piece(&mut children, &mut focused_child, || {
                div()
                    .pt(px(theme.spacing.s4))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .child(div().flex_none().child(avatar(theme, &preview.creator, crate::avatar::seed_for(&preview.creator), None, 40.0)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .gap(px(theme.spacing.half))
                            .child(
                                div()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .truncate()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.text_primary.gpui())
                                    .child(preview.creator.clone()),
                            )
                            .child(
                                div()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .gap(px(theme.spacing.s1_5))
                                    .child(icons::element(
                                        if preview.kind.is_video() {
                                            Icon::Videocam
                                        } else {
                                            Icon::Phone
                                        },
                                        icons::SIZE_ROW,
                                        colors.text_secondary,
                                        false,
                                    ))
                                    .child(
                                        div()
                                            .min_w(px(0.0))
                                            .overflow_hidden()
                                            .truncate()
                                            .text_size(px(theme.type_scale.caption))
                                            .text_color(colors.text_secondary.gpui())
                                            .child(
                                                s(
                                                    if preview.kind.is_video() {
                                                        "call.link_kind_video"
                                                    } else {
                                                        "call.link_kind_audio"
                                                    },
                                                    locale,
                                                )
                                                .to_owned(),
                                            ),
                                    ),
                            ),
                    )
                    .into_any_element()
        });
        if preview.waiting_room {
            push_standing_piece(&mut children, &mut focused_child, || {
                    div()
                        .pt(px(theme.spacing.s2))
                        .max_w_full()
                        .text_size(px(theme.type_scale.caption))
                        .line_height(px(theme.type_scale.leading_caption))
                        .text_color(colors.text_secondary.gpui())
                        .child(s("call.link_waiting_note", locale).to_owned())
                        .into_any_element()
            });
        }
        push_standing_piece(&mut children, &mut focused_child, || {
                div()
                    .pt(px(theme.spacing.s5))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(theme.spacing.s2))
                    .child(pill_button(
                        theme,
                        "calls-link-share",
                        s("call.share_link", locale).to_owned(),
                        true,
                        false,
                        CallsAction::ShareLink(preview.url.clone()),
                        cx,
                        on_action,
                    ))
                    .child(pill_button(
                        theme,
                        "calls-link-join",
                        s("call.join_call", locale).to_owned(),
                        link_join_enabled(props.live_mode, props.call_in_progress()),
                        true,
                        CallsAction::JoinLink,
                        cx,
                        on_action,
                    ))
                    .into_any_element()
        });
    }
    sheet(
        props.width,
        theme,
        locale,
        s("call.join_link", locale).to_owned(),
        (children, focused_child),
        &props.state.sheet_scroll,
        &props.state.sheet,
        cx,
        on_action,
    )
}

impl<'a> CallsProps<'a> {
    /// Whether a call already holds the stage, for the join
    /// button's rest state.
    #[must_use]
    pub fn call_in_progress(&self) -> bool {
        self.state.call_in_progress()
    }
}

/// The join dialog's link field: link glyph, the pasted
/// text or its hint, clear while text stands. Editing is
/// the caller's; a settled edit reports PreviewLink.
fn link_field<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let state = props.state;
    let empty = state.link_input.is_empty();
    let ring_focused = register_focus_stop(
        "calls-link-input",
        s("call.link_paste_hint", locale),
        CallsAction::FocusField(Field::LinkInput),
    );
    let node = a11y::text_input(
        s("call.link_paste_hint", locale).to_owned(),
        state.link_input.clone(),
        s("call.link_paste_hint", locale).to_owned(),
    );
    let mut row = div()
        .id("calls-link-input")
        .min_h(px(48.0))
        .px(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.small))
        .bg(colors.bg_search.gpui())
        .border_1()
        .border_color(
            if state.focused == Some(Field::LinkInput) { colors.accent } else { colors.bg_search }
                .gpui(),
        )
        .when(ring_focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .cursor_pointer()
        .child(
            div()
                .flex_none()
                .child(icons::element(Icon::Link, icons::SIZE_MENU, colors.text_secondary, false)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body2))
                .text_color(if empty { colors.text_secondary } else { colors.text_primary }.gpui())
                .child(if empty {
                    s("call.link_paste_hint", locale).to_owned()
                } else {
                    state.link_input.clone()
                }),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::FocusField(Field::LinkInput), cx);
        }));
    if !empty {
        let clear_label = s("search.clear", locale).to_owned();
        let clear_focused = register_focus_stop(
            "calls-link-input-clear",
            &clear_label,
            CallsAction::ClearSearch(Field::LinkInput),
        );
        let clear_node = a11y::button(clear_label);
        let clear = div()
            .id("calls-link-input-clear")
            .size(px(40.0))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|style| style.bg(colors.bg_tile.gpui()))
            .when(clear_focused, |disc| disc.border_2().border_color(colors.focus_ring.gpui()))
            .child(icons::element(Icon::X, icons::SIZE_ROW, colors.text_secondary, false))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                // The clear disc nests in the focusable
                // field: clearing must not also refocus it.
                cx.stop_propagation();
                on_action(this, CallsAction::ClearSearch(Field::LinkInput), cx);
            }));
        row = row.child(clear_node.apply(clear));
    }
    node.apply(row)
}

/// The send-link destination picker: search, then chats.
/// Choosing one sends the link there as a text message;
/// closing from the join dialog returns to it.
fn link_send_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let locale = props.locale;
    let state = props.state;
    let targets = picker_targets(props.contacts, &state.link_send_search);
    let mut children = Vec::new();
    let mut focused_child = None;
    push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
        div()
            .max_w_full()
            .overflow_hidden()
            .truncate()
            .text_size(px(theme.type_scale.caption))
            .text_color(theme.colors.text_secondary.gpui())
            .child(state.link_send_url.clone())
            .into_any_element()
    });
    push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
        search_field(
            theme,
            locale,
            "calls-link-send-search",
            &state.link_send_search,
            s("calls.search_hint", locale),
            Field::LinkSendSearch,
            state.focused,
            cx,
            on_action,
        )
        .into_any_element()
    });
    if targets.is_empty() {
        push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
            div()
                .py(px(theme.spacing.s5))
                .flex()
                .justify_center()
                .child(
                    div()
                        .text_size(px(theme.type_scale.body2))
                        .text_color(theme.colors.text_secondary.gpui())
                        .child(s("calls.picker_empty", locale).to_owned()),
                )
                .into_any_element()
        });
    } else {
        let total = targets.len();
        for (i, contact) in targets.into_iter().enumerate() {
            push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
                contact_pick_row(
                    props,
                    contact,
                    i + 1,
                    total,
                    CallsAction::SendLinkTo(contact.id.clone()),
                    cx,
                    on_action,
                )
                .into_any_element()
            });
        }
    }
    sheet(
        props.width,
        theme,
        locale,
        s("call.send_link_via_whatsapp", locale).to_owned(),
        (children, focused_child),
        &props.state.sheet_scroll,
        &props.state.sheet,
        cx,
        on_action,
    )
}

/// The add-people picker's targets: people only, never a
/// group chat (the egui candidates are DM chats or group
/// members, so a group row could only invite the group
/// itself), narrowed by the search and minus whoever
/// already stands in the call.
fn invite_targets<'a>(
    contacts: &'a [Contact],
    query: &str,
    in_call: &std::collections::HashSet<&str>,
) -> Vec<&'a Contact> {
    picker_targets(contacts, query)
        .into_iter()
        .filter(|c| !c.group && !in_call.contains(c.id.as_str()))
        .collect()
}

/// The in-call add-people picker: search, then contacts
/// not already in the call. Everyone here already paints
/// the everyone-here line instead of an empty list.
fn invite_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let locale = props.locale;
    let state = props.state;
    let in_call: std::collections::HashSet<&str> = state
        .active
        .as_ref()
        .map(|call| call.participants.iter().map(|p| p.id.as_str()).collect())
        .unwrap_or_default();
    let targets = invite_targets(props.contacts, &state.invite_search, &in_call);
    let mut children = Vec::new();
    let mut focused_child = None;
    push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
        search_field(
            theme,
            locale,
            "calls-invite-search",
            &state.invite_search,
            s("calls.search_hint", locale),
            Field::InviteSearch,
            state.focused,
            cx,
            on_action,
        )
        .into_any_element()
    });
    if targets.is_empty() {
        push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
            div()
                .py(px(theme.spacing.s5))
                .flex()
                .justify_center()
                .child(
                    div()
                        .text_size(px(theme.type_scale.body2))
                        .text_color(theme.colors.text_secondary.gpui())
                        .child(
                            s(
                                if state.invite_search.trim().is_empty() {
                                    "call.everyone_here"
                                } else {
                                    "calls.picker_empty"
                                },
                                locale,
                            )
                            .to_owned(),
                        ),
                )
                .into_any_element()
        });
    } else {
        let total = targets.len();
        for (i, contact) in targets.into_iter().enumerate() {
            push_spaced_piece(&mut children, &mut focused_child, theme.spacing.s2, || {
                contact_pick_row(
                    props,
                    contact,
                    i + 1,
                    total,
                    CallsAction::InviteParticipant(contact.id.clone()),
                    cx,
                    on_action,
                )
                .into_any_element()
            });
        }
    }
    sheet(
        props.width,
        theme,
        locale,
        s("call.add_people", locale).to_owned(),
        (children, focused_child),
        &props.state.sheet_scroll,
        &props.state.sheet,
        cx,
        on_action,
    )
}

/// One plain contact row for the send and invite pickers:
/// avatar, name, subtitle when the caller has one.
fn contact_pick_row<T: 'static>(
    props: &CallsProps<'_>,
    contact: &Contact,
    position: usize,
    total: usize,
    action: CallsAction,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let row_id = format!("calls-pick-row-{position}");
    let focused = register_focus_stop(&row_id, &contact.name, action.clone());
    let node = a11y::list_item(contact.name.clone(), false, position, total);
    let row = div()
        .id(row_id)
        .min_h(px(56.0))
        .px(px(theme.spacing.s2))
        .py(px(theme.spacing.s1))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.micro))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(avatar_kind(
            theme,
            &contact.name,
            contact_avatar_kind(contact),
            contact.avatar_seed,
            contact.avatar.as_ref(),
            contact.avatar_loading,
            40.0,
        ))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.half))
                .child(
                    div()
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(15.0))
                        .text_color(colors.text_primary.gpui())
                        .child(contact.name.clone()),
                )
                .when_some(contact.subtitle.clone(), |col, subtitle| {
                    col.child(
                        div()
                            .overflow_hidden()
                            .truncate()
                            .text_size(px(theme.type_scale.caption))
                            .text_color(colors.text_secondary.gpui())
                            .child(subtitle),
                    )
                }),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }));
    node.apply(row)
}

/// Confirm clearing one peer's history. The delete itself
/// is the caller's; this sheet only asks, in the danger
/// voice, with Cancel beside it.
fn clear_history_sheet<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let locale = props.locale;
    let peer_id = match &props.state.page {
        CallsPage::HistoryDetail { peer_id } => peer_id.clone(),
        _ => String::new(),
    };
    let mut children = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        div()
            .text_size(px(theme.type_scale.dialog_body))
            .line_height(px(theme.type_scale.leading_body))
            .text_color(theme.colors.text_secondary.gpui())
            .child(s("calls.clear_history_body", locale).to_owned())
            .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
            div()
                .pt(px(theme.spacing.s5))
                .flex()
                .items_center()
                .justify_between()
                .child(pill_button(
                    theme,
                    "calls-clear-cancel",
                    s("common.cancel", locale).to_owned(),
                    true,
                    false,
                    CallsAction::CloseSheet,
                    cx,
                    on_action,
                ))
                .child(pill_button(
                    theme,
                    "calls-clear-confirm",
                    s("common.delete", locale).to_owned(),
                    !peer_id.is_empty(),
                    true,
                    CallsAction::ClearPeerHistory(peer_id),
                    cx,
                    on_action,
                ))
                .into_any_element()
    });
    sheet(
        props.width,
        theme,
        locale,
        s("calls.clear_history", locale).to_owned(),
        (children, focused_child),
        &props.state.sheet_scroll,
        &props.state.sheet,
        cx,
        on_action,
    )
}

// ----------------------------------------------------------------
// The call stage
// ----------------------------------------------------------------

/// The full-window call stage, above the shell while a
/// call stands: identity, video grid or stage frame,
/// roster and waiting room, reactions, control discs. A
/// call that ends leaves no summary card; `None` once no
/// call stands, and the caller paints the shell alone.
/// The invite sheet rides above the stage when open.
pub fn render_overlay<T: 'static>(
    props: &CallsProps<'_>,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Option<Div> {
    let Some(call) = props.state.active.as_ref() else {
        props.state.stage_scroll.reset_top();
        return None;
    };
    if call.phase == CallPhase::Ended {
        props.state.stage_scroll.reset_top();
        return None;
    }
    let theme = props.theme;
    let colors = theme.colors;
    let mut stage = div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .bg(colors.bg_app.gpui())
        .text_color(colors.text_primary.gpui())
        .child(stage_identity(props, call))
        .child(stage_video(props, call, cx, on_action))
        .child(stage_sections(props, call, cx, on_action))
        .child(stage_reactions(props, call, cx, on_action))
        .child(stage_discs(props, call, cx, on_action));
    if props.state.sheet == Sheet::InvitePicker {
        // The invite sheet rides over the stage, so its
        // stops collect apart from the stage controls
        // around them and park for the shell's dialog
        // trap, the panel sheet's shape over the call.
        let focused = collecting_focused_stop();
        let (sheet, sheet_stops) = collect_focus_stops(focused.as_deref(), || {
            invite_sheet(props, cx, on_action)
        });
        store_sheet_focus_stops(sheet_stops);
        stage = stage.child(sheet);
    } else if props.state.sheet == Sheet::None {
        props.state.sheet_scroll.reset_top();
    }
    Some(stage)
}

/// The stage status seat: the alt-panel pill the egui
/// identity paints under the title, its padding the egui
/// galley inset. Ringing, connecting and the talk timer
/// are the stage's live fact, so they sit in a seat of
/// their own instead of floating as plain text under the
/// name; the video note under the pill reads in the same
/// secondary ink at caption size.
#[derive(Debug, Clone, Copy, PartialEq)]
struct StatusSeat {
    bg: Color,
    ink: Color,
    pad_x: f32,
    pad_y: f32,
}

fn status_seat(theme: Theme) -> StatusSeat {
    StatusSeat {
        bg: theme.colors.bg_panel_alt,
        ink: theme.colors.text_secondary,
        pad_x: 12.0,
        pad_y: 3.0,
    }
}

/// Identity block: stage avatar, title, status line, and
/// the video note when the backend gave one. On a video
/// call the grid carries the faces and this block shrinks
/// to title and status above it, the native arrangement.
fn stage_identity(props: &CallsProps<'_>, call: &ActiveCall) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let contact = props.contact(&call.peer_id);
    let mut block = div()
        .w_full()
        .max_w(px(STAGE_MAX_WIDTH))
        .pt(px(24.0))
        .px(px(theme.spacing.s6))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s1));
    if !call.stage_on() {
        // The egui identity seat: an alt-panel disc with
        // its hairline, 6pt proud of the avatar on every
        // side, and the group glyph on a group call, never
        // a person silhouette for a group.
        block = block.child(
            div()
                .size(px(STAGE_AVATAR + 12.0))
                .flex_none()
                .rounded_full()
                .bg(colors.bg_panel_alt.gpui())
                .border_1()
                .border_color(colors.hairline.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(avatar_kind(
                    theme,
                    &call.title,
                    peer_avatar_kind(call.shape.group),
                    contact.map_or(call.peer_avatar_seed, |c| c.avatar_seed),
                    contact.and_then(|c| c.avatar.as_ref()),
                    contact.is_some_and(|c| c.avatar_loading),
                    STAGE_AVATAR,
                )),
        );
    }
    block = block
        .child(
            div()
                .w_full()
                .pt(px(theme.spacing.s2))
                .overflow_hidden()
                .truncate()
                .text_center()
                .text_size(px(theme.type_scale.title))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_primary.gpui())
                .child(call.title.clone()),
        )
        .child({
            let seat = status_seat(theme);
            div()
                .max_w_full()
                .px(px(seat.pad_x))
                .py(px(seat.pad_y))
                .rounded(px(theme.radius.panel))
                .bg(seat.bg.gpui())
                .overflow_hidden()
                .truncate()
                .text_center()
                .text_size(px(theme.type_scale.caption))
                .text_color(seat.ink.gpui())
                .child(call.status_line(props.locale))
        });
    // The backend's video note first; failing that, the
    // honest waiting line while a claimed media path has
    // no frame to prove it. The note wraps whole and
    // centered: a reason is read, never ellipsized away.
    let note = call.video_note.clone().or_else(|| call.media_note(props.locale));
    if let Some(note) = note {
        block = block.child(
            div()
                .w_full()
                .pt(px(theme.spacing.s1))
                .text_center()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_secondary.gpui())
                .child(note),
        );
    }
    block
}

/// The video area. Group and link calls paint the grid;
/// a 1:1 call paints the stage frame with the local
/// preview in its corner and the caption chip on its
/// bottom edge. No video in play paints nothing: the
/// identity block is the stage.
fn stage_video<T: 'static>(
    props: &CallsProps<'_>,
    call: &ActiveCall,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    if !call.stage_on() {
        return div();
    }
    let mut area = div()
        .flex_1()
        .w_full()
        .max_w(px(STAGE_MAX_WIDTH))
        .px(px(theme.spacing.s6))
        .py(px(theme.spacing.s4))
        .flex()
        .flex_col();
    if call.shape.group && call.participants.len() > 1 {
        // A decoded frame from a sender the roster does not
        // name yet stands on the stage slot, and the grid
        // alone would never paint it: the stage frame
        // paints above the grid while it stands, so remote
        // video is never decoded into invisibility.
        if call.stage_frame.is_some() {
            area = area.child(stage_frame(props, call));
        }
        area = area.child(video_grid(props, call, cx, on_action));
    } else {
        area = area.child(stage_frame(props, call));
    }
    if let Some(caption) = call.stage_caption(props.locale) {
        area = area.child(
            div().pt(px(theme.spacing.s2)).flex().justify_center().child(
                div()
                    .max_w_full()
                    .px(px(theme.spacing.s3))
                    .py(px(theme.spacing.s1))
                    .rounded_full()
                    .bg(theme.colors.bg_tile.gpui())
                    .overflow_hidden()
                    .truncate()
                    .text_center()
                    .text_size(px(theme.type_scale.caption))
                    .text_color(theme.colors.text_primary.gpui())
                    .child(caption),
            ),
        );
    }
    area
}

/// The 1:1 stage frame: remote video when a frame stands,
/// else the peer's avatar tile at stage size, with the
/// local preview pinned to the corner while my camera
/// sends. Frames letterbox; nothing crops or stretches.
fn stage_frame(props: &CallsProps<'_>, call: &ActiveCall) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let contact = props.contact(&call.peer_id);
    // The stage slot first; a group shrunk to one named
    // participant holds their frame on the tile, and that
    // tile frame is the stage picture here, never an
    // avatar over decoded video.
    let standing = call.stage_frame.as_ref().or_else(|| {
        call.stage_holder()
            .and_then(|holder| holder.frame.as_ref())
            .or_else(|| call.participants.iter().find_map(|p| p.frame.as_ref()))
    });
    let main: AnyElement = match standing {
        Some(source) => frame_image(theme, source.clone(), theme.radius.sheet),
        None => div()
            .size_full()
            .rounded(px(theme.radius.sheet))
            .bg(colors.bg_tile.gpui())
            .flex()
            .items_center()
            .justify_center()
            .child(avatar_kind(
                theme,
                &call.title,
                peer_avatar_kind(call.shape.group),
                contact.map_or(call.peer_avatar_seed, |c| c.avatar_seed),
                contact.and_then(|c| c.avatar.as_ref()),
                contact.is_some_and(|c| c.avatar_loading),
                STAGE_AVATAR,
            ))
            .into_any_element(),
    };
    let mut frame = div()
        .relative()
        .flex_1()
        .w_full()
        .rounded(px(theme.radius.sheet))
        .overflow_hidden()
        .bg(colors.bg_tile.gpui())
        .child(main);
    if call.camera_on {
        let preview: AnyElement = match &call.preview {
            Some(source) => frame_image(theme, source.clone(), theme.radius.panel),
            // Camera claimed on, no preview frame yet: the
            // tile says it is waiting instead of wearing a
            // camera glyph that reads as sending.
            None => div()
                .size_full()
                .rounded(px(theme.radius.panel))
                .bg(colors.bg_tile_alt.gpui())
                .px(px(theme.spacing.s2))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(theme.spacing.s1))
                .child(icons::element(Icon::Videocam, icons::SIZE_LARGE, colors.text_faint, false))
                .child(
                    div()
                        .max_w_full()
                        .text_center()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(colors.text_secondary.gpui())
                        .child(s("call.camera_preview_waiting", props.locale).to_owned()),
                )
                .into_any_element(),
        };
        frame = frame.child(
            div()
                .absolute()
                .right(px(theme.spacing.s4))
                .bottom(px(theme.spacing.s4))
                .w(px(144.0))
                .h(px(192.0))
                .rounded(px(theme.radius.panel))
                .overflow_hidden()
                .border_1()
                .border_color(colors.hairline.gpui())
                .child(preview),
        );
    }
    frame
}

/// One decoded frame filling its box, cover-cropped by the
/// image element the way a camera tile crops; the stage
/// letterbox rule lives in [`fit_stage`] for callers that
/// size the box from the frame's aspect.
fn frame_image(theme: Theme, source: ImageSource, radius: f32) -> AnyElement {
    // A stray radius rests finite instead of rounding
    // the frame and its placeholders without bound.
    let radius = if radius.is_finite() { radius.clamp(0.0, 16_384.0) } else { 0.0 };
    crate::asset_cache::touch(&source, crate::asset_cache::ImageClass::Media);
    let loading = theme;
    img(source)
        .size_full()
        .rounded(px(radius))
        .object_fit(ObjectFit::Cover)
        .with_loading(move || {
            div()
                .size_full()
                .rounded(px(radius))
                .bg(loading.colors.bg_tile.gpui())
                .into_any_element()
        })
        .with_fallback(move || {
            div().size_full().rounded(px(radius)).bg(theme.colors.bg_tile.gpui()).into_any_element()
        })
        .into_any_element()
}

/// The group video grid: near-square tiles, the overflow
/// tile counting the faces past [`GRID_TILES`]. A tile tap
/// pins that participant to the stage.
fn video_grid<T: 'static>(
    props: &CallsProps<'_>,
    call: &ActiveCall,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let (painted, overflow) = grid_split(call.participants.len());
    let (cols, _rows) = grid_shape(painted + usize::from(overflow > 0));
    let mut grid = div().flex_1().flex().flex_col().gap(px(theme.spacing.s2));
    let mut index = 0;
    while index < painted {
        let mut row = div().flex_1().flex().gap(px(theme.spacing.s2));
        for _ in 0..cols {
            if index < painted {
                row = row.child(participant_tile(
                    props,
                    &call.participants[index],
                    index + 1,
                    call.participants.len(),
                    cx,
                    on_action,
                ));
                index = index.saturating_add(1);
            } else if overflow > 0 {
                row = row.child(overflow_tile(props, overflow));
                index = index.saturating_add(1);
            } else {
                row = row.child(div().flex_1());
            }
        }
        grid = grid.child(row);
    }
    grid
}

/// One grid tile: frame or avatar, name chip, mute, hand,
/// sharing and reaction marks. Marks paint only while
/// true; a quiet tile is a face and a name.
fn participant_tile<T: 'static>(
    props: &CallsProps<'_>,
    participant: &Participant,
    position: usize,
    total: usize,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let node = a11y::list_item(participant.name.clone(), false, position, total);
    let face: AnyElement = match &participant.frame {
        Some(source) => frame_image(theme, source.clone(), theme.radius.panel),
        None => div()
            .size_full()
            .rounded(px(theme.radius.panel))
            .bg(colors.bg_tile.gpui())
            .flex()
            .items_center()
            .justify_center()
            .child(avatar(theme, &participant.name, crate::avatar::seed_for_identity(&participant.id), participant.avatar.as_ref(), 64.0))
            .into_any_element(),
    };
    let mut marks = div().flex().items_center().gap(px(theme.spacing.s1));
    if participant.muted {
        marks = marks.child(icons::element(Icon::MicOff, icons::SIZE_ROW, colors.danger, false));
    }
    if participant.hand_raised {
        marks = marks.child(icons::element(Icon::BackHand, icons::SIZE_ROW, colors.warning, false));
    }
    if participant.sharing {
        marks =
            marks.child(icons::element(Icon::ScreenShare, icons::SIZE_ROW, colors.accent, false));
    }
    if let Some(reaction) = &participant.reaction {
        marks = marks.child(div().text_size(px(theme.type_scale.body)).child(reaction.clone()));
    }
    let participant_id = participant.id.clone();
    let focused = register_focus_stop(
        &format!("calls-tile-{position}"),
        &participant.name,
        CallsAction::PinStageParticipant(participant_id.clone()),
    );
    let tile = div()
        .id(("calls-tile", position))
        .when(focused, |tile| tile.border_2().border_color(colors.focus_ring.gpui()))
        .relative()
        .flex_1()
        .rounded(px(theme.radius.panel))
        .overflow_hidden()
        .bg(colors.bg_tile.gpui())
        .cursor_pointer()
        .child(face)
        .child(
            div()
                .absolute()
                .left(px(theme.spacing.s2))
                .right(px(theme.spacing.s2))
                .bottom(px(theme.spacing.s2))
                .px(px(theme.spacing.s2))
                .py(px(theme.spacing.half))
                .rounded_full()
                .bg(colors.modal_backdrop.gpui())
                .flex()
                .items_center()
                .gap(px(theme.spacing.s1_5))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(Color::opaque(0xff_ff_ff).gpui())
                        .child(participant.name.clone()),
                )
                .child(marks.flex_none()),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CallsAction::PinStageParticipant(participant_id.clone()), cx);
        }));
    node.apply(tile)
}

/// The overflow tile: how many faces the grid folded away.
fn overflow_tile(props: &CallsProps<'_>, overflow: usize) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    div()
        .flex_1()
        .rounded(px(theme.radius.panel))
        .bg(colors.bg_tile_alt.gpui())
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(theme.type_scale.heading))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_primary.gpui())
                .child(format!("+{overflow}")),
        )
}

/// Roster and waiting room under the stage, scrolling in
/// the height the window leaves so the discs stay on
/// screen. Neither paints while incoming or ended.
fn stage_sections<T: 'static>(
    props: &CallsProps<'_>,
    call: &ActiveCall,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> gpui::Stateful<Div> {
    let theme = props.theme;
    // Roster and waiting pieces stand direct in the
    // tracked sections scroll, keyed by the standing
    // call, so a Tab landing on a waiting control
    // reveals its row and another call opens at the
    // top; a ring on the tiles, reactions or discs
    // clears the landing.
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    if call.shape.group
        && !call.participants.is_empty()
        && !matches!(call.phase, CallPhase::Incoming | CallPhase::Ended)
        && !call.stage_on()
    {
        roster(props, call, &mut children, &mut focused_child);
    }
    if call.phase != CallPhase::Ended {
        if let Some(waiting) = &call.waiting {
            if waiting.is_admin {
                waiting_room(
                    props,
                    call,
                    waiting,
                    cx,
                    on_action,
                    &mut children,
                    &mut focused_child,
                );
            }
        }
    }
    props.state.stage_scroll.reset_for(&call.call_id);
    if focus_collection_active() {
        props
            .state
            .stage_scroll
            .reveal_focused_child_named(focused_child, collecting_focused_name());
    }
    div()
        .id("calls-stage-sections")
        .w_full()
        .max_w(px(STAGE_MAX_WIDTH))
        .px(px(theme.spacing.s6))
        .overflow_y_scroll()
        .track_scroll(props.state.stage_scroll.handle())
        .flex()
        .flex_col()
        .children(children)
}

/// The roster: one row per participant up to
/// [`ROSTER_SHOWN`], then the more line. Avatar, name,
/// connection word while not connected, and the live
/// marks at the right.
fn roster(
    props: &CallsProps<'_>,
    call: &ActiveCall,
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    let colors = theme.colors;
    let shown = call.participants.len().min(ROSTER_SHOWN);
    push_standing_piece(children, focused_child, || {
        div().h(px(theme.spacing.s4)).into_any_element()
    });
    for (i, participant) in call.participants.iter().take(shown).enumerate() {
        push_standing_piece(children, focused_child, || {
            let mut marks = div().flex().items_center().gap(px(theme.spacing.s2));
            if participant.sharing {
                marks = marks.child(icons::element(
                    Icon::ScreenShare,
                    icons::SIZE_ROW,
                    colors.accent,
                    false,
                ));
            }
            if participant.hand_raised {
                marks = marks.child(icons::element(
                    Icon::BackHand,
                    icons::SIZE_ROW,
                    colors.warning,
                    false,
                ));
            }
            if participant.muted {
                marks = marks.child(icons::element(
                    Icon::MicOff,
                    icons::SIZE_ROW,
                    colors.danger,
                    false,
                ));
            }
            if let Some(reaction) = &participant.reaction {
                marks =
                    marks.child(div().text_size(px(theme.type_scale.body)).child(reaction.clone()));
            }
            div()
                .id(("calls-roster", i))
                .min_h(px(36.0))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(avatar(theme, &participant.name, crate::avatar::seed_for_identity(&participant.id), participant.avatar.as_ref(), 28.0))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.s2))
                        .child(
                            div()
                                .overflow_hidden()
                                .truncate()
                                .text_size(px(15.0))
                                .text_color(colors.text_primary.gpui())
                                .child(participant.name.clone()),
                        )
                        .when(participant.state != "connected", |line| {
                            line.child(
                                div()
                                    .flex_none()
                                    .text_size(px(theme.type_scale.caption))
                                    .text_color(colors.text_faint.gpui())
                                    .child(participant.state.clone()),
                            )
                        }),
                )
                .child(marks)
                .into_any_element()
        });
    }
    if call.participants.len() > shown {
        push_standing_piece(children, focused_child, || {
            div()
                .pt(px(theme.spacing.s1))
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_secondary.gpui())
                .child(format!(
                    "+{} {}",
                    call.participants.len() - shown,
                    s("call.more_people", props.locale)
                ))
                .into_any_element()
        });
    }
}

/// The waiting room, host side: heading, one row per
/// waiting user with Admit and Deny resting while their
/// send stands unsettled, and the approval switch.
fn waiting_room<T: 'static>(
    props: &CallsProps<'_>,
    call: &ActiveCall,
    waiting: &WaitingRoom,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    push_standing_piece(children, focused_child, || {
        div().h(px(theme.spacing.s4)).into_any_element()
    });
    if !waiting.users.is_empty() {
        push_standing_piece(children, focused_child, || {
            div()
                .pb(px(theme.spacing.s2))
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_primary.gpui())
                .child(s("call.waiting_room", locale).to_owned())
                .into_any_element()
        });
        for (i, user) in waiting.users.iter().enumerate() {
            push_standing_piece(children, focused_child, || {
                let pending = call.waiting_pending(&user.id);
                div()
                .id(("calls-waiting", i))
                .min_h(px(44.0))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(avatar(theme, &user.name, crate::avatar::seed_for_identity(&user.id), None, 32.0))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(15.0))
                        .text_color(colors.text_primary.gpui())
                        .child(user.name.clone()),
                )
                .child(pill_button_named(
                    theme,
                    format!("calls-waiting-deny-{i}"),
                    s("call.deny", locale).to_owned(),
                    format!("{}, {}", s("call.deny", locale), user.name),
                    !pending,
                    false,
                    CallsAction::DenyWaiting(user.id.clone()),
                    cx,
                    on_action,
                ))
                .child(pill_button_named(
                    theme,
                    format!("calls-waiting-admit-{i}"),
                    s("call.admit", locale).to_owned(),
                    format!("{}, {}", s("call.admit", locale), user.name),
                    !pending,
                    true,
                    CallsAction::AdmitWaiting(user.id.clone()),
                    cx,
                    on_action,
                ))
                .into_any_element()
            });
        }
    }
    push_standing_piece(children, focused_child, || {
        toggle_row(
            theme,
            "calls-waiting-approval",
            s("call.require_approval", locale).to_owned(),
            None,
            waiting.approval_required,
            CallsAction::ToggleApproval(!waiting.approval_required),
            cx,
            on_action,
        )
        .into_any_element()
    });
}

/// The reaction row, Active only: six painted 36pt discs
/// centered in contiguous 40pt hit seats, mine ringed in
/// the accent. Tapping mine again clears it. While an
/// accept, decline or end send stands latched the row
/// rests dimmed with the discs below it.
fn stage_reactions<T: 'static>(
    props: &CallsProps<'_>,
    call: &ActiveCall,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    if call.phase != CallPhase::Active {
        return div();
    }
    let pending = call.action_pending;
    div().pt(px(theme.spacing.s4)).flex().items_center().justify_center().children(
        REACTIONS.into_iter().enumerate().map(|(i, emoji)| {
            let focused = !pending
                && register_focus_stop(
                    &format!("calls-reaction-{i}"),
                    emoji,
                    CallsAction::SendReaction(emoji.to_owned()),
                );
            let mine = call
                .my_reaction
                .as_deref()
                .is_some_and(|mine| crate::model::same_reaction(mine, emoji));
            let node = a11y::toggle_button(emoji.to_owned(), mine).with_disabled(pending);
            // The painted disc dims toward the stage ground
            // while pending, the control discs' rule; the
            // seat itself never paints.
            let wash = if pending {
                colors.ground_step(0.045, 1.0).mix(colors.bg_app, 0.45)
            } else {
                colors.ground_step(0.045, 1.0)
            };
            let mut painted = div()
                .size(px(REACTION_DISC))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .when(mine, |disc| {
                    disc.bg(wash.gpui()).border_1().border_color(colors.accent.gpui())
                })
                .child(div().text_size(px(theme.type_scale.heading)).child(emoji));
            if !pending {
                painted =
                    painted.group_hover(REACTION_GROUPS[i], move |style| style.bg(wash.gpui()));
            }
            let mut seat = div()
                .id(("calls-reaction", i))
                .when(focused, |seat| {
                    seat.border_2().border_color(colors.focus_ring.gpui())
                })
                .group(REACTION_GROUPS[i])
                .size(px(REACTION_SEAT))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(painted);
            if !pending {
                seat = seat.cursor_pointer().on_click(cx.listener(
                    move |this, _event, _window, cx| {
                        on_action(this, CallsAction::SendReaction(emoji.to_owned()), cx);
                    },
                ));
            }
            node.apply(seat)
        }),
    )
}

/// One control disc before rendering.
struct Disc {
    id: &'static str,
    icon: Icon,
    label: String,
    bg: Color,
    ink: Color,
    pressed: Option<bool>,
    action: CallsAction,
}

/// The disc rows. Incoming: decline and accept. Otherwise
/// mute, speaker, camera while a camera can open, end;
/// group calls add the hand and add-people row under.
/// Every disc performs a real action against the current
/// state; a control the state cannot perform is not drawn.
fn stage_discs<T: 'static>(
    props: &CallsProps<'_>,
    call: &ActiveCall,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let pending = call.action_pending;
    let mut rows = div()
        .w_full()
        .px(px(theme.spacing.s4))
        .pt(px(theme.spacing.s5))
        .pb(px(40.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s2));
    if call.phase == CallPhase::Incoming {
        let discs = vec![
            Disc {
                id: "calls-decline",
                icon: Icon::CallEnd,
                label: s("call.decline", locale).to_owned(),
                bg: colors.danger,
                ink: colors.on_danger,
                pressed: None,
                action: CallsAction::DeclineCall,
            },
            Disc {
                id: "calls-accept",
                // The handset on every incoming call, the
                // egui accept disc: the status line already
                // names the kind, and a camera glyph would
                // promise video answering itself.
                icon: Icon::Phone,
                label: s("call.accept", locale).to_owned(),
                bg: colors.accent,
                ink: colors.on_accent,
                pressed: None,
                action: CallsAction::AcceptCall,
            },
        ];
        return rows.child(disc_row(props, discs, pending, cx, on_action));
    }
    let mut discs = vec![
        Disc {
            id: "calls-mute",
            icon: if call.muted { Icon::MicOff } else { Icon::Mic },
            label: s(if call.muted { "common.unmute" } else { "common.mute" }, locale).to_owned(),
            // Muted reads from the MicOff glyph alone on
            // the resting fill, the egui disc: danger is
            // the end and decline discs' fill, never a
            // state tint on a toggle.
            bg: colors.bg_panel_alt,
            ink: colors.text_primary,
            pressed: Some(call.muted),
            action: CallsAction::ToggleControl(ControlKind::Mute),
        },
        Disc {
            id: "calls-speaker",
            // VolumeUp in both states, the egui disc: the
            // accent fill carries the on state, and a
            // crossed glyph would claim the call is silent.
            icon: Icon::VolumeUp,
            label: s("call.speaker", locale).to_owned(),
            bg: if call.speaker { colors.accent } else { colors.bg_panel_alt },
            ink: if call.speaker { colors.on_accent } else { colors.text_primary },
            pressed: Some(call.speaker),
            action: CallsAction::ToggleControl(ControlKind::Speaker),
        },
    ];
    if props.camera_available {
        discs.push(Disc {
            id: "calls-camera",
            icon: if call.camera_on { Icon::Videocam } else { Icon::VideocamOff },
            label: s("call.video", locale).to_owned(),
            bg: if call.camera_on { colors.accent } else { colors.bg_panel_alt },
            ink: if call.camera_on { colors.on_accent } else { colors.text_primary },
            pressed: Some(call.camera_on),
            action: CallsAction::ToggleControl(ControlKind::Camera),
        });
    }
    discs.push(Disc {
        id: "calls-end",
        icon: Icon::CallEnd,
        label: s("call.end", locale).to_owned(),
        bg: colors.danger,
        ink: colors.on_danger,
        pressed: None,
        action: CallsAction::EndCall,
    });
    rows = rows.child(disc_row(props, discs, pending, cx, on_action));
    if call.shape.group && matches!(call.phase, CallPhase::Connecting | CallPhase::Active) {
        let group_discs = vec![
            Disc {
                id: "calls-hand",
                icon: Icon::BackHand,
                label: s(
                    if call.hand_raised { "call.lower_hand" } else { "call.raise_hand" },
                    locale,
                )
                .to_owned(),
                bg: if call.hand_raised { colors.accent } else { colors.bg_panel_alt },
                ink: if call.hand_raised { colors.on_accent } else { colors.text_primary },
                pressed: Some(call.hand_raised),
                action: CallsAction::ToggleControl(ControlKind::Hand),
            },
            Disc {
                id: "calls-invite",
                icon: Icon::GroupAdd,
                label: s("call.add_people", locale).to_owned(),
                bg: colors.bg_panel_alt,
                ink: colors.text_primary,
                pressed: None,
                action: CallsAction::OpenInvitePicker,
            },
        ];
        rows = rows.child(disc_row(props, group_discs, pending, cx, on_action));
    }
    rows
}

/// The gap between control discs for `count` discs in
/// `available` points: the egui disc row spreads its discs
/// across the stage column with the gap clamped to
/// 12..32, so a wide stage breathes and a narrow one
/// tightens instead of wrapping a disc onto a second line
/// native never paints.
#[must_use]
pub fn disc_gap(available: f32, count: usize) -> f32 {
    if count < 2 {
        return 0.0;
    }
    if available.is_nan() || available == f32::NEG_INFINITY {
        return 12.0;
    }
    if available == f32::INFINITY {
        return 32.0;
    }
    let n = count as f32;
    ((available - n * DISC) / (n - 1.0)).clamp(12.0, 32.0)
}

/// One row of unlabeled discs. Pending dims the row and
/// eats its taps; the label lives in the a11y node. No
/// hover text stands behind it yet, unlike the egui
/// stage's hover label: that gap is stated, not papered
/// over with a painted caption native does not carry.
fn disc_row<T: 'static>(
    props: &CallsProps<'_>,
    discs: Vec<Disc>,
    pending: bool,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Div {
    let theme = props.theme;
    let gap = disc_gap(props.width - 2.0 * theme.spacing.s4, discs.len());
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(gap))
        .children(discs.into_iter().map(|disc| control_disc(props, disc, pending, cx, on_action)))
}

/// The hover fill for one control disc: the egui
/// `hover_step` derivation, 12 percent toward white on a
/// dark fill and toward black on a light one, so a call
/// action answers the pointer like every other control
/// instead of sitting flat until it is clicked.
fn disc_hover_fill(fill: Color) -> Color {
    let pole = if a11y::relative_luminance(fill) < 0.35 {
        Color::opaque(0xff_ff_ff)
    } else {
        Color::opaque(0x00_00_00)
    };
    fill.mix(pole, 0.12)
}

/// One control disc: 56pt, filled glyph while pressed,
/// toggle state announced where the disc toggles.
fn control_disc<T: 'static>(
    props: &CallsProps<'_>,
    disc: Disc,
    pending: bool,
    cx: &mut Context<T>,
    on_action: CallsHandler<T>,
) -> Stateful<Div> {
    let node = match disc.pressed {
        Some(pressed) => a11y::toggle_button(disc.label.clone(), pressed),
        None => a11y::button(disc.label.clone()),
    }
    .with_disabled(pending);
    let focused = !pending
        && register_focus_stop(disc.id, &disc.label, disc.action.clone());
    let action = disc.action.clone();
    // Pending dims toward the stage ground, the egui
    // 55-percent disc, without an opacity builder.
    let bg = if pending { disc.bg.mix(props.theme.colors.bg_app, 0.45) } else { disc.bg };
    // The glyph dims with the disc, the egui pending
    // rule: a bright glyph on a dimmed disc still reads
    // as an answering control.
    let ink = if pending { disc.ink.mix(props.theme.colors.bg_app, 0.45) } else { disc.ink };
    let mut element = div()
        .id(disc.id)
        .when(focused, |element| {
            element.border_2().border_color(props.theme.colors.focus_ring.gpui())
        })
        .size(px(DISC))
        .flex_none()
        .rounded_full()
        .bg(bg.gpui())
        .flex()
        .items_center()
        .justify_center()
        .shadow_lg()
        .child(icons::element(disc.icon, icons::SIZE_TAB, ink, disc.pressed.unwrap_or(false)));
    if !pending {
        let hover = disc_hover_fill(disc.bg);
        element = element.cursor_pointer().hover(move |style| style.bg(hover.gpui())).on_click(
            cx.listener(move |this, _event, _window, cx| {
                on_action(this, action.clone(), cx);
            }),
        );
    }
    node.apply(element)
}

// ----------------------------------------------------------------
// Tests
// ----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        id: &str,
        peer: &str,
        kind: CallKind,
        direction: Direction,
        missed: bool,
        started_at: i64,
        duration_secs: u32,
    ) -> HistoryEntry {
        HistoryEntry {
            id: id.to_owned(),
            peer_id: peer.to_owned(),
            peer_name: Some(format!("Peer {peer}")),
            peer_avatar_seed: crate::avatar::seed_for(peer),
            address: None,
            kind,
            direction,
            missed,
            started_at,
            duration_secs,
            group: false,
        }
    }

    fn contact(id: &str, name: &str) -> Contact {
        Contact {
            id: id.to_owned(),
            name: name.to_owned(),
            address: None,
            subtitle: None,
            favorite: false,
            locked: false,
            group: false,
            channel: false,
            avatar_seed: crate::avatar::seed_for(name),
            avatar: None,
            avatar_loading: false,
        }
    }

    #[test]
    fn resolve_contacts_answers_the_roster_scan() {
        // Both seats answer the per-row scan whole:
        // the plain scan on a short run and the hash
        // index past it, the first contact under a
        // repeated id standing and a dropped peer
        // resolving to nothing.
        let mut contacts: Vec<Contact> = (0..40)
            .map(|n| contact(&format!("peer-{n}"), &format!("Peer {n}")))
            .collect();
        contacts.push(contact("peer-7", "Later Duplicate"));
        let row = |peer: &str| GroupedRow {
            entry: entry("1", peer, CallKind::Voice, Direction::Incoming, false, 0, 0),
            count: 1,
        };
        let short = vec![row("peer-7"), row("dropped")];
        let resolved = resolve_contacts(&contacts, &short);
        assert_eq!(resolved[0].map(|contact| contact.name.as_str()), Some("Peer 7"));
        assert!(resolved[1].is_none());
        let long: Vec<GroupedRow> = (0..20)
            .map(|n| row(&format!("peer-{}", n * 2)))
            .chain([row("peer-7"), row("dropped")])
            .collect();
        let resolved = resolve_contacts(&contacts, &long);
        for (row, contact) in long.iter().zip(&resolved) {
            assert_eq!(
                contact.map(|contact| contact.id.as_str()),
                contacts
                    .iter()
                    .find(|contact| contact.id == row.entry.peer_id)
                    .map(|contact| contact.id.as_str())
            );
        }
        assert_eq!(
            resolved[20].map(|contact| contact.name.as_str()),
            Some("Peer 7")
        );
        assert!(resolved[21].is_none());
    }

    #[test]
    fn string_tables_are_sorted_paired_and_not_in_the_central_catalog() {
        let en: Vec<&str> = EN.iter().map(|(k, _)| *k).collect();
        let id: Vec<&str> = ID.iter().map(|(k, _)| *k).collect();
        assert_eq!(en, id, "the two tables carry the same keys");
        let mut sorted = en.clone();
        sorted.sort_unstable();
        assert_eq!(en, sorted, "binary search needs sorted keys");
        for key in &en {
            assert!(
                i18n::try_t(key, Locale::En).is_none(),
                "{key} now lives in the central catalog; delete the local copy"
            );
            assert_ne!(s(key, Locale::En), *key);
            assert_ne!(s(key, Locale::Id), *key);
        }
        // Core keys still resolve through the catalog.
        assert_eq!(s("calls.favorites", Locale::Id), "Favorit");
        assert_eq!(s("call.accept", Locale::En), "Accept");
        assert_eq!(s("no.such.key", Locale::En), "no.such.key");
    }

    #[test]
    fn panel_and_sheet_widths_yield_to_a_portrait_pane() {
        // The native desktop measure stands whole, a
        // 405 pt portrait pane paints at its own width
        // instead of the fixed 440 pt panel overflowing
        // it, a wide pane never stretches the panel past
        // native, and a stray width rests at native.
        assert_eq!(panel_width(WIDTH), WIDTH);
        assert_eq!(panel_width(405.0), 405.0);
        assert_eq!(panel_width(1440.0), WIDTH);
        assert_eq!(panel_width(f32::NAN), WIDTH);
        assert_eq!(panel_width(-10.0), 0.0);
        // The dialog card keeps its native 392 pt on
        // desktop and yields with a 16 pt scrim margin
        // on each side in portrait, never clipping.
        assert_eq!(sheet_card_width(WIDTH), 392.0);
        assert_eq!(sheet_card_width(405.0), 373.0);
        assert_eq!(sheet_card_width(320.0), 288.0);
        assert_eq!(sheet_card_width(f32::NAN), 392.0);
    }

    #[test]
    fn durations_read_like_the_reference() {
        assert_eq!(format_duration_label(0), "0 s");
        assert_eq!(format_duration_label(45), "45 s");
        assert_eq!(format_duration_label(120), "2 min");
        assert_eq!(format_duration_label(131), "2 min 11 s");
        assert_eq!(format_duration_label(3900), "1 h 5 min");
        assert_eq!(format_clock(0), "0:00");
        assert_eq!(format_clock(65), "1:05");
        assert_eq!(format_clock(3661), "1:01:01");
    }

    #[test]
    fn dates_land_on_the_local_day_grid() {
        // 2026-10-24 18:47 in Makassar (UTC+8).
        let unix = 1_792_838_820;
        assert_eq!(date_label(unix, 480), "24/10/2026");
        assert_eq!(time_label(unix, 480), "18:47");
        assert_eq!(date_label(unix, 0), "24/10/2026");
        assert_eq!(time_label(unix, 0), "10:47");
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(relative_day(unix, unix, 480, Locale::En), "Today");
        assert_eq!(relative_day(unix - 86_400, unix, 480, Locale::Id), "Kemarin");
        // Three days back inside the week: 2026-10-21 was a
        // Wednesday.
        let weekday = relative_day(unix - 3 * 86_400, unix, 480, Locale::En);
        assert_eq!(weekday, i18n::weekday_name(Locale::En, 3));
        assert_eq!(relative_day(unix - 30 * 86_400, unix, 480, Locale::En), "24/09/2026");
        assert!(local_day(i64::MAX, 480) > 0);
        assert!(relative_day(i64::MAX, i64::MIN, 480, Locale::En).contains('/'));
    }

    #[test]
    fn missed_subtitle_reads_the_relative_day_not_the_epoch() {
        // The demo clock the capture feeds: now stands at
        // day 3, 18:42 and the missed call at day 2, 22:41
        // in demo minutes mapped to unix seconds. The line
        // must read Yesterday, never 03/01/1970.
        let now = (3 * 24 * 60 + 18 * 60 + 42) * 60;
        let missed = entry(
            "3",
            "sofia",
            CallKind::Voice,
            Direction::Incoming,
            true,
            (2 * 24 * 60 + 22 * 60 + 41) * 60,
            0,
        );
        let line = missed_subtitle(&missed, now, 0, Locale::En);
        assert_eq!(line, "Missed \u{00b7} Yesterday");
        assert!(!line.contains("1970"));
        // Beyond the week a real missed call keeps its
        // calendar date, the native older-row form.
        let unix = 1_792_838_820;
        let old = entry("4", "sofia", CallKind::Voice, Direction::Incoming, true, unix, 0);
        assert_eq!(
            missed_subtitle(&old, unix + 30 * 86_400, 480, Locale::En),
            "Missed \u{00b7} 24/10/2026"
        );
    }

    #[test]
    fn grouping_folds_only_consecutive_same_calls() {
        let history = vec![
            entry("1", "a", CallKind::Voice, Direction::Incoming, false, 300, 131),
            entry("2", "a", CallKind::Voice, Direction::Incoming, false, 200, 89),
            // Kind differs: never folds, different call-back.
            entry("3", "a", CallKind::Video, Direction::Incoming, false, 100, 45),
            entry("4", "b", CallKind::Voice, Direction::Incoming, true, 90, 0),
            // Same peer as the run, separated by b: separate.
            entry("5", "a", CallKind::Voice, Direction::Incoming, false, 80, 25),
        ];
        let rows = group_calls(&history);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].count, 2);
        assert_eq!(rows[0].count_suffix(), " (2)");
        assert_eq!(rows[0].entry.id, "1", "status and date are the newest entry's");
        assert_eq!(rows[1].count, 1);
        assert_eq!(rows[1].count_suffix(), "");
        assert_eq!(missed_count(&history), 1);
        assert_eq!(peer_entries(&history, "a").len(), 4);
    }

    #[test]
    fn search_matches_name_username_and_phone_digits() {
        assert!(search_matches("Emma Wilson", None, "emma"));
        assert!(search_matches("Emma Wilson", None, "@emma"));
        assert!(search_matches("Emma", Some("+62 812-3456"), "8123456"));
        assert!(search_matches("+62 812 3456", None, "+62 812"));
        assert!(!search_matches("Emma", Some("+62 812"), "62"), "two digits never match by number");
        assert!(!search_matches("Emma", None, "ben"));
        assert!(search_matches("Emma", None, "  "));
    }

    #[test]
    fn favorite_rows_carry_video_beside_voice() {
        assert_eq!(FAVORITE_CALL_KINDS, [CallKind::Video, CallKind::Voice]);
    }

    #[test]
    fn favorites_section_rides_inside_recent_on_the_wide_panel() {
        // Wide panel: the section stands only over a
        // Recent row, never over the empty or no-match
        // state alone.
        assert!(favorites_section_visible(false, 2, 5));
        assert!(!favorites_section_visible(false, 2, 0));
        // Portrait: the section rides outside Recent's
        // states and stands above them.
        assert!(favorites_section_visible(true, 2, 0));
        assert!(favorites_section_visible(true, 2, 5));
        // No favorites, no section, either way.
        assert!(!favorites_section_visible(false, 0, 5));
        assert!(!favorites_section_visible(true, 0, 0));
    }

    /// Records every action a nested tap fires, over the
    /// four pressable parents that carry icon controls:
    /// a history row, a favorite row, the search pill and
    /// the link field, stacked at panel width.
    #[cfg(feature = "headless-shots")]
    struct NestedTapProbe {
        actions: Vec<CallsAction>,
        state: CallsState,
    }

    #[cfg(feature = "headless-shots")]
    fn record_tap(
        probe: &mut NestedTapProbe,
        action: CallsAction,
        _cx: &mut Context<NestedTapProbe>,
    ) {
        probe.actions.push(action);
    }

    #[cfg(feature = "headless-shots")]
    impl gpui::Render for NestedTapProbe {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            cx: &mut Context<Self>,
        ) -> impl gpui::IntoElement {
            let theme = Theme::dark();
            let row = GroupedRow {
                entry: entry("1", "a", CallKind::Voice, Direction::Incoming, false, 300, 60),
                count: 1,
            };
            let mut favorite = contact("a", "Peer a");
            favorite.favorite = true;
            let load = LoadState::Ready;
            let props = CallsProps {
                theme,
                locale: Locale::En,
                state: &self.state,
                contacts: &[],
                history: &[],
                history_load: &load,
                portrait: false,
                live_mode: true,
                camera_available: true,
                now_unix: 300,
                tz_offset_minutes: 0,
                e2ee_footer: false,
                width: WIDTH,
            };
            div()
                .w(px(WIDTH))
                .flex()
                .flex_col()
                .child(history_row(theme, Locale::En, 300, 0, &row, None, 1, 1, cx, record_tap))
                .child(favorite_row(theme, Locale::En, &favorite, 1, 1, cx, record_tap))
                .child(search_field(
                    theme,
                    Locale::En,
                    "probe-search",
                    "emma",
                    "Search",
                    Field::PanelSearch,
                    None,
                    cx,
                    record_tap,
                ))
                .child(link_field(&props, cx, record_tap))
        }
    }

    /// A tap on a nested icon control fires that control
    /// alone: the history info disc opens call info
    /// without placing the row's call-back, the favorite
    /// video disc calls without opening the chat, and
    /// each clear disc clears without refocusing its
    /// field. Disc centers at panel width: the info and
    /// video discs sit one disc and one gap left of the
    /// trailing disc, the clear discs at the field edge.
    #[cfg(feature = "headless-shots")]
    #[test]
    fn nested_icon_taps_never_fire_the_row_under_them() {
        let mut state = CallsState::new();
        state.link_input = "https://call.whatsapp.com/video/abc".to_owned();
        let mut app = gpui::TestApp::new();
        let mut window =
            app.open_window(|_window, _cx| NestedTapProbe { actions: Vec::new(), state });
        for (x, y) in [(352.0, 32.0), (352.0, 96.0), (404.0, 148.0), (408.0, 192.0)] {
            window.simulate_click(gpui::point(px(x), px(y)), gpui::MouseButton::Left);
        }
        let actions = window.read(|probe, _cx| probe.actions.clone());
        assert_eq!(
            actions,
            [
                CallsAction::OpenHistoryDetail("a".to_owned()),
                CallsAction::StartCall { peer_id: "a".to_owned(), kind: CallKind::Video },
                CallsAction::ClearSearch(Field::PanelSearch),
                CallsAction::ClearSearch(Field::LinkInput),
            ]
        );
    }

    #[test]
    fn group_peers_wear_the_group_avatar_form() {
        use crate::avatar::AvatarKind;

        let mut group = contact("g", "Weekend Hikers");
        group.group = true;
        let person = contact("p", "Emma Wilson");
        assert_eq!(contact_avatar_kind(&group), AvatarKind::Group);
        assert_eq!(contact_avatar_kind(&person), AvatarKind::Person);
        // A group call whose chat left the roster keeps the
        // group glyph off the entry's own fact.
        let mut dropped = entry("1", "g", CallKind::Video, Direction::Incoming, false, 300, 60);
        dropped.group = true;
        assert_eq!(history_avatar_kind(&dropped, None), AvatarKind::Group);
        // The roster contact's fact counts beside the
        // entry's, and a direct peer stays a person.
        let direct = entry("2", "g", CallKind::Voice, Direction::Outgoing, false, 200, 30);
        assert_eq!(history_avatar_kind(&direct, Some(&group)), AvatarKind::Group);
        assert_eq!(history_avatar_kind(&direct, Some(&person)), AvatarKind::Person);
        assert_eq!(history_avatar_kind(&direct, None), AvatarKind::Person);
    }

    #[test]
    fn stage_status_wears_the_alt_panel_pill_seat() {
        for theme in [Theme::dark(), Theme::light()] {
            let seat = status_seat(theme);
            assert_eq!(seat.bg, theme.colors.bg_panel_alt);
            assert_eq!(seat.ink, theme.colors.text_secondary);
            assert_eq!((seat.pad_x, seat.pad_y), (12.0, 3.0));
            assert_ne!(seat.bg, theme.colors.bg_app, "the pill lifts off the stage ground");
        }
    }

    #[test]
    fn stage_disc_hover_steps_off_every_resting_fill() {
        // The egui hover_step rule at 12 percent: dark
        // fills lighten toward white, light fills darken
        // toward black, and no resting disc fill hovers
        // at its own tone in either scheme.
        for theme in [Theme::dark(), Theme::light()] {
            for fill in [theme.colors.danger, theme.colors.accent, theme.colors.bg_panel_alt] {
                let hover = disc_hover_fill(fill);
                assert_ne!(hover, fill);
                if a11y::relative_luminance(fill) < 0.35 {
                    assert_eq!(hover, fill.mix(Color::opaque(0xff_ff_ff), 0.12));
                    assert!(a11y::relative_luminance(hover) > a11y::relative_luminance(fill));
                } else {
                    assert_eq!(hover, fill.mix(Color::opaque(0x00_00_00), 0.12));
                    assert!(a11y::relative_luminance(hover) < a11y::relative_luminance(fill));
                }
            }
        }
    }

    #[test]
    fn favorites_and_picker_follow_the_roster_rules() {
        let mut fav = contact("1", "Emma");
        fav.favorite = true;
        let mut locked = contact("2", "Ben");
        locked.favorite = true;
        locked.locked = true;
        let mut channel = contact("3", "News");
        channel.favorite = true;
        channel.channel = true;
        let plain = contact("4", "Sofia");
        let contacts = vec![fav, locked, channel, plain];
        let favorites: Vec<&str> =
            favorite_contacts(&contacts, "").iter().map(|c| c.id.as_str()).collect();
        assert_eq!(favorites, ["1"]);
        let targets: Vec<&str> =
            picker_targets(&contacts, "").iter().map(|c| c.id.as_str()).collect();
        assert_eq!(targets, ["1", "2", "4"], "channels have no call");
    }

    #[test]
    fn invite_targets_are_people_not_group_chats() {
        let person = contact("1", "Emma");
        let mut group = contact("2", "Weekend plans");
        group.group = true;
        let mut channel = contact("3", "News");
        channel.channel = true;
        let standing = contact("4", "Sofia");
        let contacts = vec![person, group, channel, standing];
        let in_call: std::collections::HashSet<&str> = ["4"].into_iter().collect();
        let targets: Vec<&str> =
            invite_targets(&contacts, "", &in_call).iter().map(|c| c.id.as_str()).collect();
        assert_eq!(targets, ["1"], "no group, channel or standing participant");
        assert!(invite_targets(&contacts, "weekend", &in_call).is_empty());
    }

    #[test]
    fn visible_rows_filter_search_and_keep_dropped_peers() {
        let mut dropped = entry("9", "gone", CallKind::Voice, Direction::Incoming, true, 50, 0);
        dropped.peer_name = Some("Dropped Peer".to_owned());
        let history =
            vec![entry("1", "a", CallKind::Voice, Direction::Incoming, false, 300, 10), dropped];
        let contacts = vec![contact("a", "Peer a")];
        assert_eq!(visible_rows(&history, &contacts, CallFilter::All, "").len(), 2);
        let missed = visible_rows(&history, &contacts, CallFilter::Missed, "");
        assert_eq!(missed.len(), 1);
        assert_eq!(missed[0].entry.peer_id, "gone");
        // The dropped peer still matches on its own name.
        assert_eq!(visible_rows(&history, &contacts, CallFilter::All, "dropped").len(), 1);
        assert!(visible_rows(&history, &contacts, CallFilter::All, "zzz").is_empty());
    }

    #[test]
    fn grid_shape_and_split_cover_the_table() {
        assert_eq!(grid_shape(0), (0, 0));
        assert_eq!(grid_shape(1), (1, 1));
        assert_eq!(grid_shape(2), (2, 1));
        assert_eq!(grid_shape(4), (2, 2));
        assert_eq!(grid_shape(6), (3, 2));
        assert_eq!(grid_shape(9), (3, 3));
        assert_eq!(grid_shape(12), (4, 3));
        assert_eq!(grid_split(5), (5, 0));
        assert_eq!(grid_split(12), (12, 0));
        assert_eq!(grid_split(20), (11, 9));
        assert_eq!(fit_stage(1280.0, 720.0, 800.0, 600.0), (800.0, 450.0));
        assert_eq!(fit_stage(0.0, 720.0, 800.0, 600.0), (0.0, 0.0));
        assert_eq!(fit_stage(f32::NAN, 720.0, 800.0, 600.0), (0.0, 0.0));
        assert_eq!(tile_edge(440.0), TILE);
        assert!(tile_edge(200.0) < TILE);
        assert_eq!(tile_edge(0.0), 0.0);
    }

    #[test]
    fn link_shape_and_creator_name_never_paint_a_raw_address() {
        assert!(link_shaped("https://call.whatsapp.com/video/abc123"));
        assert!(link_shaped("  https://call.whatsapp.com/voice/abc123  "));
        assert!(!link_shaped("https://example.com/video/abc"));
        assert!(!link_shaped("call.whatsapp.com/video/abc"));
        assert!(!link_shaped("https://call.whatsapp.com/"));
        assert!(!link_shaped("https://call.whatsapp.com/video/a b"));
        assert_eq!(link_creator_name(Some("Emma"), Locale::En), "Emma");
        assert_eq!(link_creator_name(Some("62812@s.whatsapp.net"), Locale::En), "Unknown");
        assert_eq!(link_creator_name(None, Locale::Id), "Tidak dikenal");
    }

    #[test]
    fn detail_page_keeps_native_header_actions_and_honest_empty() {
        // The detail header names the page, the identity
        // avatar reads the raw name, the three actions
        // keep equal shrink seats, the entry line
        // ellipsizes, and an empty peer log says no calls
        // yet, never the filter's no-match line.
        assert_eq!(s("calls.history_detail", Locale::En), "Call info");
        assert_eq!(s("calls.clear_history_action", Locale::En), "Delete call history");
        assert_eq!(s("calls.clear_history_action", Locale::Id), "Hapus riwayat panggilan");
        let source = include_str!(concat!("calls", ".rs"));
        let slice = |start: &str, end: &str| {
            source
                .split(start)
                .nth(1)
                .and_then(|rest| rest.split(end).next())
                .expect("the surface stands in this file")
        };
        let header = slice("fn panel_header<", "fn new_call_circle<");
        assert!(header.contains("s(\"calls.history_detail\", locale)"), "Call info header");
        assert!(header.contains(".min_w(px(0.0))"), "the header title ellipsizes");
        let detail = slice("fn history_detail<", "fn detail_clear_row<");
        assert!(
            detail.contains("history_avatar_name(contact, entries.first().copied())"),
            "the detail avatar reads the raw peer name, blank paints the silhouette"
        );
        assert_eq!(detail.matches(".max_w_full()").count(), 2, "name and address ellipsize");
        assert!(detail.contains("detail_empty_state(props)"), "the empty log is honest");
        assert!(!detail.contains("no_match_state"), "never the filter wording on detail");
        let empty = slice("fn detail_empty_state(", "fn detail_actions<");
        assert!(empty.contains("s(\"calls.empty\", props.locale)"), "no calls yet");
        assert!(empty.contains(".text_center()"), "the empty line centres");
        let action = slice("fn detail_action<", "fn detail_entry_row<");
        assert!(action.contains(".flex_1()\n        .min_w(px(0.0))"), "equal action seats");
        assert!(action.contains(".truncate()"), "the action label ellipsizes in its seat");
        assert!(action.contains("format!(\"{label}, {name}\")"), "the action names the peer");
        let row = slice("fn detail_entry_row<", "fn render_sheet<");
        assert!(
            row.contains(".flex_1()\n                .min_w(px(0.0))"),
            "the entry line ellipsizes before the day seat"
        );
        assert!(row.contains(".flex_none()"), "the day and time hold their seat");
    }

    #[test]
    fn dialpad_rules_lead_plus_ceiling_and_submit_range() {
        let mut dial = DialState::default();
        dial.press("+");
        dial.press("+");
        for digit in ["6", "2", "8", "1", "2", "3", "4"] {
            dial.press(digit);
        }
        assert_eq!(dial.number, "+6281234");
        assert!(dial.can_submit());
        dial.press("<");
        assert_eq!(dial.number, "+628123");
        assert!(!dial.can_submit(), "six digits cannot submit");
        dial.press("x");
        assert_eq!(dial.number, "+628123", "non-keys are eaten");
        for _ in 0..20 {
            dial.press("9");
        }
        assert_eq!(dial.digit_count(), MAX_PHONE_DIGITS);
        dial.checking = Some(dial.number.clone());
        assert!(!dial.can_submit(), "no second lookup in flight");
    }

    #[test]
    fn dial_outcomes_stay_distinct_and_stale_answers_drop() {
        let mut state = CallsState::new();
        assert!(state.apply(CallsAction::OpenDialpad));
        for digit in ["6", "2", "8", "1", "2", "3", "4", "5"] {
            assert!(state.apply(CallsAction::DialKey(digit)));
        }
        assert!(!state.apply(CallsAction::DialSubmit), "the caller looks it up");
        assert_eq!(state.dial.checking.as_deref(), Some("62812345"));
        assert!(state.apply(CallsAction::DialSubmit), "guard eats the double tap");
        state.note_dial_not_found("999");
        assert!(state.dial.checking.is_some(), "stale answer dropped");
        state.note_dial_not_found("62812345");
        assert!(state.dial.checking.is_none());
        assert_eq!(
            state.dial.not_found_line(Locale::En).as_deref(),
            Some("62812345 is not on WhatsApp.")
        );
        // Editing clears the outcome: it was another number.
        assert!(state.apply(CallsAction::DialKey("6")));
        assert!(state.dial.not_found.is_none());
        state.note_dial_failed("Network error".to_owned());
        assert_eq!(state.dial.error.as_deref(), Some("Network error"));
        assert!(state.dial.not_found.is_none(), "failure is never not-found");
    }

    #[test]
    fn apply_settles_local_taps_and_hands_back_the_rest() {
        let mut state = CallsState::new();
        assert_eq!(state.link_create_kind, CallKind::Video, "egui default");
        assert!(state.apply(CallsAction::SeeAllFavorites));
        assert_eq!(state.page, CallsPage::FavoritesAll);
        assert!(state.apply(CallsAction::Back));
        assert_eq!(state.page, CallsPage::List);
        assert!(!state.apply(CallsAction::Back), "no back at the list: the shell's");
        assert!(state.apply(CallsAction::SetFilter(CallFilter::Missed)));
        assert!(state.apply(CallsAction::OpenHistoryDetail("a".to_owned())));
        assert!(state.apply(CallsAction::AskClearPeerHistory));
        assert_eq!(state.sheet, Sheet::ClearPeerHistory);
        assert!(!state.apply(CallsAction::ClearPeerHistory("a".to_owned())));
        assert_eq!(state.page, CallsPage::List);
        assert_eq!(state.sheet, Sheet::None);
        // The caller's work returns false, untouched.
        assert!(
            !state.apply(CallsAction::StartCall { peer_id: "a".to_owned(), kind: CallKind::Voice })
        );
        assert!(!state.apply(CallsAction::RetryHistory));
        assert!(!state.apply(CallsAction::OpenChat("a".to_owned())));
    }

    #[test]
    fn picker_selection_selects_and_enter_is_the_callers() {
        let mut state = CallsState::new();
        assert!(state.apply(CallsAction::OpenNewCallPicker));
        assert_eq!(state.sheet, Sheet::NewCallPicker);
        assert!(state.apply(CallsAction::SelectPickerContact("a".to_owned())));
        assert_eq!(state.picker_selected.as_deref(), Some("a"));
        assert!(!state.apply(CallsAction::PickerEnter), "Enter dials voice in the caller");
        assert!(state.apply(CallsAction::CloseSheet));
        assert!(state.picker_selected.is_none(), "closing clears the selection");
    }

    #[test]
    fn link_create_guards_and_approval_rides_to_the_join() {
        let mut state = CallsState::new();
        assert!(state.apply(CallsAction::OpenLinkCreate));
        assert!(state.apply(CallsAction::SetLinkKind(CallKind::Voice)));
        assert!(state.apply(CallsAction::ToggleLinkApproval));
        assert!(!state.apply(CallsAction::CreateLink), "the caller creates");
        assert!(state.link_busy);
        assert!(state.apply(CallsAction::CreateLink), "guard eats the double tap");
        state.note_link_created(CreatedLink {
            url: "https://call.whatsapp.com/voice/abc".to_owned(),
            kind: CallKind::Voice,
            approval: true,
        });
        assert!(!state.link_busy);
        assert!(state.apply(CallsAction::CreateLink), "already created");
        assert_eq!(state.join_approval_for("https://call.whatsapp.com/voice/abc"), Some(true));
        assert_eq!(state.join_approval_for("https://call.whatsapp.com/voice/other"), None);
    }

    #[test]
    fn link_join_preview_dedupes_and_orphans_on_edit() {
        let mut state = CallsState::new();
        assert!(state.apply(CallsAction::OpenLinkJoin));
        assert!(state.apply(CallsAction::PreviewLink), "empty settles here");
        assert_eq!(state.link_error.as_deref(), Some("call.link_error_empty"));
        state.link_input = "https://call.whatsapp.com/video/abc".to_owned();
        assert!(!state.apply(CallsAction::PreviewLink), "the caller previews");
        assert!(state.link_busy);
        assert!(state.apply(CallsAction::PreviewLink), "same text, no repeat dispatch");
        state.note_link_preview(LinkPreview {
            url: "https://call.whatsapp.com/video/abc".to_owned(),
            creator: "Emma".to_owned(),
            kind: CallKind::Video,
            waiting_room: true,
        });
        assert!(state.standing_preview().is_some());
        state.link_input = "https://call.whatsapp.com/video/xyz".to_owned();
        assert!(state.standing_preview().is_none(), "edited past the attempt: orphaned");
        // Send picker from join returns to join on close.
        assert!(state.apply(CallsAction::OpenLinkSend {
            url: "https://call.whatsapp.com/video/abc".to_owned(),
            from_join: true,
        }));
        assert!(state.apply(CallsAction::CloseSheet));
        assert_eq!(state.sheet, Sheet::LinkJoin);
    }

    fn incoming(id: &str) -> PendingIncoming {
        PendingIncoming {
            call_id: id.to_owned(),
            peer_id: "a".to_owned(),
            title: "Emma".to_owned(),
            peer_avatar_seed: crate::avatar::seed_for("Emma"),
            kind: CallKind::Voice,
            group: false,
            started_at: 100,
        }
    }

    #[test]
    fn incoming_queues_behind_a_live_call_and_presents_after() {
        let mut state = CallsState::new();
        assert!(state.note_incoming(incoming("1")));
        assert_eq!(state.active.as_ref().map(|c| c.phase), Some(CallPhase::Incoming));
        assert!(state.note_incoming(incoming("2")), "first waiter kept");
        assert!(!state.note_incoming(incoming("3")), "later offers drop");
        // Decline is guarded against the double tap.
        assert!(!state.apply(CallsAction::DeclineCall), "the caller declines");
        assert!(state.apply(CallsAction::DeclineCall), "pending eats the second tap");
        let ended = state.note_phase(CallPhase::Ended).expect("ended call returns");
        assert_eq!(ended.outcome(), CallOutcome::Declined);
        assert_eq!(
            state.active.as_ref().map(|c| c.call_id.as_str()),
            Some("2"),
            "the waiter presents when the stage clears"
        );
        assert!(state.pending_incoming.is_none());
    }

    #[test]
    fn outcomes_and_history_records_follow_the_answer_flags() {
        // Missed: rang, nobody answered.
        let mut state = CallsState::new();
        state.note_incoming(incoming("1"));
        let ended = state.note_phase(CallPhase::Ended).unwrap();
        assert_eq!(ended.outcome(), CallOutcome::Missed);
        let record = ended.history_record(999).unwrap();
        assert!(record.missed);
        assert_eq!(record.duration_secs, 0, "never connected, no talk time");
        // Answered elsewhere is not missed.
        let mut state = CallsState::new();
        state.note_incoming(incoming("1"));
        let ended = state.note_ended_elsewhere().unwrap();
        assert_eq!(ended.outcome(), CallOutcome::AnsweredElsewhere);
        assert!(!ended.history_record(0).unwrap().missed);
        // Connected keeps the backend's seconds.
        let mut state = CallsState::new();
        let call = ActiveCall::fresh(
            "9",
            "a",
            "Emma",
            CallKind::Video,
            CallShape { outgoing: true, group: false, link: false },
            100,
        );
        assert_eq!(call.phase, CallPhase::Ringing);
        assert!(state.note_outgoing(call));
        assert!(
            !state.note_outgoing(ActiveCall::fresh(
                "10",
                "b",
                "Ben",
                CallKind::Voice,
                CallShape { outgoing: true, group: false, link: false },
                100,
            )),
            "one call at a time"
        );
        state.note_phase(CallPhase::Active);
        state.tick();
        state.tick();
        assert_eq!(state.active.as_ref().map(|c| c.seconds), Some(2));
        let ended = state.note_phase(CallPhase::Ended).unwrap();
        assert_eq!(ended.outcome(), CallOutcome::Connected);
        assert_eq!(ended.history_record(42).unwrap().duration_secs, 42);
        // A link join starts Connecting and leaves no record.
        let link = ActiveCall::fresh(
            "11",
            "",
            "Call link",
            CallKind::Video,
            CallShape { outgoing: true, group: true, link: true },
            100,
        );
        assert_eq!(link.phase, CallPhase::Connecting);
        assert_eq!(link.status_line(Locale::En), "Waiting for the host to let you in\u{2026}");
        assert!(link.history_record(10).is_none());
    }

    #[test]
    fn optimistic_controls_flip_queue_and_roll_back_in_order() {
        let mut state = CallsState::new();
        let mut call = ActiveCall::fresh(
            "1",
            "a",
            "Emma",
            CallKind::Voice,
            CallShape { outgoing: true, group: true, link: false },
            100,
        );
        call.phase = CallPhase::Active;
        call.connected = true;
        state.active = Some(call);
        // Two mute flips settle the display, send in caller.
        assert!(!state.apply(CallsAction::ToggleControl(ControlKind::Mute)));
        assert!(state.active.as_ref().unwrap().muted);
        assert!(!state.apply(CallsAction::ToggleControl(ControlKind::Mute)));
        assert!(!state.active.as_ref().unwrap().muted);
        let call = state.active.as_mut().unwrap();
        assert_eq!(call.pending_controls(), [ControlKind::Mute]);
        // First failure drops: a newer send still decides.
        assert_eq!(call.fail_control(ControlKind::Mute), Some(FailOutcome::Dropped));
        assert!(!call.muted, "display untouched while a newer send stands");
        // Second failure is the last: restore the original.
        assert_eq!(call.fail_control(ControlKind::Mute), Some(FailOutcome::Restore(false)));
        assert!(call.pending_controls().is_empty());
        // A settled send drops its backup quietly.
        assert!(!state.apply(CallsAction::ToggleControl(ControlKind::Speaker)));
        let call = state.active.as_mut().unwrap();
        assert!(call.speaker);
        call.settle_control(ControlKind::Speaker);
        assert!(call.pending_controls().is_empty());
        assert_eq!(call.fail_control(ControlKind::Speaker), None);
        // Reactions toggle off by tapping the standing one.
        assert!(!state.apply(CallsAction::SendReaction(REACTIONS[0].to_owned())));
        assert_eq!(state.active.as_ref().unwrap().my_reaction.as_deref(), Some(REACTIONS[0]));
        assert!(!state.apply(CallsAction::SendReaction(REACTIONS[0].to_owned())));
        assert!(state.active.as_ref().unwrap().my_reaction.is_none());
    }

    #[test]
    fn controls_refuse_phases_that_cannot_perform_them() {
        let mut state = CallsState::new();
        state.note_incoming(incoming("1"));
        assert!(
            state.apply(CallsAction::ToggleControl(ControlKind::Mute)),
            "incoming has no mute disc; the tap is eaten"
        );
        assert!(state.apply(CallsAction::SendReaction(REACTIONS[0].to_owned())));
        assert!(!state.apply(CallsAction::AcceptCall));
        assert!(state.apply(CallsAction::EndCall), "pending accept eats end");
    }

    #[test]
    fn ringing_discs_answer_and_the_pending_latch_rests_every_control() {
        let mut state = CallsState::new();
        let call = ActiveCall::fresh(
            "1",
            "a",
            "Emma",
            CallKind::Voice,
            CallShape { outgoing: true, group: false, link: false },
            100,
        );
        // The outgoing ring draws mute, speaker and camera;
        // each flip must answer there, never eat its tap.
        assert_eq!(call.phase, CallPhase::Ringing);
        state.active = Some(call);
        for kind in [ControlKind::Mute, ControlKind::Speaker, ControlKind::Camera] {
            assert!(!state.apply(CallsAction::ToggleControl(kind)), "{kind:?} answers ringing");
        }
        // The hand disc is not drawn on a 1:1 ring.
        assert!(state.apply(CallsAction::ToggleControl(ControlKind::Hand)));
        assert!(state.apply(CallsAction::OpenInvitePicker));
        assert_eq!(state.sheet, Sheet::None, "no invite sheet over a 1:1 ring");
        // Once the end send latches, flips and reactions
        // rest with the dimmed discs.
        let call = state.active.as_mut().unwrap();
        call.phase = CallPhase::Active;
        call.action_pending = true;
        assert!(state.apply(CallsAction::ToggleControl(ControlKind::Mute)));
        assert!(state.apply(CallsAction::SendReaction(REACTIONS[0].to_owned())));
        assert!(state.active.as_ref().unwrap().my_reaction.is_none());
    }

    #[test]
    fn disc_gap_spreads_and_clamps_like_the_native_row() {
        assert_eq!(disc_gap(720.0, 1), 0.0);
        assert_eq!(disc_gap(720.0, 4), 32.0, "a wide stage caps the gap");
        assert_eq!(disc_gap(250.0, 4), 12.0, "a narrow stage floors the gap");
        assert!(
            (disc_gap(280.0, 4) - 56.0 / 3.0).abs() < f32::EPSILON,
            "between floor and cap the spread is exact"
        );
        // Four discs in 320 points: (320 - 224) / 3 = 32,
        // the cap; in 260 points the spread is exact.
        assert_eq!(disc_gap(260.0, 4), 12.0);
        assert!((disc_gap(290.0, 4) - 22.0).abs() < f32::EPSILON);
        assert_eq!(disc_gap(f32::NAN, 4), 12.0);
        assert_eq!(disc_gap(f32::INFINITY, 4), 32.0);
        assert!(REACTION_DISC < REACTION_SEAT, "the seat keeps the hit floor");
    }

    #[test]
    fn roster_and_waiting_snapshots_settle_their_sends() {
        let mut call = ActiveCall::fresh(
            "1",
            "g",
            "Group",
            CallKind::Video,
            CallShape { outgoing: true, group: true, link: false },
            100,
        );
        call.phase = CallPhase::Active;
        let mut emma = Participant::new("a", "Emma");
        emma.reaction = Some(REACTIONS[1].to_owned());
        call.participants = vec![emma];
        call.note_invite_send("b");
        call.stage_participant = Some("gone".to_owned());
        call.apply_roster(vec![Participant::new("a", "Emma"), Participant::new("b", "Ben")]);
        assert_eq!(
            call.participants[0].reaction.as_deref(),
            Some(REACTIONS[1]),
            "reactions survive snapshots by id"
        );
        assert!(call.pending_controls().is_empty(), "invite settled by the roster");
        assert!(call.stage_participant.is_none(), "pin clears when its participant left");
        // Waiting room: approval settles on the sent value,
        // waiting sends settle when the user leaves the list.
        call.note_approval_send(true);
        call.note_waiting_send("w1");
        call.apply_waiting(WaitingRoom {
            is_admin: true,
            approval_required: true,
            users: vec![WaitingUser { id: "w1".to_owned(), name: "Wulan".to_owned() }],
        });
        assert_eq!(call.pending_controls(), [ControlKind::WaitingAdmit]);
        assert!(call.waiting_pending("w1"));
        call.apply_waiting(WaitingRoom {
            is_admin: true,
            approval_required: true,
            users: Vec::new(),
        });
        assert!(call.pending_controls().is_empty());
    }

    #[test]
    fn remote_frames_land_on_stage_or_tile_and_retire_whole() {
        fn frame() -> ImageSource {
            ImageSource::Render(
                crate::video_stage::frame_source(1, 1, &[0, 0, 0, 255]).expect("a 1x1 frame"),
            )
        }
        let mut call = ActiveCall::fresh(
            "1",
            "g",
            "Group",
            CallKind::Voice,
            CallShape { outgoing: true, group: true, link: false },
            100,
        );
        call.phase = CallPhase::Active;
        // A sender the roster does not name yet paints the
        // stage, and the frame itself proves video stands.
        assert!(call.apply_remote_frame(Some("a"), frame()).is_empty());
        assert!(call.stage_frame.is_some());
        assert_eq!(call.stage_sender.as_deref(), Some("a"));
        assert!(call.remote_video_on && call.kind.is_video() && call.stage_on());
        // The roster naming the sender moves ownership to
        // their tile on the next frame; the stage copy
        // retires exactly once and the tile proves the
        // camera standing.
        let orphaned = call.apply_roster(vec![Participant::new("a", "Emma")]);
        assert!(orphaned.is_empty(), "a listed participant orphans nothing");
        let replaced = call.apply_remote_frame(Some("a"), frame());
        assert_eq!(replaced.len(), 1, "the stage copy retires");
        assert!(call.stage_frame.is_none() && call.stage_sender.is_none());
        assert!(call.participants[0].frame.is_some() && call.participants[0].video_on);
        // A roster snapshot preserves the tile frame and
        // its proven standing; dropping the participant
        // hands the frame back for retirement.
        let orphaned = call.apply_roster(vec![Participant::new("a", "Emma")]);
        assert!(orphaned.is_empty());
        assert!(call.participants[0].frame.is_some() && call.participants[0].video_on);
        let orphaned = call.apply_roster(Vec::new());
        assert_eq!(orphaned.len(), 1, "a departed participant's frame retires");
        // Remote video off clears frames and standings;
        // teardown takes the preview too, each exactly
        // once.
        assert!(call.apply_remote_frame(None, frame()).is_empty());
        call.preview = Some(frame());
        let cleared = call.clear_remote_frames();
        assert_eq!(cleared.len(), 1);
        assert!(!call.remote_video_on && call.stage_frame.is_none());
        assert!(call.preview.is_some(), "the preview is not remote video");
        let taken = call.take_frames();
        assert_eq!(taken.len(), 1, "teardown takes the preview");
        assert!(call.take_frames().is_empty(), "nothing retires twice");
    }

    #[test]
    fn stage_caption_names_the_sender_and_departure_orphans_the_stage() {
        fn frame() -> ImageSource {
            ImageSource::Render(
                crate::video_stage::frame_source(1, 1, &[0, 0, 0, 255]).expect("a 1x1 frame"),
            )
        }
        let mut call = ActiveCall::fresh(
            "1",
            "g",
            "Group",
            CallKind::Video,
            CallShape { outgoing: true, group: true, link: false },
            100,
        );
        call.phase = CallPhase::Active;
        let mut emma = Participant::new("a", "Emma");
        emma.video_on = true;
        call.participants = vec![emma, Participant::new("b", "Ben")];
        // Ben's frame stands on the stage while Emma holds
        // the holder rule: the caption names Ben, whose
        // picture paints, never Emma.
        call.stage_frame = Some(frame());
        call.stage_frame_at = Some(Instant::now());
        call.stage_sender = Some("b".to_owned());
        assert_eq!(call.stage_caption(Locale::En).as_deref(), Some("Ben"));
        // Ben leaves the roster: the stage frame orphans
        // for retirement exactly once and the sender clears.
        let orphaned = call.apply_roster(vec![Participant::new("a", "Emma")]);
        assert_eq!(orphaned.len(), 1, "the departed sender's stage frame retires");
        assert!(call.stage_frame.is_none() && call.stage_sender.is_none());
        assert!(call.apply_roster(vec![Participant::new("a", "Emma")]).is_empty());
    }

    #[test]
    fn media_note_waits_only_while_no_frame_proves_the_claim() {
        fn frame() -> ImageSource {
            ImageSource::Render(
                crate::video_stage::frame_source(1, 1, &[0, 0, 0, 255]).expect("a 1x1 frame"),
            )
        }
        let mut call = ActiveCall::fresh(
            "1",
            "peer",
            "Emma",
            CallKind::Video,
            CallShape { outgoing: true, group: false, link: false },
            100,
        );
        // Ringing with nothing claimed yet: the status
        // line is the whole story.
        assert_eq!(call.media_note(Locale::En), None);
        call.phase = CallPhase::Active;
        // A video call whose peer camera is off claims no
        // media, so it waits for nothing.
        assert_eq!(call.media_note(Locale::En), None);
        // The peer's video is on but no frame has decoded:
        // the stage says it is waiting, in both locales,
        // instead of letting the avatar tile pass as video.
        call.remote_video_on = true;
        assert_eq!(call.media_note(Locale::En).as_deref(), Some("Waiting for video\u{2026}"));
        assert_eq!(call.media_note(Locale::Id).as_deref(), Some("Menunggu video\u{2026}"));
        // A standing frame retires the line.
        call.stage_frame = Some(frame());
        assert_eq!(call.media_note(Locale::En), None);
        call.stage_frame = None;
        call.remote_video_on = false;
        // My camera on with no preview frame waits by name;
        // the first preview frame retires that line too.
        call.camera_on = true;
        assert_eq!(
            call.media_note(Locale::En).as_deref(),
            Some("Waiting for camera preview\u{2026}")
        );
        call.preview = Some(frame());
        assert_eq!(call.media_note(Locale::En), None);
        // The incoming prompt never talks about media.
        call.preview = None;
        call.phase = CallPhase::Incoming;
        assert_eq!(call.media_note(Locale::En), None);
    }

    #[test]
    fn stage_caption_never_names_an_avatar_tile_as_a_picture() {
        fn frame() -> ImageSource {
            ImageSource::Render(
                crate::video_stage::frame_source(1, 1, &[0, 0, 0, 255]).expect("a 1x1 frame"),
            )
        }
        let mut call = ActiveCall::fresh(
            "1",
            "g",
            "Group",
            CallKind::Video,
            CallShape { outgoing: true, group: true, link: false },
            100,
        );
        call.phase = CallPhase::Active;
        let mut emma = Participant::new("a", "Emma");
        emma.video_on = true;
        call.participants = vec![emma];
        // Emma holds the stage rule but no frame stands:
        // no caption claims her picture is on it.
        assert_eq!(call.stage_caption(Locale::En), None);
        call.participants[0].frame = Some(frame());
        assert_eq!(call.stage_caption(Locale::En).as_deref(), Some("Emma"));
    }

    #[test]
    fn stale_frames_expire_back_to_the_avatar() {
        fn frame() -> ImageSource {
            ImageSource::Render(
                crate::video_stage::frame_source(1, 1, &[0, 0, 0, 255]).expect("a 1x1 frame"),
            )
        }
        let mut call = ActiveCall::fresh(
            "1",
            "g",
            "Group",
            CallKind::Video,
            CallShape { outgoing: true, group: true, link: false },
            100,
        );
        call.phase = CallPhase::Active;
        call.participants = vec![Participant::new("a", "Emma"), Participant::new("b", "Ben")];
        assert!(call.apply_remote_frame(Some("a"), frame()).is_empty());
        assert!(call.apply_remote_frame(Some("b"), frame()).is_empty());
        assert!(call.remote_video_on);
        // Emma's camera stops inside the group: her frame
        // ages past the bound while Ben's stays fresh, so
        // only her tile falls back and only her session is
        // named for dropping.
        let now = Instant::now();
        call.participants[0].frame_at = Some(now - Duration::from_secs(3));
        call.participants[1].frame_at = Some(now);
        let (cleared, senders) = call.expire_stale_frames(now, Duration::from_secs(2));
        assert_eq!(cleared.len(), 1);
        assert_eq!(senders, [Some("a".to_owned())]);
        assert!(call.participants[0].frame.is_none() && !call.participants[0].video_on);
        assert!(call.participants[1].frame.is_some() && call.participants[1].video_on);
        assert!(call.remote_video_on, "Ben still sends");
        // The stage slot expires the same way, and with no
        // frame left the remote-on standing falls too.
        call.participants[1].frame_at = Some(now - Duration::from_secs(3));
        let (cleared, _) = call.expire_stale_frames(now, Duration::from_secs(2));
        assert_eq!(cleared.len(), 1);
        assert!(!call.remote_video_on);
        let (cleared, senders) = call.expire_stale_frames(now, Duration::from_secs(2));
        assert!(cleared.is_empty() && senders.is_empty(), "expiry is idempotent");
    }

    #[test]
    fn stage_holder_prefers_sharing_then_pin_then_video() {
        let mut call = ActiveCall::fresh(
            "1",
            "g",
            "Group",
            CallKind::Video,
            CallShape { outgoing: true, group: true, link: false },
            100,
        );
        call.phase = CallPhase::Active;
        let mut me = Participant::new("me", "You");
        me.is_self = true;
        let mut video = Participant::new("v", "Vera");
        video.video_on = true;
        let plain = Participant::new("p", "Putra");
        call.participants = vec![me, plain, video];
        assert_eq!(call.stage_holder().map(|p| p.id.as_str()), Some("v"));
        call.stage_participant = Some("p".to_owned());
        assert_eq!(call.stage_holder().map(|p| p.id.as_str()), Some("p"));
        call.participants[1].sharing = true;
        assert_eq!(call.stage_holder().map(|p| p.id.as_str()), Some("p"));
        assert_eq!(
            call.stage_caption(Locale::En).as_deref(),
            Some("Putra is sharing their screen")
        );
        assert!(call.stage_on());
        call.phase = CallPhase::Incoming;
        assert!(!call.stage_on(), "the incoming prompt is identity and discs");
    }

    #[test]
    fn a11y_nodes_for_discs_chips_and_rows_validate_clean() {
        for node in [
            a11y::toggle_button("Mute", true),
            a11y::button("End call"),
            a11y::tab("Missed", true, 2, 2),
            a11y::radio("Video call link", true, 1, 2),
            a11y::switch("Require approval to join", false),
            a11y::list_item("Emma (2), Yesterday, 18:47", false, 1, 5),
            a11y::dialog("New call"),
            a11y::search_input("Search", "", "Search"),
        ] {
            assert!(node.validate().is_empty(), "{node:?}");
        }
    }

    #[test]
    fn favorite_name_never_paints_a_blank_roster_name() {
        assert_eq!(favorite_name(&contact("sofia", "Sofia"), Locale::En), "Sofia");
        assert_eq!(favorite_name(&contact("sofia", "  "), Locale::En), "No caller ID");
        assert_eq!(favorite_name(&contact("sofia", ""), Locale::En), "No caller ID");
    }

    #[test]
    fn list_rows_keep_their_shrink_seats_and_empty_lines_centre() {
        // The egui row budgets whole: every text seat in
        // the favorite and Recent rows can shrink, so the
        // name, count, missed day and subtitle ellipsize
        // instead of pushing the trailing discs out, and
        // the empty, no-match and failed lines wrap to
        // the pane and centre every line.
        let source = include_str!(concat!("calls", ".rs"));
        let slice = |start: &str, end: &str| {
            source
                .split(start)
                .nth(1)
                .and_then(|rest| rest.split(end).next())
                .expect("the surface stands in this file")
        };
        let favorite = slice("fn favorite_row<", "fn call_disc_button<");
        assert!(favorite.contains(".flex_1()\n                .min_w(px(0.0))"));
        assert!(favorite.contains("favorite_name(contact, locale)"));
        assert!(
            favorite.contains("&contact.name,\n            contact_avatar_kind(contact)"),
            "the favorite avatar reads the raw roster name, blank paints the silhouette"
        );
        let history = slice("fn history_row<", "fn history_name(");
        assert!(history.matches(".min_w(px(0.0))").count() >= 6, "every seat shrinks");
        assert!(history.contains("colors.danger.gpui()"), "the missed label stays red");
        assert!(history.contains("entry.direction_icon()"), "the direction glyph stands");
        assert!(
            history.contains("history_avatar_name(contact, Some(entry))"),
            "the history avatar reads the raw peer name, never the no-caller-ID wording"
        );
        let tile = slice("fn action_tile<", "fn no_match_state(");
        assert!(tile.contains(".max_w_full()"), "the tile label wraps to the tile");
        assert!(tile.contains(".text_center()"), "every wrapped tile line centres");
        assert!(!tile.contains(".truncate()"), "the tile label never truncates");
        let empty = slice("fn empty_state<", "fn action_tile<");
        assert_eq!(empty.matches(".max_w_full()").count(), 2);
        assert_eq!(empty.matches(".text_center()").count(), 2);
        let no_match = slice("fn no_match_state(", "fn failed_state<");
        assert_eq!(no_match.matches(".text_center()").count(), 2);
        let header = slice("fn section_header<", "fn filter_chip<");
        assert!(header.contains(".min_w(px(0.0))"), "the section label ellipsizes");
        assert!(
            header.contains(".gap(px(theme.spacing.s3))"),
            "the section label keeps its gap from the See all pill"
        );
    }

    #[test]
    fn history_name_never_paints_a_blank_contact_or_peer_name() {
        let mut e = entry("1", "sofia", CallKind::Voice, Direction::Incoming, false, 100, 45);
        // A real roster name wins over the entry name.
        assert_eq!(history_name(Some(&contact("sofia", "Sofia")), Some(&e), Locale::En), "Sofia");
        // A blank roster name falls back to the entry name.
        assert_eq!(history_name(Some(&contact("sofia", "  ")), Some(&e), Locale::En), "Peer sofia");
        // A blank peer name is no name: the no-caller-ID
        // wording, with or without a blank roster contact.
        e.peer_name = Some(" \t".to_owned());
        assert_eq!(history_name(None, Some(&e), Locale::En), "No caller ID");
        assert_eq!(history_name(Some(&contact("sofia", "")), Some(&e), Locale::En), "No caller ID");
        // No contact and no entry keeps the same wording.
        assert_eq!(history_name(None, None, Locale::En), "No caller ID");
    }

    #[test]
    fn history_avatar_name_stays_blank_without_a_real_peer_name() {
        let mut e = entry("1", "sofia", CallKind::Voice, Direction::Incoming, false, 100, 45);
        // A real roster name wins, then the entry name.
        assert_eq!(history_avatar_name(Some(&contact("sofia", "Sofia")), Some(&e)), "Sofia");
        assert_eq!(history_avatar_name(Some(&contact("sofia", "  ")), Some(&e)), "Peer sofia");
        assert_eq!(history_avatar_name(None, Some(&e)), "Peer sofia");
        // No real name anywhere: blank, so the avatar
        // paints the silhouette while the row label reads
        // the no-caller-ID wording.
        e.peer_name = Some(" \t".to_owned());
        assert_eq!(history_avatar_name(None, Some(&e)), "");
        assert_eq!(history_avatar_name(Some(&contact("sofia", "")), Some(&e)), "");
        e.peer_name = None;
        assert_eq!(history_avatar_name(None, Some(&e)), "");
        // The detail page over an empty log: no entry at
        // all reads the same, and a real roster name still
        // wins without one.
        assert_eq!(history_avatar_name(None, None), "");
        assert_eq!(history_avatar_name(Some(&contact("sofia", "")), None), "");
        assert_eq!(history_avatar_name(Some(&contact("sofia", "Sofia")), None), "Sofia");
    }

    #[test]
    fn dialpad_and_link_primaries_never_arm_without_a_live_session() {
        // The unavailable state is honest in the sheet:
        // no primary paints ready in the offline demo,
        // whatever the number, the busy flag or the stage
        // say, and each arms only on its live terms.
        assert!(!dial_submit_enabled(false, true));
        assert!(!dial_submit_enabled(true, false));
        assert!(dial_submit_enabled(true, true));
        assert!(!link_create_enabled(false, false));
        assert!(!link_create_enabled(true, true));
        assert!(link_create_enabled(true, false));
        assert!(!link_join_enabled(false, false));
        assert!(!link_join_enabled(true, true));
        assert!(link_join_enabled(true, false));
    }

    #[test]
    fn dialpad_and_link_rows_keep_their_shrink_seats() {
        // The number, the pasted link, the created URL
        // and the preview name ellipsize inside their
        // rows instead of pushing the clear disc, the
        // avatar or the card edge out, and the keypad
        // rows stand contiguous at the egui height.
        let source = include_str!(concat!("calls", ".rs"));
        let slice = |start: &str, end: &str| {
            source
                .split(start)
                .nth(1)
                .and_then(|rest| rest.split(end).next())
                .expect("the surface stands in this file")
        };
        let dialpad = slice("fn dialpad_sheet<", "fn dialpad_keys<");
        assert!(dialpad.contains(".flex_1()\n                        .min_w(px(0.0))"));
        assert!(dialpad.contains("dial_submit_enabled(props.live_mode, dial.can_submit())"));
        assert!(dialpad.contains("call.live_mode_only"), "the slot says why it rests");
        let keys = slice("fn dialpad_keys<", "fn dial_key<");
        assert!(!keys.contains(".gap("), "keypad rows stand contiguous");
        let key = slice("fn dial_key<", "mod dialpad_metrics_tests");
        assert!(key.contains(".h(px(DIAL_KEY_SUB_LEADING))"), "the sub seat is reserved");
        assert!(key.contains(".h(px(DIAL_KEY_H))"));
        let create = slice("fn link_create_sheet<", "fn link_join_sheet<");
        assert!(create.matches(".truncate()").count() >= 2, "kind and URL ellipsize");
        assert!(create.contains("link_create_enabled(props.live_mode, state.link_busy)"));
        assert!(create.contains("live_only_note(theme, locale)"));
        let join = slice("fn link_join_sheet<", "impl<'a> CallsProps<'a>");
        assert!(join.contains("avatar(theme, &preview.creator, crate::avatar::seed_for(&preview.creator), None, 40.0)"));
        assert!(join.contains("link_join_enabled(props.live_mode, props.call_in_progress())"));
        assert!(join.contains("live_only_note(theme, locale)"));
        let field = slice("fn link_field<", "fn link_send_sheet<");
        assert!(field.contains(".flex_1()\n                .min_w(px(0.0))"));
        assert!(field.contains(".flex_none()"), "glyph and clear disc hold their seats");
    }

    #[test]
    fn calls_row_stops_register_ahead_of_their_discs() {
        let favorite = contact("sofia", "Sofia");
        let row = GroupedRow {
            entry: entry("1", "sofia", CallKind::Voice, Direction::Incoming, false, 100, 45),
            count: 2,
        };
        let (ring, stops) = collect_focus_stops(Some("calls-recent-back-1"), || {
            register_favorite_row_stop(1, &favorite, Locale::En);
            register_favorite_disc_stops(1, &favorite, Locale::En);
            register_history_row_stop(1, &row, Some(&favorite), Locale::En, 200, 0);
            register_history_disc_stops(1, &row, Some(&favorite), Locale::En);
            collecting_focused_stop()
        });
        assert_eq!(ring.as_deref(), Some("calls-recent-back-1"));
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "calls-favorite-1",
                "calls-favorite-call-3",
                "calls-favorite-call-2",
                "calls-recent-1",
                "calls-recent-info-1",
                "calls-recent-back-1",
            ],
            "row stops ahead of their discs, painted order"
        );
        assert_eq!(stops[0].action, CallsAction::OpenChat("sofia".to_owned()));
        assert_eq!(
            stops[3].action,
            CallsAction::StartCall { peer_id: "sofia".to_owned(), kind: CallKind::Voice }
        );
        assert_eq!(stops[4].action, CallsAction::OpenHistoryDetail("sofia".to_owned()));
        assert!(stops[3].label.starts_with("Sofia (2), "), "{}", stops[3].label);
        assert!(!register_favorite_row_stop(1, &favorite, Locale::En), "no collection");
    }

    #[test]
    fn calls_harvest_cache_replays_until_the_key_moves() {
        // The standing Recent rows replay their
        // harvested stops frame after frame, a clock
        // move inside the local day included; a moved
        // name, locale or list shape rebuilds once,
        // and a replay into a collection that already
        // holds a row id keeps the first stop, the
        // direct harvest's rule.
        let builds = std::cell::Cell::new(0usize);
        let mut contacts = vec![contact("sofia", "Sofia"), contact("emma", "Emma")];
        let rows = vec![
            GroupedRow {
                entry: entry("1", "sofia", CallKind::Voice, Direction::Incoming, false, 100, 45),
                count: 2,
            },
            GroupedRow {
                entry: entry("2", "emma", CallKind::Video, Direction::Incoming, true, 90, 0),
                count: 1,
            },
        ];
        let harvest_recent = |contacts: &[Contact], now_unix: i64, locale: Locale| {
            let resolved: Vec<Option<&Contact>> = rows
                .iter()
                .map(|row| contacts.iter().find(|c| c.id == row.entry.peer_id))
                .collect();
            collect_focus_stops(None, || {
                harvest_calls_stops(
                    |key| recent_harvest_matches(key, locale, now_unix, 0, &rows, &resolved),
                    || recent_harvest_key(locale, now_unix, 0, &rows, &resolved),
                    rows.len(),
                    |index| {
                        builds.set(builds.get() + 1);
                        let _ = register_history_row_stop(
                            index + 1,
                            &rows[index],
                            resolved[index],
                            locale,
                            now_unix,
                            0,
                        );
                        register_history_disc_stops(
                            index + 1,
                            &rows[index],
                            resolved[index],
                            locale,
                        );
                    },
                )
            })
            .1
        };
        let first = harvest_recent(&contacts, 200, Locale::En);
        assert_eq!(builds.get(), 2, "one build per row on a miss");
        assert_eq!(first.len(), 6);
        assert_eq!(harvest_recent(&contacts, 200, Locale::En), first);
        assert_eq!(harvest_recent(&contacts, 3_600, Locale::En), first, "same local day");
        assert_eq!(builds.get(), 2);
        contacts[0].name = "Sofie".to_owned();
        let moved = harvest_recent(&contacts, 200, Locale::En);
        assert_eq!(builds.get(), 4);
        assert_ne!(moved[0].label, first[0].label);
        let resolved: Vec<Option<&Contact>> = rows
            .iter()
            .map(|row| contacts.iter().find(|c| c.id == row.entry.peer_id))
            .collect();
        let (_, deduped) = collect_focus_stops(None, || {
            let _ = register_focus_stop("calls-recent-1", "Chrome first", CallsAction::Back);
            harvest_calls_stops(
                |key| recent_harvest_matches(key, Locale::En, 200, 0, &rows, &resolved),
                || recent_harvest_key(Locale::En, 200, 0, &rows, &resolved),
                rows.len(),
                |_| builds.set(builds.get() + 1),
            );
        });
        assert_eq!(builds.get(), 4);
        assert_eq!(deduped.len(), moved.len());
        assert_eq!(&*deduped[0].label, "Chrome first");
        let _ = harvest_recent(&contacts, 200, Locale::Id);
        assert_eq!(builds.get(), 6);
        // The favorites shape evicts the Recent entry,
        // one entry bounding the cache, and replays
        // its own rows until a name leg moves.
        let favorites: Vec<&Contact> = contacts.iter().collect();
        let harvest_favorites = |favorites: &[&Contact]| {
            collect_focus_stops(None, || {
                harvest_calls_stops(
                    |key| favorites_harvest_matches(key, Locale::En, favorites),
                    || favorites_harvest_key(Locale::En, favorites),
                    favorites.len(),
                    |index| {
                        builds.set(builds.get() + 1);
                        let _ = register_favorite_row_stop(index + 1, favorites[index], Locale::En);
                        register_favorite_disc_stops(index + 1, favorites[index], Locale::En);
                    },
                )
            })
            .1
        };
        let favorite_stops = harvest_favorites(&favorites);
        assert_eq!(builds.get(), 8);
        assert_eq!(favorite_stops.len(), 6);
        assert_eq!(harvest_favorites(&favorites), favorite_stops);
        assert_eq!(builds.get(), 8);
        let _ = harvest_recent(&contacts, 200, Locale::En);
        assert_eq!(builds.get(), 10, "the other shape evicted the entry");
        // The keys answer their own legs whole: a
        // missed row's duration and a single row's
        // count stand behind no label, a blank name
        // and a whitespace name read the one unknown
        // wording, while the start second, the local
        // day, the zone and a same-length name move
        // each miss.
        let resolved: Vec<Option<&Contact>> = rows
            .iter()
            .map(|row| contacts.iter().find(|c| c.id == row.entry.peer_id))
            .collect();
        let key = recent_harvest_key(Locale::En, 200, 0, &rows, &resolved);
        assert!(recent_harvest_matches(&key, Locale::En, 200, 0, &rows, &resolved));
        assert!(!recent_harvest_matches(&key, Locale::En, 86_400, 0, &rows, &resolved));
        assert!(!recent_harvest_matches(&key, Locale::En, 200, 480, &rows, &resolved));
        let mut standing = rows.clone();
        standing[1].entry.duration_secs = 99;
        standing[1].count = 0;
        assert!(recent_harvest_matches(&key, Locale::En, 200, 0, &standing, &resolved));
        standing[0].entry.started_at = 101;
        assert!(!recent_harvest_matches(&key, Locale::En, 200, 0, &standing, &resolved));
        let blank = contact("blank", "");
        let spaced = contact("blank", "  ");
        let favorites_key = favorites_harvest_key(Locale::En, &[&blank]);
        assert!(favorites_harvest_matches(&favorites_key, Locale::En, &[&spaced]));
        let renamed = contact("blank", "Sofia");
        assert!(!favorites_harvest_matches(&favorites_key, Locale::En, &[&renamed]));
        assert!(!recent_harvest_matches(&favorites_key, Locale::En, 200, 0, &rows, &resolved));
    }

    #[test]
    fn calls_chrome_stops_register_in_painted_order() {
        let (rings, stops) = collect_focus_stops(Some("calls-see-all"), || {
            [
                register_new_call_stop("New call"),
                register_filter_chip_stop(CallFilter::All, 1, "All"),
                register_filter_chip_stop(CallFilter::Missed, 2, "Missed"),
                register_see_all_stop("See all"),
                register_action_tile_stop(
                    "calls-tile-start",
                    "Start a call",
                    CallsAction::OpenNewCallPicker,
                ),
                register_action_tile_stop(
                    "calls-tile-link",
                    "New call link",
                    CallsAction::OpenLinkCreate,
                ),
                register_action_tile_stop(
                    "calls-tile-dial",
                    "Call a number",
                    CallsAction::OpenDialpad,
                ),
            ]
        });
        assert_eq!(rings, [false, false, false, true, false, false, false]);
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "calls-new-call",
                "calls-filter-1",
                "calls-filter-2",
                "calls-see-all",
                "calls-tile-start",
                "calls-tile-link",
                "calls-tile-dial",
            ]
        );
        assert_eq!(stops[0].action, CallsAction::OpenNewCallPicker);
        assert_eq!(stops[1].action, CallsAction::SetFilter(CallFilter::All));
        assert_eq!(stops[2].action, CallsAction::SetFilter(CallFilter::Missed));
        assert_eq!(stops[3].action, CallsAction::SeeAllFavorites);
        assert_eq!(stops[5].action, CallsAction::OpenLinkCreate);
        assert_eq!(stops[6].action, CallsAction::OpenDialpad);
        assert!(stops.iter().all(|stop| !stop.label.trim().is_empty()));
        assert!(!register_see_all_stop("See all"), "no collection");
    }

    #[test]
    fn sheet_focus_stops_collect_in_painted_order_and_drain() {
        // Outside a collection registration paints no
        // ring and records nothing, so the panel and
        // stage controls sharing the sheet helpers stay
        // pointer paint until a sheet collection stands.
        assert!(!register_focus_stop("calls-outside", "Outside", CallsAction::CloseSheet));
        let (rings, stops) = collect_focus_stops(Some("calls-sheet-close"), || {
            [
                register_focus_stop(
                    "calls-kebab-create",
                    "Create call link",
                    CallsAction::OpenLinkCreate,
                ),
                register_focus_stop("calls-sheet-close", "Close", CallsAction::CloseSheet),
                // A second registration under one id keeps
                // the first stop and its painted place.
                register_focus_stop("calls-kebab-create", "Again", CallsAction::OpenLinkJoin),
                register_focus_stop("calls-blank", "  ", CallsAction::CloseSheet),
            ]
        });
        assert_eq!(rings, [false, true, false, false]);
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["calls-kebab-create", "calls-sheet-close", "calls-blank"]);
        assert_eq!(&*stops[0].label, "Create call link");
        // A blank label falls back to the id, so the
        // registry never rejects the stop unnamed.
        assert_eq!(&*stops[2].label, "calls-blank");
        // The parked sheet stops drain on take, so a
        // frame painting no sheet reads none instead of
        // the last sheet's rows.
        let _ = take_sheet_focus_stops();
        store_sheet_focus_stops(stops);
        assert_eq!(take_sheet_focus_stops().len(), 3);
        assert!(take_sheet_focus_stops().is_empty());
    }

    #[test]
    fn row_pieces_reveal_per_disc_tile_pill_and_key() {
        // The detail discs, the empty-state tiles, the
        // waiting Admit / Deny pills and each dialpad
        // key row stand as their own standing pieces,
        // apart from the identity, empty-state and
        // waiting blocks above them, so a Tab landing
        // on a disc, tile, pill or key reveals that
        // row alone, the latch naming the stop inside
        // it per landing.
        let source = include_str!(concat!("calls", ".rs"));
        let slice = |start: &str, end: &str| {
            source
                .split(start)
                .nth(1)
                .and_then(|rest| rest.split(end).next())
                .unwrap_or_else(|| panic!("{start} stands in this file"))
        };
        let detail = slice("fn history_detail<", "fn detail_clear_row<");
        assert!(
            detail.contains(
                "push_standing_piece(&mut children, &mut focused_child, || {\n        detail_actions(props, peer_id, &name, cx, on_action).into_any_element()\n    });"
            ),
            "the detail discs row is its own piece under the identity"
        );
        let empty = slice("fn empty_state<", "fn action_tile<");
        assert!(empty.contains("\"calls-tile-start\""));
        assert!(empty.contains("\"calls-tile-link\""));
        assert!(empty.contains("\"calls-tile-dial\""));
        assert!(
            empty.matches("push_standing_piece(children, focused_child").count() >= 8,
            "the empty column stands as pieces, tiles apart from its lines"
        );
        let waiting = slice("fn waiting_room<", "fn stage_reactions<");
        assert!(waiting.contains("calls-waiting-deny-{i}"));
        assert!(waiting.contains("calls-waiting-admit-{i}"));
        assert!(
            waiting.contains("for (i, user) in waiting.users.iter().enumerate() {\n            push_standing_piece(children, focused_child, || {"),
            "each waiting row is its own piece"
        );
        let keys = slice("fn dialpad_keys<", "fn dial_key<");
        assert!(
            keys.contains("for (row_i, keys) in DIAL_KEYS.chunks(3).enumerate() {\n        push_standing_piece(&mut children, &mut focused_child, || {"),
            "each dialpad key row is its own piece"
        );
    }

    #[test]
    fn sheet_piece_names_the_first_ringed_piece() {
        // A sheet piece builds in its own collection
        // and appends direct in the sheet scroll: the
        // first piece holding the ring names the
        // landing reveal, a later piece registering
        // the same stop keeps the first piece's place,
        // and the stops replay in painted order once
        // each. Outside a collection the piece builds
        // directly and rings nothing.
        let (built, ring) = standing_child(|| {
            assert!(!focus_collection_active());
            register_focus_stop("calls-sheet-outside", "Outside", CallsAction::CloseSheet)
        });
        assert!(!built && !ring);
        let (focused, stops) = collect_focus_stops(Some("calls-sheet-second"), || {
            let mut children = Vec::new();
            let mut focused_child = None;
            push_standing_piece(&mut children, &mut focused_child, || {
                register_focus_stop("calls-sheet-first", "First", CallsAction::CloseSheet);
                div().into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                register_focus_stop("calls-sheet-second", "Second", CallsAction::CloseSheet);
                register_focus_stop("calls-sheet-first", "Again", CallsAction::CloseSheet);
                div().into_any_element()
            });
            focused_child
        });
        assert_eq!(focused, Some(1));
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["calls-sheet-first", "calls-sheet-second"]);
        assert_eq!(&*stops[0].label, "First");
    }
}
