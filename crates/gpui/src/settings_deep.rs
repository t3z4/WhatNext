//! Deep settings: every page under the settings panel, sliced
//! in the WhatsApp native anatomy, with WhatNext's own settings
//! kept in their own section exactly as the settled egui shell
//! rules them (owner, 9 Dec 2026).
//!
//! Two families share this module and never mix. The WhatsApp
//! family mirrors the native client: Profile, Privacy (last seen
//! and online, profile photo, About, status, read receipts,
//! groups, calls, blocked contacts, locked chats, the default
//! disappearing timer), Chats (theme, chat doodle, spell
//! check, replace text with emoji, enter to send, autoplay
//! animated images), Notifications, Linked devices (the
//! device status list and this device's log out, the
//! native page a linked device can answer; other devices
//! stay managed from the phone), Storage and data, and
//! Help and feedback. The root panel head is the egui
//! one whole on the desktop panel: the account name as
//! its title, the search field under it, and the
//! thought bubble over the own avatar large and
//! centred; below the native panel width it stands
//! the phone construction instead (no title, no search
//! pill at rest, search and edit header seats, the
//! doodle band, the smaller disc and the centred name
//! and username under it), the whole block opening
//! the account menu while the Profile row opens the
//! editor, and the sync-paused warning row under it
//! while the catch-up drain stands interrupted. The
//! Keyboard shortcuts root row opens the shortcuts
//! dialog directly, the native entry's
//! destination; no shortcuts page stands behind it, and
//! the Chats theme row opens the theme chooser dialog the
//! same way, its pick staged until OK. The
//! WhatNext family touches no WhatsApp account state and
//! drills from Advanced, its one root door in the egui row
//! order: Advanced (language, the renderer
//! statement, render scale, frame rate cap, animations,
//! debug logging, media quality and cache size, each
//! persisted under its egui key and applied at its shell
//! seam), Custom theme (accent,
//! gradient, the corner radius slider, the chat wallpaper),
//! and App lock setup. Wording, row order and option sets
//! port the egui pages (`crates/app/src/settings/`) and
//! their English locale strings. Rows the egui shell ruled
//! out stay out: no font size, backup or chat history page
//! under Chats, and no keep-chats-archived switch (its
//! home is the phone). The mobile Account door paints
//! the native row set: security notifications as a real
//! local switch (the library reports a contact's
//! identity rotation; the phone's switch never syncs
//! here, so the row says the two stand apart) and the
//! remaining phone-managed rows stating their own
//! reason on tap. The stored values still load and
//! apply through the caller, exactly as in egui.
//!
//! Stateless, like `primitives` and `info_dock`: the caller
//! entity owns [`SettingsDeepState`] plus the loaded account
//! data in [`SettingsDeepProps`], and receives one
//! [`SettingsAction`] per tap through a plain function pointer
//! wired with `Context::listener`. [`SettingsDeepState::apply`]
//! is the pure transition for the actions this module can
//! settle itself (navigation, toggles, pickers, the radius
//! slider, PIN entry length); it returns `false` for the
//! actions only the caller can run (editing the profile,
//! deleting the account, opening a help page, exporting a
//! chat, unblocking a contact), so nothing here silently
//! swallows a tap. The PIN itself is never held: state counts
//! entered digits only, and persisting or checking a code stays
//! with the caller.
//!
//! No invented data: names, phone, blocked and locked rows,
//! storage figures and the version string arrive from the
//! caller, and an unloaded value renders the native empty or
//! pending line instead of a fabricated one. Row icons paint
//! through the vector [`crate::icons`] facade (WDS and
//! Material paths, never font glyphs). Light and dark paint through
//! the one [`Theme`] token set; the custom-theme accent values
//! port `AccentChoice::rgb` from core, green resolving to the
//! scheme's own native accent untouched.

use gpui::{
    canvas, div, img, point, prelude::*, px, AnyElement, Context, Div, FontWeight, KeyDownEvent,
    ObjectFit, PathBuilder, Role, SharedString, Stateful, StyledImage,
};

use crate::a11y;

use crate::app_lock::{self, LockAction};
use crate::i18n::{self, Locale};
use crate::icons::{self, Icon};
use crate::model::{format_clock, Privacy};
use crate::platform::{self, ShortcutSection};
use crate::primitives::{slider, surface, SliderState};
use crate::theme::{Color, Scheme, Theme};

/// Panel width in points: the native list width the settings
/// panel replaces (`Layout::chat_list`). The caller places the
/// panel as the left column or, in single-pane mode, full
/// width; this module never positions itself.
pub const WIDTH: f32 = 440.0;
/// Root menu row height (egui `settings_panel_row`).
pub const PANEL_ROW_H: f32 = 56.0;
/// Mobile root menu row pitch: the frozen Android
/// settings frame stands its two-line rows 77.8 pt
/// apart at the 405 pt measure, icon glyph centred
/// 38.5 pt from the left edge and the text seat at
/// 78 pt, where the desktop panel stands 56 pt rows
/// with the text seat at 57 pt.
pub const MOBILE_PANEL_ROW_H: f32 = 78.0;
/// Mobile root icon seat width: with the 16 pt side
/// pad and the 16 pt gap the text seat lands on the
/// measured 78 pt and the 24 pt glyph centres on
/// 39 pt, the frame's 38.5 pt within half a point.
pub const MOBILE_ICON_SEAT: f32 = 46.0;
/// Mobile root icon glyph edge, the frame's roughly
/// 22 pt glyphs over the panel's 20 pt menu glyph.
pub const MOBILE_ICON_SIZE: f32 = 24.0;
/// Mobile root avatar disc diameter: the frozen
/// Android settings landing frame stands its disc
/// near 128 pt at the 405 pt measure, against the
/// desktop panel's third-of-panel 146.7 pt.
pub const MOBILE_ROOT_AVATAR_D: f32 = 128.0;
/// Mobile root name line height under the disc: the
/// frame's centred name stands near 24 pt type on a
/// 32 pt line, the username line under it at the
/// body2 measure.
pub const MOBILE_ROOT_NAME_H: f32 = 32.0;
/// Mobile root name lift over the disc spacer: the
/// frame's name ink top stands near 240 pt, 12 pt
/// over the seat the flow spacer alone gives it,
/// so the name line pulls up 26 pt over the spacer
/// and the username line stands 6 pt under it, its
/// ink top near the frame's 274.5 pt. The block
/// height and the row seats below never move.
pub const MOBILE_ROOT_NAME_LIFT: f32 = 26.0;
pub const MOBILE_ROOT_USERNAME_GAP: f32 = 6.0;
/// Mobile root doodle band height inside the account
/// block: the frame's doodle ground ends near
/// 166 pt from the top, below the disc centre and
/// above its bottom edge, so with the 64 pt header
/// carrying the band's first phase the block band
/// stands 102 pt and the two phases meet at the
/// header seam with no restart.
pub const MOBILE_ROOT_DOODLE_H: f32 = 102.0;
/// Mobile root disc top inside the account block:
/// the frame's disc top stands near 99.5 pt from the
/// top, just under the thought bubble (its bottom
/// near 98 pt) with the tail dots over the disc's
/// top edge, so the disc paints absolute at 35.5 pt
/// into the block and the bubble and its tail dots
/// paint over it. The flow keeps a disc-height
/// spacer so the name and the rows keep their
/// measured seats whatever the disc seat.
pub const MOBILE_ROOT_DISC_TOP: f32 = 35.5;
/// Mobile root thought bubble width cap: the frame's
/// bubble stands near 130 pt wide and ellipsizes a
/// longer About inside it, where the desktop panel
/// bubble stretches with its line.
pub const MOBILE_ROOT_BUBBLE_MAX_W: f32 = 132.0;
/// Mobile root thought bubble height, lift and text:
/// the frozen landing frame stands its pill near
/// 38 pt tall with its top near 62.5 pt and its
/// bottom near 100.5 pt, where the desktop pill
/// stands 34 pt from the block top at 64 pt. The
/// mobile pill lifts 1.5 pt over the block top and
/// the tail dot below it tucks 2.5 pt further so
/// the disc spacer, name and rows keep their seats.
/// Its line stands at the caption measure inside
/// 16 pt side pads, filling the 132 pt cap to the
/// frame's 100 pt ink width, where the desktop
/// body2 line inside 18 pt pads truncated short
/// and centred 3 pt left of the frame ink.
pub const MOBILE_ROOT_BUBBLE_H: f32 = 38.0;
pub const MOBILE_ROOT_BUBBLE_LIFT: f32 = 1.5;
/// Mobile root header glyph edge and seats: the
/// frame's back, search, QR and edit ink centres
/// stand near x 25.8, 275.6, 327.3 and 379.3 pt
/// and y 24 pt at the 405 pt measure, the ink near
/// 18 pt wide, so the glyphs stand 24 pt in their
/// 40 pt hit discs seated 5.8 pt from the edges
/// with an 11.6 pt gap between the trailing discs,
/// the QR disc centred between search and edit.
pub const MOBILE_ROOT_GLYPH: f32 = 24.0;
pub const MOBILE_ROOT_SEAT_EDGE: f32 = 5.8;
pub const MOBILE_ROOT_SEAT_GAP: f32 = 11.6;
/// Mobile root collapsed title seat: scrolled past
/// the account block, the frame's account name ink
/// starts near x 61.5 pt, so the title stands
/// 15.7 pt past the back disc's right edge
/// (5.8 pt edge seat plus the 40 pt disc).
pub const MOBILE_ROOT_TITLE_ML: f32 = 15.7;
/// Mobile drilled-page header height: the frozen
/// Android chat settings frame stands its divider
/// under the back row at 53.5 pt at the 405 pt
/// measure, the Archived page's mobile header
/// measure, where the desktop panel stands the
/// theme header measure. The root keeps its own
/// landing construction above.
pub const MOBILE_PAGE_HEADER_H: f32 = 53.5;
/// Mobile drilled-page back arrow ink seat and
/// width: the frame's arrow ink stands 18 pt
/// wide from x 17 pt to x 35 pt and 17.5 pt
/// tall from y 15.5 pt, the root header arrow's
/// own ink width, where the drilled seat
/// painted it 16.5 pt wide from x 17.5 pt and
/// a point short at the tip and the tail. The
/// title ink starts at x 56.5 pt, the seat
/// standing half a point left so the painted
/// ink lands on it.
pub const MOBILE_PAGE_BACK_INK_X: f32 = 17.0;
pub const MOBILE_PAGE_BACK_INK_W: f32 = 18.0;
pub const MOBILE_PAGE_TITLE_X: f32 = 55.5;
/// Mobile drilled-page back hit disc: the standing
/// 40 pt header disc, seated so its glyph ink
/// lands on the frame's seat above.
pub const MOBILE_PAGE_BACK_DISC: f32 = 40.0;

/// The mobile drilled-page back seat whole: the
/// glyph box that paints the arrow ink at its
/// measured width, the button's left seat that
/// rests that ink at its measured x inside the
/// hit disc, and the title gap past the button
/// that rests the title ink at its measured x.
/// One seam for the header painter and its test,
/// read off the asset's own ink bounds, the
/// Archived mobile header's construction.
fn mobile_page_back_seat() -> (f32, f32, f32) {
    let (min_x, _, max_x, _) =
        icons::ink_bounds(Icon::ArrowBack, false).expect("the back arrow ink bounds stand");
    let glyph = MOBILE_PAGE_BACK_INK_W * icons::VIEW_BOX / (max_x - min_x);
    let ink_left = glyph * min_x / icons::VIEW_BOX;
    let button_x = MOBILE_PAGE_BACK_INK_X - ink_left - (MOBILE_PAGE_BACK_DISC - glyph) / 2.0;
    let title_gap = MOBILE_PAGE_TITLE_X - button_x - MOBILE_PAGE_BACK_DISC;
    (glyph, button_x, title_gap)
}

/// The glyph box that paints `icon` at a measured ink
/// width: the frozen Android frames stand each mark's
/// ink at its own width inside the shared seat, and
/// the asset ink fractions differ per mark, so one
/// glyph edge for every mark left the root header and
/// row ink half a point to two points narrower than
/// the frame at the 405 pt measure (the back arrow
/// 15.5 pt against the frame's 18 pt, the chats mark
/// 21 pt against 23 pt). The drilled-page back seat
/// above already seats its ink this way; the root
/// header and rows now stand the same construction,
/// read off each asset's own ink bounds and optical
/// bump, centres unmoved. A mark with no measured
/// frame width keeps the standing glyph edge.
fn mobile_ink_glyph(icon: Icon, ink_w: f32) -> f32 {
    let (min_x, _, max_x, _) =
        icons::ink_bounds(icon, false).expect("the settings mark ink bounds stand");
    ink_w * icons::VIEW_BOX / ((max_x - min_x) * icon.optical())
}

/// Mobile root header ink widths off the landing and
/// scrolled frames: back 18 pt, search 19.5 pt, QR
/// 20 pt and edit 20 pt, centred on the seats above.
fn mobile_root_header_glyph(icon: Icon) -> f32 {
    let ink_w = match icon {
        Icon::ArrowBack => 18.0,
        Icon::Search => 19.5,
        Icon::QrCode | Icon::Edit => 20.0,
        _ => return MOBILE_ROOT_GLYPH,
    };
    mobile_ink_glyph(icon, ink_w)
}

/// Mobile root row ink widths off the landing and
/// scrolled frames, in row order: subscription 20.5 pt,
/// linked devices 21.5 pt, account 24.5 pt, privacy
/// 17.5 pt, lists 22 pt, chats 23 pt, appearance
/// 21.5 pt, broadcasts 22.5 pt, events 19.5 pt,
/// notifications 17.5 pt, storage 21.5 pt, parental
/// 17.5 pt, accessibility 19 pt and app language
/// 22 pt. Help and Advanced stand past the frames'
/// last rows and keep the standing glyph edge. The
/// lists mark is the WDS switch-account stacked card
/// the frame stands, not the contacts book, and the
/// broadcasts mark is the WDS broadcast message, the
/// bubble with its dot and sound arcs at the frame
/// width, not the doubled forum bubbles. The
/// subscription mark stands the diamond outline with
/// the filled star the frame centres in it, painted
/// over the diamond in the root row below.
/// Mobile root row glyph seat offsets off the frames:
/// the parental shield ink centres 1.5 pt over the
/// shared seat centre. Every other row mark, the
/// broadcast message whole included, keeps the seat.
fn mobile_root_row_glyph_offset(id: &str) -> (f32, f32) {
    match id {
        "settings-root-parental" => (0.0, -1.5),
        _ => (0.0, 0.0),
    }
}

fn mobile_root_row_glyph(icon: Icon) -> f32 {
    let ink_w = match icon {
        Icon::Diamond => 20.5,
        Icon::Devices | Icon::Palette | Icon::DataUsage => 21.5,
        Icon::Key => 24.5,
        Icon::Lock | Icon::Bell | Icon::ShieldPerson => 17.5,
        Icon::SwitchAccount | Icon::Language => 22.0,
        Icon::ChatLines => 23.0,
        Icon::BroadcastMessage => 22.5,
        Icon::CalendarMonth => 19.5,
        Icon::AccessibilityNew => 19.0,
        _ => return MOBILE_ICON_SIZE,
    };
    mobile_ink_glyph(icon, ink_w)
}

/// Mobile chat settings row ink widths off the
/// frozen chat settings frame: the default
/// reactions smiley ink stands 21.5 pt wide from
/// x 28 pt to x 49.5 pt, where the standing 24 pt
/// glyph edge painted it 20.5 pt wide and a point
/// high of the frame seat. The backup, transfer
/// and history marks stand past the frame scope
/// and keep the standing glyph edge.
fn mobile_chat_row_glyph(icon: Icon) -> f32 {
    let ink_w = match icon {
        Icon::Smile => 21.5,
        _ => return MOBILE_ICON_SIZE,
    };
    mobile_ink_glyph(icon, ink_w)
}

/// Mobile default reactions badge seat: the frame
/// stands a filled diamond badge with a star cut
/// out of it at the row's right edge, ink 17.5 pt
/// wide from x 366 pt to x 383.5 pt and 17.5 pt
/// tall from y 348.5 pt, the star ink near 7 pt
/// centred a point over the badge centre, where
/// the capture painted an outline heart of half
/// the frame ink. The diamond glyph's outer
/// contour alone at an 18 pt ink width, painted
/// solid with the filled star over its centre in
/// the panel ground, stands the badge: the whole
/// glyph paints its facet lines across the fill
/// and lands a fifth short of the frame ink, so
/// the silhouette is the frame construction, both
/// real registry outlines and no traced path.
/// The glyph box rests 0.9 pt short of
/// the trailing pad seat and 1.6 pt above the
/// title line, so the badge ink lands on the
/// frame seat beside the title ink.
pub const MOBILE_CHAT_BADGE_INK_W: f32 = 18.0;
pub const MOBILE_CHAT_BADGE_STAR_INK_W: f32 = 7.0;
pub const MOBILE_CHAT_BADGE_MR: f32 = 0.9;
pub const MOBILE_CHAT_BADGE_MT: f32 = -1.6;

/// Mobile switch thumb seat: the frame stands the
/// 26 pt thumb inside a 4.5 pt inset at either
/// end of the 56 by 34 track. The off track
/// carries its 2 pt outline inside that inset,
/// so its pad stands 2.5 pt, where the on track
/// has no outline and its pad stands the whole
/// 4.5 pt. One shared 2.5 pt pad rested the on
/// thumb and its check 2 pt right of the frame
/// seat, the media visibility and keep chats
/// archived discs closing 2.5 pt from the track
/// edge against the off thumb's 4.5 pt.
pub const MOBILE_SWITCH_THUMB: f32 = 26.0;
pub const MOBILE_SWITCH_THUMB_INSET: f32 = 4.5;
pub const MOBILE_SWITCH_OFF_BORDER: f32 = 2.0;

/// The switch track pad for a thumb state: the
/// inset whole while on, the inset less the
/// outline while off, so the thumb inset reads
/// 4.5 pt from either track edge.
fn mobile_switch_pad(on: bool) -> f32 {
    if on {
        MOBILE_SWITCH_THUMB_INSET
    } else {
        MOBILE_SWITCH_THUMB_INSET - MOBILE_SWITCH_OFF_BORDER
    }
}

/// Mobile root name chevron seat: the landing frame
/// stands the account switcher chevron ink 12 pt wide
/// from x 362 pt to 374 pt, centred near y 251 pt on
/// the name line, the long name truncating short of
/// it. The block below the 64 pt header carries the
/// chevron absolute at that centre, 37 pt in from the
/// right edge and 187 pt under the block top, and the
/// name line caps 120 pt short of the panel width so
/// its ink ends where the frame's ellipsis stands.
pub const MOBILE_ROOT_CHEVRON_INK_W: f32 = 12.0;
pub const MOBILE_ROOT_CHEVRON_RIGHT: f32 = 37.0;
pub const MOBILE_ROOT_CHEVRON_TOP: f32 = 187.0;
pub const MOBILE_ROOT_NAME_MAX_TRIM: f32 = 120.0;

/// Whether the panel paints the mobile construction
/// at the theme's list measure: below the native
/// panel width the panel is the portrait phone or a
/// yielded window, the chat list's own rule, so the
/// panels change construction at one width.
fn mobile_panel(theme: Theme) -> bool {
    crate::chat_list::mobile_panel_width(theme.layout.chat_list)
}

/// The root row measures for the panel's
/// construction: row height, icon seat width and
/// icon glyph edge, one seam for the root rows and
/// the sync-paused row standing on their axis.
fn root_row_measures(theme: Theme) -> (f32, f32, f32) {
    if mobile_panel(theme) {
        (MOBILE_PANEL_ROW_H, MOBILE_ICON_SEAT, MOBILE_ICON_SIZE)
    } else {
        (PANEL_ROW_H, 24.0, icons::SIZE_MENU)
    }
}
/// Minimum page row height; two-line rows grow past it.
pub const ROW_MIN_H: f32 = 52.0;
/// Mobile chat settings row floor and vertical
/// pad: the frozen frame's title-only rows stand
/// 65 pt at the 405 pt measure, a title with one
/// subtitle line 68.5 pt and a second subtitle
/// line 84 pt, the text seat at 78 pt behind
/// the 46 pt icon seat the root rows already
/// stand. The pad seats the title ink 20 pt into
/// the row and the switch top 4 pt above it, the
/// frame's top-seated trailing paint, where a
/// centred switch drifted 10 to 20 pt low on
/// the two-line rows. The trailing pad stands
/// 17.5 pt so the switch right edge rests on
/// the frame seat, 1.5 pt left of the seat the
/// symmetric side pad gave it, and the icon
/// group below the archived divider stands
/// 11.5 pt of group space over its first row,
/// the frame's measured gap where a plain row
/// pitch left the title 12 pt high. The icon
/// group below the font row stands 13.5 pt:
/// at 11.5 pt the default reactions, voice
/// transcripts and sticker suggestions titles
/// rested 1.5 to 2 pt high of the frame, the
/// smiley and star badge tops 2 pt high and
/// the sticker switch top 1 pt high, where
/// the enter, media and keep rows above and
/// below stood on their seats. The group
/// divider itself stands 9 pt under the row
/// above it, a half point rule: the taller
/// icon group gap carries the archived
/// divider back onto its frame seat at
/// 557.5 pt, and the divider under keep chats
/// archived lands on its frame seat at 694 pt
/// where it stood 2 pt low.
pub const MOBILE_CHAT_ROW_MIN_H: f32 = 65.0;
pub const MOBILE_CHAT_ROW_PAD_Y: f32 = 17.0;
pub const MOBILE_CHAT_TITLE_LH: f32 = 19.0;
pub const MOBILE_CHAT_SUBTITLE_LH: f32 = 15.5;
/// Mobile chat subtitle letter spacing: the frozen
/// frame's caption ink stands about a fifth narrower
/// than the bundled Roboto advances at the same 14 pt
/// size and ink height (the enter caption ink ends at
/// 286 pt from the 78 pt seat, where Roboto advances
/// run 257 pt wide into the 237.5 pt text column), so
/// the Indonesian caption wrapped to two lines and
/// pushed every later row about 15 pt under its frame
/// seat while the frame holds one line. Tightening
/// the advances by 0.7 pt per character keeps the
/// glyph height whole and lands every standing
/// caption on its frame line count in both locales:
/// enter one line, media, sticker and keep-archived
/// two. The desktop panel keeps the untracked measure.
pub const MOBILE_CHAT_SUBTITLE_TRACKING: f32 = -0.7;
pub const MOBILE_CHAT_TRAILING_PAD: f32 = 17.5;
pub const MOBILE_CHAT_GROUP_GAP: f32 = 11.5;
pub const MOBILE_CHAT_ICON_GROUP_GAP: f32 = 13.5;
pub const MOBILE_CHAT_DIVIDER_GAP: f32 = 9.0;
pub const MOBILE_CHAT_DIVIDER_H: f32 = 0.5;
/// Corner radius slider floor, step and ceiling (egui custom
/// theme: 0.25 to 2.0 in 0.05 steps, 1.0 is native).
pub const RADIUS_MIN: f32 = 0.25;
/// Radius slider snap step.
pub const RADIUS_STEP: f32 = 0.05;
/// Corner radius slider ceiling.
pub const RADIUS_MAX: f32 = 2.0;
/// Shortest app lock PIN the setup accepts (egui app lock).
pub const PIN_MIN_DIGITS: usize = 4;
/// Longest PIN entry the dial counts before ignoring taps.
pub const PIN_MAX_DIGITS: usize = crate::app_lock::MAX_PIN_LEN;

/// One deep-settings string in `locale`: the i18n catalog
/// first, then the source-locale wording the paint carried
/// before the catalog grew the key, the shell's
/// `label(key, fallback)` pattern. Every user-facing literal
/// on these pages resolves through here, so a missing key
/// degrades to the exact English paint, never a raw key.
#[must_use]
pub fn label(key: &'static str, fallback: &'static str, locale: Locale) -> &'static str {
    i18n::try_t(key, locale).unwrap_or(fallback)
}

/// One keyboard focus stop a settings page paints: a
/// row, a person row, the dictionary field, or one
/// stop for a whole segmented group. The shell focus
/// registry walks these in painted order; Enter and
/// Space dispatch `action`, and a segment group's
/// arrow keys dispatch the neighbouring segment.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsFocusStop {
    /// Stable stop id, the element's own id key,
    /// interned so the shell registry registers the
    /// stop by sharing its allocation instead of
    /// cloning the string each frame.
    pub id: std::rc::Rc<str>,
    /// Accessible name for the registry, interned
    /// the same way.
    pub label: std::rc::Rc<str>,
    /// The accessible button wording the paint
    /// stamps, the label in the shared form gpui
    /// owns, built only where a row stamps it and
    /// then once where that stop interns or its
    /// words move, so a replay clones it by
    /// refcount instead of building its string from
    /// the joined label the registry holds. A stop
    /// no row stamps carries none and converts
    /// nothing.
    pub word: Option<SharedString>,
    /// What Enter and Space dispatch.
    pub action: SettingsAction,
    /// Segment group facts, when this stop is one.
    pub segment: Option<SegmentFocus>,
}

/// The widest segmented group the paint names:
/// the render scale group's six seats. Every
/// caller stands a fixed stack array at or under
/// this width, so the registry copy stands inline
/// with the stop instead of collecting a list.
pub const SEGMENT_ACTIONS_MAX: usize = 6;

/// A segmented group's keyboard facts: every
/// segment's action in painted order and which one
/// stands selected. The group is one Tab stop; the
/// arrows move selection and the ring follows the
/// selected segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentFocus {
    /// Each segment's action, painted order, inline
    /// in the stop; seats past `count` stand unread.
    actions: [SettingsAction; SEGMENT_ACTIONS_MAX],
    /// How many seats stand painted.
    count: usize,
    /// The selected segment's index.
    pub selected: usize,
}

impl SegmentFocus {
    /// The painted actions in order, read off the
    /// inline seats with no list behind them.
    #[must_use]
    pub fn actions(&self) -> &[SettingsAction] {
        &self.actions[..self.count]
    }

    /// One group from its painted actions, copied
    /// into the inline seats; a wider list than the
    /// paint ever names keeps its first seats.
    #[must_use]
    pub fn new(actions: &[SettingsAction], selected: usize) -> Self {
        let count = actions.len().min(SEGMENT_ACTIONS_MAX);
        let mut seats = [SettingsAction::Back; SEGMENT_ACTIONS_MAX];
        seats[..count].copy_from_slice(&actions[..count]);
        Self { actions: seats, count, selected }
    }
}

impl SettingsFocusStop {
    /// One stop whole: the interned id and label
    /// the registry shares, with no shared paint
    /// wording converted until a row stamps it
    /// through the collector.
    #[must_use]
    pub fn new(
        id: std::rc::Rc<str>,
        label: std::rc::Rc<str>,
        action: SettingsAction,
        segment: Option<SegmentFocus>,
    ) -> Self {
        Self { word: None, id, label, action, segment }
    }

    /// The action an arrow key dispatches from this
    /// stop, wrapping at both ends; `None` for a plain
    /// row or a non-arrow key.
    #[must_use]
    pub fn arrow_action(&self, key: &str) -> Option<SettingsAction> {
        let segment = self.segment.as_ref()?;
        let target = segment_arrow_target(key, segment.selected, segment.actions().len())?;
        segment.actions().get(target).copied()
    }
}

thread_local! {
    /// The next registry version stamp this thread
    /// hands out, advancing on every stamp so no
    /// two stop sequences a thread settles,
    /// replaces or clears share a version short of
    /// the counter wrapping whole.
    static STOPS_VERSION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// One fresh registry version stamp, unique to
/// the stop sequence it names on this thread.
fn next_stops_version() -> u64 {
    STOPS_VERSION.with(|cell| {
        let version = cell.get().wrapping_add(1);
        cell.set(version);
        version
    })
}

/// One surface's standing focus stops whole, the
/// stops in painted order under the version stamp
/// naming that exact sequence. The stops stand
/// private behind a read-only slice, so the only
/// ways they change are the collector settling a
/// fresh sequence, a clear and a same-length
/// replace, and each of those stamps a fresh
/// version no earlier sequence on the thread
/// carries and maintains the cache entry standing
/// for the buffer behind it, a replace reseating
/// the one index it names, behind standing
/// duplicates sharing a seat included, and a
/// change landing while the cache stands
/// borrowed standing owed beside it for the
/// next read to reseat there: a cache entry
/// stamped with the standing version therefore
/// seats
/// exactly the stops standing now, however the
/// buffer was reused since, a hit under the stamp
/// a replace just seated leaves the entry stamped
/// with that sequence whole, and a literal
/// standing nowhere behind that hit answers none
/// off the probe alone with no walk over the
/// standing seats whole, while a replace naming
/// that same literal answers its standing
/// allocation direct instead of the nowhere the
/// earlier version stood under.
#[derive(Debug)]
pub struct SettingsFocusStops {
    stops: Vec<SettingsFocusStop>,
    version: u64,
}

impl SettingsFocusStops {
    /// One registry over `stops` whole, stamped
    /// fresh: a sequence built outside the
    /// collector refreshes any cache entry a
    /// dropped sequence left standing for its
    /// buffer and takes the fresh stamp there, so
    /// its first read answers off seats naming
    /// these stops, never a seat another sequence
    /// left in that buffer.
    #[must_use]
    pub fn new(stops: Vec<SettingsFocusStop>) -> Self {
        let version = next_stops_version();
        if !stops.is_empty() {
            maintain_focus_cache(&stops, stops.as_ptr() as usize, version, None);
        }
        Self { stops, version }
    }

    /// Drop every standing stop, restamping the
    /// emptied registry and clearing the cache
    /// entry standing for its buffer behind it,
    /// so no seat over the dropped stops answers
    /// for it.
    pub fn clear(&mut self) {
        let buffer = self.stops.as_ptr() as usize;
        let stood = !self.stops.is_empty();
        self.stops.clear();
        self.version = next_stops_version();
        if stood {
            maintain_focus_cache(&self.stops, buffer, self.version, None);
        }
    }

    /// Seat `stop` at `index` in place of the
    /// stop standing there, the registry length
    /// standing whole and its version restamped,
    /// reseating that one index in the cache entry
    /// standing for the buffer, behind standing
    /// duplicates sharing a seat included, or
    /// standing owed beside a borrowed cache for
    /// the next read to reseat there, so a literal
    /// the replaced-in stop names answers its
    /// standing
    /// allocation direct, a hit on another literal
    /// first leaves the entry stamped with this
    /// sequence whole, and a nowhere behind that
    /// hit probes alone instead of validating the
    /// standing seats whole by pointer.
    pub fn replace(&mut self, index: usize, stop: SettingsFocusStop) {
        let buffer = self.stops.as_ptr() as usize;
        let replaced_version = self.version;
        self.stops[index] = stop;
        self.version = next_stops_version();
        maintain_focus_cache(
            &self.stops,
            buffer,
            self.version,
            Some((index, replaced_version)),
        );
    }

    /// The standing buffer capacity, the spare
    /// the next collection of this surface paints
    /// into at the size it sized.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.stops.capacity()
    }
}

impl Default for SettingsFocusStops {
    /// The empty registry, standing under no
    /// stamp a settled sequence carries.
    fn default() -> Self {
        Self { stops: Vec::new(), version: 0 }
    }
}

impl std::ops::Deref for SettingsFocusStops {
    type Target = [SettingsFocusStop];

    fn deref(&self) -> &Self::Target {
        &self.stops
    }
}

/// One settings paint's focus-stop collection: the
/// stops it registers in painted order and the
/// previous frame's stops standing behind them. An
/// admitted stop the standing registry already names
/// keeps that stop's interned id, and its label too
/// while the words stand unchanged, so a replayed
/// page copies no id or label into fresh registry
/// allocations. One index over the standing ids
/// answers each stop direct by its whole id, in
/// whatever order the paint names it, so a stop on
/// its first frame, a page step and a stop behind
/// one the paint just landed share the standing
/// pair behind them with no forward scan spending
/// itself to the standing end and no fresh intern
/// for a stop already standing, and the same index
/// answers the dedup guard, a stop already admitted
/// this collection standing apart from one only
/// standing behind it, so the one hash read
/// answers the record behind it into the slot it
/// probed and a duplicate and a collision between
/// two different ids are told apart by the whole
/// ids exactly as the plain walk did. The ring a literal landing
/// already allocated rides in beside the standing
/// stops, so the stop that landing names shares
/// that allocation on its first paint instead of
/// interning a second copy. The index and the spare
/// fresh buffer stand per surface between
/// collections, keyed by the standing buffer alone
/// they answer for, so an About collection leaves
/// the largest settings buffer and index standing
/// whole, a surface cleared while closed takes its
/// own pair back whole on reopen, and the next
/// settings collection grows neither.
struct FocusCollect {
    fresh: Vec<SettingsFocusStop>,
    standing: Vec<SettingsFocusStop>,
    index: StopIndex,
    ring: Option<std::rc::Rc<str>>,
    /// Whether the index seats stand validated
    /// against the standing stops this collection,
    /// settled, maintained behind a replace or
    /// refreshed whole: a replay of standing hits
    /// pays no validation, an owed maintenance
    /// behind a cache standing borrowed while the
    /// sequence changed reseating its one index
    /// where the collection takes the entry, and
    /// only seats left under another stamp with no
    /// owed note chained on it validate by pointer
    /// once at the first stop standing
    /// nowhere, or a seat naming another stop,
    /// refreshing the index whole only where they
    /// stand stale.
    validated: bool,
}

/// Where one id stands in the index: behind the
/// paint in the standing stops, or already admitted
/// into the fresh stops this collection.
#[derive(Clone, Copy)]
enum Seat {
    Standing(usize),
    Fresh(usize),
}

/// The one hash a stop id seats under, read over
/// its spelling parts in order as one byte stream
/// in eight byte chunks, a four, two and one byte
/// tail behind them, each chunk folding by one
/// rotate, xor and multiply instead of a multiply
/// per byte whole, the whole length folding first
/// so a spelling standing apart on its length
/// alone seats apart. The chunk stream crosses
/// part boundaries whole, so an indexed id hashes
/// its prefix, dash and digits direct with no
/// spelled string built ahead of the guard and
/// seats under the same hash its spelled form
/// names, and the same hash answers the index
/// read and the record behind it, a murmur final
/// mix standing behind the fold so sequential
/// ids sharing one prefix scatter over the home
/// slots instead of gathering where their last
/// digits left the fold's low bits. Equality never
/// rests on the hash alone, a hit reading the
/// seated id whole before a duplicate answers,
/// so a set of ids crafted onto one folded home,
/// a full hash shared included, still probes that
/// one sequence. The fold stands deterministic
/// across frames, which the standing seats rely
/// on.
fn hash_id_parts(parts: &[&str]) -> u64 {
    fn add(hash: u64, value: u64) -> u64 {
        (hash.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95)
    }
    let total = parts.iter().fold(0usize, |sum, part| sum + part.len());
    let mut hash = add(0, total as u64);
    let mut pending = [0u8; 8];
    let mut pending_len = 0usize;
    for part in parts {
        let mut rest = part.as_bytes();
        if pending_len > 0 {
            let take = (8 - pending_len).min(rest.len());
            pending[pending_len..pending_len + take].copy_from_slice(&rest[..take]);
            pending_len += take;
            rest = &rest[take..];
            if pending_len == 8 {
                hash = add(hash, u64::from_le_bytes(pending));
                pending_len = 0;
            }
        }
        while let Some((chunk, tail)) = rest.split_first_chunk::<8>() {
            hash = add(hash, u64::from_le_bytes(*chunk));
            rest = tail;
        }
        if !rest.is_empty() {
            pending[..rest.len()].copy_from_slice(rest);
            pending_len = rest.len();
        }
    }
    let mut rest = &pending[..pending_len];
    if let Some((chunk, tail)) = rest.split_first_chunk::<4>() {
        hash = add(hash, u64::from(u32::from_le_bytes(*chunk)));
        rest = tail;
    }
    if let Some((chunk, tail)) = rest.split_first_chunk::<2>() {
        hash = add(hash, u64::from(u16::from_le_bytes(*chunk)));
        rest = tail;
    }
    if let Some((&byte, _)) = rest.split_first() {
        hash = add(hash, u64::from(byte));
    }
    // The murmur final mix, the same finish the
    // tray key hasher stands behind its fold:
    // every output bit answers on every folded
    // bit, so sequential ids sharing one prefix
    // scatter over the home slots instead of
    // gathering where their last digits left
    // the fold's low bits.
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    hash ^ (hash >> 33)
}

/// The hash of one whole stop id spelling.
fn hash_id(id: &str) -> u64 {
    hash_id_parts(&[id])
}

/// One seated id in the index: its hash, kept so a
/// rebuild reseats it with no id hashed again, the
/// interned allocation the stop shares, where the
/// stop stands, and the collection generation that
/// admitted it. A seat from an older generation
/// than the standing one is stale: the paint
/// dropped that stop, and its slot stands for the
/// next id probing past it to reuse.
struct StopSlot {
    hash: u64,
    id: std::rc::Rc<str>,
    index: usize,
    generation: u64,
    /// How many standing stops name this seat
    /// while it stands standing, one for a seat
    /// no duplicate shares and more where
    /// standing duplicates share it, so a replace
    /// behind those duplicates retires or reseats
    /// its one share with no refresh whole and
    /// no count over the standing seats. A fresh
    /// or stale seat stands at one, the share it
    /// takes where it stands again.
    shares: usize,
    /// The standing indices past the first that
    /// share this seat, in standing order, boxed
    /// only where duplicates stand so a seat no
    /// duplicate shares carries no list beside
    /// it: a replace behind the head share reads
    /// the next share off this list direct
    /// instead of scanning the standing slot
    /// list whole for it, the head leaving and a
    /// new head landing at the front alone with
    /// no share behind either memmoving whole,
    /// a share landing between standing shares
    /// shifting the shorter side alone, and a
    /// replace behind a later share leaves the
    /// list naming the shares left standing
    /// exact.
    extra_shares: Option<Box<std::collections::VecDeque<usize>>>,
}

/// One probe of the index under a hash already
/// read: the slot naming that id where one
/// stands, and the slot its record seats in, the
/// same slot on a hit and the first stale or
/// empty slot the probe passed on a miss, so the
/// record behind the read hashes and probes
/// nothing again.
#[derive(Clone, Copy)]
struct Probe {
    slot: Option<usize>,
    insert_at: usize,
}

/// The index over one surface's stop ids: each id
/// seats under its one hash, the standing seat
/// answering a replay, a page step and a literal
/// landing, the fresh seat answering the dedup
/// guard the same way, and the record seating
/// into the slot that read already probed. The
/// table stands in the per-surface cache between
/// collections at the capacity its surface sized,
/// the settings index and the About index apart,
/// so neither collection clears or shrinks the
/// other. Settling a collection advances the
/// generation alone: the fresh seats stand as the
/// standing seats behind it and the seats the
/// paint dropped stand stale in place, read by
/// no settle walk, their slots reused by the ids
/// probing past them and compacted away only
/// where they would grow the table.
#[derive(Default)]
struct StopIndex {
    slots: Vec<Option<StopSlot>>,
    occupied: usize,
    generation: u64,
    version: u64,
    standing_slots: Vec<usize>,
    admitted_slots: Vec<usize>,
    /// How many standing seats duplicates share,
    /// read beside each seat's share count where
    /// a replace behind standing duplicates
    /// removes or lands a share, standing exact
    /// behind that replace with no count over
    /// the standing seats whole: a standing seat
    /// names its stop alone only while no
    /// duplicate stands, and a shared seat names
    /// its first share while the rest stand
    /// beside it in the standing slot list.
    duplicate_seats: usize,
    /// How many occupied seats stand stale
    /// behind a settle or a retired share, read
    /// where a record or a reseat past the load
    /// line would compact: with no stale seat
    /// standing the compaction drops nothing and
    /// rebuilds the live seats whole ahead of
    /// the growth behind it, so the growth
    /// stands direct there and the compaction
    /// pays only where stale seats leave whole.
    stale_seats: usize,
}

impl StopIndex {
    /// The table capacity its surface sized.
    #[cfg(test)]
    fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// The generation a stop admitted now seats
    /// under, one ahead of the standing seats.
    fn fresh_generation(&self) -> u64 {
        self.generation.wrapping_add(1)
    }

    /// Where one slot stands now: standing behind
    /// the paint, fresh this collection, or stale
    /// behind a settle that dropped it.
    fn classify(&self, slot: &StopSlot) -> Option<Seat> {
        if slot.generation == self.generation {
            Some(Seat::Standing(slot.index))
        } else if slot.generation == self.fresh_generation() {
            Some(Seat::Fresh(slot.index))
        } else {
            None
        }
    }

    /// Probe the table under `hash`, read once by
    /// the caller, telling a duplicate and a
    /// collision between two different ids apart
    /// by the whole ids `eq` names. The probe
    /// walks past stale seats to the first empty
    /// slot before answering a miss, so an id
    /// standing behind a stale seat still hits,
    /// and remembers that stale seat for the
    /// record to reuse.
    fn probe(&self, hash: u64, eq: impl Fn(&str) -> bool) -> Probe {
        if self.slots.is_empty() {
            return Probe { slot: None, insert_at: 0 };
        }
        let mask = self.slots.len() - 1;
        let fresh = self.fresh_generation();
        let mut at = (hash as usize) & mask;
        let mut step = 1usize;
        let mut stale = None;
        for _ in 0..=mask {
            match &self.slots[at] {
                None => return Probe { slot: None, insert_at: stale.unwrap_or(at) },
                Some(slot) if slot.hash == hash && eq(&slot.id) => {
                    return Probe { slot: Some(at), insert_at: at };
                }
                Some(slot)
                    if slot.generation != self.generation
                        && slot.generation != fresh
                        && stale.is_none() =>
                {
                    stale = Some(at);
                }
                Some(_) => {}
            }
            at = (at + step) & mask;
            step += 1;
        }
        Probe { slot: None, insert_at: stale.unwrap_or(usize::MAX) }
    }

    /// The seat `id` stands at, or none where it
    /// stands nowhere or only stale behind a
    /// settle that dropped it.
    #[cfg(test)]
    fn seat(&self, id: &str) -> Option<Seat> {
        let probe = self.probe(hash_id(id), |seated| seated == id);
        probe
            .slot
            .and_then(|at| self.slots[at].as_ref())
            .and_then(|slot| self.classify(slot))
    }

    /// Reseat the standing and admitted slot lists
    /// over the table standing now through the
    /// seat remap a rebuild read, each list
    /// naming its seats in stop order, a seat
    /// standing duplicates share naming that one
    /// seat at each of their indices whole
    /// instead of the first of them alone.
    fn reseat_lists(&mut self, remap: &[usize]) {
        for list in [&mut self.standing_slots, &mut self.admitted_slots] {
            for seat in list.iter_mut() {
                *seat = remap.get(*seat).copied().unwrap_or(usize::MAX);
            }
        }
    }

    /// Rebuild the table at `capacity` seats,
    /// reseating every kept slot under its stored
    /// hash with no id hashed again, the stale
    /// seats leaving whole where `live_only`
    /// names the compaction.
    fn rebuild(&mut self, capacity: usize, live_only: bool) {
        let old = std::mem::take(&mut self.slots);
        let mut slots: Vec<Option<StopSlot>> = (0..capacity).map(|_| None).collect();
        let mut remap = vec![usize::MAX; old.len()];
        let mask = capacity - 1;
        let mut occupied = 0;
        for (old_at, slot) in old.into_iter().enumerate() {
            let Some(slot) = slot else {
                continue;
            };
            if live_only && self.classify(&slot).is_none() {
                continue;
            }
            let mut at = (slot.hash as usize) & mask;
            let mut step = 1usize;
            while slots[at].is_some() {
                at = (at + step) & mask;
                step += 1;
            }
            remap[old_at] = at;
            slots[at] = Some(slot);
            occupied += 1;
        }
        self.slots = slots;
        self.occupied = occupied;
        if live_only {
            self.stale_seats = 0;
        }
        self.version = self.version.wrapping_add(1);
        self.reseat_lists(&remap);
    }

    /// Drop the stale seats whole at the standing
    /// capacity, where they would otherwise grow
    /// the table past the stops standing now.
    fn compact(&mut self) {
        if !self.slots.is_empty() {
            let capacity = self.slots.len();
            self.rebuild(capacity, true);
        }
    }

    /// Size the table for `entries` seats at
    /// three-quarter load ahead of the collection
    /// that records them, growing only where the
    /// standing capacity falls short.
    fn ensure_capacity(&mut self, entries: usize) {
        let needed = entries
            .saturating_mul(4)
            .div_ceil(3)
            .max(8)
            .next_power_of_two();
        if self.slots.len() < needed {
            self.rebuild(needed, false);
        }
    }

    /// Reserve room for `stops` seats: where the
    /// standing capacity falls short, the stale
    /// seats compact away before the table grows,
    /// so a page standing at its standing size
    /// grows neither and churns no rehash behind
    /// the reserve.
    fn reserve(&mut self, stops: usize) {
        if self.slots.len() < stops.saturating_mul(4).div_ceil(3).max(8) {
            if self.occupied > stops && self.stale_seats > 0 {
                self.compact();
            }
            self.ensure_capacity(stops);
        }
    }

    /// Whether seating a miss at its probed slot
    /// stands past the three-quarter load line,
    /// the one read the record and the reseat
    /// share behind their probes.
    fn past_load(&self, probe: Probe) -> bool {
        probe.slot.is_none()
            && self
                .slots
                .get(probe.insert_at)
                .is_none_or(|slot| slot.is_none())
            && (self.occupied + 1).saturating_mul(4) > self.slots.len().saturating_mul(3)
    }

    /// Record the fresh stop at `index` into the
    /// slot its read probed under `hash`, hashing
    /// and probing nothing again where the table
    /// stands as that read left it. A table moved
    /// behind the read, by a rebuild the label or
    /// segment read triggered through a nested
    /// registration, reprobes under the stored
    /// hash alone. A standing or stale seat naming
    /// the id keeps its interned allocation whole;
    /// a stale seat naming another id seats the
    /// fresh allocation in its place.
    fn record_at(
        &mut self,
        probe: Probe,
        version: u64,
        hash: u64,
        id: std::rc::Rc<str>,
        index: usize,
        eq: impl Fn(&str) -> bool,
    ) {
        let hint_stands = version == self.version
            && probe.insert_at < self.slots.len()
            && match &self.slots[probe.insert_at] {
                None => probe.slot.is_none(),
                Some(slot) => {
                    (slot.hash == hash && eq(&slot.id))
                        || (probe.slot.is_none() && self.classify(slot).is_none())
                }
            };
        let mut probe = if hint_stands {
            probe
        } else {
            self.probe(hash, &eq)
        };
        if self.past_load(probe) && self.stale_seats > 0 {
            // The table stands full of seats the
            // paint dropped: compact them away at
            // the standing capacity before growing,
            // and grow only where the live seats
            // themselves outgrow it. With no stale
            // seat standing the compaction drops
            // nothing, so the growth stands direct
            // behind the load line there.
            self.compact();
            probe = self.probe(hash, &eq);
        }
        if self.past_load(probe) {
            self.ensure_capacity(self.occupied + 1);
            probe = self.probe(hash, &eq);
        }
        let at = probe.insert_at;
        if self
            .slots
            .get(at)
            .and_then(|slot| slot.as_ref())
            .is_some_and(|slot| self.classify(slot).is_none())
        {
            self.stale_seats = self.stale_seats.saturating_sub(1);
        }
        let replace = match &self.slots[at] {
            Some(slot) => slot.hash != hash || !eq(&slot.id),
            None => false,
        };
        let fresh = self.fresh_generation();
        if self.slots[at].is_some() {
            let slot = self.slots[at].as_mut().expect("the seat stands");
            if replace {
                slot.hash = hash;
                slot.id = id;
            }
            slot.index = index;
            slot.generation = fresh;
            slot.shares = 1;
            slot.extra_shares = None;
        } else {
            self.slots[at] = Some(StopSlot {
                hash,
                id,
                index,
                generation: fresh,
                shares: 1,
                extra_shares: None,
            });
            self.occupied += 1;
        }
        self.admitted_slots.push(at);
    }

    /// Record the fresh stop at `index` under its
    /// interned id, the key sharing that
    /// allocation by refcount. The paint records
    /// through `record_at` under the hash its read
    /// already paid; this whole-id form stands for
    /// the tests alone.
    #[cfg(test)]
    fn record(&mut self, id: std::rc::Rc<str>, index: usize) {
        let hash = hash_id(&id);
        let probe = self.probe(hash, |seated| seated == &*id);
        let key = id.clone();
        self.record_at(probe, self.version, hash, id, index, move |seated| {
            seated == &*key
        });
    }

    /// Settle the index at a collection's end by
    /// advancing the generation alone, reading no
    /// entry whole: the fresh seats become the
    /// standing seats the next collection and a
    /// literal landing read, the seats the paint
    /// dropped stand stale in place for the ids
    /// probing past them to reuse, and the
    /// admitted slot list stands as the standing
    /// list the next validation reads by pointer.
    fn settle(&mut self) {
        self.generation = self.fresh_generation();
        self.version = self.version.wrapping_add(1);
        std::mem::swap(&mut self.standing_slots, &mut self.admitted_slots);
        self.admitted_slots.clear();
        // The fresh stops stand deduplicated by
        // the guard that admitted them, so no two
        // standing stops share a seat behind the
        // settle, and every occupied seat the
        // paint did not admit again stands stale
        // behind it for the compaction read.
        self.duplicate_seats = 0;
        self.stale_seats = self.occupied.saturating_sub(self.standing_slots.len());
    }

    /// One index built over `standing` whole, for
    /// a registry no collection indexed yet.
    fn over(standing: &[SettingsFocusStop]) -> Self {
        let mut index = Self::default();
        index.refresh(standing, &[]);
        index
    }

    /// Whether the standing seats name `standing`
    /// whole, read by allocation pointer and seat
    /// alone with no id hashed or compared: a
    /// same-length replace, a reorder or a refill
    /// under the standing buffer stands apart from
    /// the stops the seats were settled over.
    fn matches_standing(&self, standing: &[SettingsFocusStop]) -> bool {
        self.standing_slots.len() == standing.len()
            && self
                .standing_slots
                .iter()
                .zip(standing)
                .enumerate()
                .all(|(index, (&at, stop))| {
                    self.slots
                        .get(at)
                        .and_then(|slot| slot.as_ref())
                        .is_some_and(|slot| {
                            slot.generation == self.generation
                                && ((slot.index == index
                                    && std::rc::Rc::ptr_eq(&slot.id, &stop.id))
                                    || (slot.shares > 1
                                        && slot.index < index
                                        && &*slot.id == &*stop.id))
                        })
                })
    }

    /// Reseat the index over `standing` whole in
    /// place, preserving the fresh stops already
    /// admitted this collection behind it, the
    /// table keeping the capacity its surface
    /// sized: a standing buffer cleared and
    /// refilled, replaced at the same length, or
    /// standing again under other stops answers
    /// its seats from the stops it names now, and
    /// the refresh itself grows nothing the
    /// standing capacity already holds.
    fn refresh(&mut self, standing: &[SettingsFocusStop], fresh: &[SettingsFocusStop]) {
        for slot in &mut self.slots {
            *slot = None;
        }
        self.occupied = 0;
        self.version = self.version.wrapping_add(1);
        self.standing_slots.clear();
        self.admitted_slots.clear();
        self.duplicate_seats = 0;
        self.stale_seats = 0;
        self.ensure_capacity(standing.len() + fresh.len());
        for (index, stop) in standing.iter().enumerate() {
            let hash = hash_id(&stop.id);
            let probe = self.probe(hash, |seated| seated == &*stop.id);
            if let Some(at) = probe.slot {
                // A second standing stop naming a
                // seated id shares its seat, which
                // then names no stop alone, its
                // share count and the duplicate seat
                // count standing beside it for a
                // replace behind the duplicates.
                if let Some(slot) = &mut self.slots[at] {
                    slot.shares += 1;
                    if slot.shares == 2 {
                        self.duplicate_seats += 1;
                    }
                    slot.extra_shares
                        .get_or_insert_with(|| Box::new(std::collections::VecDeque::new()))
                        .push_back(index);
                }
                self.standing_slots.push(at);
                continue;
            }
            let at = probe.insert_at;
            self.slots[at] = Some(StopSlot {
                hash,
                id: stop.id.clone(),
                index,
                generation: self.generation,
                shares: 1,
                extra_shares: None,
            });
            self.occupied += 1;
            self.standing_slots.push(at);
        }
        for (index, stop) in fresh.iter().enumerate() {
            let hash = hash_id(&stop.id);
            let probe = self.probe(hash, |seated| seated == &*stop.id);
            if let Some(at) = probe.slot {
                let fresh = self.fresh_generation();
                if let Some(slot) = &mut self.slots[at] {
                    slot.id = stop.id.clone();
                    slot.index = index;
                    slot.generation = fresh;
                    slot.shares = 1;
                    slot.extra_shares = None;
                }
                self.admitted_slots.push(at);
                continue;
            }
            let at = probe.insert_at;
            self.slots[at] = Some(StopSlot {
                hash,
                id: stop.id.clone(),
                index,
                generation: self.fresh_generation(),
                shares: 1,
                extra_shares: None,
            });
            self.occupied += 1;
            self.admitted_slots.push(at);
        }
    }

    /// Remove the one standing share `index`
    /// held at `old_at` behind a replace, the
    /// seat retiring whole where that share stood
    /// alone and standing for its remaining
    /// duplicates where it did not, the next of
    /// them naming the seat where the replaced
    /// index named it first, read off the seat's
    /// own share list direct instead of scanning
    /// the standing slot list whole for it, and
    /// the duplicate seat and stale seat counts
    /// standing exact behind the removal with no
    /// refresh whole.
    fn remove_standing_share(
        &mut self,
        index: usize,
        old_at: usize,
        standing: &[SettingsFocusStop],
    ) {
        if let Some(old) = &mut self.slots[old_at] {
            if old.shares > 1 {
                if old.shares == 2 {
                    self.duplicate_seats = self.duplicate_seats.saturating_sub(1);
                }
                old.shares -= 1;
                if old.index == index {
                    let next = match &mut old.extra_shares {
                        Some(extra) => extra.pop_front(),
                        _ => None,
                    };
                    if let Some(next) = next {
                        old.index = next;
                        if let Some(stop) = standing.get(next) {
                            old.id = stop.id.clone();
                        }
                    }
                } else if let Some(extra) = &mut old.extra_shares {
                    if let Some(at) = extra.iter().position(|&share| share == index) {
                        let _ = extra.remove(at);
                    }
                }
                if old
                    .extra_shares
                    .as_ref()
                    .is_some_and(|extra| extra.is_empty())
                {
                    old.extra_shares = None;
                }
            } else {
                old.generation = self.generation.wrapping_sub(1);
                old.shares = 1;
                old.extra_shares = None;
                self.stale_seats += 1;
            }
        }
    }

    /// Reseat the one standing index a replace
    /// named over the stops standing now, removing
    /// the one share its predecessor held, alone
    /// or behind standing duplicates sharing its
    /// seat, and seating the replaced-in id under
    /// its one hash, a stale seat naming it or
    /// standing first on its probe reused whole,
    /// and a duplicate the replace lands sharing
    /// the seat the stop it names already holds,
    /// the first of them naming that seat as a
    /// refresh seats it, each seat's share count
    /// and the duplicate seat count standing exact
    /// behind it so a replace behind standing
    /// duplicates reseats its one index alone
    /// instead of refreshing the index whole over
    /// the stops standing, fresh stops admitted
    /// beside the standing ones standing whole
    /// behind it where neither the replaced seat
    /// nor the replaced-in id names one of them.
    /// Answers whether the reseat stood: a seat
    /// list naming another length, a replaced
    /// seat a fresh stop already took, or a
    /// replaced-in id a fresh stop already names
    /// leave the index for the caller to refresh
    /// whole instead, so no seat another stop
    /// still names retires under it.
    fn reseat_standing(&mut self, index: usize, standing: &[SettingsFocusStop]) -> bool {
        if self.standing_slots.len() != standing.len() {
            return false;
        }
        let Some(stop) = standing.get(index) else {
            return false;
        };
        let old_at = self.standing_slots[index];
        let old_stands = self
            .slots
            .get(old_at)
            .and_then(|slot| slot.as_ref())
            .is_some_and(|slot| {
                slot.generation == self.generation
                    && slot.shares >= 1
                    && (slot.index == index || (slot.shares > 1 && slot.index < index))
            });
        if !old_stands {
            return false;
        }
        if self.slots[old_at]
            .as_ref()
            .is_some_and(|slot| &*slot.id == &*stop.id)
        {
            // The replace names the id standing
            // there already, alone or behind
            // duplicates sharing its seat: the
            // seat takes that allocation whole
            // where this index names it first and
            // stands for the first share where it
            // does not, with no hash or probe
            // spent naming the seat it stands on.
            if self.slots[old_at]
                .as_ref()
                .is_some_and(|slot| slot.index == index)
            {
                if let Some(slot) = &mut self.slots[old_at] {
                    slot.id = stop.id.clone();
                }
            }
            return true;
        }
        let hash = hash_id(&stop.id);
        let probe = self.probe(hash, |seated| seated == &*stop.id);
        let seat = probe.slot.and_then(|at| {
            self.slots
                .get(at)
                .and_then(|slot| slot.as_ref())
                .map(|slot| self.classify(slot))
        });
        if matches!(seat, Some(Some(Seat::Fresh(_))))
            || (probe.slot.is_some() && seat.is_none())
        {
            return false;
        }
        if let Some(at) = probe.slot {
            match seat {
                Some(Some(Seat::Standing(other))) => {
                    if at == old_at {
                        // The replace names the id
                        // standing there under a fresh
                        // allocation: the seat takes
                        // that allocation whole where
                        // this index names it first,
                        // and stands for the first
                        // share where it does not.
                        if index == other {
                            if let Some(slot) = &mut self.slots[at] {
                                slot.id = stop.id.clone();
                            }
                        }
                    } else {
                        self.remove_standing_share(index, old_at, standing);
                        if let Some(slot) = &mut self.slots[at] {
                            if slot.shares == 1 {
                                self.duplicate_seats += 1;
                            }
                            slot.shares += 1;
                            if index < other {
                                match &mut slot.extra_shares {
                                    Some(extra) => extra.push_front(other),
                                    None => {
                                        slot.extra_shares = Some(Box::new(
                                            std::collections::VecDeque::from([other]),
                                        ));
                                    }
                                }
                                slot.index = index;
                                slot.id = stop.id.clone();
                            } else {
                                let extra = slot.extra_shares.get_or_insert_with(|| {
                                    Box::new(std::collections::VecDeque::new())
                                });
                                let mut lo = 0usize;
                                let mut hi = extra.len();
                                while lo < hi {
                                    let mid = lo + (hi - lo) / 2;
                                    if extra[mid] < index {
                                        lo = mid + 1;
                                    } else {
                                        hi = mid;
                                    }
                                }
                                extra.insert(lo, index);
                            }
                        }
                        self.standing_slots[index] = at;
                    }
                    true
                }
                Some(Some(Seat::Fresh(_))) => false,
                _ => {
                    // A stale seat names the
                    // replaced-in id already: it
                    // stands again at this index
                    // behind the removed share.
                    self.remove_standing_share(index, old_at, standing);
                    if let Some(slot) = &mut self.slots[at] {
                        slot.id = stop.id.clone();
                        slot.index = index;
                        slot.generation = self.generation;
                        slot.shares = 1;
                        slot.extra_shares = None;
                        self.stale_seats = self.stale_seats.saturating_sub(1);
                    }
                    self.standing_slots[index] = at;
                    true
                }
            }
        } else {
            self.remove_standing_share(index, old_at, standing);
            let mut probe = probe;
            if self.past_load(probe) && self.stale_seats > 0 {
                // The retired seat and the stale
                // seats beside it compact away at
                // the standing capacity before the
                // table grows, the same settle the
                // record behind a paint pays, the
                // standing and admitted slot lists
                // remapping whole through the
                // rebuild, duplicates included. With
                // no stale seat standing the
                // compaction drops nothing, so the
                // growth stands direct there.
                self.compact();
                probe = self.probe(hash, |seated| seated == &*stop.id);
            }
            if self.past_load(probe) {
                self.ensure_capacity(self.occupied + 1);
                probe = self.probe(hash, |seated| seated == &*stop.id);
            }
            if probe.slot.is_some() || probe.insert_at >= self.slots.len() {
                return false;
            }
            let at = probe.insert_at;
            match &mut self.slots[at] {
                Some(slot) => {
                    slot.hash = hash;
                    slot.id = stop.id.clone();
                    slot.index = index;
                    slot.generation = self.generation;
                    slot.shares = 1;
                    slot.extra_shares = None;
                    self.stale_seats = self.stale_seats.saturating_sub(1);
                }
                None => {
                    self.slots[at] = Some(StopSlot {
                        hash,
                        id: stop.id.clone(),
                        index,
                        generation: self.generation,
                        shares: 1,
                        extra_shares: None,
                    });
                    self.occupied += 1;
                }
            }
            self.standing_slots[index] = at;
            true
        }
    }
}

/// One surface's standing cache between
/// collections: the buffer of the stops it answers
/// for, how many stops it last seated, the emptied
/// buffer the next collection of that surface
/// paints into at the capacity that surface sized,
/// and its index. Keyed by the standing buffer
/// alone, never the length beside it, so the
/// settings pair and the About pair stand apart, an
/// About collection never takes, clears or shrinks
/// the largest settings pair, and a surface cleared
/// while it stood closed and reopened behind the
/// other surface still takes its own spare and
/// index whole instead of leaving a stale entry
/// behind to evict the other pair. A seat read
/// back validates the whole id at that seat, and a
/// length the cache did not seat or a seat naming
/// another stop refreshes the index over the stops
/// standing now, so a buffer address standing again
/// under other stops shares nothing it does not
/// name and a literal landing still hits direct.
struct FocusCache {
    buffer: usize,
    len: usize,
    /// The registry version the index seats stand
    /// validated, settled or maintained over: a
    /// standing registry carrying this stamp seats
    /// exactly these stops, and one carrying any
    /// other stamp takes the maintenance owed
    /// beside a cache standing borrowed while its
    /// sequence changed, reseating its one index
    /// there, or validates by pointer or refreshes
    /// before a nowhere answers behind it where no
    /// owed note chains on the stamp it stands
    /// under.
    version: u64,
    spare: Option<Vec<SettingsFocusStop>>,
    index: StopIndex,
}

/// How many surfaces stand cached at once: the
/// settings panel and the About dialog, with room
/// beside them, the oldest leaving whole past it.
const FOCUS_CACHE_MAX: usize = 4;

thread_local! {
    /// Stops the page under construction painted, in
    /// order, while the shell collects them. Rendering
    /// is single-threaded per window; the collector
    /// stands only for the one render call.
    static FOCUS_STOPS: std::cell::RefCell<Option<FocusCollect>> =
        const { std::cell::RefCell::new(None) };
    /// The per-surface spare buffers and indexes
    /// standing between collections.
    static FOCUS_CACHE: std::cell::RefCell<Vec<FocusCache>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// One cache maintenance a build, clear or
/// replace owed its entry while the cache stood
/// borrowed behind a read already running, kept
/// beside the cache instead of dropped whole:
/// the buffer it answers for, the stamp and
/// length the sequence took there, and the one
/// index a replace named under the stamp it
/// replaced, so the next read, collection or
/// maintenance over that buffer reseats that
/// one index and takes the stamp there instead
/// of leaving the entry under the earlier stamp
/// for a nowhere behind a hit to validate the
/// standing seats whole by pointer.
#[derive(Clone, Copy)]
struct PendingMaintain {
    buffer: usize,
    version: u64,
    len: usize,
    replaced: Option<(usize, u64)>,
}

/// How many owed maintenances stand beside the
/// cache at once, the oldest leaving whole past
/// it for the whole validation or refresh that
/// settles its buffer instead.
const PENDING_MAINTAIN_MAX: usize = 16;

thread_local! {
    /// Maintenances owed to cache entries a
    /// borrowed cache could not take where they
    /// landed, drained by the next read,
    /// collection or maintenance over their
    /// buffer, the oldest standing at the front
    /// of the deque so the cap drops it there
    /// with no note behind it shifting whole.
    static PENDING_MAINTAINS: std::cell::RefCell<std::collections::VecDeque<PendingMaintain>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
    /// The buffer a drain took its notes in,
    /// standing empty between drains for the
    /// next take naming standing notes to land
    /// in at its standing capacity instead of
    /// allocating its list fresh behind every
    /// drain.
    static PENDING_TAKEN_SPARE: std::cell::RefCell<Vec<PendingMaintain>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Drop the maintenances owed to `buffer` whole
/// direct over the standing deque in the one
/// walk, compacting it in place: the notes
/// ahead of the first note dropped stay put,
/// the notes left standing behind it move once
/// at most and keep their order at its
/// standing capacity, wherever the front of
/// the deque stands behind the notes the cap
/// already evicted, with no list allocating
/// for the notes dropped whole.
fn drop_pending_buffer(
    pending: &mut std::collections::VecDeque<PendingMaintain>,
    buffer: usize,
) {
    let mut kept = 0;
    for read in 0..pending.len() {
        let note = pending[read];
        if note.buffer != buffer {
            if kept != read {
                pending[kept] = note;
            }
            kept += 1;
        }
    }
    pending.truncate(kept);
}

/// Stand one owed maintenance beside the cache
/// where a borrowed cache could not take it,
/// folding the notes one buffer already owes
/// where the new note settles them whole: a
/// build or clear note refreshes its entry
/// whole behind it, so the notes that buffer
/// owed before it leave beside it instead of
/// standing unnamed until the cap evicts a
/// note another buffer still needs, a replace
/// chained on the last note for its buffer at
/// the same index folds into that note under
/// the stamp it replaced, and a note already
/// standing for that buffer and stamp stands
/// once. The cap still evicts the oldest note
/// whole past sixteen buffers owing at once,
/// dropping it off the front of the deque with
/// no note behind it shifting, for the whole
/// validation or refresh that settles its
/// buffer instead.
fn queue_pending_maintain(
    buffer: usize,
    version: u64,
    len: usize,
    replaced: Option<(usize, u64)>,
) {
    PENDING_MAINTAINS.with(|cell| {
        if let Ok(mut pending) = cell.try_borrow_mut() {
            // One walk over the owed notes names a
            // note already standing for this buffer
            // and stamp and the last note this
            // buffer owes, instead of a walk each
            // for the standing note, the fold and
            // the notes a build settles whole.
            let mut last = None;
            for (at, note) in pending.iter().enumerate() {
                if note.buffer == buffer {
                    if note.version == version {
                        return;
                    }
                    last = Some(at);
                }
            }
            if replaced.is_none() && last.is_some() {
                // Compact the standing deque direct
                // in place, dropping this buffer's
                // notes where they stand, the deque
                // keeping its capacity behind the
                // settle, no taken list
                // reallocating there.
                drop_pending_buffer(&mut pending, buffer);
            } else if let Some((index, replaced_version)) = replaced {
                if let Some(note) = last.and_then(|at| pending.get_mut(at)) {
                    if note.version == replaced_version
                        && note
                            .replaced
                            .is_some_and(|(last_index, _)| last_index == index)
                    {
                        note.version = version;
                        note.len = len;
                        return;
                    }
                }
            }
            while pending.len() >= PENDING_MAINTAIN_MAX {
                // The oldest note leaves off the
                // front of the deque, no note
                // behind it shifting past the cap.
                pending.pop_front();
            }
            pending.push_back(PendingMaintain { buffer, version, len, replaced });
        }
    });
}

/// Take the maintenances owed to `buffer` whole
/// direct over the standing deque in the one
/// walk: the walk names the first note owed to
/// it, so a take naming no standing note leaves
/// every note put with no list allocating and
/// no staging standing behind it, and a take
/// naming standing notes stages the notes it
/// takes on the stack at the cap width as the
/// same walk compacts the standing deque in
/// place behind the first note taken, the
/// notes owed to other buffers ahead of it
/// staying put, the ones behind it moving once
/// at most into the places the taken notes
/// left and keeping their order in the
/// standing deque itself at its standing
/// capacity, wherever its front stands behind
/// the notes the cap already evicted, then
/// copies the staged notes in their order as
/// the one slice into the buffer the last
/// drain stood back beside the cache at its
/// standing capacity,
/// growing it exact to the staged count
/// only where it stands narrower, no walk
/// ahead of the compaction counting the
/// notes owed first and no list allocating
/// fresh behind a drain standing at the
/// width an earlier drain already paid for.
fn take_pending_maintains(buffer: usize) -> Vec<PendingMaintain> {
    PENDING_MAINTAINS.with(|cell| {
        let Ok(mut pending) = cell.try_borrow_mut() else {
            return Vec::new();
        };
        let Some(first) = pending.iter().position(|note| note.buffer == buffer) else {
            return Vec::new();
        };
        // The cap bounds the notes standing at
        // sixteen, so the staged notes fit the
        // stack array whole, the places behind
        // the taken count standing unread behind
        // the slice the take copies out.
        let mut staged = [pending[first]; PENDING_MAINTAIN_MAX];
        let mut taken = 1;
        let mut kept = first;
        for read in first + 1..pending.len() {
            let note = pending[read];
            if note.buffer == buffer {
                staged[taken] = note;
                taken += 1;
            } else {
                if kept != read {
                    pending[kept] = note;
                }
                kept += 1;
            }
        }
        pending.truncate(kept);
        // The staged notes land in the buffer
        // the last drain stood back, at its
        // standing capacity where it covers the
        // staged count and grown exact to that
        // count where it stands narrower, so a
        // repeat drain at a width already paid
        // for allocates nothing.
        let mut mine = PENDING_TAKEN_SPARE
            .try_with(|cell| {
                cell.try_borrow_mut()
                    .map(|mut spare| std::mem::take(&mut *spare))
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        mine.clear();
        if mine.capacity() < taken {
            mine.reserve_exact(taken - mine.len());
        }
        mine.extend_from_slice(&staged[..taken]);
        mine
    })
}

/// Drop the maintenances owed to `buffer` where
/// no entry stands for it and the next read or
/// collection seats its index whole instead,
/// compacting the standing deque direct in
/// place in the one walk, with no list
/// allocating for the notes dropped whole, no
/// taken list reallocating behind the drop and
/// no walk ahead of it naming whether any note
/// stands owed at all.
fn discard_pending_maintains(buffer: usize) {
    PENDING_MAINTAINS.with(|cell| {
        if let Ok(mut pending) = cell.try_borrow_mut() {
            drop_pending_buffer(&mut pending, buffer);
        }
    });
}

/// Settle the maintenances owed to `entry` over
/// the stops standing now before a read,
/// collection or maintenance names it: a replace
/// note chained on the stamp the entry stands
/// under reseats its one index alone and the
/// entry takes its stamp there, so a hit under
/// that stamp leaves a nowhere behind it probing
/// alone with no whole validation by pointer,
/// and a build or clear note naming the standing
/// stamp drops whole behind it. A note
/// chained on no stamp the entry stands under
/// and naming no standing stamp drops whole for
/// the validation or refresh behind it.
fn drain_pending_maintains(
    entry: &mut FocusCache,
    stops: &[SettingsFocusStop],
    stops_version: u64,
) {
    let mut taken = take_pending_maintains(entry.buffer);
    // The notes copy out in their order and
    // the buffer empties whole behind them,
    // no drain iterator standing over the
    // notes it already handed over.
    for note in taken.iter().copied() {
        if note.version == entry.version {
            continue;
        }
        let chained = note
            .replaced
            .is_some_and(|(_, replaced_version)| entry.version == replaced_version);
        let current = note.replaced.is_none() && note.version == stops_version;
        if !chained && !current {
            continue;
        }
        let reseated = note.replaced.is_some_and(|(index, replaced_version)| {
            entry.version == replaced_version
                && entry.len == note.len
                && note.len == stops.len()
                && entry.index.reseat_standing(index, stops)
        });
        if !reseated {
            entry.index.refresh(stops, &[]);
        }
        entry.len = stops.len();
        entry.version = note.version;
    }
    taken.clear();
    // The emptied buffer stands back beside
    // the cache for the next take naming
    // standing notes, the wider of it and any
    // buffer a drain behind this one stood
    // there keeping its capacity, so repeat
    // drains land in a buffer already paid for
    // instead of allocating their list fresh.
    if taken.capacity() > 0 {
        let _ = PENDING_TAKEN_SPARE.try_with(|cell| {
            if let Ok(mut spare) = cell.try_borrow_mut() {
                if spare.capacity() < taken.capacity() {
                    *spare = taken;
                }
            }
        });
    }
}

/// Take the cache answering for the standing buffer
/// at `buffer`, where one stands: the buffer alone
/// keys it, so a surface cleared while closed takes
/// its spare and index back whole on reopen.
fn take_focus_cache(buffer: usize) -> Option<FocusCache> {
    FOCUS_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let at = cache.iter().position(|entry| entry.buffer == buffer)?;
        Some(cache.remove(at))
    })
}

/// Stand `entry` in the cache, the oldest surface
/// leaving whole where the cache already stands
/// full.
fn stand_focus_cache(entry: FocusCache) {
    FOCUS_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        cache.retain(|standing| standing.buffer != entry.buffer);
        while cache.len() >= FOCUS_CACHE_MAX {
            cache.remove(0);
        }
        cache.push(entry);
    });
}

/// Maintain the cache entry standing for `buffer`
/// behind a registry built, cleared or replaced
/// over the stops standing now, seating it under
/// `version` whole: a replace whose entry stands
/// stamped with the version it replaced reseats
/// its one index alone, behind standing
/// duplicates sharing a seat included, and every
/// other entry standing for that buffer
/// refreshes over these stops, so a hit under
/// the fresh stamp leaves the entry stamped with
/// this sequence and a nowhere behind that hit
/// probes alone. No entry standing for the
/// buffer builds nothing here, the first read
/// over the registry seating its index then, and
/// a cache standing borrowed behind a read
/// already running stands the maintenance owed
/// beside it instead of borrowing against it,
/// the next read, collection or maintenance over
/// that buffer reseating its one index and
/// taking the stamp there so a hit under it
/// leaves a nowhere behind it probing alone
/// with no whole validation by pointer.
fn maintain_focus_cache(
    stops: &[SettingsFocusStop],
    buffer: usize,
    version: u64,
    replaced: Option<(usize, u64)>,
) {
    FOCUS_CACHE.with(|cell| {
        let Ok(mut cache) = cell.try_borrow_mut() else {
            queue_pending_maintain(buffer, version, stops.len(), replaced);
            return;
        };
        let Some(entry) = cache.iter_mut().find(|entry| entry.buffer == buffer) else {
            discard_pending_maintains(buffer);
            return;
        };
        drain_pending_maintains(entry, stops, version);
        let reseated = replaced.is_some_and(|(index, replaced_version)| {
            entry.version == replaced_version
                && entry.len == stops.len()
                && entry.index.reseat_standing(index, stops)
        });
        if !reseated {
            entry.index.refresh(stops, &[]);
        }
        entry.len = stops.len();
        entry.version = version;
    });
}

/// The standing stop id `id` names among `stops`,
/// shared by refcount off that surface's index
/// direct under its one hash, with no walk over
/// the standing stops on a hit: a literal landing
/// answers from the index its collection settled.
/// A registry no collection indexed yet builds its
/// index once on that first read and answers
/// direct behind it. The buffer alone keys the
/// cache, so a registry cleared and refilled in
/// its standing buffer still answers from its own
/// entry, and the registry version stamp says
/// whether that entry seats the stops standing
/// now: an entry stamped with the standing
/// version seats exactly this sequence, since
/// the stops change only through the collector,
/// a build, a clear or a replace and each
/// restamps and maintains the entry standing for
/// the buffer, a replace reseating its one index
/// alone, so a hit naming another literal first
/// leaves that stamp standing whole and a
/// literal standing nowhere behind it answers
/// none off the index probe alone with no walk
/// over the standing seats whole, and a replace
/// naming that same literal answers its standing
/// allocation direct. A registry under any other
/// stamp first takes the maintenance owed beside
/// a cache standing borrowed while its sequence
/// changed, a replace note chained on the stamp
/// the entry stands under reseating its one
/// index and the entry taking the standing stamp
/// there, so a hit under that stamp leaves a
/// nowhere behind it probing alone; with no owed
/// note chained on it, it validates the standing
/// seats by pointer once on the miss,
/// refreshing in place only where they stand
/// stale, and the entry takes the standing stamp
/// behind the validation or refresh either way,
/// so the next nowhere on that sequence probes
/// alone again. A length the entry did not seat
/// refreshes the same way, its capacity and
/// spare whole.
#[must_use]
pub fn standing_stop_id(stops: &SettingsFocusStops, id: &str) -> Option<std::rc::Rc<str>> {
    if stops.is_empty() {
        return None;
    }
    let buffer = stops.as_ptr() as usize;
    let hash = hash_id(id);
    let answer = |index: &StopIndex| -> Option<std::rc::Rc<str>> {
        let probe = index.probe(hash, |seated| seated == id);
        let slot = probe.slot.and_then(|at| index.slots[at].as_ref())?;
        match index.classify(slot) {
            Some(Seat::Standing(at)) => stops
                .get(at)
                .filter(|stop| &*stop.id == id)
                .map(|stop| stop.id.clone()),
            _ => None,
        }
    };
    FOCUS_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(entry) = cache.iter_mut().find(|entry| entry.buffer == buffer) {
            drain_pending_maintains(entry, stops, stops.version);
            if entry.version == stops.version && entry.len == stops.len() {
                return answer(&entry.index);
            }
            if entry.len != stops.len() {
                entry.index.refresh(stops, &[]);
                entry.len = stops.len();
                entry.version = stops.version;
                return answer(&entry.index);
            }
            if let Some(found) = answer(&entry.index) {
                return Some(found);
            }
            if !entry.index.matches_standing(stops) {
                entry.index.refresh(stops, &[]);
                entry.len = stops.len();
            }
            entry.version = stops.version;
            return answer(&entry.index);
        }
        discard_pending_maintains(buffer);
        let entry = FocusCache {
            buffer,
            len: stops.len(),
            version: stops.version,
            spare: None,
            index: StopIndex::over(stops),
        };
        let found = answer(&entry.index);
        while cache.len() >= FOCUS_CACHE_MAX {
            cache.remove(0);
        }
        cache.push(entry);
        found
    })
}

/// Run one settings render collecting the focus stops
/// it paints, in painted order, deduplicated by id.
/// `standing` is the previous frame's stops for the
/// same surface, handed over whole so an admitted
/// stop shares its standing interned pair instead of
/// copying its id and label afresh each frame, and
/// `ring` is the shell ring's standing allocation,
/// shared by the stop it names where no standing
/// stop does yet, a literal landing ahead of its
/// first paint. The surface's own spare buffer and
/// index answer the collection, so a collection of
/// the other surface standing between two of this
/// one leaves the largest pair whole and this
/// collection grows neither buffer nor index where
/// the page stands at its standing size.
pub fn collect_focus_stops<R>(
    standing: SettingsFocusStops,
    ring: Option<&std::rc::Rc<str>>,
    render: impl FnOnce() -> R,
) -> (R, SettingsFocusStops) {
    let SettingsFocusStops { stops: standing, version: standing_version } = standing;
    FOCUS_STOPS.with(|cell| {
        let cached = take_focus_cache(standing.as_ptr() as usize);
        let (mut fresh, mut index, validated) = match cached {
            Some(mut entry) => {
                // A surface cleared while it stood
                // closed hands back its standing
                // buffer at another length: the spare
                // and the index capacity stand whole,
                // and the seats refresh over the stops
                // standing now instead of seating the
                // stops the clear dropped. An entry
                // stamped with the standing version
                // seats exactly these stops, so the
                // collection validates nothing whole
                // behind it, a literal standing
                // nowhere included, a same-length
                // replace reseating its one index in
                // the entry behind it the same way.
                // At the seated length under any
                // other stamp, the maintenance owed
                // beside a cache standing borrowed
                // while the sequence changed reseats
                // its one index here and the entry
                // takes the standing stamp, so the
                // collection validates nothing whole
                // behind it either; with no owed note
                // chained on it, the seats stand
                // unvalidated until the first stop
                // standing nowhere reads them by
                // pointer, so a replay pays no
                // validation and that replace still
                // shares its pair.
                drain_pending_maintains(&mut entry, &standing, standing_version);
                let mut validated =
                    entry.version == standing_version && entry.len == standing.len();
                if !validated && entry.len != standing.len() {
                    entry.index.refresh(&standing, &[]);
                    validated = true;
                }
                (entry.spare.unwrap_or_default(), entry.index, validated)
            }
            None => {
                discard_pending_maintains(standing.as_ptr() as usize);
                (Vec::new(), StopIndex::over(&standing), true)
            }
        };
        fresh.clear();
        fresh.reserve(standing.len().saturating_sub(fresh.len()));
        // Reserve for the standing seats and a
        // fresh page naming none of them standing
        // beside them, so a page step at the
        // standing size grows no table either.
        index.reserve(standing.len().saturating_mul(2));
        *cell.borrow_mut() =
            Some(FocusCollect { fresh, standing, index, ring: ring.cloned(), validated });
    });
    let rendered = render();
    let stops = FOCUS_STOPS.with(|cell| {
        cell.borrow_mut()
            .take()
            .map_or_else(SettingsFocusStops::default, |mut collect| {
                collect.standing.clear();
                collect.index.settle();
                let version = next_stops_version();
                let entry = FocusCache {
                    buffer: collect.fresh.as_ptr() as usize,
                    len: collect.fresh.len(),
                    version,
                    spare: Some(std::mem::take(&mut collect.standing)),
                    index: std::mem::take(&mut collect.index),
                };
                stand_focus_cache(entry);
                SettingsFocusStops { stops: collect.fresh, version }
            })
    });
    (rendered, stops)
}

/// Whether `id` is the indexed stop id
/// `{prefix}-{index}` exactly as formatting it
/// spells it, read without building that string:
/// the suffix stands decimal with no leading zero
/// beside the one zero itself.
fn indexed_id_matches(id: &str, prefix: &str, index: usize) -> bool {
    id.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|digits| {
            !digits.is_empty()
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && (digits.len() == 1 || !digits.starts_with('0'))
                && digits.parse::<usize>() == Ok(index)
        })
}

/// The decimal spelling of one index on the
/// stack, digits and where they start in the
/// buffer, shared by the indexed id hash, match
/// and build so none of them formats it whole.
fn index_digits(index: usize) -> ([u8; 20], usize) {
    let mut digits = [0u8; 20];
    let mut rest = index;
    let mut start = digits.len();
    loop {
        start -= 1;
        digits[start] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    (digits, start)
}

/// One stop id before it interns: a literal the
/// paint names whole, or the indexed spelling
/// `{prefix}-{index}` in its parts. Reading the
/// id this way lets the one hash, the seat match
/// and the ring match answer from the parts
/// direct, so a prefix wider than any stack
/// spelling, which no painted stop names, formats
/// nothing whole ahead of the dedup guard, a
/// duplicate and a standing stop share behind it,
/// and only a stop standing nowhere builds its
/// interned allocation, from the same parts.
#[derive(Clone, Copy)]
enum StopId<'a> {
    Text(&'a str),
    Indexed(&'a str, usize),
}

impl StopId<'_> {
    /// The one hash this id seats under, read over
    /// its parts in spelling order.
    fn hash(self) -> u64 {
        match self {
            Self::Text(id) => hash_id(id),
            Self::Indexed(prefix, index) => {
                let (digits, start) = index_digits(index);
                let digits =
                    std::str::from_utf8(&digits[start..]).expect("decimal digits stand utf8");
                hash_id_parts(&[prefix, "-", digits])
            }
        }
    }

    /// Whether the seated or standing id `seated`
    /// spells this id whole.
    fn matches(self, seated: &str) -> bool {
        match self {
            Self::Text(id) => seated == id,
            Self::Indexed(prefix, index) => indexed_id_matches(seated, prefix, index),
        }
    }

    /// The id interned whole, the registry
    /// allocation a stop standing nowhere pays,
    /// joined from its parts on a stack spelling
    /// tiered to their width at or under 1024
    /// bytes ahead of that copy, and a spelling
    /// past the stack joining in one exact
    /// string standing as the boxed spelling
    /// the registry allocation converts from
    /// whole.
    fn build(self) -> std::rc::Rc<str> {
        match self {
            Self::Text(id) => id.into(),
            Self::Indexed(prefix, index) => {
                let (digits, start) = index_digits(index);
                let digits =
                    std::str::from_utf8(&digits[start..]).expect("decimal digits stand utf8");
                joined_label(&[prefix, "-", digits])
            }
        }
    }
}

/// The widest spelling joining on the stack: at
/// or under it the parts join in a stack
/// spelling tiered to their width and copy once
/// into the allocation the caller answers with,
/// no standing scratch growing on the first
/// wide spelling or one wider than retained,
/// reserving past the spelling it joins,
/// standing capped and empty between labels
/// holding its last joined words beside the
/// next, or standing borrowed across the join
/// and the copy for a panic or a re-entrant
/// build to leave behind it, and a wider
/// spelling joins in one exact string standing
/// as the boxed spelling its allocation
/// converts from whole, the tiers standing at
/// 32, 64, 128, 256, 512 and 1024 bytes so a
/// narrow spelling zeroes its narrow tier
/// alone behind every build.
const LABEL_STACK_BYTES: usize = 1024;

/// The spelling `fill` joins at or under the
/// stack width, `total` bytes whole, read into
/// the one exact allocation `read` answers
/// with: the parts land in a stack spelling
/// tiered to their width, the narrow label a
/// row paints zeroing its narrow tier alone
/// instead of the full width, and copy once
/// into that allocation, so no intermediate
/// string allocates or drops behind the copy
/// and no retained scratch stands beside the
/// next label at the widest width a thread
/// joined.
fn with_stack_spelling<T>(
    total: usize,
    fill: impl FnOnce(&mut dyn FnMut(&str)),
    read: impl FnOnce(&str) -> T,
) -> T {
    debug_assert!(total <= LABEL_STACK_BYTES);
    fn joined<const N: usize, T>(
        total: usize,
        fill: impl FnOnce(&mut dyn FnMut(&str)),
        read: impl FnOnce(&str) -> T,
    ) -> T {
        let mut spelling = [0u8; N];
        let mut at = 0;
        fill(&mut |part: &str| {
            spelling[at..at + part.len()].copy_from_slice(part.as_bytes());
            at += part.len();
        });
        debug_assert_eq!(at, total);
        read(std::str::from_utf8(&spelling[..total]).expect("label parts stand utf8"))
    }
    match total {
        0..=32 => joined::<32, T>(total, fill, read),
        33..=64 => joined::<64, T>(total, fill, read),
        65..=128 => joined::<128, T>(total, fill, read),
        129..=256 => joined::<256, T>(total, fill, read),
        257..=512 => joined::<512, T>(total, fill, read),
        _ => joined::<LABEL_STACK_BYTES, T>(total, fill, read),
    }
}

/// The spelling `fill` joins past the stack
/// width, `total` bytes whole, in one exact
/// string standing as the boxed spelling the
/// caller converts from whole on every repeat
/// instead of a standing scratch retaining
/// the width beside every later label.
fn exact_label(total: usize, fill: impl FnOnce(&mut dyn FnMut(&str))) -> String {
    let mut exact = String::with_capacity(total);
    fill(&mut |part: &str| exact.push_str(part));
    debug_assert_eq!(exact.len(), total);
    exact
}

/// The spelling `fill` joins interned in the
/// one exact registry allocation, on the
/// tiered stack spelling at or under the stack
/// width and in one exact string past it, that
/// string standing as the boxed spelling the
/// registry allocation converts from whole
/// instead of copying out of a string dropping
/// behind the copy on every repeat.
fn registry_label(
    total: usize,
    fill: impl FnOnce(&mut dyn FnMut(&str)),
) -> std::rc::Rc<str> {
    if total > LABEL_STACK_BYTES {
        return std::rc::Rc::from(exact_label(total, fill).into_boxed_str());
    }
    with_stack_spelling(total, fill, |spelling: &str| std::rc::Rc::from(spelling))
}

/// The parts joined straight into the shared
/// wording a duplicate naming other words and a
/// paint collecting nothing answer: the wording
/// stands on the tiered stack spelling at or
/// under 1024 bytes and copies once into the
/// one wording allocation itself, no
/// intermediate exact joined string allocating
/// ahead of that copy and standing as the
/// wording allocation behind it, and a wording
/// past the stack width joins its parts in the
/// exact string it converts from, that string
/// standing as the wording allocation behind
/// the conversion where the conversion takes
/// it whole. A duplicate naming other words
/// still joins its own parts whole every call,
/// no wording cache standing beside the stop
/// it duplicates.
fn joined_word(parts: &[&str]) -> SharedString {
    let total = parts.iter().fold(0usize, |sum, part| sum.saturating_add(part.len()));
    if total > LABEL_STACK_BYTES {
        return SharedString::from(exact_label(total, |push| {
            for part in parts {
                push(part);
            }
        }));
    }
    with_stack_spelling(
        total,
        |push| {
            for part in parts {
                push(part);
            }
        },
        |spelling: &str| SharedString::from(spelling),
    )
}

/// A formatted registry label joined from its
/// parts straight into its interned allocation:
/// the wording stands on the tiered stack
/// spelling at or under 1024 bytes and copies
/// once into the registry copy, so an admitted
/// stop pays that one heap allocation and no
/// formatted string ahead of it for the
/// registry to copy and drop, the narrow label
/// zeroing its narrow tier alone. A label past
/// the stack width, a long device or person
/// name among them, joins in one exact string
/// on the frame it first stands or its words
/// move and stands as the boxed spelling the
/// one exact registry allocation converts
/// from whole on every repeat sharing
/// nothing; a replay and a duplicate naming
/// the same words share the standing label and
/// join nothing at all.
fn joined_label(parts: &[&str]) -> std::rc::Rc<str> {
    let total = parts.iter().fold(0usize, |sum, part| sum.saturating_add(part.len()));
    registry_label(total, |push| {
        for part in parts {
            push(part);
        }
    })
}

/// The app lock digit label from its template and
/// the digit spelling: every seat the template
/// names the digit joins on the tiered stack
/// spelling and copies once into the registry
/// allocation, so a template naming its digit
/// more than once, which no catalog entry does,
/// formats no string ahead of that copy either,
/// and a template naming it never stands as
/// itself. A joined label past the stack width
/// lands template part and digit by digit seat
/// in one exact string standing as the boxed
/// spelling the one exact registry allocation
/// converts from whole.
fn digit_label_parts(template: &str, digit: &str) -> std::rc::Rc<str> {
    let seats = template.matches("{digit}").count();
    if seats == 0 {
        return template.into();
    }
    let total = template.len() - seats * "{digit}".len() + seats * digit.len();
    registry_label(total, |push| {
        for (index, part) in template.split("{digit}").enumerate() {
            if index > 0 {
                push(digit);
            }
            push(part);
        }
    })
}

/// One stop's accessible wording before it interns:
/// a slice the paint already names, parts joined
/// with a colon, or the dial template with its
/// digit. Reading the wording this way lets the
/// standing label answer by comparison, part by
/// part, before any allocation builds, so a replay
/// shares the standing label and a moved label
/// builds its fresh copy once.
enum StopLabel<'a> {
    Text(&'a str),
    Parts(&'a [&'a str]),
    Digit { template: &'a str, digit: &'a str },
}

impl StopLabel<'_> {
    /// Whether the standing label already spells
    /// this wording whole, read without joining it.
    fn matches(&self, standing: &str) -> bool {
        let standing = standing.as_bytes();
        let mut at = 0;
        let mut take = |part: &str| {
            let part = part.as_bytes();
            let matches = standing.get(at..at + part.len()) == Some(part);
            at += part.len();
            matches
        };
        let whole = match self {
            Self::Text(text) => take(text),
            Self::Parts(parts) => parts.iter().all(|part| take(part)),
            Self::Digit { template, digit } => {
                template.split("{digit}").enumerate().all(|(index, part)| {
                    (index == 0 || take(digit)) && take(part)
                })
            }
        };
        whole && at == standing.len()
    }

    /// The wording interned whole, the one registry
    /// allocation a new or moved label pays.
    fn build(&self) -> std::rc::Rc<str> {
        match self {
            Self::Text(text) => (*text).into(),
            Self::Parts(parts) => joined_label(parts),
            Self::Digit { template, digit } => digit_label_parts(template, digit),
        }
    }
}

/// What one registration answered: the stop
/// admitted with the shared wording its row
/// stamps, a duplicate refused with the wording
/// the admitted stop already holds where the
/// duplicate names the same words, or a paint
/// collecting nothing.
enum RegisterOutcome {
    Admitted(Option<SharedString>),
    Duplicate(Option<SharedString>),
    NoCollect,
}

/// What the index read answered for one stop
/// before its label builds: a duplicate already
/// admitted, a standing stop sharing its pair, a
/// seat naming the id behind a standing stop
/// that no longer does, whose interned
/// allocation the stop reuses whole, or a stop
/// standing nowhere.
enum SharedStop {
    Duplicate(Option<(std::rc::Rc<str>, Option<SharedString>)>),
    Standing(std::rc::Rc<str>, std::rc::Rc<str>, Option<SharedString>),
    Seated(std::rc::Rc<str>),
    Absent,
}

/// Read what `probe` seats for `id` in the
/// collection standing now, sharing the pair or
/// wording behind it by refcount. A duplicate
/// answers its admitted label and wording only
/// where the row stamps it, so an unstamped
/// duplicate reads no caller wording at all.
fn shared_at(collect: &FocusCollect, probe: Probe, id: StopId<'_>, stamp: bool) -> SharedStop {
    let Some(slot) = probe
        .slot
        .and_then(|at| collect.index.slots.get(at))
        .and_then(|slot| slot.as_ref())
    else {
        return SharedStop::Absent;
    };
    match collect.index.classify(slot) {
        Some(Seat::Fresh(index)) => SharedStop::Duplicate(
            stamp
                .then(|| {
                    collect
                        .fresh
                        .get(index)
                        .map(|stop| (stop.label.clone(), stop.word.clone()))
                })
                .flatten(),
        ),
        Some(Seat::Standing(index)) => match collect
            .standing
            .get(index)
            .filter(|entry| id.matches(&entry.id))
        {
            Some(entry) => {
                SharedStop::Standing(entry.id.clone(), entry.label.clone(), entry.word.clone())
            }
            None => SharedStop::Seated(slot.id.clone()),
        },
        None => SharedStop::Seated(slot.id.clone()),
    }
}

/// Register one stop under `id`, answering the
/// shared wording the registry holds for it where
/// the row stamps it and the stop stands admitted
/// or already admitted under the same words: a
/// paint collecting nothing and an unstamped
/// duplicate build no label, segment list or
/// interned pair the registry would only drop,
/// and an admitted stop shares its standing
/// interned id, and label while the words stand,
/// instead of copying the pair afresh, wherever
/// in the standing order it stood. The id hashes
/// once and that one hash answers the read and
/// the record behind it, the record seating into
/// the slot the read probed, the fresh seat
/// refusing a duplicate and the standing seat
/// sharing its pair, with no scan spending itself
/// past a stop the paint just landed, so a
/// collision between two different ids still
/// admits the second exactly as the plain walk
/// did, the index never deciding equality alone.
/// A same-length replace reseats its one index
/// in the entry behind it, so the replaced-in
/// stop shares its standing pair instead of
/// interning fresh and a replay of standing hits
/// pays no validation at all, an owed
/// maintenance behind a cache standing borrowed
/// while the sequence changed reseating its one
/// index where the collection takes the entry;
/// only seats left under another stamp with no
/// owed note chained on it validate by pointer
/// once at the first stop standing
/// nowhere, or a seat naming another stop,
/// refreshing the index whole only where they
/// stand stale, preserving the stops already
/// admitted. The label read behind the
/// guard is a pure wording read that registers
/// nothing, so no second dedup read stands
/// behind it. Only a stop standing nowhere, or
/// whose label moved, builds the allocation it
/// names, the label from its parts and the id
/// from its parts, unless the ring a literal
/// landing allocated names that stop, whose
/// allocation the first paint then shares whole.
/// The shared wording converts only where `stamp`
/// names a row stamping it, once where that stop
/// interns or its words move, a stop no row stamps
/// carrying none: a stop whose row stops stamping
/// it drops the standing wording whole on that
/// transition, and a stop a row starts stamping
/// builds it once there and shares it behind. A
/// stamped duplicate naming the admitted words
/// shares that wording by refcount, wide labels
/// included, joining nothing whole.
fn register_stop<'a>(
    id: StopId<'_>,
    label: impl FnOnce() -> StopLabel<'a>,
    action: SettingsAction,
    segment: impl FnOnce() -> Option<SegmentFocus>,
    stamp: bool,
) -> RegisterOutcome {
    let hash = id.hash();
    let (probe, version, shared) = match FOCUS_STOPS.with(|cell| {
        let mut cell = cell.borrow_mut();
        let collect = cell.as_mut()?;
        let mut probe = collect.index.probe(hash, |seated| id.matches(seated));
        let mut shared = shared_at(collect, probe, id, stamp);
        if matches!(shared, SharedStop::Absent | SharedStop::Seated(_)) && !collect.validated {
            if !collect.index.matches_standing(&collect.standing) {
                let FocusCollect { standing, fresh, index, .. } = &mut *collect;
                index.refresh(standing, fresh);
            }
            collect.validated = true;
            probe = collect.index.probe(hash, |seated| id.matches(seated));
            shared = shared_at(collect, probe, id, stamp);
        }
        Some((probe, collect.index.version, shared))
    }) {
        Some(read) => read,
        None => return RegisterOutcome::NoCollect,
    };
    if matches!(shared, SharedStop::Duplicate(None)) {
        return RegisterOutcome::Duplicate(None);
    }
    let label = label();
    let (id, label, word) = match shared {
        SharedStop::Duplicate(Some((fresh_label, fresh_word))) => {
            return RegisterOutcome::Duplicate(
                label
                    .matches(&fresh_label)
                    .then(|| fresh_word.unwrap_or_else(|| SharedString::from(&*fresh_label))),
            );
        }
        SharedStop::Duplicate(None) => return RegisterOutcome::Duplicate(None),
        SharedStop::Standing(id, standing_label, word) if label.matches(&standing_label) => {
            let word = match (stamp, word) {
                (false, _) => None,
                (true, None) => Some(SharedString::from(&*standing_label)),
                (true, word) => word,
            };
            (id, standing_label, word)
        }
        SharedStop::Standing(id, _, _) | SharedStop::Seated(id) => {
            let label = label.build();
            let word = stamp.then(|| SharedString::from(&*label));
            (id, label, word)
        }
        SharedStop::Absent => {
            let label = label.build();
            let word = stamp.then(|| SharedString::from(&*label));
            let ring = FOCUS_STOPS.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .and_then(|collect| collect.ring.clone())
                    .filter(|ring| id.matches(ring))
            });
            (ring.unwrap_or_else(|| id.build()), label, word)
        }
    };
    let segment = segment();
    let held = word.clone();
    FOCUS_STOPS.with(|cell| {
        if let Some(collect) = cell.borrow_mut().as_mut() {
            let index = collect.fresh.len();
            let key = id.clone();
            collect.index.record_at(probe, version, hash, id.clone(), index, move |seated| {
                seated == &*key
            });
            collect.fresh.push(SettingsFocusStop { id, label, word, action, segment });
        }
    });
    RegisterOutcome::Admitted(held)
}

/// Register one plain button stop (header back,
/// search clear, root and profile rows): the same
/// registry index, ring and Enter/Space dispatch the
/// row grammar carries, for the controls that paint
/// outside it. The label reads behind the guard,
/// so a wording the paint itself never reads costs
/// a duplicate and a paint collecting nothing no
/// lookup, and the standing pair shares whole on a
/// replay instead of copying afresh.
fn register_button_stop<'a>(
    id: &str,
    label: impl FnOnce() -> &'a str,
    action: SettingsAction,
) {
    let _ = register_stop(StopId::Text(id), || StopLabel::Text(label()), action, || None, false);
}

/// The joined twin of [`register_button_stop`],
/// answering the accessible button wording the
/// paint stamps beside the stop: the colon wording
/// compares against the standing label part by
/// part and joins only where the words moved or
/// the stop stands new, and the wording shares the
/// joined label the registry already holds, cloned
/// by refcount for the paint instead of building
/// its string from that label, a duplicate naming
/// the admitted words sharing that wording the
/// same way and a duplicate naming other words,
/// or a paint collecting nothing, joining its own
/// parts straight into the wording allocation
/// itself, on the tiered stack spelling or
/// in its exact string past the stack width,
/// no intermediate joined string standing
/// as that allocation under it.
fn register_joined_button_stop(id: &str, parts: &[&str], action: SettingsAction) -> SharedString {
    match register_stop(StopId::Text(id), || StopLabel::Parts(parts), action, || None, true) {
        RegisterOutcome::Admitted(Some(word)) | RegisterOutcome::Duplicate(Some(word)) => word,
        _ => joined_word(parts),
    }
}

/// The indexed twin of [`register_button_stop`]:
/// the id hashes from its prefix, dash and digits
/// direct for the dedup index, however wide the
/// prefix stands, and builds straight into its
/// allocation only where no standing stop or ring
/// shares it.
fn register_indexed_button_stop<'a>(
    prefix: &str,
    index: usize,
    label: impl FnOnce() -> &'a str,
    action: SettingsAction,
) {
    let _ = register_stop(
        StopId::Indexed(prefix, index),
        || StopLabel::Text(label()),
        action,
        || None,
        false,
    );
}

/// The joined indexed twin: a person, device or
/// audience row whose label joins its name to its
/// action word, answering the accessible button
/// wording shared from that joined label the same
/// way, a duplicate naming other words and a
/// paint collecting nothing joining straight into
/// the wording allocation the same way.
fn register_indexed_joined_button_stop(
    prefix: &str,
    index: usize,
    parts: &[&str],
    action: SettingsAction,
) -> SharedString {
    match register_stop(
        StopId::Indexed(prefix, index),
        || StopLabel::Parts(parts),
        action,
        || None,
        true,
    ) {
        RegisterOutcome::Admitted(Some(word)) | RegisterOutcome::Duplicate(Some(word)) => word,
        _ => joined_word(parts),
    }
}

/// The app lock dial stop: the digit template
/// compares seat by seat against the standing
/// label and joins only where it moved.
fn register_digit_button_stop(
    prefix: &str,
    index: usize,
    locale: Locale,
    digit: u8,
    action: SettingsAction,
) {
    let mut spelling = [0u8; 3];
    let mut rest = digit;
    let mut start = spelling.len();
    loop {
        start -= 1;
        spelling[start] = b'0' + rest % 10;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    let digit_text = std::str::from_utf8(&spelling[start..]).expect("a dial digit stands utf8");
    let _ = register_stop(
        StopId::Indexed(prefix, index),
        || StopLabel::Digit { template: i18n::t("app_lock.digit", locale), digit: digit_text },
        action,
        || None,
        false,
    );
}

/// The segmented group's one stop: the segment
/// actions copy behind the same guard, so a
/// duplicate group and a paint collecting nothing
/// copy no action the registry would only drop.
fn register_segment_stop<'a>(
    id: &str,
    label: impl FnOnce() -> &'a str,
    action: SettingsAction,
    segment: impl FnOnce() -> SegmentFocus,
) {
    let _ = register_stop(
        StopId::Text(id),
        || StopLabel::Text(label()),
        action,
        || Some(segment()),
        false,
    );
}

/// Whether the registry's standing stop names `id`:
/// that control paints its focus ring.
fn stop_focused(props: &SettingsDeepProps<'_>, id: &str) -> bool {
    props.focused_stop == Some(id)
}

/// The indexed twin of [`stop_focused`], read
/// without formatting the id it names.
fn stop_focused_indexed(props: &SettingsDeepProps<'_>, prefix: &str, index: usize) -> bool {
    props.focused_stop.is_some_and(|id| indexed_id_matches(id, prefix, index))
}

// ----------------------------------------------------------------
// Pages
// ----------------------------------------------------------------

/// Which settings page stands open. `Root` is the panel menu;
/// every other variant is a page the caller shows in the
/// content area (or, single-pane, in place of the panel), and
/// [`SettingsPage::parent`] is where its header back arrow
/// steps. The caller owns the current value inside
/// [`SettingsDeepState`]; rows only ask for a change through
/// [`SettingsAction::OpenPage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsPage {
    /// The settings panel menu itself.
    #[default]
    Root,
    /// Profile: the own-profile editor (photo, About,
    /// name, reserved username, phone), drilled from the
    /// root Profile row, the egui Edit profile panel.
    Profile,
    /// Privacy list.
    Privacy,
    /// One audience picker drilled inside Privacy.
    PrivacyAudience(AudienceKind),
    /// The contact list picker behind a list audience,
    /// drilled inside its audience page.
    PrivacyContacts(AudienceKind),
    /// Blocked contacts list.
    BlockedContacts,
    /// Locked chats list.
    LockedChats,
    /// Default disappearing-messages timer picker.
    DefaultTimer,
    /// Chats list, the egui Chat settings panel.
    Chats,
    /// Chat wallpaper picker, drilled from the native
    /// Appearance chat theme row. The WhatNext Custom
    /// theme page keeps its own wallpaper row into the
    /// same picker.
    Wallpaper,
    /// Notifications page.
    Notifications,
    /// Appearance page, the native door behind the
    /// mobile root Appearance row: chat theme, app
    /// icon and app theme in the root subtitle order.
    /// Never the WhatNext Custom theme page, which
    /// drills inside Advanced alone.
    Appearance,
    /// App icon page, drilled inside Appearance. No
    /// backing in this client yet, so the page states
    /// the gap instead of painting an icon picker
    /// that settles nothing.
    AppIcon,
    /// Linked devices page: the device status list,
    /// drilled from its root row, the native Settings
    /// door for this linked device.
    LinkedDevices,
    /// One notification category drilled inside
    /// Notifications, the egui category page.
    NotificationCategory(NotifyCategory),
    /// Storage and data page.
    Storage,
    /// Manage storage, drilled inside Storage: the
    /// clearable folders and the per-chat media rows.
    ManageStorage,
    /// Help and feedback page: an index over the three
    /// sub-pages below, the egui Help page.
    Help,
    /// One Help sub-page drilled inside Help, the egui
    /// About, project and WhatsApp help sub-pages.
    HelpSub(HelpKind),
    /// WhatNext Advanced page. Not a WhatsApp setting.
    Advanced,
    /// WhatNext Custom theme page. Not a WhatsApp setting.
    CustomTheme,
    /// WhatNext App lock setup. Not a WhatsApp setting.
    AppLockSetup,
    /// One mobile root door with no backing page in
    /// this client yet (Subscription, Account, Lists,
    /// Broadcasts, Events, Parental controls and the
    /// header QR seat): the row
    /// stands in the frozen mobile row order and the
    /// page states the gap instead of painting controls
    /// that settle nothing.
    RootDoor(RootDoorKind),
    /// One mobile chat settings door with no backing
    /// page in this client yet (media visibility,
    /// default reactions, voice message transcripts,
    /// sticker suggestions, chat backup, transfer
    /// chats, chat history): the row stands in the
    /// frozen mobile chat row order and the page
    /// states the gap instead of painting a control
    /// that settles nothing.
    ChatDoor(ChatDoorKind),
    /// Message font size picker, drilled from the
    /// mobile chat settings font size row.
    FontSize,
}

/// One mobile chat settings door whose setting has
/// no backing in this client yet. The frozen chat
/// settings frame carries the row; the page behind
/// it is the honest unavailable line, never a
/// fabricated control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChatDoorKind {
    /// Media visibility.
    MediaVisibility,
    /// Default reactions.
    DefaultReactions,
    /// Voice message transcripts.
    VoiceTranscripts,
    /// Sticker suggestions.
    StickerSuggestions,
    /// Chat backup.
    ChatBackup,
    /// Transfer chats.
    TransferChats,
    /// Chat history.
    ChatHistory,
}

impl ChatDoorKind {
    /// Every door, in the frozen mobile chat order.
    pub const ALL: [Self; 7] = [
        Self::MediaVisibility,
        Self::DefaultReactions,
        Self::VoiceTranscripts,
        Self::StickerSuggestions,
        Self::ChatBackup,
        Self::TransferChats,
        Self::ChatHistory,
    ];

    /// Row and page title, the same wording.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::MediaVisibility => "Media visibility",
            Self::DefaultReactions => "Default reactions",
            Self::VoiceTranscripts => "Voice message transcripts",
            Self::StickerSuggestions => "Sticker suggestions",
            Self::ChatBackup => "Chat backup",
            Self::TransferChats => "Transfer chats",
            Self::ChatHistory => "Chat history",
        }
    }

    /// Catalog key for [`ChatDoorKind::title`].
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::MediaVisibility => "chats_page.media_visibility",
            Self::DefaultReactions => "chats_page.default_reactions",
            Self::VoiceTranscripts => "chats_page.voice_transcripts",
            Self::StickerSuggestions => "chats_page.sticker_suggestions",
            Self::ChatBackup => "chats_page.backup",
            Self::TransferChats => "chats_page.transfer_chats",
            Self::ChatHistory => "chats_page.history",
        }
    }

    /// The row subtitle, the frozen frame wording in
    /// English; empty where the frame stands the
    /// title alone.
    #[must_use]
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::MediaVisibility => {
                "Show newly downloaded media in your device gallery."
            }
            Self::VoiceTranscripts => "Read new voice messages aloud",
            Self::StickerSuggestions => {
                "See suggested stickers while typing a message"
            }
            Self::ChatHistory => "Archive, export or delete chats",
            Self::DefaultReactions | Self::ChatBackup | Self::TransferChats => "",
        }
    }

    /// Catalog key for [`ChatDoorKind::subtitle`];
    /// the title key where no subtitle stands, so
    /// the door page names no empty line.
    #[must_use]
    pub const fn subtitle_key(self) -> &'static str {
        match self {
            Self::MediaVisibility => "chats_page.media_visibility_caption",
            Self::VoiceTranscripts => "chats_page.voice_transcripts_caption",
            Self::StickerSuggestions => "chats_page.sticker_suggestions_caption",
            Self::ChatHistory => "chats_page.history_caption",
            Self::DefaultReactions | Self::ChatBackup | Self::TransferChats => {
                self.title_key()
            }
        }
    }
}

/// One mobile root door whose settings have no backing
/// in this client yet. The frozen landing and scrolled
/// frames carry the row; the page behind it is the
/// honest unavailable line, never a fabricated control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RootDoorKind {
    /// Subscription.
    Subscription,
    /// Account.
    Account,
    /// Lists.
    Lists,
    /// Broadcasts.
    Broadcasts,
    /// Events.
    Events,
    /// Parental controls.
    ParentalControls,
    /// The header QR seat.
    QrCode,
}

impl RootDoorKind {
    /// Every door, in the frozen mobile root order,
    /// the header QR seat closing the list.
    pub const ALL: [Self; 7] = [
        Self::Subscription,
        Self::Account,
        Self::Lists,
        Self::Broadcasts,
        Self::Events,
        Self::ParentalControls,
        Self::QrCode,
    ];

    /// Row and page title, the same wording.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Subscription => "Subscription",
            Self::Account => "Account",
            Self::Lists => "Lists",
            Self::Broadcasts => "Broadcasts",
            Self::Events => "Events",
            Self::ParentalControls => "Parental controls",
            Self::QrCode => "QR code",
        }
    }

    /// Catalog key for [`RootDoorKind::title`].
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Subscription => "settings.mobile_subscription",
            Self::Account => "settings.mobile_account",
            Self::Lists => "settings.mobile_lists",
            Self::Broadcasts => "settings.mobile_broadcasts",
            Self::Events => "settings.mobile_events",
            Self::ParentalControls => "settings.mobile_parental",
            Self::QrCode => "settings.mobile_qr_code",
        }
    }

    /// The root row subtitle, the frozen frame wording
    /// in English.
    #[must_use]
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Subscription => "Explore premium benefits",
            Self::Account => "Security notifications, change number",
            Self::Lists => "Manage people and groups",
            Self::Broadcasts => "Manage lists and send broadcasts",
            Self::Events => "View and manage events",
            Self::ParentalControls => "Settings for your family",
            Self::QrCode => "Your contact QR code",
        }
    }

    /// Catalog key for [`RootDoorKind::subtitle`].
    #[must_use]
    pub const fn subtitle_key(self) -> &'static str {
        match self {
            Self::Subscription => "settings.mobile_subscription_sub",
            Self::Account => "settings.mobile_account_sub",
            Self::Lists => "settings.mobile_lists_sub",
            Self::Broadcasts => "settings.mobile_broadcasts_sub",
            Self::Events => "settings.mobile_events_sub",
            Self::ParentalControls => "settings.mobile_parental_sub",
            Self::QrCode => "settings.mobile_qr_code_sub",
        }
    }
}

impl SettingsPage {
    /// Header title, the native page names.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Root => "Settings",
            Self::Profile => "Profile",
            Self::Privacy => "Privacy",
            Self::PrivacyAudience(kind) | Self::PrivacyContacts(kind) => kind.title(),
            Self::BlockedContacts => "Blocked contacts",
            Self::LockedChats => "Locked chats",
            Self::DefaultTimer => "Default message timer",
            Self::Chats => "Chat",
            Self::Wallpaper => "Chat wallpaper",
            Self::Notifications => "Notifications",
            Self::Appearance => "Appearance",
            Self::AppIcon => "App icon",
            Self::LinkedDevices => "Linked devices",
            Self::NotificationCategory(kind) => kind.title(),
            Self::Storage => "Storage and data",
            Self::ManageStorage => "Manage storage",
            Self::Help => "Help and feedback",
            Self::HelpSub(kind) => kind.title(),
            Self::Advanced => "Advanced",
            Self::CustomTheme => "Custom theme",
            Self::AppLockSetup => "App lock",
            Self::RootDoor(kind) => kind.title(),
            Self::ChatDoor(kind) => kind.title(),
            Self::FontSize => "Font size",
        }
    }

    /// Catalog key for [`SettingsPage::title`].
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Root => "nav.settings",
            Self::Profile => "settings.panel_profile",
            Self::Privacy => "settings.panel_privacy",
            Self::PrivacyAudience(kind) | Self::PrivacyContacts(kind) => kind.title_key(),
            Self::BlockedContacts => "privacy.blocked",
            Self::LockedChats => "privacy.locked_chats",
            Self::DefaultTimer => "privacy.default_timer",
            Self::Chats => "chats_page.title",
            Self::Wallpaper => "chats_page.wallpaper",
            Self::Notifications => "settings.notifications",
            Self::Appearance => "settings.mobile_appearance",
            Self::AppIcon => "appearance.app_icon",
            Self::LinkedDevices => "connect.linked_devices",
            Self::NotificationCategory(kind) => kind.title_key(),
            Self::Storage => "settings.storage_data",
            Self::ManageStorage => "settings.manage_storage",
            Self::Help => "settings.panel_help",
            Self::HelpSub(kind) => kind.title_key(),
            Self::Advanced => "settings.panel_advanced",
            Self::CustomTheme => "custom_theme.title",
            Self::AppLockSetup => "app_lock.title",
            Self::RootDoor(kind) => kind.title_key(),
            Self::ChatDoor(kind) => kind.title_key(),
            Self::FontSize => "chats_page.font_size",
        }
    }

    /// Where the header back arrow leads; `None` at the root,
    /// whose header carries no back control. Audience, blocked,
    /// locked and timer pages drill inside Privacy and the
    /// wallpaper picker drills inside Appearance, its
    /// native home. Storage drills inside Chats, the page
    /// whose row
    /// opens it; Custom theme and App lock
    /// drill inside Advanced, their egui home.
    #[must_use]
    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::Root => None,
            Self::PrivacyContacts(kind) => Some(Self::PrivacyAudience(kind)),
            Self::PrivacyAudience(_)
            | Self::BlockedContacts
            | Self::LockedChats
            | Self::DefaultTimer => Some(Self::Privacy),
            Self::Storage | Self::ChatDoor(_) | Self::FontSize => Some(Self::Chats),
            Self::CustomTheme | Self::AppLockSetup => Some(Self::Advanced),
            Self::Wallpaper | Self::AppIcon => Some(Self::Appearance),
            Self::ManageStorage => Some(Self::Storage),
            Self::NotificationCategory(_) => Some(Self::Notifications),
            Self::HelpSub(_) => Some(Self::Help),
            _ => Some(Self::Root),
        }
    }

    /// Whether the page belongs to WhatNext itself rather than
    /// to the WhatsApp account. Advanced is the one WhatNext
    /// door on the root panel, in the egui row order, and
    /// Custom theme and App lock drill inside it; nothing on
    /// them may read as a WhatsApp setting.
    #[must_use]
    pub const fn is_whatnext(self) -> bool {
        matches!(self, Self::Advanced | Self::CustomTheme | Self::AppLockSetup)
    }
}

/// One Help sub-page. The egui Help page is an index
/// over exactly these three, and no sub-page mixes the
/// two owners: About and the project are this app's,
/// WhatsApp help is WhatsApp's and Meta's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HelpKind {
    /// App facts and the Updates group.
    About,
    /// The WhatNext project doors.
    Project,
    /// WhatsApp's own help doors.
    WhatsApp,
}

impl HelpKind {
    /// All sub-pages in the egui index order.
    pub const ALL: [Self; 3] = [Self::About, Self::Project, Self::WhatsApp];

    /// Index row and sub-page title, the same wording.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::About => "About",
            Self::Project => "The WhatNext project",
            Self::WhatsApp => "WhatsApp help",
        }
    }

    /// Catalog key for [`HelpKind::title`].
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::About => "help_page.about_row",
            Self::Project => "help_page.group_project",
            Self::WhatsApp => "help_page.group_whatsapp",
        }
    }
}

// ----------------------------------------------------------------
// Notifications vocabulary
// ----------------------------------------------------------------

/// One notification category row on the Notifications
/// page. The egui page drills each category into its own
/// page carrying the one switch; there is no master
/// switch above them, so the category switches are the
/// whole gate, exactly as the egui notify settings read
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotifyCategory {
    /// Direct messages.
    Messages,
    /// Group messages, mentions and replies included.
    Groups,
    /// Status posts.
    Status,
    /// Incoming calls.
    Calls,
}

impl NotifyCategory {
    /// All categories in the egui row order.
    pub const ALL: [Self; 4] = [Self::Messages, Self::Groups, Self::Status, Self::Calls];

    /// Row and page title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Messages => "Messages",
            Self::Groups => "Groups",
            Self::Status => "Status",
            Self::Calls => "Calls",
        }
    }

    /// Catalog key for [`NotifyCategory::title`].
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Messages => "notifications.messages_row",
            Self::Groups => "notifications.groups_row",
            Self::Status => "notifications.status_row",
            Self::Calls => "notifications.calls_row",
        }
    }

    /// The switch caption on the category page, the egui
    /// caption for the same switch.
    #[must_use]
    pub const fn caption(self) -> &'static str {
        match self {
            Self::Messages => "Get notified about new messages",
            Self::Groups => "Including @mentions and replies",
            Self::Status => "Get notified when contacts post a status",
            Self::Calls => "Get notified about incoming calls",
        }
    }

    /// Catalog key for [`NotifyCategory::caption`].
    #[must_use]
    pub const fn caption_key(self) -> &'static str {
        match self {
            Self::Messages => "notifications.messages_caption",
            Self::Groups => "notifications.groups_caption",
            Self::Status => "notifications.status_caption",
            Self::Calls => "notifications.calls_caption",
        }
    }

    /// Row icon, the egui category marks.
    const fn icon(self) -> Icon {
        match self {
            Self::Messages => Icon::Chat,
            Self::Groups => Icon::Group,
            Self::Status => Icon::Status,
            Self::Calls => Icon::Phone,
        }
    }

    /// The switch this category page flips.
    #[must_use]
    pub const fn toggle(self) -> SettingToggle {
        match self {
            Self::Messages => SettingToggle::NotifyMessages,
            Self::Groups => SettingToggle::NotifyGroups,
            Self::Status => SettingToggle::NotifyStatus,
            Self::Calls => SettingToggle::NotifyCalls,
        }
    }

    /// Focus stop id of the category row.
    const fn row_id(self) -> &'static str {
        match self {
            Self::Messages => "settings-notifications-messages",
            Self::Groups => "settings-notifications-groups",
            Self::Status => "settings-notifications-status",
            Self::Calls => "settings-notifications-calls",
        }
    }

    /// Focus stop id of the category page switch.
    const fn switch_id(self) -> &'static str {
        match self {
            Self::Messages => "settings-notifications-messages-show",
            Self::Groups => "settings-notifications-groups-show",
            Self::Status => "settings-notifications-status-show",
            Self::Calls => "settings-notifications-calls-show",
        }
    }
}

// ----------------------------------------------------------------
// Privacy vocabulary
// ----------------------------------------------------------------

/// One personal-information audience row on the Privacy page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudienceKind {
    /// Last seen and online (two radio groups on one page).
    LastSeen,
    /// Profile photo.
    ProfilePhoto,
    /// About text.
    About,
    /// Status updates.
    Status,
    /// Who can add me to groups.
    Groups,
    /// Who can call me.
    Calls,
}

impl AudienceKind {
    /// Row and page title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::LastSeen => "Last seen and online",
            Self::ProfilePhoto => "Profile photo",
            Self::About => "About",
            Self::Status => "Status",
            Self::Groups => "Groups",
            Self::Calls => "Calls",
        }
    }

    /// Catalog key for [`AudienceKind::title`].
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::LastSeen => "privacy.last_seen",
            Self::ProfilePhoto => "privacy.profile_photo",
            Self::About => "privacy.about_row",
            Self::Status => "privacy.status_row",
            Self::Groups => "privacy.groups_row",
            Self::Calls => "privacy.calls_row",
        }
    }

    /// Row icon in the privacy list, the native mark for
    /// each audience.
    const fn icon(self) -> Icon {
        match self {
            Self::LastSeen => Icon::Schedule,
            Self::ProfilePhoto => Icon::Person,
            Self::About => Icon::Info,
            Self::Status => Icon::Status,
            Self::Groups => Icon::Group,
            Self::Calls => Icon::Phone,
        }
    }

    /// The audiences the native picker offers for this row.
    /// Status is contacts-based with list audiences and no
    /// Everyone or Nobody; groups drop Nobody; calls carry
    /// the egui calladd set (everyone, known contacts, my
    /// contacts); the rest carry the full set.
    #[must_use]
    pub const fn options(self) -> &'static [Audience] {
        match self {
            Self::Status => &[
                Audience::MyContacts,
                Audience::MyContactsExcept,
                Audience::OnlyShareWith,
                Audience::CloseFriends,
            ],
            Self::Groups => &[Audience::Everyone, Audience::MyContacts, Audience::MyContactsExcept],
            Self::Calls => &[Audience::Everyone, Audience::KnownContacts, Audience::MyContacts],
            Self::LastSeen | Self::ProfilePhoto | Self::About => &[
                Audience::Everyone,
                Audience::MyContacts,
                Audience::MyContactsExcept,
                Audience::Nobody,
            ],
        }
    }
}

/// Who an audience row admits. The list audiences
/// (`MyContactsExcept`, `OnlyShareWith`, `CloseFriends`) carry
/// their member list with the caller; this module only names
/// the choice and reports the tap that opens the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Audience {
    /// Everyone.
    #[default]
    Everyone,
    /// My contacts.
    MyContacts,
    /// Known contacts, the calls audience between everyone
    /// and my contacts (people the user has messaged).
    KnownContacts,
    /// My contacts except a caller-held list.
    MyContactsExcept,
    /// Only share with a caller-held list (status).
    OnlyShareWith,
    /// Close friends list (status).
    CloseFriends,
    /// Nobody.
    Nobody,
}

impl Audience {
    /// Picker label, the native wording.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Everyone => "Everyone",
            Self::MyContacts => "My contacts",
            Self::KnownContacts => "Known contacts",
            Self::MyContactsExcept => "My contacts except...",
            Self::OnlyShareWith => "Only share with...",
            Self::CloseFriends => "Close friends",
            Self::Nobody => "Nobody",
        }
    }

    /// Catalog key for [`Audience::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Everyone => "profile.everyone",
            Self::MyContacts => "privacy.status_contacts",
            Self::KnownContacts => "privacy.known_contacts",
            Self::MyContactsExcept => "privacy.contacts_except",
            Self::OnlyShareWith => "privacy.only_share_with",
            Self::CloseFriends => "privacy.status_close_friends",
            Self::Nobody => "privacy.nobody",
        }
    }

    /// Whether picking this audience needs the caller's
    /// contact list picker before it can stand.
    #[must_use]
    pub const fn needs_list(self) -> bool {
        matches!(self, Self::MyContactsExcept | Self::OnlyShareWith | Self::CloseFriends)
    }

    /// The demo model's coarser privacy value, for callers
    /// still wired to `model::Settings`. List audiences read
    /// as contacts there; the list itself never folds into
    /// the model.
    #[must_use]
    pub const fn to_model(self) -> Privacy {
        match self {
            Self::Everyone => Privacy::Everyone,
            Self::Nobody => Privacy::Nobody,
            Self::MyContacts
            | Self::KnownContacts
            | Self::MyContactsExcept
            | Self::OnlyShareWith
            | Self::CloseFriends => Privacy::MyContacts,
        }
    }

    /// The wire value a plain audience writes, in the
    /// protocol spellings the egui privacy page sends.
    /// List audiences return `None`: they write through
    /// their exception or status list, never bare, the
    /// egui no-withdrawal rule.
    #[must_use]
    pub const fn wire(self) -> Option<&'static str> {
        match self {
            Self::Everyone => Some("all"),
            Self::MyContacts => Some("contacts"),
            Self::KnownContacts => Some("known"),
            Self::Nobody => Some("none"),
            Self::MyContactsExcept | Self::OnlyShareWith | Self::CloseFriends => None,
        }
    }

    /// The audience a fetched wire value names. `known`
    /// stays its own audience, never folded into my
    /// contacts; a value outside the vocabulary returns
    /// `None` so the standing row keeps its last known
    /// value instead of a guessed neighbour.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::Everyone),
            "contacts" => Some(Self::MyContacts),
            "known" => Some(Self::KnownContacts),
            "none" => Some(Self::Nobody),
            "contact_blacklist" => Some(Self::MyContactsExcept),
            _ => None,
        }
    }
}

/// The Privacy row value for the status audience, the
/// egui `status_audience_label` wording: a list audience
/// reads as its list size, the plain audience as its name.
#[must_use]
pub fn status_audience_value(audience: Audience, count: usize, locale: Locale) -> String {
    let counted = |key: &'static str, fallback: &'static str| {
        label(key, fallback, locale).replace("{count}", &count.to_string())
    };
    match audience {
        Audience::MyContactsExcept => {
            counted("privacy.status_excluded_count", "{count} contacts excluded")
        }
        Audience::OnlyShareWith => {
            counted("privacy.status_shared_count", "Only share with {count} contacts")
        }
        Audience::CloseFriends => counted("privacy.status_included_count", "{count} included"),
        _ => label("privacy.status_contacts", "My contacts", locale).to_string(),
    }
}

/// The Privacy row value for one audience, the egui
/// `audience_label` whole: the fetched value's plain
/// name, or the unknown mark while the category stands
/// unfetched, never a guessed audience.
#[must_use]
pub fn audience_value(audience: Option<Audience>, locale: Locale) -> String {
    match audience {
        Some(audience) => label(audience.label_key(), audience.label(), locale).to_string(),
        None => "-".to_string(),
    }
}

/// Who can see when I am online, the second radio group on
/// the last seen page. Native offers exactly these two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OnlineAudience {
    /// Everyone.
    #[default]
    Everyone,
    /// Whoever the last seen audience admits.
    SameAsLastSeen,
}

impl OnlineAudience {
    /// Both choices in picker order.
    pub const ALL: [Self; 2] = [Self::Everyone, Self::SameAsLastSeen];

    /// Picker label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Everyone => "Everyone",
            Self::SameAsLastSeen => "Same as last seen",
        }
    }

    /// Catalog key for [`OnlineAudience::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Everyone => "profile.everyone",
            Self::SameAsLastSeen => "privacy.same_as_last_seen",
        }
    }

    /// The wire value this choice writes (`online`
    /// accepts only these two, the egui cycle).
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Everyone => "all",
            Self::SameAsLastSeen => "match_last_seen",
        }
    }

    /// The choice a fetched wire value names; anything
    /// else returns `None` and the standing row keeps
    /// its last known value.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::Everyone),
            "match_last_seen" => Some(Self::SameAsLastSeen),
            _ => None,
        }
    }
}

/// Default disappearing-messages timer for new chats, the
/// native four-step set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TimerChoice {
    /// Timer off.
    #[default]
    Off,
    /// 24 hours.
    Hours24,
    /// 7 days.
    Days7,
    /// 90 days.
    Days90,
}

impl TimerChoice {
    /// All durations in native order.
    pub const ALL: [Self; 4] = [Self::Off, Self::Hours24, Self::Days7, Self::Days90];

    /// Row label, also the value under the Privacy row.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Hours24 => "24 hours",
            Self::Days7 => "7 days",
            Self::Days90 => "90 days",
        }
    }

    /// The wire duration in seconds, 0 off.
    #[must_use]
    pub const fn secs(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Hours24 => 86_400,
            Self::Days7 => 604_800,
            Self::Days90 => 7_776_000,
        }
    }

    /// The choice a wire duration names; anything
    /// outside the protocol set is off.
    #[must_use]
    pub const fn from_secs(secs: u32) -> Self {
        match secs {
            86_400 => Self::Hours24,
            604_800 => Self::Days7,
            7_776_000 => Self::Days90,
            _ => Self::Off,
        }
    }

    /// Catalog key for [`TimerChoice::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Off => "profile.off",
            Self::Hours24 => "profile.duration_24h",
            Self::Days7 => "profile.duration_7d",
            Self::Days90 => "profile.duration_90d",
        }
    }
}

// ----------------------------------------------------------------
// Chats vocabulary
// ----------------------------------------------------------------

/// Theme choice. `System` resolves through the OS preference
/// in the caller, the same contract as `Scheme`: this module
/// paints whichever scheme the caller hands it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeChoice {
    /// Follow the system appearance.
    #[default]
    System,
    /// Light.
    Light,
    /// Dark.
    Dark,
}

impl ThemeChoice {
    /// All choices in the egui dialog order.
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::System];

    /// Picker label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System default",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// Chat wallpaper choice. Swatches derive from the active
/// scheme's tokens, so the picker cannot drift from the chat
/// ground it previews; a photo wallpaper is the caller's
/// file picker, reported as its own action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WallpaperChoice {
    /// The native chat ground, doodle included when on.
    #[default]
    Default,
    /// Flat panel tone.
    SolidPanel,
    /// Flat raised tone.
    SolidRaised,
    /// Accent-washed ground.
    AccentWash,
    /// Outgoing-bubble ground.
    BubbleWash,
    /// A photo the user picked. Not a swatch tile: the
    /// photo row below the grid stands for it.
    Photo,
}

impl WallpaperChoice {
    /// All choices in picker order.
    pub const ALL: [Self; 5] =
        [Self::Default, Self::SolidPanel, Self::SolidRaised, Self::AccentWash, Self::BubbleWash];

    /// Picker label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::SolidPanel => "Solid",
            Self::SolidRaised => "Solid raised",
            Self::AccentWash => "Accent tint",
            Self::BubbleWash => "Chat tint",
            Self::Photo => "Photo",
        }
    }

    /// The stable key the choice persists under in the
    /// slot settings document.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::SolidPanel => "solid_panel",
            Self::SolidRaised => "solid_raised",
            Self::AccentWash => "accent_wash",
            Self::BubbleWash => "bubble_wash",
            Self::Photo => "photo",
        }
    }

    /// The choice a persisted key names; an unknown key
    /// rests on the native ground.
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        match key {
            "solid_panel" => Self::SolidPanel,
            "solid_raised" => Self::SolidRaised,
            "accent_wash" => Self::AccentWash,
            "bubble_wash" => Self::BubbleWash,
            "photo" => Self::Photo,
            _ => Self::Default,
        }
    }

    /// The ground this choice paints under `theme`.
    #[must_use]
    pub fn ground(self, theme: Theme) -> Color {
        let colors = theme.colors;
        match self {
            Self::Default => colors.bg_chat,
            Self::SolidPanel => colors.bg_panel,
            Self::SolidRaised => colors.bg_panel_alt,
            Self::AccentWash => colors.bg_chat.mix(colors.accent, 0.16),
            Self::BubbleWash => colors.bg_chat.mix(colors.bubble_out, 0.45),
            // The photo paints over this ground; until its
            // bytes land the native ground stands.
            Self::Photo => colors.bg_chat,
        }
    }
}

/// Message font size, the native three steps. The point sizes
/// scale the preview; the caller applies the same step to the
/// conversation type ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontSizeChoice {
    /// Small.
    Small,
    /// Medium, the native default.
    #[default]
    Medium,
    /// Large.
    Large,
}

impl FontSizeChoice {
    /// All steps in picker order.
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// Picker label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    /// The step a stored point size names.
    #[must_use]
    pub const fn from_points(points: u32) -> Self {
        match points {
            14 => Self::Small,
            18 => Self::Large,
            _ => Self::Medium,
        }
    }

    /// Preview body size in points for this step.
    #[must_use]
    pub const fn points(self) -> f32 {
        match self {
            Self::Small => 14.0,
            Self::Medium => 16.0,
            Self::Large => 18.0,
        }
    }
}

/// Chat backup cadence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BackupFrequency {
    /// Never back up automatically.
    #[default]
    Never,
    /// Daily.
    Daily,
    /// Weekly.
    Weekly,
    /// Monthly.
    Monthly,
}

impl BackupFrequency {
    /// All cadences in picker order.
    pub const ALL: [Self; 4] = [Self::Never, Self::Daily, Self::Weekly, Self::Monthly];

    /// Picker label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Never => "Never",
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
        }
    }
}

/// When media downloads itself (Storage and data).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AutoDownload {
    /// Never download automatically.
    Never,
    /// On Wi-Fi only.
    #[default]
    Wifi,
    /// On Wi-Fi and mobile data.
    WifiAndMobile,
}

impl AutoDownload {
    /// All choices in picker order.
    pub const ALL: [Self; 3] = [Self::Never, Self::Wifi, Self::WifiAndMobile];

    /// Segment label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Never => "Never",
            Self::Wifi => "Wi-Fi",
            Self::WifiAndMobile => "Wi-Fi + mobile",
        }
    }
}

/// Which media kind an auto-download row governs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    /// Photos.
    Photos,
    /// Audio.
    Audio,
    /// Videos.
    Videos,
    /// Documents.
    Documents,
}

impl MediaKind {
    /// Row label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Photos => "Photos",
            Self::Audio => "Audio",
            Self::Videos => "Videos",
            Self::Documents => "Documents",
        }
    }
}

// ----------------------------------------------------------------
// WhatNext vocabulary
// ----------------------------------------------------------------

/// App language (Advanced). `System` follows the OS locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LanguageChoice {
    /// System default.
    #[default]
    System,
    /// English.
    English,
    /// Bahasa Indonesia.
    Indonesian,
}

impl LanguageChoice {
    /// All choices in picker order.
    pub const ALL: [Self; 3] = [Self::System, Self::English, Self::Indonesian];

    /// Segment label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System default",
            Self::English => "English",
            Self::Indonesian => "Bahasa Indonesia",
        }
    }
}

/// Renderer (Advanced). Applies when WhatNext restarts, which
/// the page caption says; the caller owns the restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RendererChoice {
    /// OpenGL (glow).
    #[default]
    OpenGl,
    /// Wgpu: Vulkan, Metal or DirectX 12.
    Wgpu,
}

impl RendererChoice {
    /// All choices in picker order.
    pub const ALL: [Self; 2] = [Self::OpenGl, Self::Wgpu];

    /// Segment label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenGl => "OpenGL",
            Self::Wgpu => "Wgpu",
        }
    }
}

/// Custom theme accent, porting core `AccentChoice`. Green is
/// the native accent itself, untouched in both schemes; the
/// other four carry a dark and a light step each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AccentChoice {
    /// The native WhatsApp green.
    #[default]
    Green,
    /// Blue.
    Blue,
    /// Purple.
    Purple,
    /// Orange.
    Orange,
    /// Pink.
    Pink,
}

impl AccentChoice {
    /// All five, in settings order.
    pub const ALL: [Self; 5] = [Self::Green, Self::Blue, Self::Purple, Self::Orange, Self::Pink];

    /// Swatch label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Orange => "Orange",
            Self::Pink => "Pink",
        }
    }

    /// The accent value under `theme` (core `AccentChoice::rgb`).
    #[must_use]
    pub fn color(self, theme: Theme) -> Color {
        let dark = theme.is_dark();
        let hex = match (self, dark) {
            (Self::Green, _) => return theme.colors.accent,
            (Self::Blue, true) => 0x3d_9bf5,
            (Self::Blue, false) => 0x0b_6ec9,
            (Self::Purple, true) => 0xa8_7ef0,
            (Self::Purple, false) => 0x6d_3fc9,
            (Self::Orange, true) => 0xf5_8c3d,
            (Self::Orange, false) => 0xc9_5a0b,
            (Self::Pink, true) => 0xf0_5e9e,
            (Self::Pink, false) => 0xc2_185b,
        };
        Color::opaque(hex)
    }
}

/// Where app lock setup stands. The caller persists the code
/// itself; this stage only drives which prompt paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppLockStage {
    /// No setup in flight: the page shows the standing state.
    #[default]
    Idle,
    /// Choosing a new code.
    Create,
    /// Re-entering the new code to confirm it.
    Confirm,
    /// Entering the standing code to turn app lock off.
    Disable,
    /// Entering the standing code before choosing its
    /// replacement (change lock code).
    VerifyCurrent,
}

/// Why the standing setup prompt refused its entry. The
/// caller verifies and sets this; the page only paints
/// the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppLockError {
    /// The standing code did not match.
    WrongCode,
    /// The confirmation did not match the new code.
    Mismatch,
    /// The new code is shorter than the minimum.
    TooShort,
    /// The verifier could not be created (the OS
    /// randomness source failed); nothing changed.
    Unavailable,
}

impl AppLockError {
    /// The inline line for the refusal.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::WrongCode => "That code does not match.",
            Self::Mismatch => "Those codes do not match. Choose the code again.",
            Self::TooShort => "Use at least 4 digits.",
            Self::Unavailable => "The code could not be saved on this device. Nothing changed.",
        }
    }
}

impl AppLockStage {
    /// Prompt title for the stage.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Idle => "App lock",
            Self::Create => "Create a lock code",
            Self::Confirm => "Enter the PIN again to confirm",
            Self::Disable => "Turn off app lock",
            Self::VerifyCurrent => "Change lock code",
        }
    }
}

/// Every switch row across the pages, named once so the
/// caller matches one enum instead of twenty action variants.
/// The label each row paints lives with its page; this is the
/// identity the toggle reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingToggle {
    /// Privacy: read receipts.
    ReadReceipts,
    /// Privacy advanced: disable link previews.
    DisableLinkPreviews,
    /// Chats: chat doodle background.
    ChatDoodle,
    /// Chats: Enter to send.
    EnterToSend,
    /// Chats: replace text with emoji.
    ReplaceEmoticons,
    /// Chats: autoplay animated images.
    AnimatedAutoplay,
    /// Chats: spell check.
    SpellCheck,
    /// Keep chats archived. No page paints this switch:
    /// its home is Settings > Chats on the phone, so the
    /// identity stands only so a stray action settles
    /// nothing here instead of flipping a value no row
    /// offered.
    KeepChatsArchived,
    /// Backup: include videos.
    BackupIncludeVideos,
    /// Backup: end-to-end encrypted backup.
    BackupEncrypted,
    /// Notifications: messages.
    NotifyMessages,
    /// Notifications: groups.
    NotifyGroups,
    /// Notifications: status.
    NotifyStatus,
    /// Notifications: calls.
    NotifyCalls,
    /// Account: report security code changes in
    /// WhatNext. Local only; the phone switch never
    /// syncs to a linked device.
    SecurityNotifications,
    /// Notifications: notification sound.
    NotificationSound,
    /// Notifications: show preview.
    NotificationPreview,
    /// Notifications: outgoing message sound.
    OutgoingSound,
    /// Advanced: animations.
    Animations,
    /// Advanced: increase contrast, the Accessibility
    /// door's standing control beside animations.
    HighContrast,
    /// Advanced: debug logging.
    DebugLogging,
    /// Custom theme: use custom theme.
    CustomThemeEnabled,
    /// Custom theme: gradient accent.
    GradientEnabled,
    /// App lock: standing on/off switch.
    AppLockEnabled,
    /// Help: silent once-a-day update check on launch.
    UpdateAutoCheck,
    /// Help: start at login (the egui About switch).
    Autostart,
    /// Help: keep WhatNext in the system tray.
    TrayResidence,
}

// ----------------------------------------------------------------
// Own profile editor
// ----------------------------------------------------------------

/// Longest About the native editor accepts, counted in
/// chars like its counter (the egui About dialog's cap).
pub const ABOUT_MAX_CHARS: usize = 50;

/// The About dialog's duration choices, in seconds with
/// their catalog key and source label; `None`
/// is "until I change it", the native last choice (the
/// egui dialog's table whole).
pub const ABOUT_DURATIONS: [(Option<u64>, &str, &str); 6] = [
    (Some(3_600), "profile.my_about_dur_1h", "1 hour"),
    (Some(14_400), "profile.my_about_dur_4h", "4 hours"),
    (Some(28_800), "profile.my_about_dur_8h", "8 hours"),
    (Some(86_400), "profile.my_about_dur_1d", "1 day"),
    (Some(604_800), "profile.my_about_dur_1w", "1 week"),
    (None, "profile.my_about_duration", "Until I change it"),
];

/// The native preset thoughts: emoji, catalog key and
/// source label, the egui
/// dialog's table whole. A pick writes both into the
/// dialog draft; nothing saves until the confirm check.
pub const ABOUT_PRESETS: [(&str, &str, &str); 5] = [
    ("\u{1f7e2}", "profile.my_about_preset_available", "Available to chat"),
    ("\u{23f0}", "profile.my_about_preset_slow", "Slow to respond"),
    ("\u{1f973}", "profile.my_about_preset_friends", "Hanging with friends"),
    ("\u{2708}\u{fe0f}", "profile.my_about_preset_traveling", "Traveling"),
    ("\u{1f525}", "profile.my_about_preset_exciting", "Exciting!"),
];

/// The duration subline under the About row and inside
/// the dialog: "Until I change it", or the until moment
/// in the native form ("Until Thursday at 12:15") from
/// the caller's snapshot minute, the egui line whole.
#[must_use]
pub fn about_duration_line(expiry_secs: Option<u64>, now_minutes: i64, locale: Locale) -> String {
    match expiry_secs {
        None => label("profile.my_about_duration", "Until I change it", locale).to_owned(),
        Some(secs) => {
            let until = now_minutes.saturating_add(i64::try_from(secs / 60).unwrap_or(i64::MAX));
            let weekday = u32::try_from((until.div_euclid(24 * 60) + 4).rem_euclid(7)).unwrap_or(0);
            label("profile.my_about_until", "Until {weekday} at {time}", locale)
                .replace("{weekday}", i18n::weekday_name(locale, weekday))
                .replace("{time}", &format_clock(until))
        }
    }
}

/// The About dialog's own draft while it stands open: the
/// emoji and duration picks, seeded from the standing
/// values on open and written back only on confirm. The
/// thought text itself rides the editor's About draft, so
/// the shell's text routing and the 50-character cap stay
/// the one path; cancelling reseeds it from the standing
/// value, discarding the dialog's typing whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AboutDialogState {
    /// Emoji pick, empty for none.
    pub emoji: String,
    /// Duration pick; `None` never expires.
    pub expiry_secs: Option<u64>,
    /// The emoji grid stands open under the field.
    pub emoji_open: bool,
    /// The duration list stands open under its field.
    pub duration_open: bool,
}

/// One editable own-profile field. The photo saves as it
/// is picked and the reserved username has no edit path
/// in the backend contract, so neither is a field here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProfileField {
    /// Display name.
    Name,
    /// About text.
    About,
}

impl ProfileField {
    /// Section label, the native wording.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::About => "About",
        }
    }
}

/// The own-profile editor's draft and save standing, owned
/// by the caller beside [`SettingsDeepState`] (strings keep
/// it out of the `Copy` settings state). The draft is the
/// user's text: a read-back landing mid-edit never
/// overwrites it, and a refused save keeps it whole for a
/// retry. `saving` stands from dispatch until the backend
/// settles the save; the page locks its rows meanwhile,
/// the egui rule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileEditorState {
    /// Display name draft.
    pub name: String,
    /// About draft.
    pub about: String,
    /// Standing About emoji, empty for none; the dialog
    /// confirm writes its pick here before the save
    /// dispatches, so a refused save retries from the
    /// attempted pair.
    pub about_emoji: String,
    /// Standing About duration; `None` never expires.
    pub about_expiry_secs: Option<u64>,
    /// The About dialog while it stands open.
    pub about_dialog: Option<AboutDialogState>,
    /// The field whose inline editor stands open. About
    /// edits through its dialog, never inline, the egui
    /// anatomy; the variant stays for the text routing.
    pub editing: Option<ProfileField>,
    /// A save is dispatched and unsettled.
    pub saving: bool,
    /// The last save's refusal, in user words.
    pub failed: Option<String>,
}

impl ProfileEditorState {
    /// Seeds the draft from the standing profile values.
    /// The caller reseeds on open and after a settled save,
    /// never over a draft being edited or saved.
    pub fn seed(&mut self, name: &str, about: &str) {
        self.name = name.to_owned();
        self.about = about.to_owned();
    }

    /// Seeds the About emoji and duration beside
    /// [`Self::seed`], from the standing settings.
    pub fn seed_about(&mut self, emoji: &str, expiry_secs: Option<u64>) {
        self.about_emoji = emoji.to_owned();
        self.about_expiry_secs = expiry_secs;
    }

    /// Opens the About dialog seeded from the standing
    /// emoji and duration, both pickers closed.
    pub fn open_about_dialog(&mut self) {
        self.about_dialog = Some(AboutDialogState {
            emoji: self.about_emoji.clone(),
            expiry_secs: self.about_expiry_secs,
            emoji_open: false,
            duration_open: false,
        });
    }

    /// The draft text behind one field.
    #[must_use]
    pub fn draft(&self, field: ProfileField) -> &str {
        match field {
            ProfileField::Name => &self.name,
            ProfileField::About => &self.about,
        }
    }

    /// Why this field's draft cannot save yet, as a catalog
    /// key and its source wording; `None` when it can. WhatsApp requires a
    /// name, and the About caps at the native counter.
    #[must_use]
    pub fn validation_error(&self, field: ProfileField) -> Option<(&'static str, &'static str)> {
        match field {
            ProfileField::Name if self.name.trim().is_empty() => {
                Some(("profile.my_name_empty", "Your name cannot be empty."))
            }
            ProfileField::About if self.about.chars().count() > ABOUT_MAX_CHARS => {
                Some(("profile.my_about_too_long", "About is limited to 50 characters."))
            }
            _ => None,
        }
    }
}

/// The open gradient stop editor: which stop, the hex
/// draft as typed, and why the last save refused. The
/// caller owns it beside [`SettingsDeepState`], like the
/// profile editor, because the draft is text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientEditorState {
    /// True edits the first stop, false the second.
    pub from: bool,
    /// The hex draft as typed (`#RRGGBB`).
    pub draft: String,
    /// Why the last save refused, as a catalog key and its
    /// source wording, painted under the field.
    pub error: Option<(&'static str, &'static str)>,
}

impl GradientEditorState {
    /// Open the editor on one stop's standing value.
    #[must_use]
    pub fn open(from: bool, hex: u32) -> Self {
        Self { from, draft: format!("#{hex:06X}"), error: None }
    }

    /// The parsed stop, when the draft is a full hex color.
    #[must_use]
    pub fn parsed(&self) -> Option<u32> {
        parse_hex_stop(&self.draft)
    }
}

/// Parse one gradient stop as typed: an optional `#`
/// then exactly six hex digits, the egui custom theme
/// field's rule. Anything else is refused, never guessed.
#[must_use]
pub fn parse_hex_stop(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#').unwrap_or_else(|| text.trim());
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

// Catalog keys for the remaining picker vocabularies, each
// paired with the `label` fallback beside its enum above.
impl ThemeChoice {
    /// Catalog key for [`ThemeChoice::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::System => "chats_page.theme_system_default",
            Self::Light => "appearance.theme_light",
            Self::Dark => "appearance.theme_dark",
        }
    }
}

impl WallpaperChoice {
    /// Catalog key for [`WallpaperChoice::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Default => "chats_page.wallpaper_default",
            Self::SolidPanel => "chats_page.wallpaper_solid",
            Self::SolidRaised => "chats_page.wallpaper_solid_raised",
            Self::AccentWash => "chats_page.wallpaper_accent_tint",
            Self::BubbleWash => "chats_page.wallpaper_chat_tint",
            Self::Photo => "message.photo",
        }
    }
}

impl FontSizeChoice {
    /// Catalog key for [`FontSizeChoice::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Small => "chats_page.font_small",
            Self::Medium => "chats_page.font_medium",
            Self::Large => "chats_page.font_large",
        }
    }
}

impl BackupFrequency {
    /// Catalog key for [`BackupFrequency::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Never => "settings.never",
            Self::Daily => "chats_page.backup_daily",
            Self::Weekly => "chats_page.backup_weekly",
            Self::Monthly => "chats_page.backup_monthly",
        }
    }
}

impl AutoDownload {
    /// Catalog key for [`AutoDownload::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Never => "settings.never",
            Self::Wifi => "settings.download_wifi",
            Self::WifiAndMobile => "settings.download_wifi_mobile",
        }
    }
}

impl MediaKind {
    /// Catalog key for [`MediaKind::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Photos => "settings.media_photos",
            Self::Audio => "attach.audio",
            Self::Videos => "settings.media_videos",
            Self::Documents => "settings.media_documents",
        }
    }
}

impl LanguageChoice {
    /// Catalog key for [`LanguageChoice::label`]. The system
    /// choice resolves through the catalog like every other
    /// label; the two named languages paint their own names
    /// in both locales, as the catalogs record them.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::System => "advanced_page.language_system",
            Self::English => "advanced_page.language_en",
            Self::Indonesian => "advanced_page.language_id",
        }
    }
}

impl RendererChoice {
    /// Catalog key for [`RendererChoice::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::OpenGl => "advanced_page.renderer_glow",
            Self::Wgpu => "advanced_page.renderer_wgpu_short",
        }
    }
}

impl AccentChoice {
    /// Catalog key for [`AccentChoice::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Green => "custom_theme.accent_green",
            Self::Blue => "custom_theme.accent_blue",
            Self::Purple => "custom_theme.accent_purple",
            Self::Orange => "custom_theme.accent_orange",
            Self::Pink => "custom_theme.accent_pink",
        }
    }
}

impl AppLockError {
    /// Catalog key for [`AppLockError::message`].
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::WrongCode => "locked.wrong_code",
            Self::Mismatch => "app_lock.mismatch",
            Self::TooShort => "app_lock.pin_too_short",
            Self::Unavailable => "app_lock.save_failed",
        }
    }
}

impl AppLockStage {
    /// Catalog key for [`AppLockStage::title`].
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Idle => "app_lock.title",
            Self::Create => "app_lock.create_title",
            Self::Confirm => "app_lock.confirm_pin",
            Self::Disable => "app_lock.disable_title",
            Self::VerifyCurrent => "app_lock.change_title",
        }
    }
}

impl ProfileField {
    /// Catalog key for [`ProfileField::label`].
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Name => "profile.my_name",
            Self::About => "privacy.about_row",
        }
    }
}

// ----------------------------------------------------------------
// State
// ----------------------------------------------------------------

/// Everything the deep settings pages paint that the caller
/// owns as values. Copy on purpose: the caller entity keeps
/// one, hands `&state` to [`render`] each frame, and folds
/// taps back through [`SettingsDeepState::apply`] (or its own
/// match for the actions `apply` leaves to it). Loaded account
/// data (names, lists, usage) is not state and rides in
/// [`SettingsDeepProps`] instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsDeepState {
    /// The page standing open.
    pub page: SettingsPage,
    /// The door a shared page was opened from, when it
    /// is not the page's parent: the wallpaper picker
    /// drills from the WhatsApp Appearance page and
    /// from the WhatNext Custom theme page, and Storage
    /// drills from Chats on the desktop panel and from
    /// the mobile root. Back returns through the door
    /// that opened the page, so a WhatNext page never
    /// lands the reader on a WhatsApp page (or the
    /// reverse) they never visited. `None` on every
    /// other page, whose parent is its only door.
    pub page_origin: Option<SettingsPage>,
    /// Privacy: last seen audience, `None` until the
    /// account record lands. The egui rows paint the
    /// unknown mark for a category the session has not
    /// fetched yet, never a guessed audience, and its
    /// picker checks no radio.
    pub last_seen: Option<Audience>,
    /// Privacy: online audience (its own group on the
    /// last seen page), `None` until fetched.
    pub online: Option<OnlineAudience>,
    /// Privacy: profile photo audience, `None` until
    /// fetched.
    pub profile_photo: Option<Audience>,
    /// Privacy: About audience, `None` until fetched.
    pub about_audience: Option<Audience>,
    /// Privacy: status audience, `None` until the
    /// status privacy record lands. Unknown is not the
    /// my-contacts default: the row reads the unknown
    /// mark and the status page stands down behind the
    /// unavailable line, no radio, count or cross-post
    /// switch invented from a record nobody observed.
    pub status_audience: Option<Audience>,
    /// Privacy: groups audience, `None` until fetched.
    pub groups_audience: Option<Audience>,
    /// Privacy: calls audience, `None` until fetched.
    pub calls_audience: Option<Audience>,
    /// Privacy: read receipts switch.
    pub read_receipts: bool,
    /// Privacy advanced: disable link previews switch.
    pub disable_link_previews: bool,
    /// Privacy: default disappearing timer.
    pub default_timer: TimerChoice,
    /// Chats: theme choice.
    pub theme_choice: ThemeChoice,
    /// Chats: wallpaper choice.
    pub wallpaper: WallpaperChoice,
    /// Chats: doodle background switch.
    pub chat_doodle: bool,
    /// Chats: font size step.
    pub font_size: FontSizeChoice,
    /// Chats: Enter to send switch.
    pub enter_to_send: bool,
    /// Chats: replace text with emoji switch.
    pub replace_emoticons: bool,
    /// Chats: autoplay animated images switch.
    pub animated_autoplay: bool,
    /// Chats: spell check switch.
    pub spell_check: bool,
    /// Keep chats archived, carried only: seeded from the
    /// persisted value and folded back unchanged, because
    /// no page paints its switch (the phone owns it) while
    /// the incoming-message rule still applies it.
    pub keep_chats_archived: bool,
    /// Backup: cadence.
    pub backup_frequency: BackupFrequency,
    /// Backup: include videos switch.
    pub backup_include_videos: bool,
    /// Backup: end-to-end encrypted backup switch.
    pub backup_encrypted: bool,
    /// Notifications: messages switch.
    pub notify_messages: bool,
    /// Notifications: groups switch.
    pub notify_groups: bool,
    /// Notifications: status switch.
    pub notify_status: bool,
    /// Notifications: calls switch.
    pub notify_calls: bool,
    /// Account: security code change reports in
    /// WhatNext, off until asked here.
    pub security_notifications: bool,
    /// Notifications: sound switch.
    pub notification_sound: bool,
    /// Notifications: preview switch.
    pub notification_preview: bool,
    /// Notifications: outgoing sound switch.
    pub outgoing_sound: bool,
    /// Storage: auto-download for photos.
    pub download_photos: AutoDownload,
    /// Storage: auto-download for audio.
    pub download_audio: AutoDownload,
    /// Storage: auto-download for videos.
    pub download_videos: AutoDownload,
    /// Storage: auto-download for documents.
    pub download_documents: AutoDownload,
    /// Advanced: app language.
    pub language: LanguageChoice,
    /// Advanced: the language dropdown menu stands open
    /// under its field, the egui combobox popup. A pick,
    /// Escape, any other settings action or leaving the
    /// page closes it; it never persists.
    pub language_menu_open: bool,
    /// Advanced: renderer.
    pub renderer: RendererChoice,
    /// Advanced: render scale percent (75..=150), the
    /// resolution the interface paints at.
    pub render_scale: u32,
    /// Advanced: frame rate cap, 0 is unlimited.
    pub frame_cap: u32,
    /// Advanced: animations switch, the effective
    /// value the shell resolved from the explicit
    /// choice over the system reduced-motion setting.
    pub animations: bool,
    /// Advanced: the explicit animations choice.
    /// `None` follows the system; flipping the switch
    /// records the choice so later saves never freeze
    /// a system value the user never picked.
    pub animations_choice: Option<bool>,
    /// Advanced: increase contrast switch, the
    /// effective value resolved the same way, off at
    /// rest so the native tokens paint unchanged.
    pub high_contrast: bool,
    /// Advanced: the explicit increase contrast
    /// choice, `None` following the system.
    pub high_contrast_choice: Option<bool>,
    /// Advanced: debug logging switch.
    pub debug_logging: bool,
    /// Advanced: media quality ceiling in pixels.
    pub media_quality_px: u32,
    /// Advanced: cache size percent.
    pub cache_scale: u32,
    /// Custom theme: opt-in switch. Off paints native exactly.
    pub custom_theme_enabled: bool,
    /// Custom theme: accent choice.
    pub accent: AccentChoice,
    /// Custom theme: gradient accent switch.
    pub gradient_enabled: bool,
    /// Custom theme: gradient first stop (`0xRRGGBB`).
    pub gradient_from: u32,
    /// Custom theme: gradient second stop (`0xRRGGBB`).
    pub gradient_to: u32,
    /// Custom theme: corner radius scale slider state.
    pub radius_slider: SliderState,
    /// App lock: standing on/off state.
    pub app_lock_enabled: bool,
    /// App lock: setup stage.
    pub app_lock_stage: AppLockStage,
    /// App lock: digits entered in the standing prompt. The
    /// digits themselves are never stored here.
    pub pin_len: usize,
    /// App lock: password prompt instead of the PIN dial.
    pub pin_use_password: bool,
    /// App lock: password entry shown in plain text.
    pub pin_reveal: bool,
    /// App lock: why the standing prompt last refused.
    pub app_lock_error: Option<AppLockError>,
    /// Help: automatic update checks switch.
    pub update_auto_check: bool,
    /// Help: start at login switch, off by default.
    pub autostart: bool,
    /// Help: system tray residence switch, on by default.
    pub tray_residence: bool,
}

impl Default for SettingsDeepState {
    fn default() -> Self {
        Self {
            page: SettingsPage::Root,
            page_origin: None,
            last_seen: None,
            online: None,
            profile_photo: None,
            about_audience: None,
            status_audience: None,
            groups_audience: None,
            calls_audience: None,
            read_receipts: true,
            disable_link_previews: false,
            default_timer: TimerChoice::Off,
            theme_choice: ThemeChoice::System,
            wallpaper: WallpaperChoice::Default,
            chat_doodle: true,
            font_size: FontSizeChoice::Medium,
            enter_to_send: true,
            replace_emoticons: true,
            animated_autoplay: true,
            spell_check: true,
            keep_chats_archived: true,
            backup_frequency: BackupFrequency::Never,
            backup_include_videos: false,
            backup_encrypted: false,
            notify_messages: true,
            notify_groups: true,
            notify_status: false,
            notify_calls: true,
            security_notifications: false,
            notification_sound: true,
            notification_preview: false,
            outgoing_sound: false,
            download_photos: AutoDownload::Wifi,
            download_audio: AutoDownload::Wifi,
            download_videos: AutoDownload::Never,
            download_documents: AutoDownload::Wifi,
            language: LanguageChoice::System,
            language_menu_open: false,
            renderer: RendererChoice::OpenGl,
            render_scale: 100,
            frame_cap: 0,
            animations: true,
            animations_choice: None,
            high_contrast: false,
            high_contrast_choice: None,
            debug_logging: false,
            media_quality_px: 1024,
            cache_scale: 100,
            custom_theme_enabled: false,
            accent: AccentChoice::Green,
            gradient_enabled: false,
            // The egui gradient defaults, seeded when the
            // gradient first turns on.
            gradient_from: 0x7c_3aed,
            gradient_to: 0xdb_2777,
            radius_slider: SliderState::new(RADIUS_MIN, RADIUS_MAX, RADIUS_STEP, 1.0),
            app_lock_enabled: false,
            app_lock_stage: AppLockStage::Idle,
            pin_len: 0,
            pin_use_password: false,
            pin_reveal: false,
            app_lock_error: None,
            update_auto_check: true,
            autostart: false,
            tray_residence: true,
        }
    }
}

impl SettingsDeepState {
    /// The standing audience for a kind, for the Privacy row
    /// value and the picker check. `None` while the
    /// account record has not landed, so no radio checks
    /// and the row reads the unknown mark, the status
    /// audience included.
    #[must_use]
    pub const fn audience(&self, kind: AudienceKind) -> Option<Audience> {
        match kind {
            AudienceKind::LastSeen => self.last_seen,
            AudienceKind::ProfilePhoto => self.profile_photo,
            AudienceKind::About => self.about_audience,
            AudienceKind::Status => self.status_audience,
            AudienceKind::Groups => self.groups_audience,
            AudienceKind::Calls => self.calls_audience,
        }
    }

    /// The same values standing on `page`. State is `Copy`, so
    /// a caller that routes straight to one page (app lock
    /// setup from a lock door) paints that page without
    /// mutating the page its
    /// own settings panel stands on; every other value, the
    /// standing theme choice and app lock stage included,
    /// carries over untouched.
    #[must_use]
    pub const fn at_page(mut self, page: SettingsPage) -> Self {
        self.page = page;
        self.page_origin = None;
        self
    }

    /// The standing switch value for a toggle identity.
    #[must_use]
    pub const fn toggle_value(&self, toggle: SettingToggle) -> bool {
        match toggle {
            SettingToggle::ReadReceipts => self.read_receipts,
            SettingToggle::DisableLinkPreviews => self.disable_link_previews,
            SettingToggle::ChatDoodle => self.chat_doodle,
            SettingToggle::EnterToSend => self.enter_to_send,
            SettingToggle::ReplaceEmoticons => self.replace_emoticons,
            SettingToggle::AnimatedAutoplay => self.animated_autoplay,
            SettingToggle::SpellCheck => self.spell_check,
            SettingToggle::KeepChatsArchived => self.keep_chats_archived,
            SettingToggle::BackupIncludeVideos => self.backup_include_videos,
            SettingToggle::BackupEncrypted => self.backup_encrypted,
            SettingToggle::NotifyMessages => self.notify_messages,
            SettingToggle::NotifyGroups => self.notify_groups,
            SettingToggle::NotifyStatus => self.notify_status,
            SettingToggle::NotifyCalls => self.notify_calls,
            SettingToggle::SecurityNotifications => self.security_notifications,
            SettingToggle::NotificationSound => self.notification_sound,
            SettingToggle::NotificationPreview => self.notification_preview,
            SettingToggle::OutgoingSound => self.outgoing_sound,
            SettingToggle::Animations => self.animations,
            SettingToggle::HighContrast => self.high_contrast,
            SettingToggle::DebugLogging => self.debug_logging,
            SettingToggle::CustomThemeEnabled => self.custom_theme_enabled,
            SettingToggle::GradientEnabled => self.gradient_enabled,
            SettingToggle::AppLockEnabled => self.app_lock_enabled,
            SettingToggle::UpdateAutoCheck => self.update_auto_check,
            SettingToggle::Autostart => self.autostart,
            SettingToggle::TrayResidence => self.tray_residence,
        }
    }

    fn flip(&mut self, toggle: SettingToggle) {
        let slot = match toggle {
            SettingToggle::ReadReceipts => &mut self.read_receipts,
            SettingToggle::DisableLinkPreviews => &mut self.disable_link_previews,
            SettingToggle::ChatDoodle => &mut self.chat_doodle,
            SettingToggle::EnterToSend => &mut self.enter_to_send,
            SettingToggle::ReplaceEmoticons => &mut self.replace_emoticons,
            SettingToggle::AnimatedAutoplay => &mut self.animated_autoplay,
            SettingToggle::SpellCheck => &mut self.spell_check,
            SettingToggle::KeepChatsArchived => &mut self.keep_chats_archived,
            SettingToggle::BackupIncludeVideos => &mut self.backup_include_videos,
            SettingToggle::BackupEncrypted => &mut self.backup_encrypted,
            SettingToggle::NotifyMessages => &mut self.notify_messages,
            SettingToggle::NotifyGroups => &mut self.notify_groups,
            SettingToggle::NotifyStatus => &mut self.notify_status,
            SettingToggle::NotifyCalls => &mut self.notify_calls,
            SettingToggle::SecurityNotifications => &mut self.security_notifications,
            SettingToggle::NotificationSound => &mut self.notification_sound,
            SettingToggle::NotificationPreview => &mut self.notification_preview,
            SettingToggle::OutgoingSound => &mut self.outgoing_sound,
            SettingToggle::Animations => &mut self.animations,
            SettingToggle::HighContrast => &mut self.high_contrast,
            SettingToggle::DebugLogging => &mut self.debug_logging,
            SettingToggle::CustomThemeEnabled => &mut self.custom_theme_enabled,
            SettingToggle::GradientEnabled => &mut self.gradient_enabled,
            SettingToggle::AppLockEnabled => &mut self.app_lock_enabled,
            SettingToggle::UpdateAutoCheck => &mut self.update_auto_check,
            SettingToggle::Autostart => &mut self.autostart,
            SettingToggle::TrayResidence => &mut self.tray_residence,
        };
        *slot = !*slot;
        // The accessibility switches record the flip
        // as the explicit choice: from here the user,
        // not the system setting, owns the value.
        match toggle {
            SettingToggle::Animations => self.animations_choice = Some(self.animations),
            SettingToggle::HighContrast => {
                self.high_contrast_choice = Some(self.high_contrast)
            }
            _ => {}
        }
    }

    /// The standing auto-download choice for a media kind.
    #[must_use]
    pub const fn auto_download(&self, kind: MediaKind) -> AutoDownload {
        match kind {
            MediaKind::Photos => self.download_photos,
            MediaKind::Audio => self.download_audio,
            MediaKind::Videos => self.download_videos,
            MediaKind::Documents => self.download_documents,
        }
    }

    /// Fold one tap into the state. Returns `true` when the
    /// action settled here (navigation, a toggle, a picker, a
    /// slider step, PIN entry); `false` hands the action back
    /// to the caller, which owns the account, the filesystem
    /// and the browser. Two cases deserve care:
    ///
    /// * A list audience pick settles the choice but the
    ///   caller still opens its contact list picker; check
    ///   [`Audience::needs_list`] on the action.
    /// * The app lock switch never flips directly: turning it
    ///   on starts the create prompt and turning it off starts
    ///   the disable prompt, and only a completed prompt (the
    ///   caller having verified the code) changes the standing
    ///   state. `apply` advances the stage; the caller decides
    ///   whether a confirm or disable entry was right and may
    ///   reset the stage instead of letting it complete.
    pub fn apply(&mut self, action: SettingsAction) -> bool {
        // The language menu is a popup over the Advanced
        // page: any settings action but its own toggle
        // dismisses it, the egui popup rule, so a pick
        // lands and closes and no other row answers
        // under a standing menu.
        if action != SettingsAction::ToggleLanguageMenu {
            self.language_menu_open = false;
        }
        match action {
            SettingsAction::OpenPage(page) => {
                // A shared page remembers its door; every
                // other page clears it, so a stale origin
                // never reroutes a later Back.
                self.page_origin = match page {
                    SettingsPage::Wallpaper | SettingsPage::Storage if self.page != page => {
                        Some(self.page)
                    }
                    _ => None,
                };
                self.page = page;
                if page != SettingsPage::AppLockSetup {
                    self.app_lock_stage = AppLockStage::Idle;
                    self.pin_len = 0;
                }
                true
            }
            SettingsAction::Back => {
                let door = match self.page {
                    SettingsPage::Wallpaper | SettingsPage::Storage => {
                        self.page_origin.or_else(|| self.page.parent())
                    }
                    _ => self.page.parent(),
                };
                if let Some(parent) = door {
                    self.page = parent;
                    self.page_origin = None;
                    self.app_lock_stage = AppLockStage::Idle;
                    self.pin_len = 0;
                    true
                } else {
                    false
                }
            }
            SettingsAction::Toggle(SettingToggle::AppLockEnabled) => {
                self.app_lock_stage = if self.app_lock_enabled {
                    AppLockStage::Disable
                } else {
                    AppLockStage::Create
                };
                self.pin_len = 0;
                true
            }
            // Honest gates: these switches have no
            // backing in this build (no chat backup), so
            // the pages paint their reason instead of a
            // switch and a stray action settles nothing
            // here. Keep chats archived is the same shape:
            // no page paints it because its home is
            // Settings > Chats on the phone, and the
            // Archived explainer names that home; flipping
            // the carried value here would settle a choice
            // no row offered and desync it from the phone.
            SettingsAction::Toggle(
                SettingToggle::BackupIncludeVideos
                | SettingToggle::BackupEncrypted
                | SettingToggle::KeepChatsArchived,
            ) => false,
            SettingsAction::Toggle(toggle) => {
                self.flip(toggle);
                true
            }
            SettingsAction::SetAudience { kind, audience } => {
                match kind {
                    AudienceKind::LastSeen => self.last_seen = Some(audience),
                    AudienceKind::ProfilePhoto => self.profile_photo = Some(audience),
                    AudienceKind::About => self.about_audience = Some(audience),
                    AudienceKind::Status => self.status_audience = Some(audience),
                    AudienceKind::Groups => self.groups_audience = Some(audience),
                    AudienceKind::Calls => self.calls_audience = Some(audience),
                }
                true
            }
            SettingsAction::SetOnlineAudience(audience) => {
                self.online = Some(audience);
                true
            }
            SettingsAction::SetDefaultTimer(timer) => {
                self.default_timer = timer;
                true
            }
            SettingsAction::SetThemeChoice(choice) => {
                self.theme_choice = choice;
                true
            }
            SettingsAction::SetWallpaper(choice) => {
                self.wallpaper = choice;
                true
            }
            SettingsAction::SetFontSize(choice) => {
                self.font_size = choice;
                true
            }
            SettingsAction::SetBackupFrequency(_) => false,
            SettingsAction::SetAutoDownload { kind, choice } => {
                match kind {
                    MediaKind::Photos => self.download_photos = choice,
                    MediaKind::Audio => self.download_audio = choice,
                    MediaKind::Videos => self.download_videos = choice,
                    MediaKind::Documents => self.download_documents = choice,
                }
                true
            }
            SettingsAction::ToggleLanguageMenu => {
                self.language_menu_open = !self.language_menu_open;
                true
            }
            SettingsAction::SetLanguage(choice) => {
                self.language = choice;
                true
            }
            // The renderer row is a statement, not a
            // choice: GPUI is the renderer, so a stray
            // pick settles nothing. The other advanced
            // choices settle only inside the offered
            // sets the egui page paints, so a value the
            // page cannot show never stands.
            SettingsAction::SetRenderer(_) => false,
            SettingsAction::SetRenderScale(percent) => {
                if !matches!(percent, 75 | 90 | 100 | 110 | 125 | 150) {
                    return false;
                }
                self.render_scale = percent;
                true
            }
            SettingsAction::SetFrameCap(cap) => {
                if !matches!(cap, 0 | 30 | 60 | 120) {
                    return false;
                }
                self.frame_cap = cap;
                true
            }
            SettingsAction::SetMediaQuality(px) => {
                if !matches!(px, 512 | 1024 | 2048) {
                    return false;
                }
                self.media_quality_px = px;
                true
            }
            SettingsAction::SetCacheScale(percent) => {
                if !matches!(percent, 50 | 100 | 200 | 400) {
                    return false;
                }
                self.cache_scale = percent;
                true
            }
            SettingsAction::SetAccent(accent) => {
                self.accent = accent;
                self.gradient_enabled = false;
                true
            }
            SettingsAction::RadiusStep(steps) => {
                self.radius_slider.step_by(steps);
                true
            }
            SettingsAction::RadiusPreset(scale_x100) => {
                self.radius_slider.set_value(scale_x100 as f32 / 100.0);
                true
            }
            SettingsAction::RadiusDrag(scale_x100) => {
                self.radius_slider.set_value(scale_x100 as f32 / 100.0);
                true
            }
            SettingsAction::ResetCustomTheme => {
                self.custom_theme_enabled = false;
                self.accent = AccentChoice::Green;
                self.gradient_enabled = false;
                self.radius_slider.set_value(1.0);
                true
            }
            SettingsAction::PinDigit(_) => {
                if self.app_lock_stage != AppLockStage::Idle && self.pin_len < PIN_MAX_DIGITS {
                    self.pin_len = self.pin_len.saturating_add(1);
                }
                true
            }
            SettingsAction::PinDelete => {
                self.pin_len = self.pin_len.saturating_sub(1);
                true
            }
            SettingsAction::PinContinue => {
                if self.pin_len < PIN_MIN_DIGITS {
                    return true;
                }
                // Only Create advances here. Confirm,
                // Disable and VerifyCurrent settle with
                // the caller, who holds the entry and the
                // verifier: this module never flips the
                // standing state on an unverified entry.
                if self.app_lock_stage == AppLockStage::Create {
                    self.app_lock_stage = AppLockStage::Confirm;
                    self.pin_len = 0;
                    self.app_lock_error = None;
                }
                true
            }
            SettingsAction::CancelAppLockSetup => {
                self.app_lock_stage = AppLockStage::Idle;
                self.pin_len = 0;
                self.pin_reveal = false;
                self.app_lock_error = None;
                true
            }
            SettingsAction::PinClear => {
                self.pin_len = 0;
                true
            }
            SettingsAction::TogglePinReveal => {
                self.pin_reveal = !self.pin_reveal;
                true
            }
            SettingsAction::TogglePinPassword => {
                self.pin_use_password = !self.pin_use_password;
                self.pin_len = 0;
                self.pin_reveal = false;
                self.app_lock_error = None;
                true
            }
            // Caller-owned effects: account edits, destructive
            // confirmations, external pages, file and list
            // pickers, and anything that leaves this panel.
            SettingsAction::OpenShortcutsDialog
            | SettingsAction::OpenThemeDialog
            | SettingsAction::ClearSearch
            | SettingsAction::EditSettingsSearch
            | SettingsAction::FocusPinPassword
            | SettingsAction::EditSpellPersonal
            | SettingsAction::EditProfile
            | SettingsAction::OpenAccountMenu
            | SettingsAction::EditProfileField(_)
            | SettingsAction::SaveProfileField(_)
            | SettingsAction::CancelProfileEdit
            | SettingsAction::OpenAboutDialog
            | SettingsAction::CloseAboutDialog
            | SettingsAction::ToggleAboutEmojiPicker
            | SettingsAction::PickAboutEmoji(_)
            | SettingsAction::ToggleAboutDurationPicker
            | SettingsAction::PickAboutDuration(_)
            | SettingsAction::PickAboutPreset(_)
            | SettingsAction::OpenAboutVisibility
            | SettingsAction::ConfirmAboutDialog
            | SettingsAction::ChangeProfilePhoto
            | SettingsAction::CopyProfilePhone
            | SettingsAction::CopyProfileUsername
            | SettingsAction::BlockContact
            | SettingsAction::UnblockContact(_)
            | SettingsAction::OpenLockedChat(_)
            | SettingsAction::LogOutLinkedDevice(_)
            | SettingsAction::PickWallpaperPhoto
            | SettingsAction::BackUpNow
            | SettingsAction::ExportChat
            | SettingsAction::ArchiveAllChats
            | SettingsAction::ClearAllChats
            | SettingsAction::DeleteAllChats
            | SettingsAction::SendTestNotification
            | SettingsAction::ClearVideoCache
            | SettingsAction::ClearDownloads
            | SettingsAction::ClearChatMedia(_)
            | SettingsAction::OpenHelpCenter
            | SettingsAction::OpenPrivacyPolicy
            | SettingsAction::OpenRepository
            | SettingsAction::OpenReleases
            | SettingsAction::ReportBug
            | SettingsAction::CheckForUpdates
            | SettingsAction::EditGradientStop { .. }
            | SettingsAction::SaveGradientStop
            | SettingsAction::CancelGradientStop
            | SettingsAction::LockNow
            | SettingsAction::TogglePrivacyContact { .. }
            | SettingsAction::ToggleStatusCrossPost { .. }
            | SettingsAction::CreateList
            | SettingsAction::OpenList(_)
            | SettingsAction::OpenBroadcasts
            | SettingsAction::DoorNotice(_)
            | SettingsAction::ChangeAppLockCode => false,
        }
    }
}

// ----------------------------------------------------------------
// Actions
// ----------------------------------------------------------------

/// Everything a deep settings page can ask the caller to do.
/// Confirmations for the destructive tail (clear or
/// delete all chats) are the caller's dialogs; the page
/// only reports the tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    /// Drill into a page (root rows and sub-page rows).
    OpenPage(SettingsPage),
    /// Header back arrow: step to the page's parent.
    Back,
    /// Root Keyboard shortcuts row: the caller opens the
    /// shortcuts dialog, the native entry's destination.
    /// No page stands behind the row.
    OpenShortcutsDialog,
    /// Chats Theme row: the caller opens the theme
    /// chooser dialog, the native row's destination.
    /// No page stands behind the row, and the pick
    /// stages in the dialog until OK commits it.
    OpenThemeDialog,
    /// Lists door: create one custom list through the
    /// caller's lists create page, the same door the
    /// chat list filter strip opens.
    CreateList,
    /// Lists door: open the chats of the custom list
    /// at this index into the caller's door rows.
    OpenList(usize),
    /// Broadcasts door: open the caller's broadcast
    /// lists page, where lists open, edit and delete
    /// through the backend contract.
    OpenBroadcasts,
    /// Account door: one phone-managed row tapped;
    /// the caller toasts the row's own specific
    /// unavailable wording, never the generic door
    /// line.
    DoorNotice(&'static str),
    /// Root search clear control. The query text itself is
    /// caller-owned input, like the composer draft.
    ClearSearch,
    /// Root search field tapped or tabbed to: the caller
    /// routes typing into the query.
    EditSettingsSearch,
    /// App lock password field tapped or tabbed to: the
    /// setup keyboard already owns typing, so the caller
    /// only records the standing stop.
    FocusPinPassword,
    /// A switch row flipped.
    Toggle(SettingToggle),
    /// Chats: the personal dictionary field was tapped;
    /// the caller owns the text and its persistence.
    EditSpellPersonal,
    /// Root profile row: the profile editor.
    EditProfile,
    /// Root account block: the caller opens the account
    /// menu, the egui avatar block's door; the Profile
    /// row below it is the editor's own door.
    OpenAccountMenu,
    /// Profile: open one field's inline editor.
    EditProfileField(ProfileField),
    /// Profile: commit the open field's draft. The caller
    /// dispatches it and settles on the backend's answer;
    /// this module never claims the save.
    SaveProfileField(ProfileField),
    /// Profile: abandon the open field's draft.
    CancelProfileEdit,
    /// Profile: the About row, opening its dialog
    /// (emoji, thought, visibility, duration, presets).
    OpenAboutDialog,
    /// About dialog: the X, the scrim or Escape; the
    /// draft is discarded whole.
    CloseAboutDialog,
    /// About dialog: the emoji button toggles its grid.
    ToggleAboutEmojiPicker,
    /// About dialog: an emoji grid pick, by index into
    /// the caller's catalog slice.
    PickAboutEmoji(usize),
    /// About dialog: the duration field toggles its list.
    ToggleAboutDurationPicker,
    /// About dialog: a duration pick, seconds from the
    /// save; `None` never expires.
    PickAboutDuration(Option<u64>),
    /// About dialog: a preset thought pick, by index
    /// into [`ABOUT_PRESETS`].
    PickAboutPreset(usize),
    /// About dialog: the visibility row; the caller
    /// opens Privacy on the About audience page, where
    /// the audience actually lives.
    OpenAboutVisibility,
    /// About dialog: the confirm check; the caller
    /// dispatches the save and settles on the answer.
    ConfirmAboutDialog,
    /// Profile: the avatar disc, change the profile photo
    /// (the caller's file picker; the pick saves at once).
    ChangeProfilePhoto,
    /// Profile: copy the phone row's number.
    CopyProfilePhone,
    /// Profile: copy the username row's handle.
    CopyProfileUsername,
    /// An audience was picked for a privacy row. List
    /// audiences still need the caller's contact picker.
    SetAudience {
        /// The privacy row.
        kind: AudienceKind,
        /// The picked audience.
        audience: Audience,
    },
    /// The online audience was picked (last seen page).
    SetOnlineAudience(OnlineAudience),
    /// A contact row in the privacy list picker was
    /// toggled; the index names the caller's contact
    /// slice and the caller writes the whole new list.
    TogglePrivacyContact {
        /// The audience being edited.
        kind: AudienceKind,
        /// Index into the caller's privacy contacts.
        index: usize,
    },
    /// Privacy status page: a cross-post switch flipped.
    /// The caller writes the standing status record with
    /// the one flag changed, the egui cross-post rows.
    ToggleStatusCrossPost {
        /// True for Facebook, false for Instagram.
        facebook: bool,
    },
    /// Blocked page: block a contact (picker).
    BlockContact,
    /// Blocked page: unblock the row at this index into the
    /// caller's blocked slice.
    UnblockContact(usize),
    /// Locked chats page: open the row at this index into
    /// the caller's locked slice (authentication is the
    /// caller's).
    OpenLockedChat(usize),
    /// Linked devices page: log out the row at this index
    /// into the caller's device slice. The caller confirms
    /// first, the native tap-then-log-out step, and only
    /// this device's row carries a log out the backend can
    /// run; no other device is unlinked from here.
    LogOutLinkedDevice(usize),
    /// Default disappearing timer picked.
    SetDefaultTimer(TimerChoice),
    /// Theme dialog OK: the staged choice commits.
    /// A radio pick inside the dialog never sends
    /// this; only the confirming action does.
    SetThemeChoice(ThemeChoice),
    /// Wallpaper choice picked.
    SetWallpaper(WallpaperChoice),
    /// Wallpaper page: choose a photo (file picker).
    PickWallpaperPhoto,
    /// Font size step picked.
    SetFontSize(FontSizeChoice),
    /// Backup cadence picked.
    SetBackupFrequency(BackupFrequency),
    /// Backup page: back up now.
    BackUpNow,
    /// Chat history: export a chat.
    ExportChat,
    /// Chat history: archive all chats.
    ArchiveAllChats,
    /// Chat history: clear all chats (danger).
    ClearAllChats,
    /// Chat history: delete all chats (danger).
    DeleteAllChats,
    /// Notifications: send a test notification.
    SendTestNotification,
    /// Storage: clear the cached videos folder. The
    /// caller confirms first; the files re-download on
    /// next play.
    ClearVideoCache,
    /// Storage: clear the saved downloads folder. The
    /// caller confirms first; these are the user's own
    /// saved files.
    ClearDownloads,
    /// Storage: clear one chat's saved and cached
    /// media; the index names the caller's manage-row
    /// slice and the caller confirms first.
    ClearChatMedia(usize),
    /// An auto-download choice was picked.
    SetAutoDownload {
        /// The media kind.
        kind: MediaKind,
        /// The picked choice.
        choice: AutoDownload,
    },
    /// Help: WhatsApp Help Center (external).
    OpenHelpCenter,
    /// Help: WhatsApp Privacy Policy (external).
    OpenPrivacyPolicy,
    /// Help: the WhatNext repository (external).
    OpenRepository,
    /// Help: WhatNext releases (external).
    OpenReleases,
    /// Help: report a bug.
    ReportBug,
    /// Help: check for updates.
    CheckForUpdates,
    /// Advanced: the language field was tapped; its
    /// dropdown menu opens or closes under it, the egui
    /// combobox field. No page stands behind the field.
    ToggleLanguageMenu,
    /// Advanced: language picked from the dropdown menu;
    /// the menu closes with the pick.
    SetLanguage(LanguageChoice),
    /// Advanced: renderer picked (applies on restart).
    SetRenderer(RendererChoice),
    /// Advanced: render scale percent picked.
    SetRenderScale(u32),
    /// Advanced: frame rate cap picked, 0 is unlimited.
    SetFrameCap(u32),
    /// Advanced: media quality ceiling picked, in pixels.
    SetMediaQuality(u32),
    /// Advanced: cache size percent picked.
    SetCacheScale(u32),
    /// Custom theme: accent swatch picked. Clears the
    /// gradient, the egui rule.
    SetAccent(AccentChoice),
    /// Custom theme: edit a gradient stop hex value. The
    /// text field is the caller's; `from` picks the stop.
    EditGradientStop {
        /// True for the first stop, false for the second.
        from: bool,
    },
    /// Custom theme: commit the open gradient stop draft.
    /// The caller parses and persists it; a refused draft
    /// stays open with its error.
    SaveGradientStop,
    /// Custom theme: abandon the open gradient stop draft.
    CancelGradientStop,
    /// Custom theme: radius slider stepped (keyboard and the
    /// step controls; drag fractions enter through
    /// `SliderState::set_fraction` on the caller's state).
    RadiusStep(i32),
    /// Custom theme: radius preset picked, scale times 100
    /// (50 sharp, 100 native, 150 soft, 200 round).
    RadiusPreset(u32),
    /// Custom theme: radius slider dragged to a scale
    /// times 100, snapped by the slider state.
    RadiusDrag(u32),
    /// Custom theme: reset to native.
    ResetCustomTheme,
    /// App lock dial digit. The digit value is reported so
    /// the caller can build the code; state only counts it.
    PinDigit(u8),
    /// App lock dial delete.
    PinDelete,
    /// App lock dial clear.
    PinClear,
    /// App lock: show or hide the password entry.
    TogglePinReveal,
    /// App lock prompt continue.
    PinContinue,
    /// App lock: switch between PIN and password prompts.
    TogglePinPassword,
    /// App lock: lock WhatNext now.
    LockNow,
    /// App lock: change the standing code.
    ChangeAppLockCode,
    /// App lock: abandon the standing prompt, back to the
    /// page's idle state.
    CancelAppLockSetup,
}

/// Callback into the caller entity, one action per tap. A
/// plain function pointer, like `primitives::PickHandler`, so
/// the pages stay stateless and ownership stays in one place.
pub type SettingsHandler<T> = fn(&mut T, SettingsAction, &mut Context<T>);

// ----------------------------------------------------------------
// Props
// ----------------------------------------------------------------

/// One person row the caller resolved (blocked contacts,
/// locked chats). Empty subtitle hides the second line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersonRow<'a> {
    /// Display name.
    pub name: &'a str,
    /// About or phone line under the name.
    pub subtitle: &'a str,
}

/// One linked device row the caller resolved (the native
/// device status list): the device name over its activity
/// line. Only this device's row stands today, because a
/// linked device cannot read the account's other devices;
/// the slice keeps the native list shape for the day the
/// backend can answer it, and no row is ever invented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkedDeviceRow<'a> {
    /// Device name, as the phone's list names it.
    pub name: &'a str,
    /// Activity line under the name (this device, active
    /// now, last active), caller formatted.
    pub subtitle: &'a str,
}

/// One contact the privacy list picker offers. `checked`
/// is the standing list membership the caller resolved
/// (excepted, shared with, or close friend, by the
/// audience the picker edits); the toggle reports the
/// index and the caller writes the new list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivacyContact<'a> {
    /// Display name.
    pub name: &'a str,
    /// About or phone line under the name.
    pub subtitle: &'a str,
    /// On the standing list.
    pub checked: bool,
}

/// Storage figures the caller measured. This module formats
/// and proportions them; it never invents a byte count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageUsage {
    /// Chat archive database bytes in this slot.
    pub chats_bytes: u64,
    /// Saved media bytes in the downloads folder.
    pub downloads_bytes: u64,
    /// Cached playback bytes in the video cache.
    pub video_cache_bytes: u64,
    /// Everything else this slot holds on disk.
    pub other_bytes: u64,
}

/// One per-chat media row on the manage page, caller
/// resolved and largest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManageRow<'a> {
    /// Chat name, or the address part when no chat
    /// resolves.
    pub name: &'a str,
    /// Measured size and file count line.
    pub subtitle: &'a str,
}

impl StorageUsage {
    /// Total bytes across the three buckets.
    #[must_use]
    pub const fn total(self) -> u64 {
        self.chats_bytes
            .saturating_add(self.downloads_bytes)
            .saturating_add(self.video_cache_bytes)
            .saturating_add(self.other_bytes)
    }

    /// Saved and cached media together, the usage
    /// bar's middle segment.
    #[must_use]
    pub const fn media_bytes(self) -> u64 {
        self.downloads_bytes.saturating_add(self.video_cache_bytes)
    }

    /// Bucket shares of the total as `(chats, media, other)`
    /// fractions for the usage bar. An empty store reads as
    /// three zeroes, never a divide by zero.
    #[must_use]
    pub fn shares(self) -> (f32, f32, f32) {
        let total = self.chats_bytes as f64
            + self.downloads_bytes as f64
            + self.video_cache_bytes as f64
            + self.other_bytes as f64;
        if total == 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let share = |bytes: f64| (bytes / total) as f32;
        (
            share(self.chats_bytes as f64),
            share(self.downloads_bytes as f64 + self.video_cache_bytes as f64),
            share(self.other_bytes as f64),
        )
    }
}

/// Format a byte count the settings way: whole bytes, then
/// one decimal through KB, MB and GB (binary steps, the
/// storage page's own arithmetic).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit = unit.saturating_add(1);
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Everything one frame of deep settings paints. Build with
/// [`SettingsDeepProps::new`] and set the fields the caller
/// has loaded; unloaded data stays at its empty default and
/// renders as the native empty or pending line.
#[derive(Debug, Clone, Copy)]
pub struct SettingsDeepProps<'a> {
    /// Tokens for the active scheme; light and dark paint
    /// through the same code.
    pub theme: Theme,
    /// Interface locale every label on these pages resolves
    /// in; the caller sets its standing locale, the default
    /// paints the source wording.
    pub locale: Locale,
    /// The caller-owned values.
    pub state: &'a SettingsDeepState,
    /// Own profile name. Empty prints the generic profile
    /// line, never an invented name.
    pub profile_name: &'a str,
    /// Own About text; empty hides the line.
    pub about: &'a str,
    /// The standing About emoji, empty for none. Rows
    /// paint this confirmed value, never the editor's
    /// attempted pair after a refused save.
    pub about_emoji: &'a str,
    /// The own profile photo's encoded bytes, when the
    /// backend read one back; `None` paints the native
    /// own-account disc.
    pub own_photo: Option<&'a [u8]>,
    /// The own @username without the `@`, when the
    /// read-back carries one. Display only: no username
    /// edit command stands in the backend contract.
    pub username: Option<&'a str>,
    /// Whether that handle stands reserved on the
    /// read-back's proof; the profile section label
    /// says reserved only then.
    pub username_reserved: bool,
    /// The profile editor's draft and save standing. The
    /// Profile page paints from it; `None` paints the
    /// standing values read-only.
    pub profile_editor: Option<&'a ProfileEditorState>,
    /// The open gradient stop editor, when one stands.
    pub gradient_editor: Option<&'a GradientEditorState>,
    /// A wallpaper photo stands picked and paints the
    /// chat ground; the photo row says so instead of
    /// offering the pick as if none stood.
    pub wallpaper_photo_standing: bool,
    /// The picked wallpaper photo's encoded bytes, for
    /// the wallpaper page preview.
    pub wallpaper_photo: Option<&'a [u8]>,
    /// The About visibility audience label, when the
    /// caller holds the privacy record; `None` paints
    /// the unknown line, never a guessed audience.
    pub about_visibility: Option<&'a str>,
    /// The About duration subline, caller-formatted from
    /// the standing expiry at its clock.
    pub about_duration: &'a str,
    /// The emoji glyphs the About dialog's grid offers,
    /// the caller's standing catalog.
    pub about_emoji_catalog: &'a [&'a str],
    /// Own phone number as the account reports it; `None`
    /// prints the pending line.
    pub phone: Option<&'a str>,
    /// Blocked contacts, caller order.
    pub blocked: &'a [PersonRow<'a>],
    /// Locked chats, caller order.
    pub locked_chats: &'a [PersonRow<'a>],
    /// Linked devices, caller order. `None` while the
    /// session state has not landed yet, so the page
    /// paints its loading line; `Some` empty is the
    /// native empty state (demo, or no link standing),
    /// never a fabricated device.
    pub linked_devices: Option<&'a [LinkedDeviceRow<'a>]>,
    /// Contacts the privacy list picker offers, caller
    /// order, checked state resolved by the caller.
    pub privacy_contacts: &'a [PrivacyContact<'a>],
    /// Size of the standing privacy list the open page
    /// names: the status audience list on the Privacy
    /// page and its status picker, the exception list on
    /// an audience picker. The rows read it as the egui
    /// count lines; it never invents a size.
    pub audience_list_count: usize,
    /// Status cross-post flags from the standing record,
    /// painted on the Privacy status page.
    pub status_share_facebook: bool,
    /// See `status_share_facebook`.
    pub status_share_instagram: bool,
    /// Measured storage; `None` prints the pending line.
    pub storage: Option<StorageUsage>,
    /// Per-chat media rows for the manage page, caller
    /// order (largest first).
    pub manage_rows: &'a [ManageRow<'a>],
    /// Last backup line the caller formatted (for example a
    /// date); `None` prints that no backup stands yet.
    pub last_backup: Option<&'a str>,
    /// App version for the Help page; `None` hides the row
    /// value instead of printing a fabricated version.
    pub version: Option<&'a str>,
    /// Root panel search query, caller-owned input. Filters
    /// the panel rows only, the native behaviour.
    pub search_query: &'a str,
    /// The catch-up drain stands interrupted, so the root
    /// panel paints its sync-paused warning row under the
    /// account block, the egui conditional row whole.
    pub sync_paused: bool,
    /// A newer release waits: the update dot on the Help row.
    pub update_available: bool,
    /// The Updates group's status line on the About
    /// sub-page, caller-formatted from the update phase
    /// the egui status row reads; empty paints no row
    /// rather than a fabricated state.
    pub update_status: &'a str,
    /// The standing status is a failure, so the row
    /// paints it in the danger ink, the egui rule.
    pub update_failed: bool,
    /// The setup password entry as it paints (bullets, or
    /// plain while revealed). The caller owns the entry;
    /// empty outside the password prompt.
    pub pin_masked: &'a str,
    /// The personal dictionary editor's text, caller
    /// owned; paints under the spell check switch
    /// while it stands on.
    pub spell_personal_text: &'a str,
    /// The dictionary field holds keyboard focus.
    pub spell_personal_focused: bool,
    /// How far the mobile root body stands scrolled
    /// under its header, in points. Zero at rest; the
    /// scrolled capture stands it at
    /// [`MOBILE_ROOT_SCROLLED_OFFSET`] so the collapsed
    /// name header and the mid-list rows paint as the
    /// frozen scrolled frame carries them. The live
    /// panel scrolls natively and leaves this at zero.
    pub root_scroll_offset: f32,
    /// The shell focus registry's standing stop id,
    /// when it names a row, segment group, person row
    /// or field on this page: that control paints its
    /// focus ring. `None` paints none.
    pub focused_stop: Option<&'a str>,
    /// The account's custom lists for the mobile
    /// Lists door, caller order, each subtitle the
    /// caller-formatted chat count. Empty paints the
    /// native empty line over the create row.
    pub custom_lists: &'a [ManageRow<'a>],
    /// The account's broadcast lists for the mobile
    /// Broadcasts door, caller order, each subtitle
    /// the caller-formatted recipient count when
    /// known. Empty paints the native empty line
    /// over the manage row.
    pub broadcast_lists: &'a [ManageRow<'a>],
}

impl<'a> SettingsDeepProps<'a> {
    /// Root panel for `state` with nothing else loaded yet.
    #[must_use]
    pub fn new(theme: Theme, state: &'a SettingsDeepState) -> Self {
        Self {
            theme,
            locale: Locale::default(),
            state,
            profile_name: "",
            about: "",
            about_emoji: "",
            own_photo: None,
            username: None,
            username_reserved: false,
            profile_editor: None,
            gradient_editor: None,
            wallpaper_photo_standing: false,
            wallpaper_photo: None,
            about_visibility: None,
            about_duration: "Until I change it",
            about_emoji_catalog: &[],
            phone: None,
            blocked: &[],
            locked_chats: &[],
            linked_devices: None,
            privacy_contacts: &[],
            audience_list_count: 0,
            status_share_facebook: false,
            status_share_instagram: false,
            storage: None,
            manage_rows: &[],
            last_backup: None,
            version: None,
            search_query: "",
            sync_paused: false,
            update_available: false,
            update_status: "",
            update_failed: false,
            pin_masked: "",
            spell_personal_text: "",
            spell_personal_focused: false,
            root_scroll_offset: 0.0,
            focused_stop: None,
            custom_lists: &[],
            broadcast_lists: &[],
        }
    }
}

/// Manage storage, drilled inside Storage: the two
/// clearable shared folders with their measured sizes,
/// then the per-chat media rows largest first. The
/// archive itself never clears here; chats leave
/// through Chat history with its wire confirmations.
fn manage_storage_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    match props.storage {
        Some(usage) => {
            children.push(
                section_label(
                    theme,
                    label("settings.free_up_space", "Free up space", props.locale),
                )
                .into_any_element(),
            );
            children.push(nav_row(
                props,
                "settings-storage-clear-cache",
                Icon::Database,
                label("settings.clear_cached_videos", "Clear cached videos", props.locale),
                label(
                    "settings.cached_videos_caption",
                    "{size}; videos download again when played",
                    props.locale,
                )
                .replace("{size}", &format_bytes(usage.video_cache_bytes)),
                SettingsAction::ClearVideoCache,
                cx,
                on_action,
            ));
            children.push(nav_row(
                props,
                "settings-storage-clear-downloads",
                Icon::Document,
                label("settings.clear_downloads", "Clear downloads", props.locale),
                label("settings.downloads_caption", "{size}; files you saved", props.locale)
                    .replace("{size}", &format_bytes(usage.downloads_bytes)),
                SettingsAction::ClearDownloads,
                cx,
                on_action,
            ));
            children.push(
                section_label(theme, label("settings.chats", "Chats", props.locale))
                    .into_any_element(),
            );
            if props.manage_rows.is_empty() {
                children.push(
                    empty_state(
                        theme,
                        label("settings.no_downloaded_media", "No downloaded media", props.locale),
                        label(
                            "settings.no_downloaded_media_caption",
                            "Media you save or play will appear here by chat.",
                            props.locale,
                        ),
                    )
                    .into_any_element(),
                );
            }
            for (index, row) in props.manage_rows.iter().enumerate() {
                children.push(person_row(
                    props,
                    ("settings-storage-chat", index),
                    &PersonRow { name: row.name, subtitle: row.subtitle },
                    label("app_lock.clear", "Clear", props.locale),
                    SettingsAction::ClearChatMedia(index),
                    cx,
                    on_action,
                ));
            }
            children.push(
                prose(
                    theme,
                    label("settings.clear_chat_note", "Clearing a chat here removes its saved downloads and cached videos only. The messages stay; clear or delete the chat itself from Chat history.", props.locale),
                )
                .into_any_element(),
            );
        }
        None => {
            children.push(
                empty_state(
                    theme,
                    label(
                        "settings.storage_unavailable",
                        "Storage usage unavailable",
                        props.locale,
                    ),
                    label(
                        "settings.storage_unmeasured",
                        "WhatNext has not measured its storage yet.",
                        props.locale,
                    ),
                )
                .into_any_element(),
            );
        }
    }
    div().flex().flex_col().children(children)
}

// ----------------------------------------------------------------
// Keyboard shortcuts dialog
// ----------------------------------------------------------------

/// The narrowest dialog body that still carries two
/// columns, the egui dialog rule: below it a column is
/// too narrow for the longest label beside its key caps,
/// so the rows stack in one column in table order.
const SHORTCUT_TWO_COLUMN_MIN_W: f32 = 720.0;

/// How many columns the row block lays out at `width`.
fn shortcut_column_count(width: f32) -> usize {
    if width >= SHORTCUT_TWO_COLUMN_MIN_W {
        2
    } else {
        1
    }
}

/// One key cap's width for `part`, the egui chip formula.
fn shortcut_chip_width(part: &str) -> f32 {
    (14.0 + part.chars().count().min(128) as f32 * 7.0).min(910.0)
}

/// The full width of a chord's key caps, gaps included.
fn shortcut_chips_width(chord: &str) -> f32 {
    let parts: Vec<&str> = chord.split('+').collect();
    (parts.iter().take(16).map(|part| shortcut_chip_width(part)).sum::<f32>()
        + 4.0 * parts.len().min(16).saturating_sub(1) as f32)
        .min(16_384.0)
}

/// Whether a row stacks its key caps under the label: the
/// label and the caps together exceed the row, so side by
/// side the caps would paint over the label's tail.
fn shortcut_row_stacks(row_w: f32, label_w: f32, chord: &str) -> bool {
    // A stray non-finite measure stacks, the safe shape:
    // caps under the label never paint over its tail.
    if !row_w.is_finite() || !label_w.is_finite() {
        return true;
    }
    label_w.min(16_384.0) + 12.0 + shortcut_chips_width(chord) > row_w.min(16_384.0)
}

/// The dialog card size for a window, the egui rule: the
/// window less its margins, capped at 880 by 640.
fn shortcuts_dialog_size(window_w: f32, window_h: f32) -> (f32, f32) {
    // A stray non-finite window read rests empty instead
    // of painting the dialog at NaN geometry.
    let axis = |value: f32, margin: f32, cap: f32| {
        if value.is_finite() { (value - margin).clamp(0.0, cap) } else { 0.0 }
    };
    (axis(window_w, 32.0, 880.0), axis(window_h, 48.0, 640.0))
}

/// One dialog row: the action label on the left, its
/// key-cap chips right-aligned, or under the label when
/// the row is too narrow for both, the egui row whole.
/// The 12 pt right inset keeps the caps clear of the
/// scroll bar over the content's right edge.
fn shortcut_dialog_row(
    theme: Theme,
    locale: Locale,
    shortcut: &platform::Shortcut,
    row_w: f32,
) -> AnyElement {
    let colors = theme.colors;
    let text = i18n::t(shortcut.label_key, locale);
    // The egui row measures the label at 13.5 pt; the
    // estimate here only decides the stack, never paint.
    let label_w = text.chars().count() as f32 * 6.75;
    let stacks = shortcut_row_stacks(row_w, label_w, shortcut.chord);
    let caps: Vec<AnyElement> = shortcut
        .chord
        .split('+')
        .map(|part| {
            div()
                .w(px(shortcut_chip_width(part)))
                .h(px(22.0))
                .flex_none()
                .rounded(px(5.0))
                .bg(colors.bg_panel_alt.gpui())
                .border_1()
                .border_color(colors.border.gpui())
                .flex()
                .items_center()
                .justify_center()
                .text_color(colors.text_secondary.gpui())
                .text_size(px(11.0))
                .child(part.to_string())
                .into_any_element()
        })
        .collect();
    let caps = div().flex().gap(px(4.0)).children(caps);
    let name = div()
        .min_w(px(0.0))
        .overflow_hidden()
        .truncate()
        .text_size(px(13.5))
        .text_color(colors.text_primary.gpui())
        .child(text.to_string());
    let row = a11y::A11y::new(Role::Label, format!("{text}, {}", shortcut.chord))
        .apply(div().id(shortcut.id).h(px(if stacks { 68.0 } else { 45.0 })).pr(px(12.0)).flex());
    if stacks {
        row.flex_col()
            .justify_center()
            .gap(px(theme.spacing.s2))
            .child(name)
            .child(div().flex().justify_end().child(caps))
            .into_any_element()
    } else {
        row.items_center()
            .gap(px(theme.spacing.s3))
            .child(div().flex_1().min_w(px(0.0)).child(name))
            .child(caps)
            .into_any_element()
    }
}

/// One section's rows in the reference dialog's row-major
/// order: at two columns the rows deal out across the
/// columns one row at a time, even rows down the left
/// column and odd rows down the right; one column keeps
/// the table order top to bottom.
fn shortcut_dialog_columns(
    theme: Theme,
    locale: Locale,
    section: ShortcutSection,
    body_w: f32,
) -> Div {
    // A stray body width rests finite instead of
    // painting unbounded shortcut columns.
    let body_w = if body_w.is_finite() { body_w.clamp(0.0, 16_384.0) } else { 0.0 };
    let rows: Vec<&platform::Shortcut> =
        platform::SHORTCUTS.iter().filter(|shortcut| shortcut.section == section).collect();
    let columns = shortcut_column_count(body_w);
    let column_w = if columns == 2 { (body_w - theme.spacing.s2) / 2.0 } else { body_w };
    let mut block = div().flex().gap(px(theme.spacing.s2));
    for column in 0..columns {
        let cells: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .filter(|(index, _)| index % columns == column)
            .map(|(_, shortcut)| shortcut_dialog_row(theme, locale, shortcut, column_w - 12.0))
            .collect();
        block = block.child(div().flex_1().min_w(px(0.0)).flex().flex_col().children(cells));
    }
    block
}

/// The Keyboard shortcuts modal, the egui dialog whole:
/// the settings list entry opens it directly over a dim,
/// label and key-cap rows in two columns (one at narrow
/// widths) with the Calls rows under their own heading,
/// scrollable, and one green OK pill at the bottom
/// right. There is no shortcuts settings page behind
/// the entry. The rows render from the platform
/// registry the bindings answer, so the dialog cannot
/// promise a chord the app does not honor. A backdrop
/// press or the OK pill closes through `on_close`;
/// Escape stays with the caller's shortcut gate.
pub fn shortcuts_dialog<T: 'static>(
    theme: Theme,
    locale: Locale,
    window_w: f32,
    window_h: f32,
    cx: &mut Context<T>,
    on_close: fn(&mut T, &mut Context<T>),
) -> Div {
    let colors = theme.colors;
    let (width, height) = shortcuts_dialog_size(window_w, window_h);
    let body_w = (width - 48.0).max(0.0);
    let ok = label("shortcuts.ok", "OK", locale);
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(colors.modal_backdrop.gpui())
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, _event, _window, cx| {
                on_close(this, cx);
            }),
        )
        .child(
            surface(theme)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|_this, _event, _window, cx| cx.stop_propagation()),
                )
                .w(px(width))
                .h(px(height))
                .p(px(theme.layout.dialog_padding))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(theme.type_scale.dialog_title))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label("shortcuts.title", "Keyboard shortcuts", locale)),
                )
                .child(
                    div()
                        .id("shortcuts-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .pt(px(theme.spacing.s3))
                        .child(shortcut_dialog_columns(
                            theme,
                            locale,
                            ShortcutSection::Main,
                            body_w,
                        ))
                        .child(
                            div()
                                .pt(px(theme.spacing.s4))
                                .pb(px(theme.spacing.s3))
                                .text_size(px(theme.type_scale.heading))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label("shortcuts.calls", "Calls", locale)),
                        )
                        .child(shortcut_dialog_columns(
                            theme,
                            locale,
                            ShortcutSection::Calls,
                            body_w,
                        )),
                )
                .child(
                    div().pt(px(theme.spacing.s3)).flex().justify_end().child(
                        a11y::default_button(ok.to_string())
                            .apply(div().id("shortcuts-ok"))
                            .px(px(theme.spacing.s5))
                            .py(px(theme.spacing.s2_5))
                            .rounded(px(theme.radius.button_medium))
                            .bg(colors.accent.gpui())
                            .text_color(colors.on_accent.gpui())
                            .text_size(px(theme.type_scale.body2))
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .child(ok)
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                on_close(this, cx);
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &KeyDownEvent, _window, cx| {
                                    if row_key_activates(event.keystroke.key.as_str()) {
                                        cx.stop_propagation();
                                        on_close(this, cx);
                                    }
                                },
                            )),
                    ),
                ),
        )
}

// ----------------------------------------------------------------
// Render
// ----------------------------------------------------------------

/// Render the standing page as a panel capped at the
/// 440 pt measure and following narrower surfaces
/// whole: header, then
/// the scrolling page body. The caller places it as the left
/// panel (root) or the content column (a page); this module
/// never positions itself absolutely and never opens a popup,
/// sub-pages drill in place through [`SettingsPage::parent`].
pub fn render<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    // The header constructs before the body so its
    // back stop registers ahead of the body stops,
    // the painted order the registry walks.
    let header = header(props, cx, on_action);
    let body: AnyElement = match props.state.page {
        SettingsPage::Root => root_body(props, cx, on_action).into_any_element(),
        SettingsPage::Profile => profile_body(props, cx, on_action).into_any_element(),
        SettingsPage::Privacy => privacy_body(props, cx, on_action).into_any_element(),
        SettingsPage::PrivacyAudience(kind) => {
            audience_body(props, kind, cx, on_action).into_any_element()
        }
        SettingsPage::PrivacyContacts(kind) => {
            privacy_contacts_body(props, kind, cx, on_action).into_any_element()
        }
        SettingsPage::BlockedContacts => blocked_body(props, cx, on_action).into_any_element(),
        SettingsPage::LockedChats => locked_body(props, cx, on_action).into_any_element(),
        SettingsPage::DefaultTimer => timer_body(props, cx, on_action).into_any_element(),
        SettingsPage::Chats => chats_body(props, cx, on_action).into_any_element(),
        SettingsPage::Wallpaper => wallpaper_body(props, cx, on_action).into_any_element(),
        SettingsPage::Notifications => notifications_body(props, cx, on_action).into_any_element(),
        SettingsPage::Appearance => appearance_body(props, cx, on_action).into_any_element(),
        SettingsPage::AppIcon => app_icon_body(props),
        SettingsPage::LinkedDevices => linked_devices_body(props, cx, on_action).into_any_element(),
        SettingsPage::NotificationCategory(kind) => {
            notification_category_body(props, kind, cx, on_action).into_any_element()
        }
        SettingsPage::Storage => storage_body(props, cx, on_action).into_any_element(),
        SettingsPage::ManageStorage => manage_storage_body(props, cx, on_action).into_any_element(),
        SettingsPage::Help => help_body(props, cx, on_action).into_any_element(),
        SettingsPage::HelpSub(kind) => help_sub_body(props, kind, cx, on_action),
        SettingsPage::Advanced => advanced_body(props, cx, on_action).into_any_element(),
        SettingsPage::CustomTheme => custom_theme_body(props, cx, on_action).into_any_element(),
        SettingsPage::AppLockSetup => app_lock_body(props, cx, on_action).into_any_element(),
        SettingsPage::RootDoor(kind) => root_door_body(props, kind, cx, on_action),
        SettingsPage::ChatDoor(kind) => chat_door_body(props, kind),
        SettingsPage::FontSize => font_size_body(props, cx, on_action).into_any_element(),
    };
    div()
        .w_full()
        .max_w(px(WIDTH))
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.colors.bg_panel.gpui())
        .text_color(theme.colors.text_primary.gpui())
        .child(header)
        .child(
            div()
                .id("settings-deep-scroll")
                .flex_1()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .pb(px(theme.spacing.s6))
                .child(
                    div()
                        .when(
                            props.state.page == SettingsPage::Root
                                && props.root_scroll_offset > 0.0,
                            |body_wrap| body_wrap.mt(px(-props.root_scroll_offset)),
                        )
                        .child(body),
                ),
        )
}

/// Render one named page from the caller's standing values,
/// whatever page `props.state` itself stands on. This is the
/// entry a shell door outside the settings panel calls: it
/// paints the same panel [`render`] paints (header with the
/// page's back step included), only the page is named by the
/// caller instead of read from state, and the caller's state
/// is not mutated. Actions still report through `on_action`,
/// so a tap on the back arrow arrives as
/// [`SettingsAction::Back`] and the caller decides where
/// back leads from a door that never opened the panel.
pub fn render_page<T: 'static>(
    page: SettingsPage,
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let state = props.state.at_page(page);
    let props = SettingsDeepProps { state: &state, ..*props };
    render(&props, cx, on_action)
}

/// The WhatNext custom theme page from the caller's standing
/// values; [`render_page`] named for its door.
pub fn render_custom_theme<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    render_page(SettingsPage::CustomTheme, props, cx, on_action)
}

/// The WhatNext app lock setup page from the caller's
/// standing values; [`render_page`] named for its door.
/// Setup only: this page arms, changes and turns off the
/// lock code. It is not the unlock screen a locked window
/// shows, and a caller routing a lock-now door here would
/// paint the setup switch where the code prompt belongs.
pub fn render_app_lock_setup<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    render_page(SettingsPage::AppLockSetup, props, cx, on_action)
}

/// The root header title: the account name while one
/// stands, else the page title. Drilled pages keep
/// their own title whole.
fn root_title(props: &SettingsDeepProps<'_>) -> String {
    let page = props.state.page;
    let name = props.profile_name.trim();
    if page == SettingsPage::Root && !name.is_empty() {
        name.to_owned()
    } else {
        label(page.title_key(), page.title(), props.locale).to_owned()
    }
}

/// The thought bubble's line over the root avatar: the
/// standing About, or the native placeholder while no
/// About stands, the egui bubble whole.
fn thought_bubble_text(props: &SettingsDeepProps<'_>) -> String {
    let about = props.about.trim();
    if about.is_empty() {
        label("settings.panel_mood_hint", "Share a thought", props.locale).to_owned()
    } else {
        about.to_owned()
    }
}

/// Root avatar disc diameter: a third of the panel
/// width, the native measure the egui block paints
/// (its radius is a sixth of the panel).
const ROOT_AVATAR_D: f32 = WIDTH / 3.0;
/// Thought bubble pill height, the egui bubble.
const ROOT_BUBBLE_H: f32 = 34.0;

/// One trailing icon seat on the mobile root header:
/// the frozen Android landing frame carries its
/// search, QR and edit seats at the header's right
/// edge over the doodle ground, no account title and
/// no search pill. Search and edit are doors the
/// panel already owns; the QR seat opens the honest
/// unavailable door, because no own-QR page stands
/// in this client yet.
fn root_header_icon<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: &'static str,
    icon: Icon,
    action: SettingsAction,
    margin_right: f32,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let name = match action {
        SettingsAction::EditProfile => {
            label("settings.panel_profile", "Profile", props.locale).to_string()
        }
        SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::QrCode)) => {
            label("settings.mobile_qr_code", "QR code", props.locale).to_string()
        }
        _ => label("settings.panel_search", "Search", props.locale).to_string(),
    };
    let focused = stop_focused(props, id);
    a11y::button(name)
        .apply(div().id(id))
        .size(px(40.0))
        .mr(px(margin_right))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(focused, |el| {
            el.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .child(icons::element_resting(
            icon,
            mobile_root_header_glyph(icon),
            theme.colors.text_primary,
        ))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            if row_key_activates(event.keystroke.key.as_str()) {
                cx.stop_propagation();
                on_action(this, action, cx);
            }
        }))
}

/// Page header: back arrow left of the title on drilled
/// pages, and at the root the account name as the title,
/// the egui panel head; an unnamed account keeps the
/// Settings title rather than an invented name. The
/// blocked page alone carries a trailing header action,
/// the egui add-contact icon button at the header's
/// right edge opening the contact list to block from.
fn header<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let page = props.state.page;
    if page.parent().is_some() || (page == SettingsPage::Root && mobile_panel(theme)) {
        register_button_stop(
            "settings-deep-back",
            || label("common.back", "Back", props.locale),
            SettingsAction::Back,
        );
    }
    let add_label = label("privacy.block_contact", "Block a contact", props.locale);
    if page == SettingsPage::BlockedContacts {
        register_button_stop(
            "settings-blocked-add",
            || add_label,
            SettingsAction::BlockContact,
        );
    }
    let back_focused = stop_focused(props, "settings-deep-back");
    let add_focused = stop_focused(props, "settings-blocked-add");
    // The mobile root stands the phone construction:
    // no account title in the header (the name stands
    // centred under the disc) and the search, QR and
    // edit seats at the right edge, the frozen landing
    // frame whole. The desktop panel keeps its title.
    let mobile_root = page == SettingsPage::Root && mobile_panel(theme);
    // Scrolled past the account block, the mobile root
    // header collapses to the account name and the
    // doodle ground leaves, the frozen scrolled frame.
    let mobile_root_collapsed = mobile_root && props.root_scroll_offset > 0.0;
    if mobile_root {
        register_button_stop(
            "settings-deep-search-icon",
            || label("settings.panel_search", "Search", props.locale),
            SettingsAction::EditSettingsSearch,
        );
        register_button_stop(
            "settings-deep-qr-code",
            || label("settings.mobile_qr_code", "QR code", props.locale),
            SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::QrCode)),
        );
        register_button_stop(
            "settings-deep-edit-profile",
            || label("settings.panel_profile", "Profile", props.locale),
            SettingsAction::EditProfile,
        );
    }
    // A drilled page below the native width stands
    // the phone toolbar the frozen chat settings
    // frame carries: the back ink and title ink at
    // their measured seats over the divider at
    // 53.5 pt, the Archived mobile header's
    // construction, where the desktop panel header
    // stood 64 pt with its title seat 69 pt in.
    // The mobile root and the desktop panel keep
    // their standing constructions whole.
    let mobile_page = page.parent().is_some() && mobile_panel(theme);
    let (back_glyph, back_x, title_gap) = mobile_page_back_seat();
    let mut bar = div()
        .relative()
        .overflow_hidden()
        .h(px(if mobile_page {
            MOBILE_PAGE_HEADER_H
        } else {
            theme.layout.header
        }))
        .px(px(if mobile_page || mobile_root {
            0.0
        } else {
            theme.spacing.s4
        }))
        .flex()
        .items_center()
        .gap(px(if mobile_page || mobile_root {
            0.0
        } else {
            theme.spacing.s3
        }))
        .when(mobile_root, |bar| bar.pb(px(16.0)))
        .when(mobile_page, |bar| {
            // The frame's ink centres near 23.5 pt
            // over the divider at 53.5 pt, so the
            // row centres 2 pt above the bar's own
            // centre; its divider stands a faint
            // step over the ground (near 22, 27, 31
            // on 11, 16, 20), never the desktop
            // border rung.
            bar.pr(px(theme.spacing.s4))
                .pb(px(5.0))
                .border_b_1()
                .border_color(
                    theme
                        .colors
                        .bg_panel
                        .mix(theme.colors.text_primary, 0.045)
                        .gpui(),
                )
        })
        .when(mobile_root && !mobile_root_collapsed, |bar| {
            bar.child(crate::conversation::doodle_layer(
                theme,
                theme.layout.chat_list,
                theme.layout.header,
            ))
        })
        .when(page.parent().is_some() || mobile_root, |bar| {
            bar.child(
                a11y::button(label("common.back", "Back", props.locale).to_string())
                    .apply(div().id("settings-deep-back"))
                    .when(mobile_page, |el| el.ml(px(back_x)))
                    .when(mobile_root, |el| el.ml(px(MOBILE_ROOT_SEAT_EDGE)))
                    .size(px(MOBILE_PAGE_BACK_DISC))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(back_focused, |el| {
                        el.bg(theme.colors.bg_search.gpui())
                            .border_1()
                            .border_color(theme.colors.focus_ring.gpui())
                    })
                    .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                    .child(icons::element_resting(
                        Icon::ArrowBack,
                        if mobile_page {
                            back_glyph
                        } else if mobile_root {
                            mobile_root_header_glyph(Icon::ArrowBack)
                        } else {
                            icons::SIZE_MENU
                        },
                        theme.colors.text_primary,
                    ))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::Back, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if row_key_activates(event.keystroke.key.as_str()) {
                            cx.stop_propagation();
                            on_action(this, SettingsAction::Back, cx);
                        }
                    })),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .when(mobile_page, |el| el.ml(px(title_gap)))
                .when(mobile_root, |el| el.ml(px(MOBILE_ROOT_TITLE_ML)))
                .overflow_hidden()
                .truncate()
                // The frame's title ink stands near
                // 38.5 pt wide and 15.5 pt tall for
                // the four-letter page name: the
                // dialog-title step at medium, over
                // the desktop heading semibold whose
                // ink stood 44 pt wide.
                .text_size(px(if mobile_page {
                    theme.type_scale.dialog_title
                } else {
                    theme.type_scale.heading
                }))
                .font_weight(if mobile_page {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::SEMIBOLD
                })
                .child(if mobile_root && !mobile_root_collapsed {
                    String::new()
                } else {
                    root_title(props)
                }),
        );
    if mobile_root {
        bar = bar
            .child(root_header_icon(
                props,
                "settings-deep-search-icon",
                Icon::Search,
                SettingsAction::EditSettingsSearch,
                MOBILE_ROOT_SEAT_GAP,
                cx,
                on_action,
            ))
            .child(root_header_icon(
                props,
                "settings-deep-qr-code",
                Icon::QrCode,
                SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::QrCode)),
                MOBILE_ROOT_SEAT_GAP,
                cx,
                on_action,
            ))
            .child(root_header_icon(
                props,
                "settings-deep-edit-profile",
                Icon::Edit,
                SettingsAction::EditProfile,
                MOBILE_ROOT_SEAT_EDGE,
                cx,
                on_action,
            ));
    }
    if page == SettingsPage::BlockedContacts {
        bar = bar.child(
            a11y::button(add_label.to_string())
                .apply(div().id("settings-blocked-add"))
                .size(px(BLOCKED_ADD_HIT))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(add_focused, |el| {
                    el.bg(theme.colors.bg_search.gpui())
                        .border_1()
                        .border_color(theme.colors.focus_ring.gpui())
                })
                .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                .child(icons::element_resting(
                    Icon::PersonAdd,
                    icons::SIZE_ROW,
                    theme.colors.text_secondary,
                ))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, SettingsAction::BlockContact, cx);
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                    if row_key_activates(event.keystroke.key.as_str()) {
                        cx.stop_propagation();
                        on_action(this, SettingsAction::BlockContact, cx);
                    }
                })),
        );
    }
    bar
}

/// One root menu entry before search filtering. The
/// action is the row's destination whole: Profile opens
/// the editor and Keyboard shortcuts opens the dialog,
/// the egui rows with no page behind them; every other
/// row opens its page.
struct RootEntry {
    id: &'static str,
    action: SettingsAction,
    icon: Icon,
    title_key: &'static str,
    title: &'static str,
    subtitle_key: &'static str,
    subtitle: &'static str,
}

/// The root rows in the egui panel order, whole: Profile,
/// Privacy, Chats, Notifications, Keyboard shortcuts,
/// Linked devices, Advanced and Help and feedback, one
/// flat list with no section label. Storage and data, Custom theme and App
/// lock carry no root row here, exactly as the egui panel
/// carries none: Storage drills from Chats, and Custom
/// theme and App lock from the head of Advanced, so every
/// door stays reachable at its page. No Account page
/// stands anywhere, the egui ruling.
/// Profile and Keyboard shortcuts carry no page, exactly
/// as the egui panel rows carry no tab: they open the
/// profile editor and the shortcuts dialog directly.
const ROOT_ROWS: &[RootEntry] = &[
    RootEntry {
        id: "settings-root-profile",
        action: SettingsAction::EditProfile,
        icon: Icon::AccountCircle,
        title_key: "settings.panel_profile",
        title: "Profile",
        subtitle_key: "settings.panel_profile_sub",
        subtitle: "Name, profile photo, username",
    },
    RootEntry {
        id: "settings-root-privacy",
        action: SettingsAction::OpenPage(SettingsPage::Privacy),
        icon: Icon::Lock,
        title_key: "settings.panel_privacy",
        title: "Privacy",
        subtitle_key: "settings.panel_privacy_sub",
        subtitle: "Blocked contacts, disappearing messages",
    },
    RootEntry {
        id: "settings-root-chats",
        action: SettingsAction::OpenPage(SettingsPage::Chats),
        icon: Icon::ChatLines,
        title_key: "settings.chats",
        title: "Chats",
        subtitle_key: "settings.panel_chats_sub",
        subtitle: "Theme, chat settings",
    },
    RootEntry {
        id: "settings-root-notifications",
        action: SettingsAction::OpenPage(SettingsPage::Notifications),
        icon: Icon::Bell,
        title_key: "settings.notifications",
        title: "Notifications",
        subtitle_key: "settings.panel_notifications_sub",
        subtitle: "Messages, groups, sounds",
    },
    RootEntry {
        id: "settings-root-shortcuts",
        action: SettingsAction::OpenShortcutsDialog,
        icon: Icon::Keyboard,
        title_key: "settings.panel_shortcuts",
        title: "Keyboard shortcuts",
        subtitle_key: "settings.panel_shortcuts_sub",
        subtitle: "Quick actions",
    },
    RootEntry {
        id: "settings-root-linked-devices",
        action: SettingsAction::OpenPage(SettingsPage::LinkedDevices),
        icon: Icon::Link,
        title_key: "connect.linked_devices",
        title: "Linked devices",
        subtitle_key: "settings.panel_linked_sub",
        subtitle: "This device, log out",
    },
    RootEntry {
        id: "settings-root-advanced",
        action: SettingsAction::OpenPage(SettingsPage::Advanced),
        icon: Icon::Settings,
        title_key: "settings.panel_advanced",
        title: "Advanced",
        subtitle_key: "settings.panel_advanced_sub",
        subtitle: "Renderer, quality, performance",
    },
    RootEntry {
        id: "settings-root-help",
        action: SettingsAction::OpenPage(SettingsPage::Help),
        icon: Icon::Help,
        title_key: "settings.panel_help",
        title: "Help and feedback",
        subtitle_key: "settings.panel_help_sub",
        subtitle: "Help Center, contact us, Privacy Policy",
    },
];

/// The mobile root rows in the frozen landing and
/// scrolled frame order whole: Subscription, Linked
/// devices, Account, Privacy, Lists, Chats, Appearance,
/// Broadcasts, Events, Notifications, Storage and data,
/// Parental controls, Accessibility and App language,
/// then Help and feedback and the WhatNext Advanced door
/// closing the list so no desktop door is lost at phone
/// width. Profile stands behind the header edit seat and
/// the account block, and Keyboard shortcuts stays a
/// desktop row. Appearance opens the native Appearance
/// page (chat theme, app icon, app theme), never the
/// WhatNext Custom theme page under Advanced,
/// Accessibility and App language open Advanced where
/// those choices stand, and the six doors with no
/// backing yet open their honest unavailable page.
const MOBILE_ROOT_ROWS: &[RootEntry] = &[
    RootEntry {
        id: "settings-root-subscription",
        action: SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::Subscription)),
        icon: Icon::Diamond,
        title_key: "settings.mobile_subscription",
        title: "Subscription",
        subtitle_key: "settings.mobile_subscription_sub",
        subtitle: "Explore premium benefits",
    },
    RootEntry {
        id: "settings-root-linked-devices",
        action: SettingsAction::OpenPage(SettingsPage::LinkedDevices),
        icon: Icon::Devices,
        title_key: "connect.linked_devices",
        title: "Linked devices",
        subtitle_key: "settings.mobile_linked_sub",
        subtitle: "Use WhatNext on other devices",
    },
    RootEntry {
        id: "settings-root-account",
        action: SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::Account)),
        icon: Icon::Key,
        title_key: "settings.mobile_account",
        title: "Account",
        subtitle_key: "settings.mobile_account_sub",
        subtitle: "Security notifications, change number",
    },
    RootEntry {
        id: "settings-root-privacy",
        action: SettingsAction::OpenPage(SettingsPage::Privacy),
        icon: Icon::Lock,
        title_key: "settings.panel_privacy",
        title: "Privacy",
        subtitle_key: "settings.panel_privacy_sub",
        subtitle: "Blocked contacts, disappearing messages",
    },
    RootEntry {
        id: "settings-root-lists",
        action: SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::Lists)),
        icon: Icon::SwitchAccount,
        title_key: "settings.mobile_lists",
        title: "Lists",
        subtitle_key: "settings.mobile_lists_sub",
        subtitle: "Manage people and groups",
    },
    RootEntry {
        id: "settings-root-chats",
        action: SettingsAction::OpenPage(SettingsPage::Chats),
        icon: Icon::ChatLines,
        title_key: "settings.chats",
        title: "Chats",
        subtitle_key: "settings.mobile_chats_sub",
        subtitle: "Chat history, backup",
    },
    RootEntry {
        id: "settings-root-appearance",
        action: SettingsAction::OpenPage(SettingsPage::Appearance),
        icon: Icon::Palette,
        title_key: "settings.mobile_appearance",
        title: "Appearance",
        subtitle_key: "settings.mobile_appearance_sub",
        subtitle: "Chat theme, app icon, app theme",
    },
    RootEntry {
        id: "settings-root-broadcasts",
        action: SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::Broadcasts)),
        icon: Icon::BroadcastMessage,
        title_key: "settings.mobile_broadcasts",
        title: "Broadcasts",
        subtitle_key: "settings.mobile_broadcasts_sub",
        subtitle: "Manage lists and send broadcasts",
    },
    RootEntry {
        id: "settings-root-events",
        action: SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::Events)),
        icon: Icon::CalendarMonth,
        title_key: "settings.mobile_events",
        title: "Events",
        subtitle_key: "settings.mobile_events_sub",
        subtitle: "View and manage events",
    },
    RootEntry {
        id: "settings-root-notifications",
        action: SettingsAction::OpenPage(SettingsPage::Notifications),
        icon: Icon::Bell,
        title_key: "settings.notifications",
        title: "Notifications",
        subtitle_key: "settings.mobile_notifications_sub",
        subtitle: "Messages, groups & call ringtones",
    },
    RootEntry {
        id: "settings-root-storage",
        action: SettingsAction::OpenPage(SettingsPage::Storage),
        icon: Icon::DataUsage,
        title_key: "settings.storage_data",
        title: "Storage and data",
        subtitle_key: "settings.panel_storage_sub",
        subtitle: "Network usage, auto-download",
    },
    RootEntry {
        id: "settings-root-parental",
        action: SettingsAction::OpenPage(SettingsPage::RootDoor(RootDoorKind::ParentalControls)),
        icon: Icon::ShieldPerson,
        title_key: "settings.mobile_parental",
        title: "Parental controls",
        subtitle_key: "settings.mobile_parental_sub",
        subtitle: "Settings for your family",
    },
    RootEntry {
        id: "settings-root-accessibility",
        action: SettingsAction::OpenPage(SettingsPage::Advanced),
        icon: Icon::AccessibilityNew,
        title_key: "settings.mobile_accessibility",
        title: "Accessibility",
        subtitle_key: "settings.mobile_accessibility_sub",
        subtitle: "Increase contrast, animations",
    },
    RootEntry {
        id: "settings-root-app-language",
        action: SettingsAction::OpenPage(SettingsPage::Advanced),
        icon: Icon::Language,
        title_key: "settings.mobile_app_language",
        title: "App language",
        subtitle_key: "settings.mobile_app_language_sub",
        subtitle: "English (device language)",
    },
    RootEntry {
        id: "settings-root-help",
        action: SettingsAction::OpenPage(SettingsPage::Help),
        icon: Icon::Help,
        title_key: "settings.panel_help",
        title: "Help and feedback",
        subtitle_key: "settings.panel_help_sub",
        subtitle: "Help Center, contact us, Privacy Policy",
    },
    RootEntry {
        id: "settings-root-advanced",
        action: SettingsAction::OpenPage(SettingsPage::Advanced),
        icon: Icon::Settings,
        title_key: "settings.panel_advanced",
        title: "Advanced",
        subtitle_key: "settings.panel_advanced_sub",
        subtitle: "Renderer, quality, performance",
    },
];

/// The root rows for the panel construction: the frozen
/// mobile order at phone width, the egui panel order on
/// the desktop panel.
fn root_rows(theme: Theme) -> &'static [RootEntry] {
    if mobile_panel(theme) {
        MOBILE_ROOT_ROWS
    } else {
        ROOT_ROWS
    }
}

/// The scrolled mobile root offset the frozen scrolled
/// frame stands at: the account block and the first
/// four rows (Subscription through Privacy) scrolled
/// away, the Privacy subtitle sliver still showing over
/// the Lists row under the collapsed name header. The
/// frame's Lists title ink stands near 101.5 pt; the
/// offset stands 10.5 pt past the earlier 526 pt seat
/// that left every scrolled row 10 to 11.5 pt low.
pub const MOBILE_ROOT_SCROLLED_OFFSET: f32 = 536.5;

/// The contact QR payload for one own phone number:
/// the native `wa.me` link over the number's digits
/// alone, so a formatted number encodes the same code
/// the phone paints. `None` when no digit stands, so
/// the door paints its honest pending line instead of
/// a code that reaches nobody.
#[must_use]
pub fn contact_qr_payload(phone: &str) -> Option<String> {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    (!digits.is_empty()).then(|| format!("https://wa.me/{digits}"))
}

/// One mobile root door page. Lists, Broadcasts and
/// the contact QR code stand on data this client
/// really holds: the custom lists and broadcast lists
/// the backend reports, each row opening its chats
/// or the broadcast page, and the own number encoded
/// as the native contact code. The Account rows are
/// phone-managed on a linked device, so each states
/// its own specific reason on tap instead of the
/// generic door line. Subscription, Events and
/// Parental controls carry no backing in this client
/// yet and keep the honest unavailable line whole.
fn root_door_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    kind: RootDoorKind,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let locale = props.locale;
    let mut children: Vec<AnyElement> = Vec::new();
    match kind {
        RootDoorKind::Lists => {
            if props.custom_lists.is_empty() {
                children.push(
                    empty_state(
                        theme,
                        label("labels.empty", "No labels yet", locale),
                        label(
                            "lists.intro_filters",
                            "Any list you create becomes a filter at the top of your Chats tab.",
                            locale,
                        ),
                    )
                    .into_any_element(),
                );
            }
            for (index, list) in props.custom_lists.iter().enumerate() {
                if index > 0 {
                    children.push(divider(theme).into_any_element());
                }
                children.push(row(
                    props,
                    ("settings-door-list", index).into(),
                    Some(Icon::SwitchAccount.into()),
                    list.name.to_owned(),
                    list.subtitle.to_owned(),
                    Trailing::Chevron,
                    false,
                    SettingsAction::OpenList(index),
                    cx,
                    on_action,
                ));
            }
            children.push(divider(theme).into_any_element());
            children.push(nav_row(
                props,
                "settings-door-list-create",
                Icon::ChatPlus,
                label("lists.new_entry", "New list", locale),
                label(
                    "lists.intro_private",
                    "Only you can see your lists.",
                    locale,
                )
                .to_owned(),
                SettingsAction::CreateList,
                cx,
                on_action,
            ));
        }
        RootDoorKind::Broadcasts => {
            if props.broadcast_lists.is_empty() {
                children.push(
                    empty_state(
                        theme,
                        label("chats.broadcast_empty", "No broadcast lists yet", locale),
                        label(
                            "chats.broadcast_empty_caption",
                            "Send a message to many people at once. Only people who have saved your number will receive it.",
                            locale,
                        ),
                    )
                    .into_any_element(),
                );
            }
            for (index, list) in props.broadcast_lists.iter().enumerate() {
                if index > 0 {
                    children.push(divider(theme).into_any_element());
                }
                children.push(row(
                    props,
                    ("settings-door-broadcast", index).into(),
                    Some(Icon::BroadcastMessage.into()),
                    list.name.to_owned(),
                    list.subtitle.to_owned(),
                    Trailing::Chevron,
                    false,
                    SettingsAction::OpenBroadcasts,
                    cx,
                    on_action,
                ));
            }
            children.push(divider(theme).into_any_element());
            children.push(nav_row(
                props,
                "settings-door-broadcast-manage",
                Icon::BroadcastMessage,
                label("chats.broadcast_lists", "Broadcast lists", locale),
                label(kind.subtitle_key(), kind.subtitle(), locale).to_owned(),
                SettingsAction::OpenBroadcasts,
                cx,
                on_action,
            ));
        }
        RootDoorKind::QrCode => {
            let matrix = props
                .phone
                .and_then(contact_qr_payload)
                .and_then(|payload| crate::connect::qr_matrix_for_payload(&payload));
            match matrix {
                Some(matrix) => {
                    children.push(contact_qr_card(props, &matrix).into_any_element());
                }
                None => {
                    children.push(
                        prose(
                            theme,
                            label(kind.subtitle_key(), kind.subtitle(), locale),
                        )
                        .into_any_element(),
                    );
                    children.push(
                        prose(
                            theme,
                            label(
                                "profile.my_phone_unavailable",
                                "Phone number unavailable",
                                locale,
                            ),
                        )
                        .into_any_element(),
                    );
                }
            }
        }
        RootDoorKind::Account => {
            // The native Account row set in its order.
            // Security notifications stand as a real
            // switch: the library reports a contact's
            // identity rotation, and this local choice
            // decides whether WhatNext speaks it. The
            // phone's own switch never syncs to a linked
            // device, so the prose under the row says
            // the two stand apart. The remaining rows
            // are phone-managed writes a linked device
            // cannot answer, so each tap states that
            // row's own reason, the specific wording
            // the catalog already carries.
            children.push(row(
                props,
                "settings-door-account-security".into(),
                Some(Icon::Lock.into()),
                label("settings.security_notifications", "Security notifications", locale)
                    .to_owned(),
                label(
                    "settings.security_notifications_caption",
                    "Get notified when a contact's security code changes",
                    locale,
                )
                .to_owned(),
                Trailing::Switch(props.state.security_notifications),
                false,
                SettingsAction::Toggle(SettingToggle::SecurityNotifications),
                cx,
                on_action,
            ));
            children.push(
                prose(
                    theme,
                    label(
                        "settings.security_notifications_local",
                        "This switch is only for WhatNext. It does not change the security notifications setting on your phone.",
                        locale,
                    ),
                )
                .into_any_element(),
            );
            for (index, (id, icon, title_key, title, caption_key, caption, notice_key)) in [
                (
                    "settings-door-account-two-step",
                    Icon::Key,
                    "settings.two_step",
                    "Two-step verification",
                    "settings.two_step_caption",
                    "Add an extra layer of security",
                    "shell.settings_two_step_unavailable",
                ),
                (
                    "settings-door-account-change-number",
                    Icon::Person,
                    "settings.change_number",
                    "Change number",
                    "settings.change_number_caption",
                    "Move your account to a new phone number",
                    "shell.settings_change_number_unavailable",
                ),
                (
                    "settings-door-account-info",
                    Icon::Document,
                    "settings.request_account_info",
                    "Request account info",
                    "settings.request_account_info_caption",
                    "Create a report of your account information",
                    "shell.settings_account_info_unavailable",
                ),
                (
                    "settings-door-account-delete",
                    Icon::Block,
                    "settings.delete_account",
                    "Delete my account",
                    "",
                    "",
                    "shell.settings_delete_account_unavailable",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let _ = index;
                children.push(divider(theme).into_any_element());
                children.push(row(
                    props,
                    id.into(),
                    Some(icon.into()),
                    label(title_key, title, locale).to_owned(),
                    label(caption_key, caption, locale).to_owned(),
                    Trailing::Chevron,
                    false,
                    SettingsAction::DoorNotice(notice_key),
                    cx,
                    on_action,
                ));
            }
        }
        RootDoorKind::Subscription | RootDoorKind::Events | RootDoorKind::ParentalControls => {
            children.push(
                prose(theme, label(kind.subtitle_key(), kind.subtitle(), locale))
                    .into_any_element(),
            );
            children.push(
                prose(
                    theme,
                    label(
                        "settings.door_unavailable",
                        "This setting is not available in WhatNext yet.",
                        locale,
                    ),
                )
                .into_any_element(),
            );
        }
    }
    div().flex().flex_col().children(children).into_any_element()
}

/// The own contact code on its white card, the native
/// QR page construction: the matrix over a quiet
/// margin, the profile name and number under it. The
/// card stays white in both schemes, as a code must.
fn contact_qr_card(props: &SettingsDeepProps<'_>, matrix: &crate::connect::QrMatrix) -> Div {
    let theme = props.theme;
    let side = 232.0_f32;
    // Pure black modules at an integer cell inside the
    // four-module quiet zone, the shared QR geometry:
    // a fractional cell with no quiet zone is a code a
    // scanner can refuse.
    let (cell, offset) = crate::connect::qr_paint_geometry(side, matrix.width);
    let code = div()
        .size(px(side))
        .relative()
        .overflow_hidden()
        .bg(Color::opaque(0xffffff).gpui())
        .child(
            div()
                .absolute()
                .left(px(offset))
                .top(px(offset))
                .child(crate::connect::qr_matrix_rows(
                    matrix,
                    cell,
                    Color::opaque(0x000000),
                )),
        );
    let mut card = div()
        .mx(px(theme.spacing.s4))
        .my(px(theme.spacing.s4))
        .p(px(theme.spacing.s5))
        .rounded(px(theme.radius.panel))
        .bg(Color::opaque(0xffffff).gpui())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s3))
        .child(code);
    if !props.profile_name.is_empty() {
        card = card.child(
            div()
                .text_size(px(theme.type_scale.heading))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Color::opaque(0x111b21).gpui())
                .child(props.profile_name.to_owned()),
        );
    }
    if let Some(phone) = props.phone {
        card = card.child(
            div()
                .text_size(px(theme.type_scale.body2))
                .text_color(Color::opaque(0x54656f).gpui())
                .child(phone.to_owned()),
        );
    }
    card
}

/// Whether a root entry survives the panel search: every
/// whitespace token of the query appears in its title or
/// subtitle. The whole of settings search, the native rule.
fn root_entry_matches(entry: &RootEntry, query: &str, locale: Locale) -> bool {
    let haystack = format!(
        "{} {} {} {}",
        entry.title,
        entry.subtitle,
        label(entry.title_key, entry.title, locale),
        label(entry.subtitle_key, entry.subtitle, locale)
    )
    .to_lowercase();
    query.split_whitespace().all(|token| haystack.contains(&token.to_lowercase()))
}

/// Whether the root search is filtering: a query of
/// spaces alone filters nothing, the egui panel rule
/// (it trims before deciding), so the account block
/// stands and every row shows exactly as with no query.
fn root_search_active(query: &str) -> bool {
    !query.trim().is_empty()
}

/// Whether the root search pill paints: always on the
/// desktop panel, and on the mobile construction only
/// while a query stands (at rest the header search
/// seat is the door, the frozen landing frame).
fn root_search_pill_stands(mobile: bool, query: &str) -> bool {
    !mobile || !query.is_empty()
}

fn root_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let query = props.search_query;
    // The mobile root carries no search pill at rest,
    // the frozen landing frame whole: search stands
    // behind the header seat, and the pill returns
    // only while a query stands so it stays editable
    // and clearable. The desktop panel keeps its pill.
    let mut children: Vec<AnyElement> = Vec::new();
    if root_search_pill_stands(mobile_panel(theme), query) {
        children.push(search_field(props, cx, on_action).into_any_element());
    }
    if !root_search_active(query) {
        children.push(account_block(props, cx, on_action).into_any_element());
        if sync_paused_row_stands(props.sync_paused, query) {
            children.push(sync_paused_row(props).into_any_element());
        }
    }
    let rows: Vec<&RootEntry> = root_rows(theme)
        .iter()
        .filter(|entry| root_entry_matches(entry, query, props.locale))
        .collect();
    for entry in &rows {
        children.push(root_row(props, entry, cx, on_action));
    }
    if rows.is_empty() {
        children.push(
            empty_state(
                theme,
                label("settings.no_match", "No settings match your search.", props.locale),
                "",
            )
            .into_any_element(),
        );
    }
    div().flex().flex_col().children(children)
}

/// Whether the sync-paused warning row stands on the
/// root panel: only while the drain stands interrupted
/// and no search query filters the panel, the egui
/// conditional row whole (the account block it follows
/// stands under the same query rule).
fn sync_paused_row_stands(sync_paused: bool, query: &str) -> bool {
    sync_paused && !root_search_active(query)
}

/// The warning row's two lines in `locale`, over the
/// keys the catalog already carries.
fn sync_paused_lines(locale: Locale) -> (&'static str, &'static str) {
    (
        label("settings.sync_paused", "Sync paused", locale),
        label(
            "settings.sync_paused_sub",
            "Some chats have not finished syncing. Sync continues when the connection returns.",
            locale,
        ),
    )
}

/// The conditional sync-paused warning row under the
/// account block: the yellow triangle with its mark and
/// the two lines beside it on the root rows' axis, the
/// egui row whole. A status row, not a destination: no
/// click target and no focus stop.
fn sync_paused_row(props: &SettingsDeepProps<'_>) -> Div {
    let theme = props.theme;
    let (title, subtitle) = sync_paused_lines(props.locale);
    let (row_h, seat_w, _) = root_row_measures(theme);
    div()
        .h(px(row_h))
        .mb(px(theme.spacing.s2))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s4))
        .child(div().w(px(seat_w)).flex_none().flex().justify_center().child(warning_triangle(theme)))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.half))
                .child(
                    div()
                        .text_size(px(theme.type_scale.body))
                        .line_height(px(theme.type_scale.leading_body))
                        .font_weight(FontWeight::MEDIUM)
                        .overflow_hidden()
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_color(theme.colors.text_secondary.gpui())
                        .text_size(px(theme.type_scale.body2))
                        .line_height(px(theme.type_scale.leading_body2))
                        .overflow_hidden()
                        .truncate()
                        .child(subtitle),
                ),
        )
}

/// The warning triangle with its mark, the egui
/// hand-painted polygon whole: an 11 pt half-width, the
/// apex 11 pt over the centre and the base 8.8 pt under
/// it, the mark semibold in the panel ink. The icon
/// registry carries no warning glyph, and inventing one
/// is out of bounds.
fn warning_triangle(theme: Theme) -> Div {
    let fill = theme.colors.warning;
    div()
        .relative()
        .w(px(22.0))
        .h(px(19.8))
        .flex_none()
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |bounds, _state, window, _cx| {
                    let mut builder = PathBuilder::fill();
                    for (index, (x, y)) in
                        [(11.0, 0.0), (22.0, 19.8), (0.0, 19.8)].iter().enumerate()
                    {
                        let at = point(bounds.origin.x + px(*x), bounds.origin.y + px(*y));
                        if index == 0 {
                            builder.move_to(at);
                        } else {
                            builder.line_to(at);
                        }
                    }
                    builder.close();
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, fill.gpui());
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .top(px(5.0))
                .left_0()
                .w_full()
                .text_center()
                .text_color(theme.colors.bg_panel.gpui())
                .text_size(px(theme.type_scale.caption))
                .line_height(px(theme.type_scale.leading_caption))
                .font_weight(FontWeight::SEMIBOLD)
                .child("!"),
        )
}

/// The panel search field. The text is caller-owned input;
/// the field paints the query or the native placeholder and
/// reports the clear tap.
fn search_field<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let query = props.search_query;
    register_button_stop(
        "settings-deep-search",
        || label("settings.panel_search", "Search", props.locale),
        SettingsAction::EditSettingsSearch,
    );
    if !query.is_empty() {
        register_button_stop(
            "settings-deep-search-clear",
            || label("settings.clear_search", "Clear search", props.locale),
            SettingsAction::ClearSearch,
        );
    }
    let search_focused = stop_focused(props, "settings-deep-search");
    let clear_focused = stop_focused(props, "settings-deep-search-clear");
    div().px(px(theme.spacing.s4)).pb(px(theme.spacing.s3)).child(
        a11y::text_input(
            label("settings.panel_search", "Search", props.locale).to_string(),
            query.to_string(),
            label("settings.panel_search", "Search", props.locale).to_string(),
        )
        .apply(div().id("settings-deep-search"))
        .h(px(theme.layout.search_pill))
        .rounded_full()
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .bg(theme.colors.bg_search.gpui())
        .when(search_focused, |field| field.border_1().border_color(theme.colors.focus_ring.gpui()))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, SettingsAction::EditSettingsSearch, cx);
        }))
        .child(icons::element_resting(Icon::Search, icons::SIZE_MENU, theme.colors.text_faint))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_color(
                    if query.is_empty() {
                        theme.colors.text_secondary
                    } else {
                        theme.colors.text_primary
                    }
                    .gpui(),
                )
                .text_size(px(theme.type_scale.dialog_body))
                .child(
                    if query.is_empty() {
                        label("settings.panel_search", "Search", props.locale)
                    } else {
                        query
                    }
                    .to_string(),
                ),
        )
        .when(!query.is_empty(), |field| {
            field.child(
                a11y::button(
                    label("settings.clear_search", "Clear search", props.locale).to_string(),
                )
                .apply(div().id("settings-deep-search-clear"))
                .size(px(theme.layout.hit_target_min))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(clear_focused, |el| {
                    el.border_1().border_color(theme.colors.focus_ring.gpui())
                })
                .child(icons::element_resting(
                    Icon::X,
                    icons::SIZE_ROW,
                    theme.colors.text_secondary,
                ))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    cx.stop_propagation();
                    on_action(this, SettingsAction::ClearSearch, cx);
                }))
                .on_key_down(cx.listener(
                    move |this, event: &KeyDownEvent, _window, cx| {
                        if row_key_activates(event.keystroke.key.as_str()) {
                            cx.stop_propagation();
                            on_action(this, SettingsAction::ClearSearch, cx);
                        }
                    },
                )),
            )
        }),
    )
}

/// The standing About with its emoji riding before it,
/// the egui row whole; empty while no About stands.
fn about_with_emoji(props: &SettingsDeepProps<'_>) -> String {
    let emoji = props.about_emoji.trim();
    if emoji.is_empty() || props.about.trim().is_empty() {
        props.about.to_owned()
    } else {
        format!("{emoji} {}", props.about)
    }
}

/// The root account block, the egui panel head whole:
/// the thought bubble over its two descending tail dots
/// and the own avatar disc large and centred under
/// them. The whole block is the account menu's door,
/// as in egui; the Profile row below opens the editor.
/// The bubble carries the standing About, or the native
/// placeholder line while none stands.
/// The account block's whole measured height: bubble,
/// its two tail dots, the disc and the bottom pad. The
/// block reserves this height and never shrinks: in the
/// scrolling root column the bubble and the disc
/// wrapper used to collapse to zero height and paint
/// over the Profile, Privacy and Chats rows below, the
/// bubble invisible and only its tail dots standing
/// in flow.
#[cfg(test)]
fn account_block_height(bottom_pad: f32) -> f32 {
    account_block_height_for(ROOT_AVATAR_D, bottom_pad, 0.0)
}

/// The account block height at one disc measure, with
/// `name_h` of centred name and username lines under
/// the disc on the mobile construction (zero on the
/// desktop panel, whose title carries the name).
fn account_block_height_for(avatar_d: f32, bottom_pad: f32, name_h: f32) -> f32 {
    let dot_big = avatar_d * 0.15;
    let dot_small = avatar_d * 0.075;
    ROOT_BUBBLE_H - dot_big * 0.225 + dot_big + 2.0 + dot_small + 7.0 + avatar_d + name_h
        + bottom_pad
}

/// The name measure the account block reserves: the
/// mobile name line whole, whether the reserved
/// username stands under it or not. The username
/// flow (its 6 pt gap and body2 leading under the
/// 32 pt name line lifted 26 pt over the disc
/// spacer) sums to the same 32 pt, so the line
/// paints inside the reserved measure and the rows
/// below keep their seats either way. Reserving the
/// leading on top of the name line stood the block
/// 20 pt taller the moment a username landed and
/// pushed every root row a leading below its frame
/// seat. The desktop panel carries the name in the
/// header title and reserves nothing.
fn account_block_name_h(mobile: bool) -> f32 {
    if mobile { MOBILE_ROOT_NAME_H } else { 0.0 }
}

fn account_block<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let bubble = thought_bubble_text(props);
    let name = props.profile_name.trim();
    let block_label = if name.is_empty() { bubble.clone() } else { format!("{name}, {bubble}") };
    register_button_stop(
        "settings-deep-account",
        || block_label.as_str(),
        SettingsAction::OpenAccountMenu,
    );
    let focused = stop_focused(props, "settings-deep-account");
    // Tail dots sized off the disc, the egui measure:
    // the larger tucked under the pill, the smaller
    // below it, pointing at the avatar. The mobile
    // construction stands the frame's smaller disc
    // with the centred name (and the reserved
    // username while one stands) under it, over the
    // doodle band; the desktop panel keeps its disc
    // and carries the name in the header title.
    let mobile = mobile_panel(theme);
    let avatar_d = if mobile { MOBILE_ROOT_AVATAR_D } else { ROOT_AVATAR_D };
    let username = props.username.map(str::trim).filter(|name| !name.is_empty());
    let name_h = account_block_name_h(mobile);
    let dot_big = avatar_d * 0.15;
    let dot_small = avatar_d * 0.075;
    let block_h = account_block_height_for(avatar_d, theme.spacing.s3, name_h);
    a11y::button(block_label)
        .apply(div().id("settings-deep-account"))
        .relative()
        .overflow_hidden()
        .flex()
        .flex_col()
        .flex_none()
        .h(px(block_h))
        .items_center()
        .px(px(theme.spacing.s4))
        .pb(px(theme.spacing.s3))
        .cursor_pointer()
        .when(focused, |el| {
            el.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .when(mobile, |block| {
            block
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(MOBILE_ROOT_DOODLE_H))
                        .overflow_hidden()
                        .child(crate::conversation::doodle_layer_at(
                            theme,
                            theme.layout.chat_list,
                            MOBILE_ROOT_DOODLE_H,
                            theme.layout.header,
                        )),
                )
                // The disc paints behind the bubble at
                // the frame seat; the flow spacer below
                // keeps the name and rows where they
                // stand.
                .child(
                    div()
                        .absolute()
                        .top(px(MOBILE_ROOT_DISC_TOP))
                        .left(px((theme.layout.chat_list - avatar_d) / 2.0))
                        .child(crate::avatar::seeded_bytes_hero(
                            theme,
                            props.profile_name,
                            crate::avatar::AvatarKind::Own,
                            props.own_photo,
                            avatar_d,
                            0,
                        )),
                )
        })
        .child(
            div()
                .max_w_full()
                .when(mobile, |el| {
                    el.max_w(px(MOBILE_ROOT_BUBBLE_MAX_W))
                        .mt(px(-MOBILE_ROOT_BUBBLE_LIFT))
                })
                .flex_none()
                .h(px(if mobile {
                    MOBILE_ROOT_BUBBLE_H
                } else {
                    ROOT_BUBBLE_H
                }))
                .px(px(if mobile {
                    theme.spacing.s4
                } else {
                    theme.spacing.s4_5
                }))
                .rounded_full()
                .flex()
                .items_center()
                .overflow_hidden()
                .bg(theme.colors.bg_search.gpui())
                .text_color(theme.colors.text_secondary.gpui())
                .text_size(px(if mobile {
                    theme.type_scale.caption
                } else {
                    theme.type_scale.body2
                }))
                .child(div().min_w(px(0.0)).overflow_hidden().truncate().child(bubble)),
        )
        .child(
            div()
                .mt(px(if mobile { -14.5 } else { -dot_big * 0.225 }))
                .size(px(dot_big))
                .flex_none()
                .rounded_full()
                .bg(theme.colors.bg_search.gpui()),
        )
        .child(
            div()
                .mt(px(2.0))
                .size(px(dot_small))
                .flex_none()
                .rounded_full()
                .bg(theme.colors.bg_search.gpui()),
        )
        .child(
            div()
                .mt(px(if mobile { 14.68 } else { 7.0 }))
                .flex_none()
                .h(px(avatar_d))
                .when(!mobile, |el| {
                    el.child(crate::avatar::seeded_bytes(
                        theme,
                        props.profile_name,
                        crate::avatar::AvatarKind::Own,
                        props.own_photo,
                        avatar_d,
                        0,
                    ))
                }),
        )
        .when(mobile, |block| {
            block.child(
                div()
                    .mt(px(-MOBILE_ROOT_NAME_LIFT))
                    .flex_none()
                    .h(px(MOBILE_ROOT_NAME_H))
                    .flex()
                    .items_end()
                    .max_w(px(theme.layout.chat_list - MOBILE_ROOT_NAME_MAX_TRIM))
                    .overflow_hidden()
                    .truncate()
                    .text_size(px(24.0))
                    .line_height(px(MOBILE_ROOT_NAME_H))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if name.is_empty() {
                        label("settings.panel_profile", "Profile", props.locale).to_string()
                    } else {
                        name.to_string()
                    }),
            )
        })
        .when(mobile, |block| {
            // The account switcher chevron on the name
            // line, absolute at the frame seat; the
            // block's own click opens the account menu,
            // so the mark carries no seat of its own.
            let glyph = mobile_ink_glyph(Icon::ChevronDown, MOBILE_ROOT_CHEVRON_INK_W);
            block.child(
                div()
                    .absolute()
                    .top(px(MOBILE_ROOT_CHEVRON_TOP - glyph / 2.0))
                    .right(px(MOBILE_ROOT_CHEVRON_RIGHT - glyph / 2.0))
                    .child(icons::element_resting(
                        Icon::ChevronDown,
                        glyph,
                        theme.colors.text_secondary,
                    )),
            )
        })
        .when(mobile && username.is_some(), |block| {
            block.child(
                div()
                    .mt(px(MOBILE_ROOT_USERNAME_GAP))
                    .flex_none()
                    .max_w_full()
                    .overflow_hidden()
                    .truncate()
                    .text_color(theme.colors.text_secondary.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .line_height(px(theme.type_scale.leading_body2))
                    .child(format!("@{}", username.unwrap_or_default())),
            )
        })
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, SettingsAction::OpenAccountMenu, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            if row_key_activates(event.keystroke.key.as_str()) {
                cx.stop_propagation();
                on_action(this, SettingsAction::OpenAccountMenu, cx);
            }
        }))
}

/// One root menu row: icon, title and subtitle on the
/// native two-line rhythm, 56 pt on the desktop panel
/// and the measured 78 pt pitch on the mobile
/// construction, update dot on Help while a release
/// waits.
fn root_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    entry: &RootEntry,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let action = entry.action;
    let id = entry.id;
    register_button_stop(
        id,
        || label(entry.title_key, entry.title, props.locale),
        action,
    );
    let focused = stop_focused(props, id);
    let (row_h, seat_w, icon_size) = root_row_measures(theme);
    a11y::button(label(entry.title_key, entry.title, props.locale).to_string())
        .with_description(label(entry.subtitle_key, entry.subtitle, props.locale).to_string())
        .apply(div().id(id))
        .h(px(row_h))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s4))
        .rounded(px(theme.radius.small))
        .cursor_pointer()
        .when(focused, |el| {
            el.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .child({
            let seat = if mobile_panel(theme) && id == "settings-root-subscription" {
                // The frame subscription mark is a diamond
                // outline with a filled star centred in it:
                // the diamond glyph at its measured ink
                // width with the star glyph over its centre,
                // both real registry outlines, no traced path.
                let glyph = mobile_root_row_glyph(entry.icon);
                let star = mobile_ink_glyph(Icon::Star, 8.5);
                div()
                    .relative()
                    .w(px(seat_w))
                    .h(px(glyph))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(icons::element_resting(
                        entry.icon,
                        glyph,
                        theme.colors.text_secondary,
                    ))
                    .child(
                        div()
                            .absolute()
                            .left(px((seat_w - star) / 2.0))
                            .top(px((glyph - star) / 2.0 - 1.0))
                            .child(icons::element_selected(
                                Icon::Star,
                                star,
                                theme.colors.text_secondary,
                            )),
                    )
            } else {
                icon_seat_sized(
                    theme,
                    entry.icon.into(),
                    seat_w,
                    if mobile_panel(theme) {
                        mobile_root_row_glyph(entry.icon)
                    } else {
                        icon_size
                    },
                )
            };
            if mobile_panel(theme) {
                let (dx, dy) = mobile_root_row_glyph_offset(entry.id);
                div().relative().left(px(dx)).top(px(dy)).child(seat)
            } else {
                div().child(seat)
            }
        })
        .child(text_block(
            theme,
            label(entry.title_key, entry.title, props.locale).to_string(),
            label(entry.subtitle_key, entry.subtitle, props.locale).to_string(),
        ))
        .when(
            action == SettingsAction::OpenPage(SettingsPage::Help) && props.update_available,
            |row| row.child(div().size(px(8.0)).rounded_full().bg(theme.colors.accent.gpui())),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            if row_key_activates(event.keystroke.key.as_str()) {
                cx.stop_propagation();
                on_action(this, action, cx);
            }
        }))
        .into_any_element()
}

// ----------------------------------------------------------------
// Profile (own-profile editor)
// ----------------------------------------------------------------

/// The Edit profile page in the egui panel's anatomy: the
/// large avatar disc (a standing photo under its camera
/// badge, the camera-plus placeholder while none stands;
/// the whole disc is the change-photo button and native
/// has no remove-photo button), then About, Name, the
/// reserved username and
/// Phone sections in that order, each a muted label over
/// its content row. There is no global save button: a
/// field's inline editor commits that field, and the photo
/// saves as it is picked. While a save is in flight the
/// rows lock and the saving line stands; a refusal speaks
/// under the form with the draft kept whole. The username
/// row is display only (no username edit command stands in
/// the backend contract) and says so instead of offering a
/// pencil that saves nowhere.
fn profile_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let editor = props.profile_editor;
    let saving = editor.is_some_and(|editor| editor.saving);
    let mut children: Vec<AnyElement> = vec![profile_avatar(props, saving, cx, on_action)];
    children.push(profile_field_section(props, ProfileField::About, cx, on_action));
    children.push(profile_field_section(props, ProfileField::Name, cx, on_action));
    if let Some(username) = props.username.filter(|name| !name.trim().is_empty()) {
        // The label claims reserved only on the
        // read-back's state proof; an active handle, or
        // one the fallback read without a state, stands
        // under the plain username label.
        let (label_key, label_text) = if props.username_reserved {
            ("profile.my_reserved_username", "Reserved username")
        } else {
            ("profile.my_username", "Username")
        };
        children.push(
            section_label(theme, label(label_key, label_text, props.locale)).into_any_element(),
        );
        children.push(profile_readout_row(
            props,
            Some(Icon::AtSign),
            username.trim().to_owned(),
            Icon::Copy,
            Some(SettingsAction::CopyProfileUsername),
            cx,
            on_action,
        ));
        children.push(
            prose(
                theme,
                label(
                    "profile.my_username_unavailable",
                    "Username editing is not available in WhatNext yet.",
                    props.locale,
                ),
            )
            .into_any_element(),
        );
    }
    if let Some(phone) = props.phone.filter(|phone| !phone.trim().is_empty()) {
        children.push(
            section_label(theme, label("profile.my_phone", "Phone", props.locale))
                .into_any_element(),
        );
        children.push(profile_readout_row(
            props,
            Some(Icon::Phone),
            phone.trim().to_owned(),
            Icon::Copy,
            Some(SettingsAction::CopyProfilePhone),
            cx,
            on_action,
        ));
    }
    if saving {
        children.push(
            prose(
                theme,
                label("profile.my_saving", "Saving to your account\u{2026}", props.locale),
            )
            .into_any_element(),
        );
    } else if let Some(failed) = editor.and_then(|editor| editor.failed.as_deref()) {
        children.push(
            div()
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s2))
                .text_color(theme.colors.danger.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(failed.to_owned())
                .into_any_element(),
        );
    }
    div().flex().flex_col().children(children)
}

/// Profile avatar disc diameter.
const PROFILE_AVATAR_D: f32 = 128.0;
/// Photo-less profile disc and glyph, the native pair the
/// egui editor paints (`OWN_AVATAR_PAIR_NEW_CHAT`): a dark
/// teal disc with the camera-plus glyph, never the own
/// silhouette and never a camera badge over nothing.
const PROFILE_PLACEHOLDER_DISC: Color = Color::opaque(0x09_2d2f);
const PROFILE_PLACEHOLDER_GLYPH: Color = Color::opaque(0x42_c7b8);
/// Camera badge diameter over a standing photo, the egui
/// badge (radius 14, centred 0.72 radii out on both axes).
const PROFILE_BADGE_D: f32 = 28.0;

/// Whether a decodable own photo stands, the egui
/// `photo_texture.is_some()` branch: bytes that sniff as
/// no image paint the placeholder, not a broken disc.
fn profile_photo_stands(own_photo: Option<&[u8]>) -> bool {
    own_photo.is_some_and(|bytes| crate::avatar::photo_source(bytes).is_some())
}

/// The centred avatar disc, the native change-photo
/// affordance: a standing photo under the small camera
/// badge at its lower right, or the camera-plus
/// placeholder disc while no photo stands. A tap asks
/// the caller for its file picker; while a save is in
/// flight the disc rests.
fn profile_avatar<T: 'static>(
    props: &SettingsDeepProps<'_>,
    saving: bool,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    if !saving {
        register_button_stop(
            "settings-profile-photo",
            || label("profile.my_change_photo", "Change profile photo", props.locale),
            SettingsAction::ChangeProfilePhoto,
        );
    }
    let focused = !saving && stop_focused(props, "settings-profile-photo");
    let photo_stands = profile_photo_stands(props.own_photo);
    let disc = a11y::button(
        label("profile.my_change_photo", "Change profile photo", props.locale).to_string(),
    )
    .apply(div().id("settings-profile-photo"))
    .relative()
    .size(px(PROFILE_AVATAR_D))
    .flex_none()
    .rounded_full()
    .when(focused, |disc| disc.border_1().border_color(theme.colors.focus_ring.gpui()))
    .when(photo_stands, |disc| {
        disc.child(crate::avatar::seeded_bytes(
            theme,
            props.profile_name,
            crate::avatar::AvatarKind::Own,
            props.own_photo,
            PROFILE_AVATAR_D,
            0,
        ))
        .child(
            div()
                .absolute()
                .right(px(4.0))
                .bottom(px(4.0))
                .size(px(PROFILE_BADGE_D))
                .rounded_full()
                .bg(theme.colors.accent.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(
                    Icon::PhotoCamera,
                    icons::SIZE_ROW,
                    theme.colors.on_accent,
                )),
        )
    })
    .when(!photo_stands, |disc| {
        disc.child(
            div()
                .size(px(PROFILE_AVATAR_D))
                .rounded_full()
                .bg(PROFILE_PLACEHOLDER_DISC.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(
                    Icon::AddPhoto,
                    PROFILE_AVATAR_D / 2.0 * 0.95,
                    PROFILE_PLACEHOLDER_GLYPH,
                )),
        )
    });
    let disc = if saving {
        disc
    } else {
        disc.cursor_pointer()
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, SettingsAction::ChangeProfilePhoto, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if row_key_activates(event.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    on_action(this, SettingsAction::ChangeProfilePhoto, cx);
                }
            }))
    };
    div()
        .flex()
        .flex_none()
        .justify_center()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s5))
        .child(disc)
        .into_any_element()
}

/// One editable section: the muted label, then the content
/// row with its pencil, or the inline editor while this
/// field stands open (the field box, the hint or counter
/// line, and the cancel / save pair, the egui editor).
fn profile_field_section<T: 'static>(
    props: &SettingsDeepProps<'_>,
    field: ProfileField,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let editor = props.profile_editor;
    let editing = editor.is_some_and(|editor| editor.editing == Some(field));
    let saving = editor.is_some_and(|editor| editor.saving);
    let mut section = div()
        .flex()
        .flex_col()
        .child(section_label(theme, label(field.label_key(), field.label(), props.locale)));
    if editing {
        let draft = editor.map_or("", |editor| editor.draft(field));
        let placeholder = match field {
            ProfileField::Name => label("profile.my_name_placeholder", "Your name", props.locale),
            ProfileField::About => {
                label("profile.my_about_prompt", "Share a thought", props.locale)
            }
        };
        let shown = if draft.is_empty() { placeholder.to_owned() } else { draft.to_owned() };
        let field_id = match field {
            ProfileField::Name => "settings-profile-name-field",
            ProfileField::About => "settings-profile-about-field",
        };
        register_button_stop(
            field_id,
            || label(field.label_key(), field.label(), props.locale),
            SettingsAction::EditProfileField(field),
        );
        let field_focused = stop_focused(props, field_id);
        section = section.child(
            div().px(px(theme.spacing.s4)).child(
                a11y::text_input(
                    label(field.label_key(), field.label(), props.locale).to_string(),
                    draft.to_string(),
                    placeholder.to_string(),
                )
                .apply(div().id(field_id))
                .min_h(px(theme.layout.search_pill))
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s2_5))
                .flex()
                .items_center()
                .rounded(px(theme.radius.micro))
                .border_1()
                .border_color(
                    if field_focused { theme.colors.focus_ring } else { theme.colors.accent }
                        .gpui(),
                )
                .cursor_pointer()
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, SettingsAction::EditProfileField(field), cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(theme.type_scale.body))
                        .text_color(
                            if draft.is_empty() {
                                theme.colors.text_secondary
                            } else {
                                theme.colors.text_primary
                            }
                            .gpui(),
                        )
                        .child(shown),
                ),
            ),
        );
        let note = match field {
            ProfileField::Name => label(
                "profile.my_name_hint",
                "This is the name other people see for you.",
                props.locale,
            )
            .to_owned(),
            ProfileField::About => {
                format!("{}/{ABOUT_MAX_CHARS}", draft.chars().count())
            }
        };
        let error = editor.and_then(|editor| editor.validation_error(field));
        section = section.child(
            div()
                .px(px(theme.spacing.s4))
                .pt(px(theme.spacing.s2))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(theme.type_scale.caption))
                        .text_color(
                            if error.is_some() {
                                theme.colors.danger
                            } else {
                                theme.colors.text_secondary
                            }
                            .gpui(),
                        )
                        .child(error.map_or(note, |(key, fallback)| {
                            label(key, fallback, props.locale).to_owned()
                        })),
                )
                .child(profile_icon_button(
                    props,
                    match field {
                        ProfileField::Name => "settings-profile-name-cancel",
                        ProfileField::About => "settings-profile-about-cancel",
                    },
                    label("common.cancel", "Cancel", props.locale),
                    Icon::X,
                    !saving,
                    SettingsAction::CancelProfileEdit,
                    cx,
                    on_action,
                ))
                .child(profile_icon_button(
                    props,
                    match field {
                        ProfileField::Name => "settings-profile-name-save",
                        ProfileField::About => "settings-profile-about-save",
                    },
                    label("common.save", "Save", props.locale),
                    Icon::Check,
                    !saving && error.is_none(),
                    SettingsAction::SaveProfileField(field),
                    cx,
                    on_action,
                )),
        );
    } else {
        let (value, muted) = match field {
            ProfileField::Name => {
                if props.profile_name.trim().is_empty() {
                    (
                        label("profile.my_name_placeholder", "Your name", props.locale).to_owned(),
                        true,
                    )
                } else {
                    (props.profile_name.to_owned(), false)
                }
            }
            ProfileField::About => {
                if props.about.trim().is_empty() {
                    (
                        label("profile.my_about_prompt", "Share a thought", props.locale)
                            .to_owned(),
                        true,
                    )
                } else {
                    (about_with_emoji(props), false)
                }
            }
        };
        let leading = match field {
            ProfileField::Name => None,
            ProfileField::About => Some(Icon::Smile),
        };
        section = section
            .child(profile_value_row(props, field, leading, value, muted, saving, cx, on_action));
        if field == ProfileField::About {
            section = section.child(prose(theme, props.about_duration));
        }
    }
    section.into_any_element()
}

/// The content row of a closed field: leading mark, value,
/// pencil at the right edge. The whole row opens the
/// editor, the native rhythm; while a save is in flight it
/// rests.
#[allow(clippy::too_many_arguments)]
fn profile_value_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    field: ProfileField,
    leading: Option<Icon>,
    value: String,
    muted: bool,
    saving: bool,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let id = match field {
        ProfileField::Name => "settings-profile-name",
        ProfileField::About => "settings-profile-about",
    };
    let action = match field {
        ProfileField::Name => SettingsAction::EditProfileField(field),
        ProfileField::About => SettingsAction::OpenAboutDialog,
    };
    if !saving {
        register_button_stop(id, || value.as_str(), action);
    }
    let focused = stop_focused(props, id);
    let row = a11y::button(value.clone())
        .apply(div().id(id))
        .mx(px(theme.spacing.s2))
        .px(px(theme.spacing.s2))
        .min_h(px(46.0))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.small))
        .when(focused && !saving, |row| {
            row.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .when_some(leading, |row, icon| {
            row.child(icons::element_resting(icon, icons::SIZE_MENU, theme.colors.accent))
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body))
                .text_color(
                    if muted { theme.colors.text_secondary } else { theme.colors.text_primary }
                        .gpui(),
                )
                .child(value),
        )
        .child(icons::element_resting(Icon::Edit, icons::SIZE_ROW, theme.colors.text_secondary));
    let row = if saving {
        row
    } else {
        row.cursor_pointer()
            .hover(|style| style.bg(theme.colors.bg_search.gpui()))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if row_key_activates(event.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    on_action(this, action, cx);
                }
            }))
    };
    row.into_any_element()
}

/// A display-only content row (reserved username, phone):
/// leading mark, value, trailing mark. Only a row with an
/// action (the phone copy) answers a tap.
fn profile_readout_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    leading: Option<Icon>,
    value: String,
    trailing: Icon,
    action: Option<SettingsAction>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let copy_label = action.map(|action| {
        register_joined_button_stop(
            if action == SettingsAction::CopyProfileUsername {
                "settings-profile-username"
            } else {
                "settings-profile-phone"
            },
            &[label("common.copy", "Copy", props.locale), ": ", &value],
            action,
        )
    });
    let row_id = if action == Some(SettingsAction::CopyProfileUsername) {
        "settings-profile-username"
    } else {
        "settings-profile-phone"
    };
    let focused = action.is_some() && stop_focused(props, row_id);
    let base = div().id(row_id);
    let row = if let Some(copy_label) = copy_label {
        base.role(Role::Button).aria_label(copy_label)
    } else {
        base
    };
    let row = row
        .mx(px(theme.spacing.s2))
        .px(px(theme.spacing.s2))
        .min_h(px(46.0))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.small))
        .when(focused, |row| {
            row.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .when_some(leading, |row, icon| {
            row.child(icons::element_resting(icon, icons::SIZE_MENU, theme.colors.text_secondary))
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body))
                .child(value),
        )
        .child(icons::element_resting(trailing, icons::SIZE_ROW, theme.colors.text_secondary));
    let row = match action {
        Some(action) => row
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.bg_search.gpui()))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if row_key_activates(event.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    on_action(this, action, cx);
                }
            })),
        None => row,
    };
    row.into_any_element()
}

/// One round editor control (cancel, save). A disabled
/// control paints faint and answers nothing, so a refused
/// draft cannot dispatch.
#[allow(clippy::too_many_arguments)]
fn profile_icon_button<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: &'static str,
    stop_label: &'static str,
    icon: Icon,
    enabled: bool,
    action: SettingsAction,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    if enabled {
        register_button_stop(id, || stop_label, action);
    }
    let focused = enabled && stop_focused(props, id);
    let button = a11y::button(stop_label.to_string())
        .apply(div().id(id))
        .size(px(theme.layout.hit_target_min))
        .flex_none()
        .rounded_full()
        .when(focused, |button| {
            button
                .bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .flex()
        .items_center()
        .justify_center()
        .child(icons::element_resting(
            icon,
            icons::SIZE_ROW,
            if enabled { theme.colors.accent } else { theme.colors.text_faint },
        ));
    let button = if enabled {
        button
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.bg_search.gpui()))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if row_key_activates(event.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    on_action(this, action, cx);
                }
            }))
    } else {
        button
    };
    button.into_any_element()
}

/// The About dialog over the profile page, sliced to the
/// egui modal whole: scrim, X plus title, the emoji button
/// beside the rounded thought field with its 0/50 counter,
/// the visibility row, the duration outlined dropdown with
/// its until line, the preset list, and the confirm check
/// FAB. Confirming writes the picks and raises the save;
/// the emoji and duration ride that same save. `None`
/// while no dialog stands. The caller places it in the
/// overlay layer; the card stops its clicks so only the
/// scrim, the X and Escape close it.
pub fn render_about_dialog<T: 'static>(
    props: &SettingsDeepProps<'_>,
    width: f32,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Option<AnyElement> {
    let theme = props.theme;
    let colors = theme.colors;
    let editor = props.profile_editor?;
    let dialog = editor.about_dialog.as_ref()?;
    let draft = &editor.about;
    let mut children: Vec<AnyElement> = Vec::new();
    // X plus title.
    children.push(
        div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.s2))
            .child(profile_icon_button(
                props,
                "settings-about-dialog-close",
                label("common.cancel", "Cancel", props.locale),
                Icon::X,
                true,
                SettingsAction::CloseAboutDialog,
                cx,
                on_action,
            ))
            .child(
                div()
                    .text_size(px(theme.type_scale.heading))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label("privacy.about_row", "About", props.locale)),
            )
            .into_any_element(),
    );
    // Emoji button beside the thought field.
    let emoji = dialog.emoji.trim();
    register_button_stop(
        "settings-about-dialog-emoji",
        || label("profile.my_about_prompt", "Share a thought", props.locale),
        SettingsAction::ToggleAboutEmojiPicker,
    );
    let emoji_focused = stop_focused(props, "settings-about-dialog-emoji");
    let emoji_button = div()
        .id("settings-about-dialog-emoji")
        .role(gpui::Role::Button)
        .aria_label(label("profile.my_about_prompt", "Share a thought", props.locale))
        .size(px(48.0))
        .flex_none()
        .rounded(px(theme.radius.small))
        .border_1()
        .border_color(if emoji_focused { colors.focus_ring } else { colors.border }.gpui())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .child(if emoji.is_empty() {
            icons::element_resting(Icon::Smile, 26.0, colors.accent).into_any_element()
        } else {
            div().text_size(px(24.0)).child(emoji.to_owned()).into_any_element()
        })
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, SettingsAction::ToggleAboutEmojiPicker, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            if row_key_activates(event.keystroke.key.as_str()) {
                cx.stop_propagation();
                on_action(this, SettingsAction::ToggleAboutEmojiPicker, cx);
            }
        }));
    let shown = if draft.is_empty() {
        label("profile.my_about_prompt", "Share a thought", props.locale).to_owned()
    } else {
        draft.clone()
    };
    register_button_stop(
        "settings-about-dialog-field",
        || label("profile.my_about_prompt", "Share a thought", props.locale),
        SettingsAction::OpenAboutDialog,
    );
    let field_focused = stop_focused(props, "settings-about-dialog-field");
    children.push(
        div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.s2))
            .child(emoji_button)
            .child(
                a11y::text_input(
                    label("profile.my_about_prompt", "Share a thought", props.locale).to_string(),
                    draft.clone(),
                    label("profile.my_about_prompt", "Share a thought", props.locale).to_string(),
                )
                .apply(div().id("settings-about-dialog-field"))
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(48.0))
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s2_5))
                .flex()
                .items_center()
                .rounded(px(theme.radius.small))
                .border_1()
                .border_color(if field_focused { colors.focus_ring } else { colors.accent }.gpui())
                .cursor_pointer()
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, SettingsAction::OpenAboutDialog, cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(theme.type_scale.body))
                        .text_color(
                            if draft.is_empty() {
                                colors.text_secondary
                            } else {
                                colors.text_primary
                            }
                            .gpui(),
                        )
                        .child(shown),
                ),
            )
            .into_any_element(),
    );
    children.push(
        div()
            .flex()
            .justify_end()
            .text_size(px(theme.type_scale.caption))
            .text_color(colors.text_secondary.gpui())
            .child(format!("{}/{ABOUT_MAX_CHARS}", draft.chars().count()))
            .into_any_element(),
    );
    if dialog.emoji_open {
        let cells: Vec<AnyElement> = props
            .about_emoji_catalog
            .iter()
            .enumerate()
            .map(|(index, glyph)| {
                let glyph = (*glyph).to_owned();
                register_indexed_button_stop(
                    "settings-about-emoji-cell",
                    index,
                    || glyph.as_str(),
                    SettingsAction::PickAboutEmoji(index),
                );
                let focused = stop_focused_indexed(props, "settings-about-emoji-cell", index);
                div()
                    .id(("settings-about-emoji-cell", index))
                    .role(gpui::Role::Button)
                    .aria_label(glyph.clone())
                    .size(px(40.0))
                    .flex_none()
                    .rounded(px(theme.radius.micro))
                    .when(focused, |cell| {
                        cell.bg(colors.bg_search.gpui())
                            .border_1()
                            .border_color(colors.focus_ring.gpui())
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .text_size(px(22.0))
                    .child(glyph)
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::PickAboutEmoji(index), cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if row_key_activates(event.keystroke.key.as_str()) {
                            cx.stop_propagation();
                            on_action(this, SettingsAction::PickAboutEmoji(index), cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        children.push(
            div()
                .id("settings-about-emoji-grid")
                .max_h(px(160.0))
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .gap(px(theme.spacing.half))
                .children(cells)
                .into_any_element(),
        );
    }
    // Visibility row: lock, label, chevron. No read-back
    // yet means the audience is unknown, not a guessed
    // one, the egui rule.
    let visibility = match props.about_visibility {
        Some(audience) => {
            label("profile.my_about_visibility", "Visible in chats for: {audience}", props.locale)
                .replace("{audience}", audience)
        }
        None => label(
            "profile.my_about_visibility_unknown",
            "Visible in chats for: \u{2026}",
            props.locale,
        )
        .to_owned(),
    };
    register_button_stop(
        "settings-about-dialog-visibility",
        || visibility.as_str(),
        SettingsAction::OpenAboutVisibility,
    );
    let visibility_focused = stop_focused(props, "settings-about-dialog-visibility");
    children.push(
        div()
            .id("settings-about-dialog-visibility")
            .role(gpui::Role::Button)
            .aria_label(visibility.clone())
            .min_h(px(44.0))
            .rounded(px(theme.radius.small))
            .when(visibility_focused, |row| {
                row.bg(colors.bg_search.gpui()).border_1().border_color(colors.focus_ring.gpui())
            })
            .flex()
            .items_center()
            .gap(px(theme.spacing.s3))
            .cursor_pointer()
            .hover(|style| style.bg(colors.bg_search.gpui()))
            .child(icons::element_resting(Icon::Lock, icons::SIZE_MENU, colors.text_secondary))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(theme.type_scale.body2))
                    .text_color(colors.text_secondary.gpui())
                    .child(visibility),
            )
            .child(icons::element_resting(
                Icon::ChevronRight,
                icons::SIZE_ROW,
                colors.text_secondary,
            ))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, SettingsAction::OpenAboutVisibility, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if row_key_activates(event.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    on_action(this, SettingsAction::OpenAboutVisibility, cx);
                }
            }))
            .into_any_element(),
    );
    // Duration dropdown.
    let duration_label =
        ABOUT_DURATIONS.iter().find(|(secs, _, _)| *secs == dialog.expiry_secs).map_or(
            label("profile.my_about_duration", "Until I change it", props.locale),
            |(_, key, fallback)| label(key, fallback, props.locale),
        );
    register_button_stop(
        "settings-about-dialog-duration",
        || duration_label,
        SettingsAction::ToggleAboutDurationPicker,
    );
    let duration_focused = stop_focused(props, "settings-about-dialog-duration");
    children.push(
        div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.s3))
            .child(icons::element_resting(Icon::Schedule, icons::SIZE_MENU, colors.text_secondary))
            .child(
                div()
                    .id("settings-about-dialog-duration")
                    .role(gpui::Role::Button)
                    .aria_label(duration_label)
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(48.0))
                    .px(px(theme.spacing.s3))
                    .py(px(theme.spacing.s2))
                    .rounded(px(theme.radius.small))
                    .border_1()
                    .border_color(
                        if duration_focused { colors.focus_ring } else { colors.border }.gpui(),
                    )
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s2))
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(theme.type_scale.caption))
                                    .text_color(colors.text_secondary.gpui())
                                    .child(label(
                                        "profile.my_about_duration_label",
                                        "Duration",
                                        props.locale,
                                    )),
                            )
                            .child(
                                div().text_size(px(theme.type_scale.body)).child(duration_label),
                            ),
                    )
                    .child(icons::element_resting(
                        Icon::ChevronDown,
                        icons::SIZE_ROW,
                        colors.text_secondary,
                    ))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::ToggleAboutDurationPicker, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if row_key_activates(event.keystroke.key.as_str()) {
                            cx.stop_propagation();
                            on_action(this, SettingsAction::ToggleAboutDurationPicker, cx);
                        }
                    })),
            )
            .into_any_element(),
    );
    if dialog.duration_open {
        for (index, (secs, key, fallback)) in ABOUT_DURATIONS.into_iter().enumerate() {
            let text = label(key, fallback, props.locale);
            let selected = secs == dialog.expiry_secs;
            register_indexed_button_stop(
                "settings-about-duration",
                index,
                || text,
                SettingsAction::PickAboutDuration(secs),
            );
            let focused = stop_focused_indexed(props, "settings-about-duration", index);
            children.push(
                div()
                    .id(("settings-about-duration", index))
                    .role(gpui::Role::Button)
                    .aria_label(text)
                    .min_h(px(40.0))
                    .pl(px(52.0))
                    .flex()
                    .items_center()
                    .rounded(px(theme.radius.small))
                    .when(selected, |row| row.bg(colors.bg_panel_alt.gpui()))
                    .when(focused, |row| row.border_1().border_color(colors.focus_ring.gpui()))
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .text_size(px(theme.type_scale.body))
                    .child(text)
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::PickAboutDuration(secs), cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if row_key_activates(event.keystroke.key.as_str()) {
                            cx.stop_propagation();
                            on_action(this, SettingsAction::PickAboutDuration(secs), cx);
                        }
                    }))
                    .into_any_element(),
            );
        }
    }
    children.push(
        div()
            .pl(px(52.0))
            .text_size(px(theme.type_scale.body2))
            .text_color(colors.text_secondary.gpui())
            .child(props.about_duration.to_owned())
            .into_any_element(),
    );
    children.push(divider(theme).into_any_element());
    for (index, (glyph, key, fallback)) in ABOUT_PRESETS.iter().enumerate() {
        let text = label(key, fallback, props.locale);
        register_indexed_button_stop(
            "settings-about-preset",
            index,
            || text,
            SettingsAction::PickAboutPreset(index),
        );
        let focused = stop_focused_indexed(props, "settings-about-preset", index);
        children.push(
            div()
                .id(("settings-about-preset", index))
                .role(gpui::Role::Button)
                .aria_label(text)
                .min_h(px(48.0))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .rounded(px(theme.radius.small))
                .when(focused, |row| {
                    row.bg(colors.bg_search.gpui())
                        .border_1()
                        .border_color(colors.focus_ring.gpui())
                })
                .cursor_pointer()
                .hover(|style| style.bg(colors.bg_search.gpui()))
                .child(
                    div()
                        .w(px(40.0))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .text_size(px(20.0))
                        .child((*glyph).to_owned()),
                )
                .child(div().text_size(px(theme.type_scale.body)).child(text))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, SettingsAction::PickAboutPreset(index), cx);
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                    if row_key_activates(event.keystroke.key.as_str()) {
                        cx.stop_propagation();
                        on_action(this, SettingsAction::PickAboutPreset(index), cx);
                    }
                }))
                .into_any_element(),
        );
    }
    if let Some(failed) = &editor.failed {
        children.push(
            div()
                .text_color(colors.danger.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(failed.clone())
                .into_any_element(),
        );
    }
    // Confirm check FAB, bottom right.
    register_button_stop(
        "settings-about-dialog-confirm",
        || label("common.save", "Save", props.locale),
        SettingsAction::ConfirmAboutDialog,
    );
    let confirm_focused = stop_focused(props, "settings-about-dialog-confirm");
    children.push(
        div()
            .flex()
            .justify_end()
            .child(
                div()
                    .id("settings-about-dialog-confirm")
                    .role(gpui::Role::Button)
                    .aria_label(label("common.save", "Save", props.locale))
                    .size(px(52.0))
                    .rounded_full()
                    .when(confirm_focused, |button| {
                        button.border_1().border_color(colors.focus_ring.gpui())
                    })
                    .bg(colors.accent.gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icons::element_resting(Icon::Check, 24.0, colors.on_accent))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::ConfirmAboutDialog, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if row_key_activates(event.keystroke.key.as_str()) {
                            cx.stop_propagation();
                            on_action(this, SettingsAction::ConfirmAboutDialog, cx);
                        }
                    })),
            )
            .into_any_element(),
    );
    let card = div()
        .id("settings-about-dialog")
        .role(gpui::Role::Dialog)
        .aria_label(label("privacy.about_row", "About", props.locale))
        .w(px(width))
        .max_h(px(720.0))
        .rounded(px(theme.radius.dialog))
        .bg(colors.bg_panel.gpui())
        .text_color(colors.text_primary.gpui())
        .p(px(theme.layout.dialog_padding))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s3))
        .child(
            div()
                .id("settings-about-dialog-scroll")
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.s3))
                .children(children),
        )
        .on_click(cx.listener(|_this, _event, _window, cx| {
            cx.stop_propagation();
        }));
    Some(
        div()
            .id("settings-about-dialog-scrim")
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .bg(colors.modal_backdrop.gpui())
            .flex()
            .items_center()
            .justify_center()
            .child(card)
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, SettingsAction::CloseAboutDialog, cx);
            }))
            .into_any_element(),
    )
}

// ----------------------------------------------------------------
// Privacy
// ----------------------------------------------------------------

fn privacy_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let state = props.state;
    let audience_row =
        |kind: AudienceKind, id: &'static str, value: String, cx: &mut Context<T>| {
            nav_row(
                props,
                id,
                kind.icon(),
                label(kind.title_key(), kind.title(), props.locale),
                value,
                SettingsAction::OpenPage(SettingsPage::PrivacyAudience(kind)),
                cx,
                on_action,
            )
        };
    let blocked_value = if props.blocked.is_empty() {
        label("privacy.blocked_none_value", "None", props.locale).to_string()
    } else {
        label("privacy.blocked_count", "{count} blocked", props.locale)
            .replace("{count}", &props.blocked.len().to_string())
    };
    let locked_value = if props.locked_chats.is_empty() {
        label("privacy.blocked_none_value", "None", props.locale).to_string()
    } else {
        label("privacy.locked_count", "{count} locked", props.locale)
            .replace("{count}", &props.locked_chats.len().to_string())
    };
    div().flex().flex_col().children(vec![
        section_label(theme, label("privacy.who_can_see", "Who can see my personal information", props.locale)).into_any_element(),
        audience_row(
            AudienceKind::LastSeen,
            "settings-privacy-last-seen",
            format!(
                "{}, {}",
                audience_value(state.last_seen, props.locale),
                state.online.map_or_else(
                    || "-".to_string(),
                    |online| label(online.label_key(), online.label(), props.locale).to_string(),
                )
            ),
            cx,
        ),
        audience_row(
            AudienceKind::ProfilePhoto,
            "settings-privacy-profile-photo",
            audience_value(state.profile_photo, props.locale),
            cx,
        ),
        audience_row(
            AudienceKind::About,
            "settings-privacy-about",
            audience_value(state.about_audience, props.locale),
            cx,
        ),
        audience_row(
            AudienceKind::Status,
            "settings-privacy-status",
            state.status_audience.map_or_else(
                || "-".to_string(),
                |audience| {
                    status_audience_value(audience, props.audience_list_count, props.locale)
                },
            ),
            cx,
        ),
        switch_row(
            props,
            "settings-privacy-read-receipts",
            label("privacy.read_receipts", "Read receipts", props.locale),
            label("privacy.read_receipts_caption", "If you turn this off, you won't send or receive read receipts. Read receipts are always sent for group chats.", props.locale),
            SettingToggle::ReadReceipts,
            cx,
            on_action,
        ),
        section_label(theme, label("privacy.disappearing_group", "Disappearing messages", props.locale)).into_any_element(),
        nav_row(
            props,
            "settings-privacy-default-timer",
            Icon::Timer,
            label("privacy.default_timer", "Default message timer", props.locale),
            label(state.default_timer.label_key(), state.default_timer.label(), props.locale).to_string(),
            SettingsAction::OpenPage(SettingsPage::DefaultTimer),
            cx,
            on_action,
        ),
        divider(theme).into_any_element(),
        audience_row(
            AudienceKind::Groups,
            "settings-privacy-groups",
            audience_value(state.groups_audience, props.locale),
            cx,
        ),
        audience_row(
            AudienceKind::Calls,
            "settings-privacy-calls",
            audience_value(state.calls_audience, props.locale),
            cx,
        ),
        nav_row(
            props,
            "settings-privacy-blocked",
            Icon::Block,
            label("privacy.blocked", "Blocked contacts", props.locale),
            blocked_value,
            SettingsAction::OpenPage(SettingsPage::BlockedContacts),
            cx,
            on_action,
        ),
        nav_row(
            props,
            "settings-privacy-locked",
            Icon::Lock,
            label("privacy.locked_chats", "Locked chats", props.locale),
            locked_value,
            SettingsAction::OpenPage(SettingsPage::LockedChats),
            cx,
            on_action,
        ),
        section_label(theme, label("privacy.advanced_group", "Advanced", props.locale)).into_any_element(),
        switch_row(
            props,
            "settings-privacy-link-previews",
            label("privacy.disable_link_previews", "Disable link previews", props.locale),
            label("privacy.disable_link_previews_desc", "To help protect your IP address, previews for links you share in chats will no longer be generated.", props.locale),
            SettingToggle::DisableLinkPreviews,
            cx,
            on_action,
        ),
        // The egui row's green Learn more link under
        // the switch row, its own tap target so it
        // opens the Help Center and never toggles the
        // switch above it.
        learn_more_link(props, cx, on_action),
        prose(
            theme,
            label("app_lock.privacy_pointer_deep", "App lock is a WhatNext setting, separate from your WhatsApp settings. It lives under Advanced on the settings panel.", props.locale),
        )
        .into_any_element(),
        // No Account door closes the page: the egui panel
        // carries no Account page at all, the identity
        // read-back living on the profile editor and the
        // phone-managed security rows standing as dead
        // ends a linked device cannot answer.
    ])
}

/// The Learn more link's hit height under the link
/// previews switch row, the blocked header button's
/// measure; the link text itself stands at the
/// description's body2 rung.
const LEARN_MORE_HIT: f32 = 28.0;

/// The link previews Learn more link, the egui
/// anatomy as close as a separate tap target gets:
/// the accent link at the description's size and
/// inset, never a full primary-ink nav row. The
/// egui link rides inline at the description's end;
/// here it stands under the switch row so its tap
/// opens the Help Center and never toggles.
fn learn_more_link<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let text = label("privacy.learn_more", "Learn more", props.locale);
    register_button_stop(
        "settings-privacy-link-previews-learn",
        || text,
        SettingsAction::OpenHelpCenter,
    );
    let focused = stop_focused(props, "settings-privacy-link-previews-learn");
    a11y::button(text.to_string())
        .apply(div().id("settings-privacy-link-previews-learn"))
        .min_h(px(LEARN_MORE_HIT))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .cursor_pointer()
        .text_color(theme.colors.accent.gpui())
        .text_size(px(theme.type_scale.body2))
        .line_height(px(theme.type_scale.leading_body2))
        .when(focused, |link| {
            link.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .child(text)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, SettingsAction::OpenHelpCenter, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            if row_key_activates(event.keystroke.key.as_str()) {
                cx.stop_propagation();
                on_action(this, SettingsAction::OpenHelpCenter, cx);
            }
        }))
        .into_any_element()
}

/// The status audience row's height, the egui native
/// anatomy the Status panel page paints from the same
/// rows, so both pages read identical.
const STATUS_AUDIENCE_ROW_H: f32 = 64.0;
/// The status audience disc diameter, glyph at menu
/// size centred in it.
const STATUS_AUDIENCE_DISC: f32 = 40.0;
/// The share-with check badge diameter on the disc's
/// lower right.
const STATUS_AUDIENCE_BADGE: f32 = 14.0;
/// The close-friends heart ink, the egui status token;
/// it stands on the disc in both schemes.
const CLOSE_FRIENDS_PURPLE: Color = Color::opaque(0xC1_5ADD);

/// One status audience's disc mark: its glyph, whether
/// the check badge rides the disc, and whether the
/// glyph takes the close-friends purple over the
/// primary ink. `None` for an audience the status
/// picker never offers.
const fn status_audience_mark(audience: Audience) -> Option<(Icon, bool, bool)> {
    match audience {
        Audience::MyContacts => Some((Icon::Person, false, false)),
        Audience::MyContactsExcept => Some((Icon::PersonRemove, false, false)),
        Audience::OnlyShareWith => Some((Icon::Person, true, false)),
        Audience::CloseFriends => Some((Icon::Heart, false, true)),
        Audience::Everyone | Audience::KnownContacts | Audience::Nobody => None,
    }
}

/// One status audience row, the egui native anatomy
/// whole: the disc glyph at the left, the label over
/// its subline, and the radio at the right edge. A
/// list audience's subline reads its size with the
/// Edit action and chevron in the accent, its own hit
/// area and registry stop opening the picker for that
/// audience, selected or not; the row body keeps the
/// standing audience action and stop.
#[allow(clippy::too_many_arguments)]
fn status_audience_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    index: usize,
    audience: Audience,
    subtitle: String,
    selected: bool,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let action = SettingsAction::SetAudience { kind: AudienceKind::Status, audience };
    let title = label(audience.label_key(), audience.label(), props.locale);
    register_indexed_button_stop("settings-audience", index, || title, action);
    let focused = stop_focused_indexed(props, "settings-audience", index);
    let (icon, badge, purple) =
        status_audience_mark(audience).unwrap_or((Icon::Person, false, false));
    let glyph = if purple { CLOSE_FRIENDS_PURPLE } else { colors.text_primary };
    let mut disc = div()
        .relative()
        .size(px(STATUS_AUDIENCE_DISC))
        .flex_none()
        .rounded_full()
        .bg(colors.bg_search.gpui())
        .flex()
        .items_center()
        .justify_center()
        .child(icons::element(icon, icons::SIZE_MENU, glyph, selected));
    if badge {
        disc = disc.child(
            div()
                .absolute()
                .right(px(-1.0))
                .bottom(px(-1.0))
                .size(px(STATUS_AUDIENCE_BADGE))
                .rounded_full()
                .bg(colors.text_primary.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element(Icon::Check, 11.0, colors.bg_search, false)),
        );
    }
    let mut text =
        div().flex_1().min_w(px(0.0)).flex().flex_col().gap(px(theme.spacing.half)).child(
            div()
                .overflow_hidden()
                .truncate()
                .text_color(colors.text_primary.gpui())
                .text_size(px(theme.type_scale.body))
                .line_height(px(theme.type_scale.leading_body))
                .child(title),
        );
    if !subtitle.is_empty() {
        let edit_word = label("common.edit", "Edit", props.locale);
        let edit_label = register_indexed_joined_button_stop(
            "settings-audience-edit",
            index,
            &[edit_word, ": ", title],
            action,
        );
        let edit_focused = stop_focused_indexed(props, "settings-audience-edit", index);
        let edit = div()
            .id(("settings-audience-edit", index))
            .min_h(px(24.0))
            .flex()
            .items_center()
            .gap(px(theme.spacing.half))
            .cursor_pointer()
            .text_size(px(theme.type_scale.body2))
            .text_color(colors.accent.gpui())
            .when(edit_focused, |edit| {
                edit.bg(colors.bg_search.gpui()).border_1().border_color(colors.focus_ring.gpui())
            })
            .child(format!("{subtitle} · {edit_word}"))
            .child(icons::element(Icon::ChevronRight, icons::SIZE_BADGE, colors.accent, false))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                cx.stop_propagation();
                on_action(this, action, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if row_key_activates(event.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    on_action(this, action, cx);
                }
            }));
        text = text.child(edit.role(Role::Button).aria_label(edit_label));
    }
    let node = row_a11y(&title, &subtitle, &Trailing::Radio(selected));
    node.apply(
        div()
            .id(("settings-audience", index))
            .h(px(STATUS_AUDIENCE_ROW_H))
            .px(px(theme.spacing.s4))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s3))
            .cursor_pointer()
            .when(focused, |row| {
                row.bg(colors.bg_search.gpui()).border_1().border_color(colors.focus_ring.gpui())
            })
            .hover(|style| style.bg(colors.bg_search.gpui()))
            .child(disc)
            .child(text)
            .child(radio(theme, selected)),
    )
    .on_click(cx.listener(move |this, _event, _window, cx| {
        on_action(this, action, cx);
    }))
    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
        if row_key_activates(event.keystroke.key.as_str()) {
            cx.stop_propagation();
            on_action(this, action, cx);
        }
    }))
    .into_any_element()
}

/// One audience picker. Last seen carries its second group
/// (who can see when I am online) and the native footnote;
/// status carries its own footnote.
fn audience_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    kind: AudienceKind,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let state = props.state;
    let mut children: Vec<AnyElement> = Vec::new();
    if kind == AudienceKind::Status && state.status_audience.is_none() {
        // No record observed yet: the whole status block
        // stands down behind the unavailable line, the
        // Status panel rule. Painting the rows would check
        // my contacts, count an empty list and switch
        // cross-post off, all from a default nobody read.
        children.push(
            prose(theme, crate::status::s("updates.privacy_unavailable", props.locale))
                .into_any_element(),
        );
        return div().flex().flex_col().children(children);
    }
    if kind == AudienceKind::LastSeen {
        children.push(
            section_label(
                theme,
                label("privacy.last_seen_group", "Who can see my last seen", props.locale),
            )
            .into_any_element(),
        );
    } else if kind == AudienceKind::Status {
        children.push(
            prose(
                theme,
                label(
                    "privacy.status_privacy_caption",
                    "Audience who can see my status",
                    props.locale,
                ),
            )
            .into_any_element(),
        );
    }
    for (index, audience) in kind.options().iter().enumerate() {
        let audience = *audience;
        // The status rows carry the egui sublines: the
        // list sizes under the list audiences and the
        // include line under close friends.
        let subtitle = if kind == AudienceKind::Status {
            match audience {
                Audience::MyContactsExcept => {
                    label("privacy.status_excluded_short", "{count} excluded", props.locale)
                        .replace("{count}", &props.audience_list_count.to_string())
                }
                Audience::OnlyShareWith => status_audience_value(
                    Audience::OnlyShareWith,
                    props.audience_list_count,
                    props.locale,
                ),
                Audience::CloseFriends => {
                    label("privacy.status_close_friends_include", "Include people", props.locale)
                        .to_string()
                }
                _ => String::new(),
            }
        } else {
            String::new()
        };
        if kind == AudienceKind::Status {
            // The egui card breaks its status rows with
            // space only, never a hairline, and never
            // over the first row.
            if index > 0 {
                children.push(div().h(px(theme.spacing.s2)).into_any_element());
            }
            children.push(status_audience_row(
                props,
                index,
                audience,
                subtitle,
                state.audience(kind) == Some(audience),
                cx,
                on_action,
            ));
        } else {
            children.push(radio_row(
                props,
                ("settings-audience", index),
                label(audience.label_key(), audience.label(), props.locale),
                subtitle,
                state.audience(kind) == Some(audience),
                SettingsAction::SetAudience { kind, audience },
                cx,
                on_action,
            ));
        }
    }
    // A standing exception audience reads its list size
    // under the radios, the egui audience page line.
    if kind != AudienceKind::Status && state.audience(kind) == Some(Audience::MyContactsExcept) {
        children.push(
            prose(
                theme,
                &label("privacy.status_excluded_count", "{count} contacts excluded", props.locale)
                    .replace("{count}", &props.audience_list_count.to_string()),
            )
            .into_any_element(),
        );
    }
    if kind == AudienceKind::LastSeen {
        children.push(
            section_label(
                theme,
                label("privacy.online_group", "Who can see when I'm online", props.locale),
            )
            .into_any_element(),
        );
        for (index, online) in OnlineAudience::ALL.iter().enumerate() {
            let online = *online;
            children.push(radio_row(
                props,
                ("settings-online", index),
                label(online.label_key(), online.label(), props.locale),
                String::new(),
                state.online == Some(online),
                SettingsAction::SetOnlineAudience(online),
                cx,
                on_action,
            ));
        }
        children.push(
            prose(
                theme,
                label("privacy.last_seen_footnote", "If you don't share your last seen or online status, you won't be able to see other people's last seen or online status.", props.locale),
            )
            .into_any_element(),
        );
    }
    if kind == AudienceKind::Status {
        // The egui status section's cross-post rows under
        // the audience list, writing the same record.
        children.push(
            section_label(
                theme,
                label("privacy.status_cross_post_caption", "Also share my status to", props.locale),
            )
            .into_any_element(),
        );
        for (facebook, on, id, key, fallback) in [
            (
                true,
                props.status_share_facebook,
                "settings-privacy-status-facebook",
                "privacy.status_share_facebook",
                "Share to Facebook",
            ),
            (
                false,
                props.status_share_instagram,
                "settings-privacy-status-instagram",
                "privacy.status_share_instagram",
                "Share to Instagram",
            ),
        ] {
            children.push(row(
                props,
                id.into(),
                None,
                label(key, fallback, props.locale).to_string(),
                String::new(),
                Trailing::Switch(on),
                false,
                SettingsAction::ToggleStatusCrossPost { facebook },
                cx,
                on_action,
            ));
        }
        children.push(
            prose(
                theme,
                label(
                    "privacy.status_privacy_footnote",
                    "Privacy changes won't affect statuses you've already shared.",
                    props.locale,
                ),
            )
            .into_any_element(),
        );
    }
    if kind != AudienceKind::Status && kind.options().iter().any(|audience| audience.needs_list()) {
        children.push(
            prose(
                theme,
                label("privacy.exceptions_caption", "People on this list are excluded, even though they are contacts. Changes are sent to WhatsApp immediately.", props.locale),
            )
            .into_any_element(),
        );
    }
    div().flex().flex_col().children(children)
}

/// The contact list picker behind a list audience: the
/// caption for the audience being edited, then one
/// checkbox row per contact the caller offers. Opening
/// it writes nothing; a toggle reports its index and the
/// caller writes the whole new list, the egui exception
/// picker's rule.
fn privacy_contacts_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    kind: AudienceKind,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    if kind == AudienceKind::Status && props.state.status_audience.is_none() {
        // The picker edits the standing list; with no
        // record observed there is no list, and every
        // contact unchecked would invent one.
        return div().flex().flex_col().child(prose(
            theme,
            crate::status::s("updates.privacy_unavailable", props.locale),
        ));
    }
    let caption = match (kind, props.state.audience(kind)) {
        (AudienceKind::Status, Some(Audience::OnlyShareWith)) => {
            label("privacy.only_share_caption", "Only the people you pick here can see your status updates.", props.locale)
        }
        (AudienceKind::Status, Some(Audience::CloseFriends)) => {
            label("privacy.close_friends_caption", "Only your close friends can see status updates you share with them.", props.locale)
        }
        (AudienceKind::Status, _) => {
            label("privacy.except_caption", "People on this list will not see your status updates.", props.locale)
        }
        _ => label("privacy.exceptions_caption", "People on this list are excluded, even though they are contacts. Changes are sent to WhatsApp immediately.", props.locale),
    };
    let mut children: Vec<AnyElement> = vec![prose(theme, caption).into_any_element()];
    if props.privacy_contacts.is_empty() {
        children.push(
            empty_state(
                theme,
                label("updates.privacy_none", "No contacts yet", props.locale),
                label(
                    "privacy.no_contacts_caption",
                    "Contacts you can pick will appear here.",
                    props.locale,
                ),
            )
            .into_any_element(),
        );
        return div().flex().flex_col().children(children);
    }
    for (index, contact) in props.privacy_contacts.iter().enumerate() {
        let action = SettingsAction::TogglePrivacyContact { kind, index };
        register_indexed_button_stop(
            "settings-privacy-contact",
            index,
            || contact.name,
            action,
        );
        let focused = stop_focused_indexed(props, "settings-privacy-contact", index);
        children.push(
            a11y::checkbox(contact.name.to_string(), a11y::TriState::from_bool(contact.checked))
                .apply(div().id(("settings-privacy-contact", index)))
                .min_h(px(ROW_MIN_H))
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s1_5))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .cursor_pointer()
                .when(focused, |row| {
                    row.bg(theme.colors.bg_search.gpui())
                        .border_1()
                        .border_color(theme.colors.focus_ring.gpui())
                })
                .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                .child(crate::avatar::element(
                    theme,
                    contact.name,
                    crate::avatar::AvatarKind::Person,
                    None,
                    40.0,
                ))
                .child(text_block(theme, contact.name.to_string(), contact.subtitle.to_string()))
                .child(checkbox(theme, contact.checked))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, action, cx);
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                    if row_key_activates(event.keystroke.key.as_str()) {
                        cx.stop_propagation();
                        on_action(this, action, cx);
                    }
                }))
                .into_any_element(),
        );
    }
    div().flex().flex_col().children(children)
}

/// The blocked header add button's hit square, the
/// egui icon button size; its glyph snaps to the row
/// size inside it.
const BLOCKED_ADD_HIT: f32 = 28.0;
/// The blocked empty state's disc diameter, the egui
/// composed anatomy.
const BLOCKED_EMPTY_DISC: f32 = 72.0;

/// The blocked page's empty state, the egui composed
/// anatomy whole: the block glyph at tab size in a
/// panel-alt disc, the semibold title under it and
/// the caption under that, centred, the two 16 pt
/// spaces the egui page stacks over it (one under
/// the header, one over the disc).
fn blocked_empty_state(props: &SettingsDeepProps<'_>) -> Div {
    let theme = props.theme;
    div()
        .flex()
        .flex_col()
        .items_center()
        .px(px(theme.spacing.s4))
        .pt(px(theme.spacing.s4 * 2.0))
        .child(
            div()
                .size(px(BLOCKED_EMPTY_DISC))
                .flex_none()
                .rounded_full()
                .bg(theme.colors.bg_panel_alt.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(
                    Icon::Block,
                    icons::SIZE_TAB,
                    theme.colors.text_secondary,
                )),
        )
        .child(
            div()
                .mt(px(theme.spacing.s2))
                .max_w_full()
                .text_center()
                .text_color(theme.colors.text_primary.gpui())
                .text_size(px(theme.type_scale.body))
                .font_weight(FontWeight::SEMIBOLD)
                .child(label("privacy.blocked_none", "No blocked contacts", props.locale)),
        )
        .child(
            div()
                .mt(px(theme.spacing.s1))
                .max_w_full()
                .text_center()
                .text_color(theme.colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(label(
                    "privacy.blocked_none_caption",
                    "When you block someone, they will appear here.",
                    props.locale,
                )),
        )
}

/// The blocked contacts page: the named rows with a
/// divider between them, never over the first, the
/// egui card order; the add action stands in the
/// header, not as a row over the list.
fn blocked_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    if props.blocked.is_empty() {
        children.push(blocked_empty_state(props).into_any_element());
    } else {
        for (index, person) in props.blocked.iter().enumerate() {
            if index > 0 {
                children.push(divider(theme).into_any_element());
            }
            children.push(person_row(
                props,
                ("settings-blocked", index),
                person,
                label("common.unblock", "Unblock", props.locale),
                SettingsAction::UnblockContact(index),
                cx,
                on_action,
            ));
        }
    }
    div().flex().flex_col().children(children)
}

fn locked_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = vec![prose(
        theme,
        label("privacy.locked_caption", "Locked chats stay hidden behind your lock code and move out of the chat list. Opening one asks for the code first.", props.locale),
    )
    .into_any_element()];
    if props.locked_chats.is_empty() {
        children.push(
            empty_state(
                theme,
                label("privacy.locked_none", "No locked chats", props.locale),
                label(
                    "privacy.locked_none_caption",
                    "Chats you lock will appear here.",
                    props.locale,
                ),
            )
            .into_any_element(),
        );
    } else {
        for (index, person) in props.locked_chats.iter().enumerate() {
            children.push(person_row(
                props,
                ("settings-locked", index),
                person,
                label("common.open", "Open", props.locale),
                SettingsAction::OpenLockedChat(index),
                cx,
                on_action,
            ));
        }
    }
    div().flex().flex_col().children(children)
}

/// The linked devices page, the native device status
/// list in panel anatomy: the section line, then one row
/// per device the caller resolved, its name over the
/// activity line and the log out pill at the right edge,
/// the tap the caller confirms before anything unlinks.
/// While the session state has not landed the loading
/// line stands, and an empty list paints the native
/// empty state; neither invents a device. The closing
/// note names where the other devices live, because a
/// linked device cannot list or unlink them: that list
/// is the phone's, exactly as native rules it.
fn linked_devices_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = vec![section_label(
        theme,
        label("settings.linked_device_status", "Device status", props.locale),
    )
    .into_any_element()];
    match props.linked_devices {
        None => children.push(
            empty_state(
                theme,
                label("settings.linked_loading", "Loading linked devices\u{2026}", props.locale),
                "",
            )
            .into_any_element(),
        ),
        Some([]) => children.push(
            empty_state(
                theme,
                label("settings.linked_none", "No linked devices", props.locale),
                label(
                    "settings.linked_none_caption",
                    "Devices you link will appear here.",
                    props.locale,
                ),
            )
            .into_any_element(),
        ),
        Some(devices) => {
            for (index, device) in devices.iter().enumerate() {
                if index > 0 {
                    children.push(divider(theme).into_any_element());
                }
                children.push(linked_device_row(props, index, device, cx, on_action));
            }
        }
    }
    children.push(
        prose(
            theme,
            label(
                "settings.linked_other_note",
                "Other linked devices are managed from WhatsApp on your phone.",
                props.locale,
            ),
        )
        .into_any_element(),
    );
    div().flex().flex_col().children(children)
}

/// One device status row: the link glyph on the shared
/// icon axis, the device name over its activity line,
/// and the log out pill at the right edge. A button
/// like every other settings row, named for the action
/// it runs, so the registry stop and the accessible
/// name say log out, not only the device.
fn linked_device_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    index: usize,
    device: &LinkedDeviceRow<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let action = SettingsAction::LogOutLinkedDevice(index);
    let log_out = label("account.log_out", "Log out", props.locale);
    let node_label = register_indexed_joined_button_stop(
        "settings-linked-device",
        index,
        &[device.name, ": ", log_out],
        action,
    );
    let focused = stop_focused_indexed(props, "settings-linked-device", index);
    div()
        .id(("settings-linked-device", index))
        .role(Role::Button)
        .aria_label(node_label)
        .when(!device.subtitle.is_empty(), |row| {
            row.aria_description(device.subtitle.to_owned())
        })
        .min_h(px(ROW_MIN_H))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s1_5))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .when(focused, |el| {
            el.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .child(icon_seat(theme, Icon::Link.into()))
        .child(text_block(theme, device.name.to_string(), device.subtitle.to_string()))
        .child(row_button(theme, log_out, false))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            if row_key_activates(event.keystroke.key.as_str()) {
                cx.stop_propagation();
                on_action(this, action, cx);
            }
        }))
        .into_any_element()
}

fn timer_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = vec![prose(
        theme,
        label("privacy.default_timer_caption", "New chats start with this disappearing-messages timer. Chats you already have keep their own setting.", props.locale),
    )
    .into_any_element()];
    for (index, timer) in TimerChoice::ALL.iter().enumerate() {
        let timer = *timer;
        children.push(radio_row(
            props,
            ("settings-timer", index),
            label(timer.label_key(), timer.label(), props.locale),
            String::new(),
            props.state.default_timer == timer,
            SettingsAction::SetDefaultTimer(timer),
            cx,
            on_action,
        ));
    }
    div().flex().flex_col().children(children)
}

// ----------------------------------------------------------------
// Chats
// ----------------------------------------------------------------

fn chats_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    // The egui Chat settings panel whole: Display holds
    // the theme row and the chat doodle switch, Chat
    // settings holds spell check (with the personal
    // dictionary under it while it is on), replace text
    // with emoji, enter to send and autoplay animated
    // images, in that order. No wallpaper, font size,
    // backup or chat history row stands here; the egui
    // shell ruled those out of this panel, and the
    // wallpaper lives under Custom theme. The Storage
    // and data door closes the page: the egui root panel
    // carries no storage row, and the chat media store
    // and its auto-download choices drill from here.
    let theme = props.theme;
    if mobile_panel(theme) {
        return mobile_chats_body(props, cx, on_action);
    }
    let state = props.state;
    div().flex().flex_col().children(vec![
        section_label(theme, label("chats_page.display", "Display", props.locale))
            .into_any_element(),
        nav_row(
            props,
            "settings-chats-theme",
            Icon::Contrast,
            label("chats.theme", "Theme", props.locale),
            label(state.theme_choice.label_key(), state.theme_choice.label(), props.locale)
                .to_string(),
            SettingsAction::OpenThemeDialog,
            cx,
            on_action,
        ),
        switch_row(
            props,
            "settings-chats-doodle",
            label("appearance.doodle", "Chat doodle background", props.locale),
            label(
                "appearance.doodle_caption",
                "A faint doodle pattern behind the messages in every chat.",
                props.locale,
            ),
            SettingToggle::ChatDoodle,
            cx,
            on_action,
        ),
        section_label(theme, label("chats_page.chat_settings", "Chat settings", props.locale))
            .into_any_element(),
        switch_row(
            props,
            "settings-chats-spell",
            label("chats_page.spell_check", "Spell check", props.locale),
            label("chats_page.spell_check_caption", "Check spelling as you type", props.locale),
            SettingToggle::SpellCheck,
            cx,
            on_action,
        ),
        spell_personal_editor(props, cx, on_action),
        switch_row(
            props,
            "settings-chats-emoticons",
            label("chats_page.replace_emoticons", "Replace text with emoji", props.locale),
            label(
                "chats_page.replace_emoticons_caption",
                "Emoji will replace certain text as you type",
                props.locale,
            ),
            SettingToggle::ReplaceEmoticons,
            cx,
            on_action,
        ),
        switch_row(
            props,
            "settings-chats-enter",
            label("chats_page.enter_sends", "Enter to send", props.locale),
            label(
                "chats_page.enter_sends_caption",
                "The Enter key will send your message",
                props.locale,
            ),
            SettingToggle::EnterToSend,
            cx,
            on_action,
        ),
        switch_row(
            props,
            "settings-chats-autoplay",
            label("chats_page.animated_autoplay", "Autoplay animated images", props.locale),
            label(
                "chats_page.animated_autoplay_caption",
                "Make emoji and GIFs move automatically",
                props.locale,
            ),
            SettingToggle::AnimatedAutoplay,
            cx,
            on_action,
        ),
        divider(theme).into_any_element(),
        nav_row(
            props,
            "settings-chats-storage",
            Icon::Database,
            label("settings.storage_data", "Storage and data", props.locale),
            label("settings.panel_storage_sub", "Network usage, auto-download", props.locale)
                .to_string(),
            SettingsAction::OpenPage(SettingsPage::Storage),
            cx,
            on_action,
        ),
    ])
}

/// The mobile chat settings body, the frozen
/// Android frame whole: Chat settings holds enter
/// to send, media visibility, font size, default
/// reactions, voice message transcripts and
/// sticker suggestions; Archived chats holds keep
/// chats archived; then chat backup, transfer
/// chats and chat history close the page. Enter
/// to send, keep chats archived and font size
/// settle on the standing state; the rows with
/// no backing in this client open their honest
/// unavailable door instead of flipping a value
/// nothing reads. The desktop panel keeps the
/// egui row set above whole.
fn mobile_chats_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let locale = props.locale;
    let door = |kind: ChatDoorKind| SettingsAction::OpenPage(SettingsPage::ChatDoor(kind));
    div().flex().flex_col().children(vec![
        mobile_section_label(
            theme,
            label("chats_page.chat_settings", "Chat settings", locale),
        )
        .into_any_element(),
        mobile_chat_row(
            props,
            "settings-chats-enter",
            None,
            label("chats_page.enter_sends", "Enter to send", locale),
            label(
                "chats_page.enter_sends_caption",
                "The Enter key will send your message",
                locale,
            ),
            Trailing::MobileSwitch(props.state.enter_to_send),
            SettingsAction::Toggle(SettingToggle::EnterToSend),
            cx,
            on_action,
        ),
        mobile_chat_row(
            props,
            "settings-chats-media-visibility",
            None,
            label(ChatDoorKind::MediaVisibility.title_key(), ChatDoorKind::MediaVisibility.title(), locale),
            label(
                ChatDoorKind::MediaVisibility.subtitle_key(),
                ChatDoorKind::MediaVisibility.subtitle(),
                locale,
            ),
            Trailing::MobileSwitchDoor(true),
            door(ChatDoorKind::MediaVisibility),
            cx,
            on_action,
        ),
        mobile_chat_row(
            props,
            "settings-chats-font-size",
            None,
            label("chats_page.font_size", "Font size", locale),
            label(props.state.font_size.label_key(), props.state.font_size.label(), locale),
            Trailing::None,
            SettingsAction::OpenPage(SettingsPage::FontSize),
            cx,
            on_action,
        ),
        div().h(px(MOBILE_CHAT_ICON_GROUP_GAP)).into_any_element(),
        mobile_chat_row(
            props,
            "settings-chats-default-reactions",
            Some(Icon::Smile.into()),
            label(ChatDoorKind::DefaultReactions.title_key(), ChatDoorKind::DefaultReactions.title(), locale),
            "",
            Trailing::PremiumBadge,
            door(ChatDoorKind::DefaultReactions),
            cx,
            on_action,
        ),
        mobile_chat_row(
            props,
            "settings-chats-voice-transcripts",
            None,
            label(ChatDoorKind::VoiceTranscripts.title_key(), ChatDoorKind::VoiceTranscripts.title(), locale),
            label(
                ChatDoorKind::VoiceTranscripts.subtitle_key(),
                ChatDoorKind::VoiceTranscripts.subtitle(),
                locale,
            ),
            Trailing::None,
            door(ChatDoorKind::VoiceTranscripts),
            cx,
            on_action,
        ),
        mobile_chat_row(
            props,
            "settings-chats-sticker-suggestions",
            None,
            label(ChatDoorKind::StickerSuggestions.title_key(), ChatDoorKind::StickerSuggestions.title(), locale),
            label(
                ChatDoorKind::StickerSuggestions.subtitle_key(),
                ChatDoorKind::StickerSuggestions.subtitle(),
                locale,
            ),
            Trailing::MobileSwitchDoor(false),
            door(ChatDoorKind::StickerSuggestions),
            cx,
            on_action,
        ),
        mobile_divider(theme).into_any_element(),
        mobile_section_label(
            theme,
            label("chats_page.archived_chats", "Archived chats", locale),
        )
        .into_any_element(),
        mobile_chat_row(
            props,
            "settings-chats-keep-archived",
            None,
            label("chats_page.keep_archived", "Keep chats archived", locale),
            label(
                "chats_page.keep_archived_caption",
                "Archived chats stay archived when new messages arrive",
                locale,
            ),
            Trailing::MobileSwitch(props.state.keep_chats_archived),
            SettingsAction::Toggle(SettingToggle::KeepChatsArchived),
            cx,
            on_action,
        ),
        mobile_divider(theme).into_any_element(),
        div().h(px(MOBILE_CHAT_GROUP_GAP)).into_any_element(),
        mobile_chat_row(
            props,
            "settings-chats-backup",
            Some(Icon::Update.into()),
            label(ChatDoorKind::ChatBackup.title_key(), ChatDoorKind::ChatBackup.title(), locale),
            "",
            Trailing::None,
            door(ChatDoorKind::ChatBackup),
            cx,
            on_action,
        ),
        mobile_chat_row(
            props,
            "settings-chats-transfer",
            Some(Icon::Devices.into()),
            label(ChatDoorKind::TransferChats.title_key(), ChatDoorKind::TransferChats.title(), locale),
            "",
            Trailing::None,
            door(ChatDoorKind::TransferChats),
            cx,
            on_action,
        ),
        mobile_chat_row(
            props,
            "settings-chats-history",
            Some(Icon::History.into()),
            label(ChatDoorKind::ChatHistory.title_key(), ChatDoorKind::ChatHistory.title(), locale),
            label(
                ChatDoorKind::ChatHistory.subtitle_key(),
                ChatDoorKind::ChatHistory.subtitle(),
                locale,
            ),
            Trailing::None,
            door(ChatDoorKind::ChatHistory),
            cx,
            on_action,
        ),
    ])
}

/// The mobile section line: regular secondary
/// type seated 26 pt from the left edge, the
/// frozen frame's section ink seat, over the
/// desktop section label's semibold inset. The
/// ink rests 28.5 pt under the header or group
/// divider above it and the first row title ink
/// 35 pt under the section ink, the frame's
/// measured gaps, the label box standing 43 pt
/// whole so no row seat below it moves.
fn mobile_section_label(theme: Theme, label: &'static str) -> Div {
    div()
        .pl(px(26.0))
        .pt(px(23.5))
        .pb(px(3.0))
        .text_color(theme.colors.text_secondary.gpui())
        .text_size(px(15.0))
        .line_height(px(16.5))
        .child(label)
}

/// The mobile group divider ink: in the dark
/// construction the frozen frame's measured
/// #23282C (35, 40, 44), over the floating
/// surface hairline #464846 the capture
/// painted 35 units brighter as a bright
/// neutral rule. The same native dark guard
/// as the archived divider stands: a custom
/// border and light keep the hairline whole,
/// no light phone frame stands to measure
/// against.
fn mobile_divider_ink(theme: Theme) -> Color {
    if theme.is_dark() && theme.colors.border.hex == 0x26_2828 {
        Color::opaque(0x23_282c)
    } else {
        theme.colors.hairline
    }
}

/// The mobile group divider: a full width
/// half point rule in the measured ink, the
/// frozen frame's group rule, over the
/// desktop divider's inset line.
fn mobile_divider(theme: Theme) -> Div {
    div()
        .mt(px(MOBILE_CHAT_DIVIDER_GAP))
        .h(px(MOBILE_CHAT_DIVIDER_H))
        .w_full()
        .bg(mobile_divider_ink(theme).gpui())
}

/// One mobile chat door page: the row subtitle
/// where the frame stands one, then the honest
/// unavailable line, the root door construction.
fn chat_door_body(props: &SettingsDeepProps<'_>, kind: ChatDoorKind) -> AnyElement {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    if !kind.subtitle().is_empty() {
        children.push(
            prose(theme, label(kind.subtitle_key(), kind.subtitle(), props.locale))
                .into_any_element(),
        );
    }
    children.push(
        prose(
            theme,
            if kind == ChatDoorKind::ChatBackup {
                label(
                    "chats_page.backup_unavailable",
                    "WhatNext cannot create or restore chat backups yet. Your chats stay in the encrypted archive on this device.",
                    props.locale,
                )
            } else {
                label(
                    "settings.door_unavailable",
                    "This setting is not available in WhatNext yet.",
                    props.locale,
                )
            },
        )
        .into_any_element(),
    );
    div().flex().flex_col().children(children).into_any_element()
}

/// The font size picker behind the mobile row:
/// the three standing steps as radio rows, the
/// pick settling on the state the conversation
/// type ladder already reads.
fn font_size_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let mut children: Vec<AnyElement> = Vec::new();
    for (index, choice) in FontSizeChoice::ALL.iter().enumerate() {
        let choice = *choice;
        children.push(radio_row(
            props,
            ("settings-font-size", index),
            label(choice.label_key(), choice.label(), props.locale),
            String::new(),
            props.state.font_size == choice,
            SettingsAction::SetFontSize(choice),
            cx,
            on_action,
        ));
    }
    div().flex().flex_col().children(children)
}

/// The personal dictionary editor under the spell
/// check switch, the egui field group: sub-label,
/// wrapping caption, then the field at full width
/// with the short hint while empty. Paints nothing
/// while spell check stands off. The caller owns
/// the text; a tap asks it for keyboard focus.
fn spell_personal_editor<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    if !props.state.spell_check {
        return div().into_any_element();
    }
    let theme = props.theme;
    let colors = theme.colors;
    let text = props.spell_personal_text;
    let hint = label("chats_page.spell_personal_hint", "Separate words by commas", props.locale);
    register_button_stop(
        "settings-chats-spell-personal",
        || label("chats_page.spell_personal", "Personal dictionary", props.locale),
        SettingsAction::EditSpellPersonal,
    );
    let focused =
        props.spell_personal_focused || props.focused_stop == Some("settings-chats-spell-personal");
    let shown = if text.is_empty() { hint.to_string() } else { text.to_string() };
    let field = a11y::text_input(
        label("chats_page.spell_personal", "Personal dictionary", props.locale).to_string(),
        text.to_string(),
        hint.to_string(),
    )
    .with_description(
        label(
            "chats_page.spell_personal_caption",
            "Words you use that the dictionary does not know, separated by commas",
            props.locale,
        )
        .to_string(),
    )
    .apply(
        div()
            .id("settings-chats-spell-personal")
            .w_full()
            .min_h(px(40.0))
            .px(px(theme.spacing.s3))
            .py(px(theme.spacing.s2))
            .rounded(px(theme.radius.small))
            .bg(colors.bg_search.gpui())
            .when(focused, |field| field.border_1().border_color(colors.accent.gpui()))
            .text_size(px(theme.type_scale.body))
            .text_color(
                if text.is_empty() { colors.text_faint } else { colors.text_primary }.gpui(),
            )
            .cursor_pointer()
            .child(shown),
    )
    .on_click(cx.listener(move |this, _event, _window, cx| {
        on_action(this, SettingsAction::EditSpellPersonal, cx);
    }))
    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
        if row_key_activates(event.keystroke.key.as_str()) {
            cx.stop_propagation();
            on_action(this, SettingsAction::EditSpellPersonal, cx);
        }
    }));
    div()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s1))
        .child(
            div()
                .text_color(colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(label("chats_page.spell_personal", "Personal dictionary", props.locale)),
        )
        .child(
            div()
                .text_color(colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.caption))
                .child(label(
                    "chats_page.spell_personal_caption",
                    "Words you use that the dictionary does not know, separated by commas",
                    props.locale,
                )),
        )
        .child(field)
        .into_any_element()
}

/// The theme the chat preview paints with. The shell hands
/// these pages the portrait ground theme in portrait mode
/// (its panel applies that overlay before settings render,
/// the same overlay the conversation column applies), so
/// the preview already stands on the phone ground there.
/// This overlay keeps the preview on that same path even
/// if a caller grounds only the panel rung: while the dark
/// panel stands on the mobile ground, the chat, raised and
/// search rungs re-derive from it exactly as the portrait
/// overlay derives them, and the incoming bubble wears the
/// raised rung (#1A1F22) instead of lagging on the desktop
/// tone (#242626) the conversation no longer paints.
/// Re-applying it derives the same rungs again, never a
/// second step. Desktop dark keeps its table exactly (its
/// panel rung is not the mobile ground) and light never
/// moves: its panel and mobile ground are the same white,
/// and its chat cream and white bubble keep their measured
/// values in every shape.
fn preview_theme(theme: Theme) -> Theme {
    if theme.scheme != Scheme::Dark || theme.colors.bg_panel != theme.colors.bg_mobile_ground {
        return theme;
    }
    theme.portrait_ground()
}

/// Two-bubble preview on a ground, shared by the wallpaper
/// and custom theme pages. The accent
/// paints the outgoing bubble's check and the send disc, so a
/// custom accent previews where it will actually sit. The
/// bubbles paint through [`preview_theme`], so the preview
/// wears the portrait rungs whenever the page stands on
/// the portrait ground.
fn chat_preview(
    theme: Theme,
    ground: Color,
    accent: Color,
    font_points: f32,
    locale: Locale,
) -> Div {
    let theme = preview_theme(theme);
    let colors = theme.colors;
    // A stray font size rests at the body rung instead
    // of painting non-finite preview text.
    let font_points = if font_points.is_finite() {
        font_points.clamp(1.0, 512.0)
    } else {
        theme.type_scale.body
    };
    let bubble = |text: &'static str, outgoing: bool| {
        div().flex().w_full().when(outgoing, |row| row.justify_end()).child(
            div()
                .max_w(px(320.0))
                .px(px(theme.spacing.s2))
                .py(px(theme.spacing.s1_5))
                .rounded(px(theme.radius.bubble))
                .shadow_sm()
                .bg(if outgoing { colors.bubble_out } else { colors.bubble_in }.gpui())
                .text_color(colors.text_primary.gpui())
                .text_size(px(font_points))
                .line_height(px(font_points * 1.4))
                .child(text),
        )
    };
    div()
        .mx(px(theme.spacing.s4))
        .my(px(theme.spacing.s3))
        .rounded(px(theme.radius.panel))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s4))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s2))
        .bg(ground.gpui())
        .child(bubble(label("chats_page.preview_question", "How does this look?", locale), false))
        .child(bubble(label("chats_page.preview_answer", "Exactly like native.", locale), true))
        .child(
            div().flex().justify_end().child(
                div()
                    .size(px(theme.layout.composer))
                    .rounded_full()
                    .bg(accent.gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::element_resting(Icon::Send, icons::SIZE_MENU, colors.on_accent)),
            ),
        )
}

/// One answer from the theme chooser dialog: a radio
/// stages its pick, Cancel discards it whole, and OK
/// commits it. The caller owns the staged pick, the
/// egui `theme_dialog_pick` beside its open flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeDialogAction {
    /// A radio was picked; stage it, commit nothing.
    Pick(ThemeChoice),
    /// Cancel, the backdrop or Escape: discard.
    Cancel,
    /// OK: commit the staged pick.
    Confirm,
}

/// The dialog card width for a window, the egui rule:
/// 272 pt of content inside the 24 pt frame padding,
/// yielding on a narrow window so the card keeps its
/// 16 pt edge margins.
fn theme_dialog_width(window_w: f32) -> f32 {
    272.0_f32.min((window_w - 80.0).max(0.0)) + 48.0
}

/// The Theme chooser modal, the egui dialog whole: the
/// Chats theme row opens it directly over a dim, the
/// title over Light, Dark and System default radios in
/// the native order (the 52 pt radio row, ring left of
/// the label), and the action row with Cancel as the
/// quiet outline and OK as the accent filled pill. The
/// radios only stage `pick`; the standing choice moves
/// on OK alone, and Cancel, Escape and a backdrop press
/// discard the staged pick. Trap order is the radios,
/// Cancel, then OK; `focus_index` marks the trapped
/// control the caller walks.
#[allow(clippy::too_many_arguments)]
pub fn theme_dialog<T: 'static>(
    theme: Theme,
    locale: Locale,
    pick: ThemeChoice,
    focus_index: usize,
    window_w: f32,
    cx: &mut Context<T>,
    on_action: fn(&mut T, ThemeDialogAction, &mut Context<T>),
) -> Div {
    let colors = theme.colors;
    let title = label("appearance.theme", "Theme", locale);
    let cancel = label("common.cancel", "Cancel", locale);
    let ok = label("common.ok", "OK", locale);
    let radios: Vec<AnyElement> = ThemeChoice::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            let choice = *choice;
            let selected = pick == choice;
            let text = label(choice.label_key(), choice.label(), locale);
            a11y::radio(text.to_string(), selected, index + 1, ThemeChoice::ALL.len())
                .apply(div().id(("theme-dialog-radio", index)))
                .h(px(52.0))
                .px(px(theme.spacing.s2))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .rounded(px(theme.radius.small))
                .border_2()
                .border_color(
                    if focus_index == index { colors.accent } else { colors.popup }.gpui(),
                )
                .cursor_pointer()
                .child(radio(theme, selected))
                .child(
                    div()
                        .text_color(colors.text_primary.gpui())
                        .text_size(px(theme.type_scale.body))
                        .child(text),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, ThemeDialogAction::Pick(choice), cx);
                }))
                .into_any_element()
        })
        .collect();
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(colors.modal_backdrop.gpui())
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, _event, _window, cx| {
                on_action(this, ThemeDialogAction::Cancel, cx);
            }),
        )
        .child(
            surface(theme)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|_this, _event, _window, cx| cx.stop_propagation()),
                )
                .w(px(theme_dialog_width(window_w)))
                .p(px(theme.layout.dialog_padding))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(theme.type_scale.dialog_title))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(div().pt(px(theme.spacing.s2)).flex().flex_col().children(radios))
                .child(
                    div()
                        .pt(px(theme.spacing.s6))
                        .flex()
                        .justify_between()
                        .gap(px(theme.spacing.s2))
                        .child(
                            a11y::button(cancel.to_string())
                                .apply(div().id("theme-dialog-cancel"))
                                .px(px(theme.spacing.s4))
                                .py(px(theme.spacing.s2))
                                .rounded(px(theme.radius.button_medium))
                                .border_2()
                                .border_color(
                                    if focus_index == 3 { colors.accent } else { colors.hairline }
                                        .gpui(),
                                )
                                .text_color(colors.text_primary.gpui())
                                .text_size(px(theme.type_scale.body2))
                                .cursor_pointer()
                                .child(cancel)
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    on_action(this, ThemeDialogAction::Cancel, cx);
                                })),
                        )
                        .child(
                            a11y::default_button(ok.to_string())
                                .apply(div().id("theme-dialog-ok"))
                                .px(px(theme.spacing.s4))
                                .py(px(theme.spacing.s2))
                                .rounded(px(theme.radius.button_medium))
                                .border_2()
                                .border_color(
                                    if focus_index == 4 {
                                        colors.text_primary
                                    } else {
                                        colors.accent
                                    }
                                    .gpui(),
                                )
                                .bg(colors.accent.gpui())
                                .text_color(colors.on_accent.gpui())
                                .text_size(px(theme.type_scale.body2))
                                .cursor_pointer()
                                .child(ok)
                                .on_click(cx.listener(move |this, _event, _window, cx| {
                                    on_action(this, ThemeDialogAction::Confirm, cx);
                                })),
                        ),
                ),
        )
}

fn wallpaper_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let state = props.state;
    // The preview paints the standing choice: a picked
    // photo covers the ground behind the sample bubbles,
    // the same layering the conversation paints.
    let photo_source = (state.wallpaper == WallpaperChoice::Photo)
        .then(|| props.wallpaper_photo.and_then(crate::avatar::media_source))
        .flatten();
    // The preview and its swatches paint the conversation
    // grounds, so they read the preview theme: in portrait
    // dark that is the mobile ground and its derived rungs,
    // the same grounds the conversation column paints.
    let ground_theme = preview_theme(theme);
    let preview = match photo_source {
        Some(source) => div()
            .relative()
            .child(img(source).absolute().inset_0().size_full().object_fit(ObjectFit::Cover))
            .child(chat_preview(
                ground_theme,
                Color::with_alpha(0, 0),
                theme.colors.accent,
                14.0,
                props.locale,
            ))
            .into_any_element(),
        None => chat_preview(
            ground_theme,
            state.wallpaper.ground(ground_theme),
            theme.colors.accent,
            14.0,
            props.locale,
        )
        .into_any_element(),
    };
    let mut children: Vec<AnyElement> = vec![preview];
    // Swatch grid: one tile per choice, check on the standing
    // one, label under each tile. Five 72 pt tiles and their
    // gaps fill the 440 pt panel exactly, so the grid wraps
    // and each label ellipsizes inside its tile column: a
    // wider localized label or a narrower column moves the
    // last tile to the next line instead of clipping it off
    // the page edge, the egui card row's no-floor rule.
    let tiles: Vec<AnyElement> = WallpaperChoice::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            let choice = *choice;
            let selected = state.wallpaper == choice;
            register_indexed_button_stop(
                "settings-wallpaper",
                index,
                || label(choice.label_key(), choice.label(), props.locale),
                SettingsAction::SetWallpaper(choice),
            );
            let focused = stop_focused_indexed(props, "settings-wallpaper", index);
            div()
                .w(px(72.0))
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme.spacing.s1_5))
                .child(
                    a11y::radio(
                        label(choice.label_key(), choice.label(), props.locale).to_string(),
                        selected,
                        index + 1,
                        WallpaperChoice::ALL.len(),
                    )
                    .apply(div().id(("settings-wallpaper", index)))
                    .w(px(72.0))
                    .h(px(96.0))
                    .rounded(px(theme.radius.small))
                    .bg(choice.ground(ground_theme).gpui())
                    .border_1()
                    .border_color(
                        if focused {
                            theme.colors.focus_ring
                        } else if selected {
                            theme.colors.accent
                        } else {
                            theme.colors.border
                        }
                        .gpui(),
                    )
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.colors.accent.gpui())
                    .text_size(px(theme.type_scale.heading))
                    .cursor_pointer()
                    .when(selected, |tile| {
                        tile.child(icons::element_resting(
                            Icon::Check,
                            icons::SIZE_MENU,
                            theme.colors.accent,
                        ))
                    })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::SetWallpaper(choice), cx);
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &KeyDownEvent, _window, cx| {
                            if row_key_activates(event.keystroke.key.as_str()) {
                                cx.stop_propagation();
                                on_action(this, SettingsAction::SetWallpaper(choice), cx);
                            }
                        },
                    )),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .text_center()
                        .text_color(theme.colors.text_secondary.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .child(label(choice.label_key(), choice.label(), props.locale)),
                )
                .into_any_element()
        })
        .collect();
    children.push(
        div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s3))
            .flex()
            .flex_wrap()
            .gap(px(theme.spacing.s3))
            .children(tiles)
            .into_any_element(),
    );
    // The two rows under the swatches stand the same
    // words and the same backing in both constructions.
    // The mobile panel paints them in the mobile row
    // anatomy the frozen chat settings frame stands
    // (the 46 pt glyph seat, the 78 pt text seat, the
    // mobile switch, no chevron), the construction the
    // mobile Appearance and notifications pages already
    // stand; the desktop switch and nav rows painted
    // this drilled page at the mobile framing with the
    // desktop switch, the 52 pt text seat and a
    // chevron, the last item 44 page in the desktop
    // anatomy. The words resolve once above the branch
    // so no lookup site doubles.
    let doodle_title = label("custom_theme.doodle", "WhatsApp doodle", props.locale);
    let doodle_caption = label(
        "appearance.doodle_caption",
        "A faint doodle pattern behind the messages in every chat.",
        props.locale,
    );
    let photo_title = label("chats_page.wallpaper_choose_photo", "Choose a photo", props.locale);
    let photo_caption = if props.wallpaper_photo_standing {
        label(
            "chats_page.wallpaper_photo_set",
            "A photo is set as the wallpaper for chats",
            props.locale,
        )
    } else {
        label(
            "chats_page.wallpaper_photo_caption",
            "Set a photo as the wallpaper for chats",
            props.locale,
        )
    };
    if mobile_panel(theme) {
        children.push(mobile_chat_row(
            props,
            "settings-wallpaper-doodle",
            None,
            doodle_title,
            doodle_caption,
            Trailing::MobileSwitch(props.state.toggle_value(SettingToggle::ChatDoodle)),
            SettingsAction::Toggle(SettingToggle::ChatDoodle),
            cx,
            on_action,
        ));
        children.push(mobile_chat_row(
            props,
            "settings-wallpaper-photo",
            Some(Icon::AddPhoto.into()),
            photo_title,
            photo_caption,
            Trailing::None,
            SettingsAction::PickWallpaperPhoto,
            cx,
            on_action,
        ));
    } else {
        children.push(switch_row(
            props,
            "settings-wallpaper-doodle",
            doodle_title,
            doodle_caption,
            SettingToggle::ChatDoodle,
            cx,
            on_action,
        ));
        children.push(nav_row(
            props,
            "settings-wallpaper-photo",
            Icon::AddPhoto,
            photo_title,
            photo_caption.to_string(),
            SettingsAction::PickWallpaperPhoto,
            cx,
            on_action,
        ));
    }
    div().flex().flex_col().children(children)
}

// ----------------------------------------------------------------
// Appearance
// ----------------------------------------------------------------

/// The native Appearance page whole, in the mobile
/// root subtitle order: chat theme, app icon, app
/// theme. Chat theme drills into the wallpaper picker
/// the conversation ground already reads, app theme
/// opens the standing theme dialog over the persisted
/// choice, and app icon drills into its honest
/// unavailable page. No custom color, gradient or
/// radius control stands here; those stay on the
/// WhatNext Custom theme page inside Advanced, so the
/// native door never paints a WhatNext setting as a
/// WhatsApp one.
fn appearance_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    if mobile_panel(props.theme) {
        return mobile_appearance_body(props, cx, on_action);
    }
    let state = props.state;
    div().flex().flex_col().children(vec![
        nav_row(
            props,
            "settings-appearance-chat-theme",
            Icon::Palette,
            label("appearance.chat_theme", "Chat theme", props.locale),
            label(state.wallpaper.label_key(), state.wallpaper.label(), props.locale)
                .to_string(),
            SettingsAction::OpenPage(SettingsPage::Wallpaper),
            cx,
            on_action,
        ),
        nav_row(
            props,
            "settings-appearance-app-icon",
            Icon::GridView,
            label("appearance.app_icon", "App icon", props.locale),
            String::new(),
            SettingsAction::OpenPage(SettingsPage::AppIcon),
            cx,
            on_action,
        ),
        nav_row(
            props,
            "settings-appearance-app-theme",
            Icon::Contrast,
            label("appearance.app_theme", "App theme", props.locale),
            label(state.theme_choice.label_key(), state.theme_choice.label(), props.locale)
                .to_string(),
            SettingsAction::OpenThemeDialog,
            cx,
            on_action,
        ),
    ])
}

/// The mobile Appearance body: the same three rows
/// and the same standing words as the desktop page
/// above, painted in the mobile row anatomy the
/// frozen chat settings frame stands (the 46 pt
/// glyph seat, the 78 pt text seat, no chevron on
/// a drill row), the construction the mobile
/// notifications page already stands. The desktop
/// nav row painted this page at the mobile framing
/// with its 52 pt text seat and chevrons, the one
/// item 44 page still in the desktop anatomy.
fn mobile_appearance_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let state = props.state;
    let locale = props.locale;
    div().flex().flex_col().children(vec![
        mobile_chat_row(
            props,
            "settings-appearance-chat-theme",
            Some(Icon::Palette.into()),
            label("appearance.chat_theme", "Chat theme", locale),
            label(state.wallpaper.label_key(), state.wallpaper.label(), locale),
            Trailing::None,
            SettingsAction::OpenPage(SettingsPage::Wallpaper),
            cx,
            on_action,
        ),
        mobile_chat_row(
            props,
            "settings-appearance-app-icon",
            Some(Icon::GridView.into()),
            label("appearance.app_icon", "App icon", locale),
            "",
            Trailing::None,
            SettingsAction::OpenPage(SettingsPage::AppIcon),
            cx,
            on_action,
        ),
        mobile_chat_row(
            props,
            "settings-appearance-app-theme",
            Some(Icon::Contrast.into()),
            label("appearance.app_theme", "App theme", locale),
            label(state.theme_choice.label_key(), state.theme_choice.label(), locale),
            Trailing::None,
            SettingsAction::OpenThemeDialog,
            cx,
            on_action,
        ),
    ])
}

/// The app icon page: the honest unavailable line
/// alone, the root door construction. This client
/// cannot change its launcher icon yet, so no picker
/// stands here.
fn app_icon_body(props: &SettingsDeepProps<'_>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(prose(
            props.theme,
            label(
                "settings.door_unavailable",
                "This setting is not available in WhatNext yet.",
                props.locale,
            ),
        ))
        .into_any_element()
}

// ----------------------------------------------------------------
// Notifications
// ----------------------------------------------------------------

fn notifications_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    // The egui anatomy whole: the four category rows
    // drill into their own pages with the state word
    // under the title, then preview, sound and outgoing
    // sound in that order, the test row and the
    // permission footnote. No master switch and no
    // section labels stand above them; the sound gate is
    // global, so its switch lives here once and never on
    // a category page, where it would read as a
    // per-category choice.
    if mobile_panel(props.theme) {
        return mobile_notifications_body(props, cx, on_action);
    }
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    for kind in NotifyCategory::ALL {
        let on = props.state.toggle_value(kind.toggle());
        children.push(nav_row(
            props,
            kind.row_id(),
            kind.icon(),
            label(kind.title_key(), kind.title(), props.locale),
            label(
                if on { "notifications.on" } else { "notifications.off" },
                if on { "On" } else { "Off" },
                props.locale,
            )
            .to_string(),
            SettingsAction::OpenPage(SettingsPage::NotificationCategory(kind)),
            cx,
            on_action,
        ));
    }
    children.push(divider(theme).into_any_element());
    children.push(switch_row(
        props,
        "settings-notifications-preview",
        label("notifications.preview", "Show preview", props.locale),
        label("notifications.preview_caption", "Show message text in notifications", props.locale),
        SettingToggle::NotificationPreview,
        cx,
        on_action,
    ));
    children.push(switch_row(
        props,
        "settings-notifications-sound",
        label("notifications.sound", "Notification sound", props.locale),
        label(
            "notifications.sound_caption",
            "Play a sound for every notification category",
            props.locale,
        ),
        SettingToggle::NotificationSound,
        cx,
        on_action,
    ));
    children.push(switch_row(
        props,
        "settings-notifications-outgoing",
        label("notifications.outgoing_sound", "Play sound for outgoing messages", props.locale),
        label(
            "notifications.outgoing_sound_caption",
            "Play a short sound when your message is sent",
            props.locale,
        ),
        SettingToggle::OutgoingSound,
        cx,
        on_action,
    ));
    children.push(divider(theme).into_any_element());
    // The test row is an action, not a drill: the egui
    // row carries no icon and no chevron, only its title
    // beside the quiet Send button that fires the test.
    children.push(row(
        props,
        "settings-notifications-test".into(),
        None,
        label("notifications.test", "Send a test notification", props.locale).to_string(),
        String::new(),
        Trailing::Button(label("notifications.test_send", "Send", props.locale)),
        false,
        SettingsAction::SendTestNotification,
        cx,
        on_action,
    ));
    children.push(
        prose(
            theme,
            label("notifications.permission_note", "If notifications do not appear, check that WhatNext is allowed to send notifications in your device settings.", props.locale),
        )
        .into_any_element(),
    );
    div().flex().flex_col().children(children)
}

/// The mobile notifications body: the same row set
/// and the same backing state as the desktop page
/// above, painted in the mobile row anatomy the
/// frozen chat settings frame stands (the 46 pt
/// glyph seat, the 78 pt text seat, the mobile
/// switch, the full width group divider, no
/// chevron on a drill row). Every row settles on
/// the standing state the delivery gates read:
/// the four category switches, preview, sound and
/// outgoing sound persist through the shell sync,
/// and the test row fires the standing action.
/// No row here flips a value nothing reads.
fn mobile_notifications_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let locale = props.locale;
    let mut children: Vec<AnyElement> = Vec::new();
    for kind in NotifyCategory::ALL {
        let on = props.state.toggle_value(kind.toggle());
        children.push(mobile_chat_row(
            props,
            kind.row_id(),
            Some(kind.icon().into()),
            label(kind.title_key(), kind.title(), locale),
            label(
                if on { "notifications.on" } else { "notifications.off" },
                if on { "On" } else { "Off" },
                locale,
            ),
            Trailing::None,
            SettingsAction::OpenPage(SettingsPage::NotificationCategory(kind)),
            cx,
            on_action,
        ));
    }
    children.push(mobile_divider(theme).into_any_element());
    for (id, title_key, title, caption_key, caption, toggle) in [
        (
            "settings-notifications-preview",
            "notifications.preview",
            "Show preview",
            "notifications.preview_caption",
            "Show message text in notifications",
            SettingToggle::NotificationPreview,
        ),
        (
            "settings-notifications-sound",
            "notifications.sound",
            "Notification sound",
            "notifications.sound_caption",
            "Play a sound for every notification category",
            SettingToggle::NotificationSound,
        ),
        (
            "settings-notifications-outgoing",
            "notifications.outgoing_sound",
            "Play sound for outgoing messages",
            "notifications.outgoing_sound_caption",
            "Play a short sound when your message is sent",
            SettingToggle::OutgoingSound,
        ),
    ] {
        children.push(mobile_chat_row(
            props,
            id,
            None,
            label(title_key, title, locale),
            label(caption_key, caption, locale),
            Trailing::MobileSwitch(props.state.toggle_value(toggle)),
            SettingsAction::Toggle(toggle),
            cx,
            on_action,
        ));
    }
    children.push(mobile_divider(theme).into_any_element());
    children.push(mobile_chat_row(
        props,
        "settings-notifications-test",
        None,
        label("notifications.test", "Send a test notification", locale),
        "",
        Trailing::Button(label("notifications.test_send", "Send", locale)),
        SettingsAction::SendTestNotification,
        cx,
        on_action,
    ));
    children.push(
        prose(
            theme,
            label("notifications.permission_note", "If notifications do not appear, check that WhatNext is allowed to send notifications in your device settings.", locale),
        )
        .into_any_element(),
    );
    div().flex().flex_col().children(children)
}

/// One category page: the category switch alone, titled
/// Show notifications over its caption, the egui page.
/// The switch is the same state the row state word
/// reads. The mobile panel paints the same switch
/// in the mobile row anatomy.
fn notification_category_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    kind: NotifyCategory,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    if mobile_panel(props.theme) {
        return div().flex().flex_col().child(mobile_chat_row(
            props,
            kind.switch_id(),
            None,
            label("notifications.show", "Show notifications", props.locale),
            label(kind.caption_key(), kind.caption(), props.locale),
            Trailing::MobileSwitch(props.state.toggle_value(kind.toggle())),
            SettingsAction::Toggle(kind.toggle()),
            cx,
            on_action,
        ));
    }
    div().flex().flex_col().child(switch_row(
        props,
        kind.switch_id(),
        label("notifications.show", "Show notifications", props.locale),
        label(kind.caption_key(), kind.caption(), props.locale),
        kind.toggle(),
        cx,
        on_action,
    ))
}

// ----------------------------------------------------------------
// Storage and data
// ----------------------------------------------------------------

/// Segment widths for the storage usage bar: the shares
/// split what the gaps between standing segments leave of
/// `bar_width`, so segments and gaps together end exactly
/// on the page inset. A zero share stands no segment and
/// claims no gap; three zero shares stand nothing, and
/// the caller paints the empty track instead.
fn storage_bar_widths(shares: [f32; 3], bar_width: f32, gap: f32) -> [f32; 3] {
    let clean = |value: f32| if value.is_finite() { value.clamp(0.0, 16_384.0) } else { 0.0 };
    let shares = shares.map(clean);
    // Huge finite shares normalize by their peak first,
    // so their sum cannot overflow to infinity and
    // scale every segment away.
    let peak = shares.iter().copied().fold(0.0_f32, f32::max);
    let shares = if peak > 1.0 { shares.map(|share| share / peak) } else { shares };
    let standing = shares.iter().filter(|share| **share > 0.0).count();
    if standing == 0 {
        return [0.0; 3];
    }
    let gaps = clean(gap) * (standing - 1) as f32;
    let room = (clean(bar_width) - gaps).max(0.0);
    let total: f32 = shares.iter().sum();
    let scale = if total > 1.0 { 1.0 / total } else { 1.0 };
    shares.map(|share| if share > 0.0 { room * share * scale } else { 0.0 })
}

/// One storage bucket row: the legend dot in the bar
/// segment's own colour, the bucket name, and its size
/// on the right edge, so each row names the segment it
/// counts. Downloads and cached videos share the media
/// segment and its colour.
fn storage_bucket_row(theme: Theme, label: &'static str, bytes: u64, color: Color) -> AnyElement {
    div()
        .min_h(px(44.0))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(div().size(px(8.0)).flex_none().rounded_full().bg(color.gpui()))
        .child(div().flex_1().text_size(px(theme.type_scale.body)).child(label))
        .child(
            div()
                .text_color(theme.colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(format_bytes(bytes)),
        )
        .into_any_element()
}

fn storage_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let state = props.state;
    let mut children: Vec<AnyElement> = Vec::new();
    match props.storage {
        Some(usage) => {
            let (chats, media, other) = usage.shares();
            let bar_width = WIDTH - theme.spacing.s4 * 2.0;
            let widths = storage_bar_widths([chats, media, other], bar_width, theme.spacing.half);
            let segment_colors =
                [theme.colors.accent, theme.colors.tick_read, theme.colors.text_faint];
            let segments: Vec<AnyElement> = widths
                .iter()
                .zip(segment_colors)
                .filter(|(width, _)| **width > 0.0)
                .map(|(width, color)| {
                    div()
                        .w(px(*width))
                        .h(px(8.0))
                        .rounded(px(theme.radius.hairline))
                        .bg(color.gpui())
                        .into_any_element()
                })
                .collect();
            children.push(
                section_label(theme, label("settings.storage_used", "Storage used", props.locale))
                    .into_any_element(),
            );
            children.push(
                div()
                    .px(px(theme.spacing.s4))
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.s3))
                    .child(
                        div()
                            .text_size(px(theme.type_scale.heading))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format_bytes(usage.total())),
                    )
                    .child(if segments.is_empty() {
                        // An empty store still stands the
                        // bar's track, the native empty
                        // meter, never a blank gap under
                        // the total.
                        div()
                            .w_full()
                            .h(px(8.0))
                            .rounded(px(theme.radius.hairline))
                            .bg(theme.colors.bg_search.gpui())
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .gap(px(theme.spacing.half))
                            .children(segments)
                            .into_any_element()
                    })
                    .into_any_element(),
            );
            for (label, bytes, color) in [
                (
                    label("settings.chats", "Chats", props.locale),
                    usage.chats_bytes,
                    theme.colors.accent,
                ),
                (
                    label("settings.storage_downloads", "Downloads", props.locale),
                    usage.downloads_bytes,
                    theme.colors.tick_read,
                ),
                (
                    label("settings.storage_cached_videos", "Cached videos", props.locale),
                    usage.video_cache_bytes,
                    theme.colors.tick_read,
                ),
                (
                    label("settings.storage_other", "Other", props.locale),
                    usage.other_bytes,
                    theme.colors.text_faint,
                ),
            ] {
                children.push(storage_bucket_row(theme, label, bytes, color));
            }
            children.push(nav_row(
                props,
                "settings-storage-manage",
                Icon::Database,
                label("settings.manage_storage", "Manage storage", props.locale),
                label(
                    "settings.manage_storage_caption",
                    "Review and delete large items",
                    props.locale,
                )
                .to_string(),
                SettingsAction::OpenPage(SettingsPage::ManageStorage),
                cx,
                on_action,
            ));
        }
        None => {
            children.push(
                empty_state(
                    theme,
                    label(
                        "settings.storage_unavailable",
                        "Storage usage unavailable",
                        props.locale,
                    ),
                    label(
                        "settings.storage_unmeasured",
                        "WhatNext has not measured its storage yet.",
                        props.locale,
                    ),
                )
                .into_any_element(),
            );
        }
    }
    if props.storage.is_some() {
        children.push(
            prose(
                theme,
                label("settings.storage_note", "Chats and Other count this account on this device. Downloads and cached videos are shared folders, so they include media saved from other accounts on this device.", props.locale),
            )
            .into_any_element(),
        );
    }
    children.push(
        section_label(
            theme,
            label("settings.media_auto_download", "Media auto-download", props.locale),
        )
        .into_any_element(),
    );
    children.push(
        prose(
            theme,
            label("settings.media_auto_download_note", "Choose when photos, voice messages and video posters download themselves. Documents download when you save them. This device cannot tell Wi-Fi from mobile data, so both allowing choices download.", props.locale),
        )
        .into_any_element(),
    );
    for kind in [MediaKind::Photos, MediaKind::Audio, MediaKind::Videos] {
        let options = AutoDownload::ALL.map(|choice| {
            (
                label(choice.label_key(), choice.label(), props.locale),
                state.auto_download(kind) == choice,
                SettingsAction::SetAutoDownload { kind, choice },
            )
        });
        let id_prefix = match kind {
            MediaKind::Photos => "settings-download-photos",
            MediaKind::Audio => "settings-download-audio",
            MediaKind::Videos => "settings-download-videos",
            MediaKind::Documents => "settings-download-documents",
        };
        children.push(segmented(
            props,
            id_prefix,
            label(kind.label_key(), kind.label(), props.locale),
            &options,
            cx,
            on_action,
        ));
    }
    div().flex().flex_col().children(children)
}

// ----------------------------------------------------------------
// Help and feedback
// ----------------------------------------------------------------

/// The Help index, the egui page whole: the identity
/// block (brand mark, wordmark, tagline) over three
/// chevron rows, one per sub-page. The About row
/// carries the version as its value and drills to the
/// About sub-page; it never fires the update check the
/// flat page wired it to.
fn help_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let version = props.version.unwrap_or("").to_string();
    div().flex().flex_col().children(vec![
        div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.s2))
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s4))
            .child(brand_mark(theme))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(theme.spacing.half))
                    .child(
                        div()
                            .text_size(px(19.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("WhatNext"),
                    )
                    .child(
                        div()
                            .text_color(theme.colors.text_secondary.gpui())
                            .text_size(px(theme.type_scale.body2))
                            .line_height(px(theme.type_scale.leading_body2))
                            .child(label(
                                "help_page.tagline",
                                "An unofficial WhatsApp client for desktop, written in Rust.",
                                props.locale,
                            )),
                    ),
            )
            .into_any_element(),
        help_index_row(props, HelpKind::About, version, cx, on_action),
        help_index_row(props, HelpKind::Project, String::new(), cx, on_action),
        help_index_row(props, HelpKind::WhatsApp, String::new(), cx, on_action),
    ])
}

/// One Help index row: title and value stacked, chevron
/// on the shared right edge, no icon seat, the egui
/// nav row.
fn help_index_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    kind: HelpKind,
    value: String,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let id = match kind {
        HelpKind::About => "settings-help-about",
        HelpKind::Project => "settings-help-project",
        HelpKind::WhatsApp => "settings-help-whatsapp",
    };
    row(
        props,
        id.into(),
        None,
        label(kind.title_key(), kind.title(), props.locale).to_string(),
        value,
        Trailing::Chevron,
        false,
        SettingsAction::OpenPage(SettingsPage::HelpSub(kind)),
        cx,
        on_action,
    )
}

/// One Help sub-page drilled inside the index.
fn help_sub_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    kind: HelpKind,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    match kind {
        HelpKind::About => help_about_body(props, cx, on_action).into_any_element(),
        HelpKind::Project => help_project_body(props, cx, on_action).into_any_element(),
        HelpKind::WhatsApp => help_whatsapp_body(props, cx, on_action).into_any_element(),
    }
}

/// A static fact whose value wraps whole under its
/// title, the egui built-with and unofficial rows.
fn help_fact_block(theme: Theme, title: &'static str, body: &'static str) -> AnyElement {
    div()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.half))
        .child(div().text_size(px(theme.type_scale.body)).child(title))
        .child(
            div()
                .text_color(theme.colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .child(body),
        )
        .into_any_element()
}

/// The Updates group's status row, the egui row whole:
/// the Status title at the left edge and the standing
/// phase's line wrapping beside it, in the danger ink
/// while the last step failed. No status stands, no
/// row paints.
fn update_status_row(props: &SettingsDeepProps<'_>) -> AnyElement {
    let theme = props.theme;
    if props.update_status.is_empty() {
        return div().into_any_element();
    }
    div()
        .min_h(px(44.0))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s4))
        .child(div().flex_none().text_size(px(theme.type_scale.body)).child(label(
            "about_page.status",
            "Status",
            props.locale,
        )))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_right()
                .text_color(
                    if props.update_failed {
                        theme.colors.danger
                    } else {
                        theme.colors.text_secondary
                    }
                    .gpui(),
                )
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .child(props.update_status.to_owned()),
        )
        .into_any_element()
}

/// The About sub-page: the app facts (version,
/// license, creator, built with, the unofficial
/// note), then the Updates group, so the update dot
/// on the Help root row lands on the status and the
/// action it points at, the egui sub-page.
fn help_about_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let version = props.version.unwrap_or("").to_string();
    div().flex().flex_col().children(vec![
        value_row(
            theme,
            label("about_page.version", "Version", props.locale),
            version,
        ),
        value_row(
            theme,
            label("about_page.license", "License", props.locale),
            "MIT".to_string(),
        ),
        value_row(
            theme,
            label("about_page.created_by", "Created by", props.locale),
            "t3z4".to_string(),
        ),
        help_fact_block(
            theme,
            label("about_page.built_with", "Built with", props.locale),
            label(
                "about_page.built_with_summary",
                "GPUI for the interface, whatsapp-rust for the WhatsApp protocol, rusqlite and SQLCipher for the local archive.",
                props.locale,
            ),
        ),
        help_fact_block(
            theme,
            label("about_page.unofficial", "Unofficial client", props.locale),
            label(
                "about_page.unofficial_body",
                "WhatNext is an unofficial client. It is not affiliated with, endorsed by, or sponsored by WhatsApp LLC or Meta Platforms, Inc. \"WhatsApp\" is a trademark of its respective owner.",
                props.locale,
            ),
        ),
        section_label(theme, label("about_page.updates", "Updates", props.locale))
            .into_any_element(),
        update_status_row(props),
        nav_row(
            props,
            "settings-help-updates",
            Icon::Update,
            label("about_page.check_updates", "Check for updates", props.locale),
            if props.update_available {
                label(
                    "about_page.status_available_generic",
                    "A new version is available.",
                    props.locale,
                )
                .to_string()
            } else {
                String::new()
            },
            SettingsAction::CheckForUpdates,
            cx,
            on_action,
        ),
        switch_row(
            props,
            "settings-help-auto-check",
            label("about_page.auto_check", "Automatic checks", props.locale),
            label(
                "about_page.auto_check_caption",
                "Check for a new version once a day on launch",
                props.locale,
            ),
            SettingToggle::UpdateAutoCheck,
            cx,
            on_action,
        ),
        // The two desktop-behaviour switches, in the egui
        // About page's order. They are this app's own
        // behaviour, not WhatsApp settings, and never
        // only in the tray menu: that menu exists only
        // while the tray setting is on and a host is
        // present, so the switch could never turn itself
        // back on from there. The tray caption departs
        // from the egui wording on purpose: gpui-ce 0.2.2
        // has no window hide API, so closing quits in
        // this build and the caption says so instead of
        // promising a hide to the tray.
        switch_row(
            props,
            "settings-help-autostart",
            label("about_page.autostart", "Start at login", props.locale),
            label(
                "about_page.autostart_caption",
                "Launch WhatNext automatically when you log in to this computer",
                props.locale,
            ),
            SettingToggle::Autostart,
            cx,
            on_action,
        ),
        switch_row(
            props,
            "settings-help-tray",
            label("about_page.tray", "Keep WhatNext in the system tray", props.locale),
            label(
                "about_page.tray_caption_deep",
                "Show the tray icon with Open and Quit while WhatNext runs. Closing the window still quits in this build",
                props.locale,
            ),
            SettingToggle::TrayResidence,
            cx,
            on_action,
        ),
    ])
}

/// One external-link row on a Help sub-page: the
/// title at the page inset and the address as the
/// accent link on the right edge, no icon seat and
/// no chevron, the egui link row. The repository
/// row alone carries the GitHub mark beside its
/// address, the egui `github_row` control; the
/// releases row beside it paints the bare link.
/// The whole row stays the click target and its
/// button role, focus stop and action stand
/// unchanged.
#[allow(clippy::too_many_arguments)]
fn help_link_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: &'static str,
    title: &'static str,
    address: String,
    github_mark: bool,
    action: SettingsAction,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    row(
        props,
        id.into(),
        None,
        title.to_string(),
        String::new(),
        if github_mark { Trailing::GitHubLink(address) } else { Trailing::Link(address) },
        false,
        action,
        cx,
        on_action,
    )
}

/// The project sub-page: this project's own doors, the
/// repository and its releases as link rows, and the
/// bug report as the filled secondary button beside
/// the contact title, the egui rows. None of them
/// drills, so none paints an icon seat or a chevron
/// promising a page behind it.
fn help_project_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let repo = core::crash::GITHUB_REPO;
    div().flex().flex_col().children(vec![
        help_link_row(
            props,
            "settings-help-repository",
            "GitHub",
            format!("github.com/{repo}"),
            true,
            SettingsAction::OpenRepository,
            cx,
            on_action,
        ),
        help_link_row(
            props,
            "settings-help-releases",
            label("help_page.releases", "Releases", props.locale),
            format!("github.com/{repo}/releases"),
            false,
            SettingsAction::OpenReleases,
            cx,
            on_action,
        ),
        row(
            props,
            "settings-help-report".into(),
            None,
            label("help_page.contact_us", "Contact us", props.locale).to_string(),
            String::new(),
            Trailing::SecondaryButton(label("about_page.report_bug", "Report a bug", props.locale)),
            false,
            SettingsAction::ReportBug,
            cx,
            on_action,
        ),
    ])
}

/// The WhatsApp help sub-page: WhatsApp's own doors,
/// under the note that keeps the two owners apart.
/// No terms row and no contact row stand here; the
/// egui page carries the Help Center and the Privacy
/// Policy only, each a link row with its address on
/// the right edge, no icon seat and no chevron.
fn help_whatsapp_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    div().flex().flex_col().children(vec![
        prose(
            theme,
            label(
                "help_page.whatsapp_note",
                "WhatsApp's and Meta's own pages. They cover the WhatsApp service and your WhatsApp account, not this app.",
                props.locale,
            ),
        )
        .into_any_element(),
        help_link_row(
            props,
            "settings-help-center",
            label("help_page.help_center", "Help Center", props.locale),
            ["faq", "whatsapp", "com"].join("."),
            false,
            SettingsAction::OpenHelpCenter,
            cx,
            on_action,
        ),
        help_link_row(
            props,
            "settings-help-privacy-policy",
            label("help_page.privacy_policy", "Privacy Policy", props.locale),
            ["whatsapp", "com/legal/privacy-policy"].join("."),
            false,
            SettingsAction::OpenPrivacyPolicy,
            cx,
            on_action,
        ),
    ])
}

// ----------------------------------------------------------------
// Advanced (WhatNext)
// ----------------------------------------------------------------

/// The Advanced page in the egui order whole: the intro,
/// Custom theme and App lock at the head, then language,
/// renderer, render scale, frame rate, behavior, media
/// quality and cache size. The renderer row reads GPUI
/// here, this build's one renderer, where the egui page
/// offers its choice.
fn advanced_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let state = props.state;
    let percent = |value: u32| -> &'static str {
        match value {
            50 => "50%",
            75 => "75%",
            90 => "90%",
            100 => "100%",
            110 => "110%",
            125 => "125%",
            150 => "150%",
            200 => "200%",
            400 => "400%",
            _ => "",
        }
    };
    // The segmented options stand as stack arrays
    // the paint names whole, so no caller collects a
    // list for the elements to read back.
    let render_scale = [75, 90, 100, 110, 125, 150].map(|value| {
        (percent(value), state.render_scale == value, SettingsAction::SetRenderScale(value))
    });
    let frame_cap = [
        (label("advanced_page.frame_cap_unlimited", "Unlimited", props.locale), 0),
        ("30 fps", 30),
        ("60 fps", 60),
        ("120 fps", 120),
    ]
    .map(|(text, value)| (text, state.frame_cap == value, SettingsAction::SetFrameCap(value)));
    let media_quality = [
        (label("advanced_page.media_low", "Low (512 px)", props.locale), 512),
        (label("advanced_page.media_standard", "Standard (1024 px)", props.locale), 1024),
        (label("advanced_page.media_high", "High (2048 px)", props.locale), 2048),
    ]
    .map(|(text, value)| {
        (text, state.media_quality_px == value, SettingsAction::SetMediaQuality(value))
    });
    let cache = [50, 100, 200, 400].map(|value| {
        (percent(value), state.cache_scale == value, SettingsAction::SetCacheScale(value))
    });
    div().flex().flex_col().children(vec![
        prose(
            theme,
            label(
                "advanced_page.intro",
                "These settings belong to WhatNext itself, not to your WhatsApp account.",
                props.locale,
            ),
        )
        .into_any_element(),
        section_label(theme, label("custom_theme.group", "Custom theme", props.locale))
            .into_any_element(),
        nav_row(
            props,
            "settings-advanced-custom-theme",
            Icon::Contrast,
            label("custom_theme.title", "Custom theme", props.locale),
            label("custom_theme.panel_sub", "Accent, gradient, radius", props.locale).to_string(),
            SettingsAction::OpenPage(SettingsPage::CustomTheme),
            cx,
            on_action,
        ),
        section_label(theme, label("app_lock.group", "App lock", props.locale)).into_any_element(),
        nav_row(
            props,
            "settings-advanced-app-lock",
            Icon::Lock,
            label("app_lock.title", "App lock", props.locale),
            if state.app_lock_enabled {
                label("profile.on", "On", props.locale)
            } else {
                label("profile.off", "Off", props.locale)
            }
            .to_string(),
            SettingsAction::OpenPage(SettingsPage::AppLockSetup),
            cx,
            on_action,
        ),
        language_dropdown(props, "settings-advanced-language", cx, on_action),
        value_row(
            theme,
            label("advanced_page.renderer", "Renderer", props.locale),
            label("advanced_page.renderer_gpui", "GPUI", props.locale).to_string(),
        ),
        prose(
            theme,
            label(
                "advanced_page.renderer_note",
                "This build paints with GPUI on the GPU. There is no renderer choice to make here.",
                props.locale,
            ),
        )
        .into_any_element(),
        segmented(
            props,
            "settings-advanced-render-scale",
            label("advanced_page.render_scale", "Render scale", props.locale),
            &render_scale,
            cx,
            on_action,
        ),
        segmented(
            props,
            "settings-advanced-frame-cap",
            label("advanced_page.frame_cap", "Frame rate cap", props.locale),
            &frame_cap,
            cx,
            on_action,
        ),
        section_label(theme, label("advanced_page.behavior", "Behavior", props.locale))
            .into_any_element(),
        switch_row(
            props,
            "settings-advanced-animations",
            label("advanced_page.animations", "Animations", props.locale),
            label(
                "advanced_page.animations_caption",
                "Interface motion and transitions",
                props.locale,
            ),
            SettingToggle::Animations,
            cx,
            on_action,
        ),
        switch_row(
            props,
            "settings-advanced-high-contrast",
            label("advanced_page.high_contrast", "Increase contrast", props.locale),
            label(
                "advanced_page.high_contrast_caption",
                "Stronger text, borders and focus ring",
                props.locale,
            ),
            SettingToggle::HighContrast,
            cx,
            on_action,
        ),
        switch_row(
            props,
            "settings-advanced-debug",
            label("advanced_page.debug", "Debug logging", props.locale),
            label(
                "advanced_page.debug_caption",
                "Verbose local logs for bug reports. Applies when WhatNext restarts.",
                props.locale,
            ),
            SettingToggle::DebugLogging,
            cx,
            on_action,
        ),
        segmented(
            props,
            "settings-advanced-media-quality",
            label("advanced_page.media_quality", "Media quality", props.locale),
            &media_quality,
            cx,
            on_action,
        ),
        segmented(
            props,
            "settings-advanced-cache",
            label("advanced_page.cache_size", "Cache size", props.locale),
            &cache,
            cx,
            on_action,
        ),
    ])
}

/// Register the language field stop: the title alone,
/// the same split the combobox node paints (the title
/// as its name, the current choice as its value), so
/// the registry never announces the choice twice. The
/// title comes back for the combobox and group label.
fn register_language_field(id: &str, locale: Locale) -> &'static str {
    let title = label("advanced_page.language", "App language", locale);
    register_button_stop(id, || title, SettingsAction::ToggleLanguageMenu);
    title
}

/// Register one language menu row stop under its own
/// choice wording, never the field title. The row
/// names its stop by prefix and index, so the
/// id builds only behind the dedup guard, straight
/// into its registry allocation,
/// and the ring reads the standing stop the same
/// way, formatting nothing per paint.
fn register_language_menu_row(id: &str, index: usize, choice: LanguageChoice, text: &str) {
    register_indexed_button_stop(
        id,
        index,
        || text,
        SettingsAction::SetLanguage(choice),
    );
}

/// The language group, the egui combobox whole: the
/// group label over a dropdown field (the current
/// language and a chevron down on the search fill, so
/// the picker scales as languages are added), and
/// while it stands open its menu under the field at
/// the field's width, every choice with a check on
/// the current one. A pick applies live through the
/// standing settings sync and closes the menu; the
/// field itself only opens and closes it.
fn language_dropdown<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: &'static str,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let state = props.state;
    let title = register_language_field(id, props.locale);
    let choices = LanguageChoice::ALL
        .map(|choice| (choice, label(choice.label_key(), choice.label(), props.locale)));
    let current = choices
        .iter()
        .find(|(choice, _)| *choice == state.language)
        .map(|(_, text)| *text)
        .unwrap_or("");
    let field_focused = stop_focused(props, id);
    let menu_open = state.language_menu_open;
    let field = a11y::combobox(title, current, state.language_menu_open)
        .apply(div().id(id))
        .h(px(48.0))
        .rounded(px(theme.radius.small))
        .bg(colors.bg_search.gpui())
        .when(field_focused, |field| field.border_1().border_color(colors.focus_ring.gpui()))
        .flex()
        .items_center()
        .cursor_pointer()
        .hover(|style| style.bg(colors.chip_active.gpui()))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .pl(px(theme.spacing.s4))
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body))
                .child(current),
        )
        .child(
            div()
                .w(px(40.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(Icon::ChevronDown, 22.0, colors.text_secondary)),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, SettingsAction::ToggleLanguageMenu, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            let key = event.keystroke.key.as_str();
            if row_key_activates(key) || (key == "down" && !menu_open) {
                cx.stop_propagation();
                on_action(this, SettingsAction::ToggleLanguageMenu, cx);
            }
        }));
    let mut column = div()
        .px(px(theme.spacing.s4))
        .pb(px(theme.spacing.s2))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s2))
        .child(field);
    if state.language_menu_open {
        // The language row elements stand as the
        // iterator the menu children read whole, so
        // the paint collects no element list to
        // hand back, the segment rail's rule.
        let rows = choices.iter().enumerate().map(|(index, (choice, text))| {
            let choice = *choice;
            let text = *text;
            let selected = choice == state.language;
            register_language_menu_row(id, index, choice, text);
            let focused = stop_focused_indexed(props, id, index);
            a11y::menu_item(text, focused)
                .with_selected(selected)
                .apply(div().id((id, index)))
                .min_h(px(40.0))
                .mx(px(theme.spacing.half))
                .px(px(theme.spacing.s3))
                .rounded(px(theme.radius.micro))
                .when(focused, |row| row.bg(colors.bg_search.gpui()))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .cursor_pointer()
                .hover(|style| style.bg(colors.bg_search.gpui()))
                .child(
                    div().w(px(20.0)).flex_none().flex().items_center().justify_center().when(
                        selected,
                        |seat| {
                            seat.child(icons::element_resting(
                                Icon::Check,
                                icons::SIZE_MENU,
                                colors.text_primary,
                            ))
                        },
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.body))
                        .child(text),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, SettingsAction::SetLanguage(choice), cx);
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                    if row_key_activates(event.keystroke.key.as_str()) {
                        cx.stop_propagation();
                        on_action(this, SettingsAction::SetLanguage(choice), cx);
                    }
                }))
                .into_any_element()
        });
        column = column.child(
            a11y::menu(title)
                .apply(surface(theme).id(format!("{id}-menu")))
                .py(px(theme.spacing.half))
                .flex()
                .flex_col()
                .children(rows),
        );
    }
    div().flex().flex_col().child(section_label(theme, title)).child(column).into_any_element()
}

// ----------------------------------------------------------------
// Custom theme (WhatNext)
// ----------------------------------------------------------------

/// The open gradient stop's inline editor, in the
/// profile field editor's anatomy: the hex field with a
/// live swatch of the parsed draft, the hint or refusal
/// under it, and the cancel and save pair.
fn gradient_stop_editor<T: 'static>(
    props: &SettingsDeepProps<'_>,
    editor: &GradientEditorState,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let parsed = editor.parsed();
    let shown = if editor.draft.is_empty() { "#RRGGBB".to_owned() } else { editor.draft.clone() };
    let field_label = if editor.from {
        label("custom_theme.gradient_from", "From", props.locale)
    } else {
        label("custom_theme.gradient_to", "To", props.locale)
    };
    register_button_stop(
        "settings-gradient-hex-field",
        || field_label,
        SettingsAction::EditGradientStop { from: editor.from },
    );
    let field_focused = stop_focused(props, "settings-gradient-hex-field");
    div()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s2))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(
                    div()
                        .size(px(28.0))
                        .flex_none()
                        .rounded(px(theme.radius.micro))
                        .bg(parsed.map_or(theme.colors.bg_tile, Color::opaque).gpui())
                        .border_1()
                        .border_color(theme.colors.border.gpui()),
                )
                .child(
                    a11y::text_input(
                        field_label.to_string(),
                        editor.draft.clone(),
                        "#RRGGBB".to_string(),
                    )
                    .apply(div().id("settings-gradient-hex-field"))
                    .flex_1()
                    .min_w(px(0.0))
                    .px(px(theme.spacing.s3))
                    .py(px(theme.spacing.s2))
                    .rounded(px(theme.radius.micro))
                    .border_1()
                    .border_color(
                        if field_focused { theme.colors.focus_ring } else { theme.colors.accent }
                            .gpui(),
                    )
                    .cursor_pointer()
                    .on_click(cx.listener({
                        let from = editor.from;
                        move |this, _event, _window, cx| {
                            on_action(this, SettingsAction::EditGradientStop { from }, cx);
                        }
                    }))
                    .text_size(px(theme.type_scale.body))
                    .text_color(
                        if editor.draft.is_empty() {
                            theme.colors.text_secondary
                        } else {
                            theme.colors.text_primary
                        }
                        .gpui(),
                    )
                    .child(shown),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(theme.type_scale.caption))
                        .text_color(
                            if editor.error.is_some() {
                                theme.colors.danger
                            } else {
                                theme.colors.text_secondary
                            }
                            .gpui(),
                        )
                        .child(
                            editor
                                .error
                                .map_or(
                                    label(
                                        "custom_theme.hex_hint",
                                        "Type a hex color, for example #7C3AED.",
                                        props.locale,
                                    ),
                                    |(key, fallback)| label(key, fallback, props.locale),
                                )
                                .to_owned(),
                        ),
                )
                .child(profile_icon_button(
                    props,
                    "settings-gradient-cancel",
                    label("common.cancel", "Cancel", props.locale),
                    Icon::X,
                    true,
                    SettingsAction::CancelGradientStop,
                    cx,
                    on_action,
                ))
                .child(profile_icon_button(
                    props,
                    "settings-gradient-save",
                    label("common.save", "Save", props.locale),
                    Icon::Check,
                    parsed.is_some(),
                    SettingsAction::SaveGradientStop,
                    cx,
                    on_action,
                )),
        )
        .into_any_element()
}

fn custom_theme_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let state = props.state;
    let accent = if state.gradient_enabled {
        Color::opaque(state.gradient_from)
    } else {
        state.accent.color(theme)
    };
    let mut children: Vec<AnyElement> = vec![
        switch_row(
            props,
            "settings-custom-enable",
            label("custom_theme.enable", "Use custom theme", props.locale),
            label(
                "custom_theme.enable_sub",
                "Off keeps the exact WhatsApp native colors and corners",
                props.locale,
            ),
            SettingToggle::CustomThemeEnabled,
            cx,
            on_action,
        ),
        section_label(theme, label("custom_theme.preview", "Preview", props.locale))
            .into_any_element(),
        chat_preview(theme, preview_theme(theme).colors.bg_chat, accent, 14.0, props.locale)
            .into_any_element(),
        section_label(theme, label("custom_theme.accent", "Accent", props.locale))
            .into_any_element(),
    ];
    // Accent swatches: five flat choices; picking one clears
    // the gradient, the egui rule.
    let swatches: Vec<AnyElement> = AccentChoice::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            let choice = *choice;
            let selected = !state.gradient_enabled && state.accent == choice;
            register_indexed_button_stop(
                "settings-accent",
                index,
                || label(choice.label_key(), choice.label(), props.locale),
                SettingsAction::SetAccent(choice),
            );
            let focused = stop_focused_indexed(props, "settings-accent", index);
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme.spacing.s1_5))
                .child(
                    a11y::radio(
                        label(choice.label_key(), choice.label(), props.locale).to_string(),
                        selected,
                        index + 1,
                        AccentChoice::ALL.len(),
                    )
                    .apply(div().id(("settings-accent", index)))
                    .size(px(44.0))
                    .rounded_full()
                    .bg(choice.color(theme).gpui())
                    .border_1()
                    .border_color(
                        if focused {
                            theme.colors.focus_ring
                        } else if selected {
                            theme.colors.text_primary
                        } else {
                            theme.colors.border
                        }
                        .gpui(),
                    )
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.colors.on_accent.gpui())
                    .cursor_pointer()
                    .when(selected, |disc| {
                        disc.child(icons::element_resting(
                            Icon::Check,
                            icons::SIZE_ROW,
                            theme.colors.on_accent,
                        ))
                    })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::SetAccent(choice), cx);
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &KeyDownEvent, _window, cx| {
                            if row_key_activates(event.keystroke.key.as_str()) {
                                cx.stop_propagation();
                                on_action(this, SettingsAction::SetAccent(choice), cx);
                            }
                        },
                    )),
                )
                .child(
                    div()
                        .text_color(theme.colors.text_secondary.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .child(label(choice.label_key(), choice.label(), props.locale)),
                )
                .into_any_element()
        })
        .collect();
    children.push(
        div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s2))
            .flex()
            .gap(px(theme.spacing.s4))
            .children(swatches)
            .into_any_element(),
    );
    children.push(switch_row(
        props,
        "settings-custom-gradient",
        label("custom_theme.gradient", "Gradient accent", props.locale),
        label(
            "custom_theme.gradient_caption",
            "Blend two colors across accent surfaces",
            props.locale,
        ),
        SettingToggle::GradientEnabled,
        cx,
        on_action,
    ));
    if state.gradient_enabled {
        for (from, hex) in [(true, state.gradient_from), (false, state.gradient_to)] {
            let stop_id = if from { "settings-gradient-from" } else { "settings-gradient-to" };
            let stop_label = if from {
                label("custom_theme.gradient_from", "From", props.locale)
            } else {
                label("custom_theme.gradient_to", "To", props.locale)
            };
            register_button_stop(
                stop_id,
                || stop_label,
                SettingsAction::EditGradientStop { from },
            );
            let focused = stop_focused(props, stop_id);
            children.push(
                a11y::button(stop_label.to_string())
                    .apply(div().id(stop_id))
                    .min_h(px(ROW_MIN_H))
                    .px(px(theme.spacing.s4))
                    .py(px(theme.spacing.s1_5))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .cursor_pointer()
                    .when(focused, |row| {
                        row.bg(theme.colors.bg_search.gpui())
                            .border_1()
                            .border_color(theme.colors.focus_ring.gpui())
                    })
                    .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                    .child(
                        div()
                            .size(px(28.0))
                            .rounded(px(theme.radius.micro))
                            .bg(Color::opaque(hex).gpui())
                            .border_1()
                            .border_color(theme.colors.border.gpui()),
                    )
                    .child(text_block(
                        theme,
                        if from {
                            label("custom_theme.gradient_from", "From", props.locale)
                        } else {
                            label("custom_theme.gradient_to", "To", props.locale)
                        }
                        .to_string(),
                        format!("#{hex:06X}"),
                    ))
                    .child(chevron(theme))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::EditGradientStop { from }, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if row_key_activates(event.keystroke.key.as_str()) {
                            cx.stop_propagation();
                            on_action(this, SettingsAction::EditGradientStop { from }, cx);
                        }
                    }))
                    .into_any_element(),
            );
            if let Some(editor) = props.gradient_editor.filter(|editor| editor.from == from) {
                children.push(gradient_stop_editor(props, editor, cx, on_action));
            }
        }
    }
    children.push(
        section_label(theme, label("custom_theme.radius", "Corner radius", props.locale))
            .into_any_element(),
    );
    let presets = [
        (label("custom_theme.radius_sharp", "Sharp", props.locale), 50),
        (label("custom_theme.radius_native", "Native", props.locale), 100),
        (label("custom_theme.radius_soft", "Soft", props.locale), 150),
        (label("custom_theme.radius_round", "Round", props.locale), 200),
    ]
    .map(|(label, scale_x100)| {
        let selected = (state.radius_slider.value * 100.0).round() as i32 == scale_x100 as i32;
        (label, selected, SettingsAction::RadiusPreset(scale_x100))
    });
    children.push(segmented(
        props,
        "settings-custom-radius-preset",
        label("custom_theme.radius_scale", "Scale", props.locale),
        &presets,
        cx,
        on_action,
    ));
    // The radius slider in the native anatomy, through the
    // shared primitive: a press or drag on the track
    // reports its fraction and settles as RadiusDrag, the
    // step buttons beside it carry registry stops, so the
    // value steps by keyboard too, the egui slider's arrow
    // rule in button form.
    let radius_value = state.radius_slider.value;
    // Built before the step buttons borrow the context
    // again below.
    let radius_slider = slider(
        theme,
        &state.radius_slider,
        WIDTH - 112.0,
        "settings-radius-slider",
        label("custom_theme.radius", "Corner radius", props.locale),
        cx,
        move |this, fraction, cx| {
            let value = RADIUS_MIN + fraction * (RADIUS_MAX - RADIUS_MIN);
            on_action(this, SettingsAction::RadiusDrag((value * 100.0).round() as u32), cx);
        },
    );
    let step_button = |id: &'static str, icon: Icon, steps: i32, stop_label: &'static str| {
        // The label carries the standing value, the egui
        // slider's widget_info value in button form.
        let stop_label = format!("{stop_label}: {radius_value:.2}");
        register_button_stop(id, || stop_label.as_str(), SettingsAction::RadiusStep(steps));
        let focused = stop_focused(props, id);
        a11y::button(stop_label)
            .apply(div().id(id))
            .size(px(theme.layout.hit_target_min))
            .rounded_full()
            .bg(theme.colors.bg_search.gpui())
            .when(focused, |button| button.border_1().border_color(theme.colors.focus_ring.gpui()))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icons::element_resting(icon, icons::SIZE_MENU, theme.colors.text_primary))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, SettingsAction::RadiusStep(steps), cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if row_key_activates(event.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    on_action(this, SettingsAction::RadiusStep(steps), cx);
                }
            }))
            .into_any_element()
    };
    children.push(
        div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s2))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.s1))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(theme.type_scale.body)).child(label(
                        "custom_theme.radius_scale",
                        "Scale",
                        props.locale,
                    )))
                    .child(
                        div()
                            .text_color(theme.colors.text_secondary.gpui())
                            .text_size(px(theme.type_scale.body2))
                            .child(format!("{:.2}", state.radius_slider.value)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s2))
                    .child(step_button(
                        "settings-radius-down",
                        Icon::Minus,
                        -1,
                        label(
                            "custom_theme.radius_decrease",
                            "Decrease corner radius scale",
                            props.locale,
                        ),
                    ))
                    .child(radius_slider)
                    .child(step_button(
                        "settings-radius-up",
                        Icon::Plus,
                        1,
                        label(
                            "custom_theme.radius_increase",
                            "Increase corner radius scale",
                            props.locale,
                        ),
                    )),
            )
            .into_any_element(),
    );
    children.push(divider(theme).into_any_element());
    // The wallpaper row stands here too, the egui
    // custom theme home; the native home is the
    // Appearance chat theme row, and back from the
    // picker lands there.
    children.push(nav_row(
        props,
        "settings-custom-wallpaper",
        Icon::Image,
        label("custom_theme.wallpaper", "Wallpaper", props.locale),
        label(state.wallpaper.label_key(), state.wallpaper.label(), props.locale).to_string(),
        SettingsAction::OpenPage(SettingsPage::Wallpaper),
        cx,
        on_action,
    ));
    children.push(nav_row(
        props,
        "settings-custom-reset",
        Icon::Update,
        label("custom_theme.reset", "Reset to native", props.locale),
        label(
            "custom_theme.reset_caption",
            "Exact WhatsApp native colors and corners",
            props.locale,
        )
        .to_string(),
        SettingsAction::ResetCustomTheme,
        cx,
        on_action,
    ));
    div().flex().flex_col().children(children)
}

// ----------------------------------------------------------------
// App lock setup (WhatNext)
// ----------------------------------------------------------------

fn app_lock_body<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> Div {
    let theme = props.theme;
    let state = props.state;
    if state.app_lock_stage == AppLockStage::Idle {
        let mut children: Vec<AnyElement> = vec![
            switch_row(
                props,
                "settings-app-lock-enable",
                label("app_lock.title", "App lock", props.locale),
                label("app_lock.caption", "Ask for the local lock code when WhatNext starts. The code gates this window on this device only; it does not encrypt your chats.", props.locale),
                SettingToggle::AppLockEnabled,
                cx,
                on_action,
            ),
            prose(theme, label("app_lock.forgot", "Forgot it? Log out from your phone's linked devices to remove it.", props.locale))
                .into_any_element(),
        ];
        if state.app_lock_enabled {
            children.push(divider(theme).into_any_element());
            children.push(nav_row(
                props,
                "settings-app-lock-now",
                Icon::Lock,
                label("app_lock.lock_now", "Lock WhatNext", props.locale),
                label("app_lock.lock_now_sub", "Show the lock screen now", props.locale)
                    .to_string(),
                SettingsAction::LockNow,
                cx,
                on_action,
            ));
            children.push(nav_row(
                props,
                "settings-app-lock-change",
                Icon::Edit,
                label("app_lock.change_title", "Change lock code", props.locale),
                String::new(),
                SettingsAction::ChangeAppLockCode,
                cx,
                on_action,
            ));
        }
        return div().flex().flex_col().children(children);
    }
    // Setup prompt: the rotary dial (the digits
    // themselves never reach this module's state, only
    // their count) or the masked password field, the
    // reserved error line, then Continue. The caller
    // holds the entry and settles every stage.
    let stage = state.app_lock_stage;
    let prompt = if state.pin_use_password {
        match stage {
            AppLockStage::Create => {
                label("app_lock.create_password", "Choose a password", props.locale)
            }
            AppLockStage::Confirm => label(
                "app_lock.confirm_password",
                "Enter the password again to confirm",
                props.locale,
            ),
            AppLockStage::VerifyCurrent => {
                label("app_lock.current_password", "Enter your current password", props.locale)
            }
            _ => label("app_lock.enter_password_prompt", "Enter your password", props.locale),
        }
    } else {
        match stage {
            AppLockStage::Create => {
                label("app_lock.create_pin", "Choose a PIN of at least 4 digits", props.locale)
            }
            AppLockStage::Confirm => {
                label("app_lock.confirm_pin", "Enter the PIN again to confirm", props.locale)
            }
            AppLockStage::VerifyCurrent => {
                label("app_lock.current_pin", "Enter your current PIN", props.locale)
            }
            _ => label("app_lock.enter_pin_prompt", "Enter your PIN", props.locale),
        }
    };
    let error_line = state
        .app_lock_error
        .map_or("", |error| label(error.message_key(), error.message(), props.locale));
    let mut column = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s2))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s5))
        .child(div().text_size(px(theme.type_scale.dialog_title)).child(label(
            stage.title_key(),
            stage.title(),
            props.locale,
        )))
        .child(
            div()
                .text_color(theme.colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(prompt),
        )
        .child(
            div()
                .h(px(18.0))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.colors.danger.gpui())
                .text_size(px(theme.type_scale.caption))
                .child(error_line),
        );
    // One adapter from the dial's actions to this page's:
    // digits, delete and clear report; the rest of the
    // dial vocabulary has no setup meaning.
    let dial_action = move |this: &mut T, action: LockAction, cx: &mut Context<T>| {
        let mapped = match action {
            LockAction::Digit(digit) => Some(SettingsAction::PinDigit(digit)),
            LockAction::Delete => Some(SettingsAction::PinDelete),
            LockAction::Clear => Some(SettingsAction::PinClear),
            LockAction::ToggleReveal => Some(SettingsAction::TogglePinReveal),
            LockAction::Submit | LockAction::TogglePassword | LockAction::Cancel => None,
        };
        if let Some(mapped) = mapped {
            on_action(this, mapped, cx);
        }
    };
    if !state.pin_use_password {
        // The dial keys register in painted order, the
        // egui dial's focusable buttons; typed digits
        // keep working beside the registry walk.
        for digit in [1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 0] {
            register_digit_button_stop(
                "settings-app-lock-digit",
                usize::from(digit),
                props.locale,
                digit,
                SettingsAction::PinDigit(digit),
            );
        }
        register_button_stop(
            "settings-app-lock-clear",
            || label("app_lock.clear", "Clear", props.locale),
            SettingsAction::PinClear,
        );
        register_button_stop(
            "settings-app-lock-delete",
            || label("app_lock.delete_digit", "Delete digit", props.locale),
            SettingsAction::PinDelete,
        );
    }
    if state.pin_use_password {
        column = column
            .child(
                div()
                    .size(px(52.0))
                    .rounded_full()
                    .bg(theme.colors.chip_active.gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::element_resting(
                        Icon::Lock,
                        icons::SIZE_LARGE,
                        theme.colors.accent,
                    )),
            )
            .child(password_setup_field(props, cx, on_action));
    } else {
        column = column.child(app_lock::render_dial(
            theme,
            state.pin_len,
            280.0,
            props.locale,
            props.focused_stop,
            cx,
            dial_action,
        ));
    }
    let ready = state.pin_len >= PIN_MIN_DIGITS;
    let continue_label = if stage == AppLockStage::Disable {
        label("app_lock.disable", "Turn off", props.locale)
    } else {
        label("app_lock.continue", "Continue", props.locale)
    };
    if ready {
        register_button_stop(
            "settings-app-lock-continue",
            || continue_label,
            SettingsAction::PinContinue,
        );
    }
    let continue_focused = ready && stop_focused(props, "settings-app-lock-continue");
    let mut children: Vec<AnyElement> = vec![column.into_any_element()];
    children.push(
        div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s3))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.s2))
            .child(
                a11y::button(continue_label.to_string())
                    .apply(div().id("settings-app-lock-continue"))
                    .h(px(44.0))
                    .rounded(px(theme.radius.button_medium))
                    .when(continue_focused, |button| {
                        button.border_1().border_color(theme.colors.focus_ring.gpui())
                    })
                    .bg(if ready { theme.colors.accent } else { theme.colors.bg_search }.gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(
                        if ready { theme.colors.on_accent } else { theme.colors.text_faint }.gpui(),
                    )
                    .text_size(px(theme.type_scale.body))
                    .when(ready, |button| button.cursor_pointer())
                    .child(continue_label)
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, SettingsAction::PinContinue, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if row_key_activates(event.keystroke.key.as_str()) {
                            cx.stop_propagation();
                            on_action(this, SettingsAction::PinContinue, cx);
                        }
                    })),
            )
            .into_any_element(),
    );
    children.push(nav_row(
        props,
        "settings-app-lock-password-toggle",
        Icon::Keyboard,
        if state.pin_use_password {
            label("app_lock.use_pin", "Use PIN instead", props.locale)
        } else {
            label("app_lock.use_password", "Use password instead", props.locale)
        },
        String::new(),
        SettingsAction::TogglePinPassword,
        cx,
        on_action,
    ));
    children.push(nav_row(
        props,
        "settings-app-lock-cancel",
        Icon::X,
        label("common.cancel", "Cancel", props.locale),
        String::new(),
        SettingsAction::CancelAppLockSetup,
        cx,
        on_action,
    ));
    div().flex().flex_col().children(children)
}

/// The setup password field: the caller's masked entry
/// and the show/hide control. Typing reaches the shell's
/// key handler; this paints only what the props carry.
fn password_setup_field<T: 'static>(
    props: &SettingsDeepProps<'_>,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let reveal_label = if props.state.pin_reveal {
        label("updates.hide", "Hide", props.locale)
    } else {
        label("updates.show", "Show", props.locale)
    };
    register_button_stop(
        "settings-app-lock-password",
        || label("app_lock.password", "Password", props.locale),
        SettingsAction::FocusPinPassword,
    );
    register_button_stop(
        "settings-app-lock-reveal",
        || reveal_label,
        SettingsAction::TogglePinReveal,
    );
    let field_focused = stop_focused(props, "settings-app-lock-password");
    let reveal_focused = stop_focused(props, "settings-app-lock-reveal");
    a11y::text_input(
        label("app_lock.password", "Password", props.locale).to_string(),
        props.pin_masked.to_string(),
        label("app_lock.password", "Password", props.locale).to_string(),
    )
    .apply(div().id("settings-app-lock-password"))
    .w(px(312.0))
    .h(px(44.0))
    .rounded(px(theme.radius.button_medium))
    .bg(colors.bg_search.gpui())
    .border_1()
    .border_color(if field_focused { colors.focus_ring } else { colors.border }.gpui())
    .cursor_pointer()
    .on_click(cx.listener(move |this, _event, _window, cx| {
        on_action(this, SettingsAction::FocusPinPassword, cx);
    }))
    .flex()
    .items_center()
    .px(px(theme.spacing.s4))
    .gap(px(theme.spacing.s2))
    .child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .text_color(colors.text_primary.gpui())
            .text_size(px(theme.type_scale.body))
            .child(if props.pin_masked.is_empty() {
                label("app_lock.password", "Password", props.locale).to_owned()
            } else {
                props.pin_masked.to_owned()
            }),
    )
    .child(
        a11y::button(reveal_label.to_string())
            .apply(div().id("settings-app-lock-reveal"))
            .px(px(theme.spacing.s2))
            .py(px(theme.spacing.s1))
            .rounded(px(theme.radius.small))
            .when(reveal_focused, |button| button.border_1().border_color(colors.focus_ring.gpui()))
            .text_color(colors.accent.gpui())
            .text_size(px(theme.type_scale.body2))
            .cursor_pointer()
            .hover(|style| style.bg(colors.bg_panel_alt.gpui()))
            .child(reveal_label)
            .on_click(cx.listener(move |this, _event, _window, cx| {
                cx.stop_propagation();
                on_action(this, SettingsAction::TogglePinReveal, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if row_key_activates(event.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    on_action(this, SettingsAction::TogglePinReveal, cx);
                }
            })),
    )
    .into_any_element()
}

/// Parse the personal dictionary editor's text the
/// egui way: comma or whitespace separated, sorted
/// and deduplicated.
#[must_use]
pub fn parse_spell_personal(text: &str) -> Vec<String> {
    let mut words: Vec<String> = text
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(|word| word.trim().to_owned())
        .filter(|word| !word.is_empty())
        .collect();
    words.sort();
    words.dedup();
    words
}

/// The accessibility node one settings row paints:
/// a switch row is a switch with its toggled state,
/// a radio row a radio with its checked state, any
/// other row a button; the subtitle rides as the
/// description, never spelled into the label. A row
/// whose trailing control carries its own words (the
/// link address, the button label) and paints no
/// subtitle speaks those words as the description,
/// so the whole-row target never hides them.
fn row_a11y(title: &str, subtitle: &str, trailing: &Trailing) -> a11y::A11y {
    let node = match trailing {
        Trailing::Switch(on) | Trailing::MobileSwitch(on) => {
            a11y::switch(title.to_owned(), *on)
        }
        Trailing::Radio(selected) => {
            let mut node = a11y::A11y::new(Role::RadioButton, title.to_owned());
            node.toggled = Some(a11y::TriState::from_bool(*selected));
            node
        }
        Trailing::Chevron
        | Trailing::MobileSwitchDoor(_)
        | Trailing::PremiumBadge
        | Trailing::None
        | Trailing::Button(_)
        | Trailing::SecondaryButton(_)
        | Trailing::Link(_)
        | Trailing::GitHubLink(_) => a11y::button(title.to_owned()),
    };
    let trailing_words = match trailing {
        Trailing::Button(label) | Trailing::SecondaryButton(label) => Some(*label),
        Trailing::Link(address) | Trailing::GitHubLink(address) => Some(address.as_str()),
        _ => None,
    };
    if !subtitle.is_empty() && subtitle != title {
        node.with_description(subtitle.to_owned())
    } else if let Some(words) = trailing_words.filter(|words| !words.is_empty() && *words != title)
    {
        node.with_description(words.to_owned())
    } else {
        node
    }
}

/// Whether a key activates a settings row or segment:
/// Enter and Space, the native control keys. Tab
/// stays the shell's focus walk.
fn row_key_activates(key: &str) -> bool {
    matches!(key, "enter" | "space")
}

/// The segment an arrow key moves to from `index` in
/// a group of `count`, wrapping at both ends; `None`
/// for any other key.
fn segment_arrow_target(key: &str, index: usize, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    // A stale index wraps from inside the group
    // instead of overflowing its step.
    let index = index % count;
    match key {
        "right" | "down" => Some((index + 1) % count),
        "left" | "up" => Some((index + count - 1) % count),
        _ => None,
    }
}

// ----------------------------------------------------------------
// Row grammar
// ----------------------------------------------------------------

/// Element id for a row: singletons carry a stable name,
/// repeated rows an index suffix, so ids stay unique per page.
#[derive(Debug, Clone, Copy)]
enum RowId {
    Named(&'static str),
    Indexed(&'static str, usize),
}

impl From<&'static str> for RowId {
    fn from(id: &'static str) -> Self {
        Self::Named(id)
    }
}

impl From<(&'static str, usize)> for RowId {
    fn from((id, index): (&'static str, usize)) -> Self {
        Self::Indexed(id, index)
    }
}

/// What rides a row's right edge.
enum Trailing {
    Chevron,
    Switch(bool),
    /// The mobile chat settings switch, 56 by 34
    /// with the check or minus thumb the frozen
    /// frame paints, on a row whose toggle settles.
    MobileSwitch(bool),
    /// The same mobile switch paint on a door row
    /// whose setting has no backing yet: the row
    /// opens the honest unavailable page, so the
    /// accessible node stays a button, never a
    /// switch that settles nothing.
    MobileSwitchDoor(bool),
    /// The filled diamond badge with the star cut
    /// out of it the default reactions row carries
    /// at its right edge.
    PremiumBadge,
    /// No trailing control, the font size and
    /// voice transcripts rows.
    None,
    Radio(bool),
    /// The quiet outline button an action row carries
    /// instead of a chevron, the egui button beside its
    /// title; the whole row stays the click target.
    Button(&'static str),
    /// The filled secondary button an action row
    /// carries instead of a chevron, the egui
    /// `Btn::Secondary` pill beside its title; the
    /// whole row stays the click target.
    SecondaryButton(&'static str),
    /// The external-link address an action row carries
    /// instead of a chevron, the egui link action
    /// beside its title; the whole row stays the
    /// click target.
    Link(String),
    /// The repository link with the GitHub mark
    /// beside its address, the egui `github_row`
    /// control; the whole row stays the click
    /// target.
    GitHubLink(String),
}

/// What marks a row's icon seat: a vector icon from the
/// facade, or the one letter mark the subset cannot paint
/// (font size, module note).
#[derive(Clone, Copy)]
enum RowMark {
    Vector(Icon),
    Letter(&'static str),
}

impl From<Icon> for RowMark {
    fn from(icon: Icon) -> Self {
        Self::Vector(icon)
    }
}

impl From<&'static str> for RowMark {
    fn from(letter: &'static str) -> Self {
        Self::Letter(letter)
    }
}

/// One settings row: optional icon, title and subtitle
/// stacked, trailing control, whole row the click target with
/// the native hover wash. Flat on the page, no card fill, the
/// reference presentation the egui shell settled. The title
/// stands on one line and ellipsizes, as the root rows' text
/// block does; a chevron row's value line does the same, so a
/// long audience value never wraps the row taller in a narrow
/// panel. A switch row's caption keeps wrapping whole: it is
/// prose, not a value.
#[allow(clippy::too_many_arguments)]
fn row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: RowId,
    mark: Option<RowMark>,
    title: String,
    subtitle: String,
    trailing: Trailing,
    danger: bool,
    action: SettingsAction,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    row_inner(
        props, id, mark, title, subtitle, trailing, danger, false, action, cx, on_action,
    )
}

/// One mobile chat settings row: the frozen frame
/// construction, text seat at 78 pt behind the
/// 46 pt icon seat (empty where the frame stands
/// no glyph) and the mobile trailing paint.
#[allow(clippy::too_many_arguments)]
fn mobile_chat_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: &'static str,
    mark: Option<RowMark>,
    title: &'static str,
    subtitle: &'static str,
    trailing: Trailing,
    action: SettingsAction,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    row_inner(
        props,
        id.into(),
        mark,
        title.to_string(),
        subtitle.to_string(),
        trailing,
        false,
        true,
        action,
        cx,
        on_action,
    )
}

#[allow(clippy::too_many_arguments)]
fn row_inner<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: RowId,
    mark: Option<RowMark>,
    title: String,
    subtitle: String,
    trailing: Trailing,
    danger: bool,
    mobile: bool,
    action: SettingsAction,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let node = row_a11y(&title, &subtitle, &trailing);
    // The registry key builds behind the guard: a
    // named row interns its standing name only once
    // admitted, an indexed row formats its key only
    // then, and the ring read formats nothing.
    let focused = match id {
        RowId::Named(name) => {
            register_button_stop(name, || title.as_str(), action);
            stop_focused(props, name)
        }
        RowId::Indexed(name, index) => {
            register_indexed_button_stop(name, index, || title.as_str(), action);
            stop_focused_indexed(props, name, index)
        }
    };
    let ink = if danger { theme.colors.danger } else { theme.colors.text_primary };
    let value_one_line = matches!(trailing, Trailing::Chevron);
    let mut el = div()
        .min_h(px(if mobile { MOBILE_CHAT_ROW_MIN_H } else { ROW_MIN_H }))
        .pl(px(theme.spacing.s4))
        .pr(px(if mobile {
            MOBILE_CHAT_TRAILING_PAD
        } else {
            theme.spacing.s4
        }))
        .py(px(if mobile {
            MOBILE_CHAT_ROW_PAD_Y
        } else {
            theme.spacing.s1_5
        }))
        .flex()
        .when(mobile, |el| el.items_start())
        .when(!mobile, |el| el.items_center())
        .gap(px(if mobile { theme.spacing.s4 } else { theme.spacing.s3 }))
        .cursor_pointer()
        .when(focused, |el| {
            el.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .hover(|style| style.bg(theme.colors.bg_search.gpui()));
    if mobile {
        // The 46 pt seat stands whole whether or
        // not a glyph rides it, so every title
        // lands on the frame's 78 pt text seat.
        el = el.child(match mark {
            // The glyph ink rests 5 pt above the
            // title ink in the frame, so the seat
            // pulls up past the row pad.
            Some(mark) => {
                // The smiley ink centre rests low
                // of the other marks at the standing
                // pull-up, so its seat drops half a
                // point onto the frame centre.
                let (glyph, pull_up) = match mark {
                    RowMark::Vector(icon) => (
                        mobile_chat_row_glyph(icon),
                        if icon == Icon::Smile { -3.5 } else { -4.0 },
                    ),
                    RowMark::Letter(_) => (MOBILE_ICON_SIZE, -4.0),
                };
                icon_seat_sized(theme, mark, MOBILE_ICON_SEAT, glyph).mt(px(pull_up))
            }
            None => div().w(px(MOBILE_ICON_SEAT)).flex_none(),
        });
    } else if let Some(mark) = mark {
        el = el.child(icon_seat(theme, mark));
    }
    el = el.child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(if mobile { 0.0 } else { theme.spacing.half }))
            .child(
                // The mobile title wraps onto a second
                // line where it outgrows the text column,
                // the phone construction; the desktop
                // panel title ellipsizes in its fixed
                // measure. Truncating on mobile cut the
                // outgoing sound title mid-word.
                div()
                    .when(!mobile, |title| title.overflow_hidden().truncate())
                    .text_color(ink.gpui())
                    .text_size(px(if mobile { 17.0 } else { theme.type_scale.body }))
                    .line_height(px(if mobile {
                        MOBILE_CHAT_TITLE_LH
                    } else {
                        theme.type_scale.leading_body
                    }))
                    .child(title),
            )
            .when(!subtitle.is_empty(), |block| {
                let mut line = div()
                    .when(value_one_line, |line| line.overflow_hidden().truncate())
                    .text_color(theme.colors.text_secondary.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .line_height(px(if mobile {
                        MOBILE_CHAT_SUBTITLE_LH
                    } else {
                        theme.type_scale.leading_body2
                    }))
                    .child(subtitle);
                if mobile {
                    // The frame caption measure whole:
                    // tracked advances, glyph height
                    // unmoved (see the constant).
                    line.text_style().letter_spacing =
                        Some(px(MOBILE_CHAT_SUBTITLE_TRACKING));
                }
                block.child(line)
            }),
    );
    el = match trailing {
        Trailing::Chevron => el.child(chevron(theme)),
        Trailing::Switch(on) => el.child(switch(theme, on)),
        Trailing::MobileSwitch(on) | Trailing::MobileSwitchDoor(on) => {
            el.child(mobile_switch(theme, on))
        }
        Trailing::PremiumBadge => {
            let glyph = mobile_ink_glyph(Icon::Diamond, MOBILE_CHAT_BADGE_INK_W);
            let star = mobile_ink_glyph(Icon::Star, MOBILE_CHAT_BADGE_STAR_INK_W);
            el.child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(glyph))
                    .h(px(glyph))
                    .mt(px(MOBILE_CHAT_BADGE_MT))
                    .mr(px(MOBILE_CHAT_BADGE_MR))
                    .child(icons::element_silhouette(
                        Icon::Diamond,
                        glyph,
                        theme.colors.text_secondary,
                        false,
                    ))
                    .child(
                        div()
                            .absolute()
                            .left(px((glyph - star) / 2.0))
                            .top(px((glyph - star) / 2.0 - 0.9))
                            .child(icons::element_selected(
                                Icon::Star,
                                star,
                                theme.colors.bg_panel,
                            )),
                    ),
            )
        }
        Trailing::None => el,
        Trailing::Radio(selected) => el.child(radio(theme, selected)),
        Trailing::Button(label) => el.child(row_button(theme, label, false)),
        Trailing::SecondaryButton(label) => el.child(row_button(theme, label, true)),
        Trailing::Link(address) => el.child(link_action(theme, address)),
        Trailing::GitHubLink(address) => el.child(
            div()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(github_mark(theme))
                .child(link_action(theme, address)),
        ),
    };
    let el = match id {
        RowId::Named(name) => el.id(name),
        RowId::Indexed(name, index) => el.id((name, index)),
    };
    node.apply(el)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            if row_key_activates(event.keystroke.key.as_str()) {
                cx.stop_propagation();
                on_action(this, action, cx);
            }
        }))
        .into_any_element()
}

/// Chevron row onto a sub-page or caller surface, current
/// value stacked under the title, the native nav grammar.
#[allow(clippy::too_many_arguments)]
fn nav_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: &'static str,
    mark: impl Into<RowMark>,
    title: &'static str,
    value: String,
    action: SettingsAction,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    row(
        props,
        id.into(),
        Some(mark.into()),
        title.to_string(),
        value,
        Trailing::Chevron,
        false,
        action,
        cx,
        on_action,
    )
}

/// Switch row: the whole row toggles, the switch rides the
/// shared right edge.
#[allow(clippy::too_many_arguments)]
fn switch_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    toggle: SettingToggle,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    row(
        props,
        id.into(),
        None,
        title.to_string(),
        subtitle.to_string(),
        Trailing::Switch(props.state.toggle_value(toggle)),
        false,
        SettingsAction::Toggle(toggle),
        cx,
        on_action,
    )
}

/// Radio picker row: ring at the right edge, accent-filled
/// when standing.
#[allow(clippy::too_many_arguments)]
fn radio_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: (&'static str, usize),
    label: &'static str,
    subtitle: String,
    selected: bool,
    action: SettingsAction,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    row(
        props,
        id.into(),
        None,
        label.to_string(),
        subtitle,
        Trailing::Radio(selected),
        false,
        action,
        cx,
        on_action,
    )
}

/// Person row (blocked, locked, storage): avatar
/// disc, name and subtitle, one quiet action label
/// at the right edge. A button like every other
/// settings row: role, registry stop, focus ring,
/// Enter and Space activation.
#[allow(clippy::too_many_arguments)]
fn person_row<T: 'static>(
    props: &SettingsDeepProps<'_>,
    id: (&'static str, usize),
    person: &PersonRow<'_>,
    action_label: &'static str,
    action: SettingsAction,
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let node_label = register_indexed_joined_button_stop(
        id.0,
        id.1,
        &[person.name, ": ", action_label],
        action,
    );
    let focused = stop_focused_indexed(props, id.0, id.1);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(node_label)
        .when(!person.subtitle.is_empty(), |row| {
            row.aria_description(person.subtitle.to_owned())
        })
        .min_h(px(ROW_MIN_H))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s1_5))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .when(focused, |el| {
            el.bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(theme.colors.focus_ring.gpui())
        })
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .child(crate::avatar::element(
            theme,
            person.name,
            crate::avatar::AvatarKind::Person,
            None,
            40.0,
        ))
        .child(text_block(theme, person.name.to_string(), person.subtitle.to_string()))
        .child(
            div()
                .text_color(theme.colors.accent.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(action_label),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action, cx);
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            if row_key_activates(event.keystroke.key.as_str()) {
                cx.stop_propagation();
                on_action(this, action, cx);
            }
        }))
        .into_any_element()
}

/// A choice group, the egui segmented track whole: the
/// group label semibold in the secondary tone with the
/// standing value read out in the accent at its right
/// edge, then the 48 pt recessed rail, the selected seat
/// in the chip tone inset 4 pt, its label semibold in the
/// primary tone over an accent detent dot, the rest
/// regular in the secondary tone over a quiet dot, a hover
/// wash on the unselected stops. The Advanced page's own
/// WhatNext craft, reused for auto-download rows.
fn segmented<T: 'static, const N: usize>(
    props: &SettingsDeepProps<'_>,
    id_prefix: &'static str,
    label: &'static str,
    options: &[(&'static str, bool, SettingsAction); N],
    cx: &mut Context<T>,
    on_action: SettingsHandler<T>,
) -> AnyElement {
    // Every caller names a fixed stack array at or
    // under the inline seat width, so the registry
    // action copy below collects no list.
    const { assert!(N <= SEGMENT_ACTIONS_MAX, "segmented group past the inline seats") };
    let theme = props.theme;
    let current =
        options.iter().find(|(_, selected, _)| *selected).map(|(label, _, _)| *label).unwrap_or("");
    let group_label = label;
    let count = options.len();
    let selected_index = options.iter().position(|(_, selected, _)| *selected).unwrap_or(0);
    // One registry stop for the whole radio group;
    // the arrows move selection from there. The
    // segment actions copy behind the guard into
    // the stop's inline seats, straight from the
    // painted options, so a duplicate group and a
    // paint collecting nothing copy no action the
    // registry would only drop, and an admitted
    // group collects no action list at all.
    register_segment_stop(
        id_prefix,
        || group_label,
        options
            .get(selected_index)
            .map(|(_, _, action)| *action)
            .unwrap_or(SettingsAction::Back),
        || SegmentFocus {
            actions: std::array::from_fn(|seat| {
                options.get(seat).map_or(SettingsAction::Back, |(_, _, action)| *action)
            }),
            count: N,
            selected: selected_index,
        },
    );
    let group_focused = props.focused_stop == Some(id_prefix);
    // The segment elements stand as the iterator
    // the rail's children read whole, so the paint
    // collects no element list to hand back.
    let segments = options
        .iter()
        .enumerate()
        .map(|(index, (label, selected, action))| {
            let selected = *selected;
            let action = *action;
            // The arrow neighbours stand as copies off
            // the painted options, so no segment
            // element clones the whole action list to
            // answer one step either way.
            let next_action = options[(index + 1) % count].2;
            let prev_action = options[(index + count - 1) % count].2;
            let node = a11y::radio(format!("{group_label}: {label}"), selected, index + 1, count);
            // The egui hover wash: the rail tone mixed
            // toward the alternate panel, unselected only.
            let hover_wash = theme.colors.bg_search.mix(theme.colors.bg_panel_alt, 0.55).gpui();
            node.apply(
                div()
                    .id((id_prefix, index))
                    .flex_1()
                    .h(px(40.0))
                    .rounded(px(theme.radius.small))
                    .when(selected, |segment| segment.bg(theme.colors.chip_active.gpui()))
                    .when(!selected, |segment| segment.hover(move |style| style.bg(hover_wash)))
                    .when(selected && group_focused, |segment| {
                        segment.border_1().border_color(theme.colors.focus_ring.gpui())
                    })
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(theme.spacing.half))
                    .px(px(theme.spacing.s1))
                    .overflow_hidden()
                    .text_color(
                        if selected {
                            theme.colors.text_primary
                        } else {
                            theme.colors.text_secondary
                        }
                        .gpui(),
                    )
                    .text_size(px(13.5))
                    .when(selected, |segment| segment.font_weight(FontWeight::SEMIBOLD))
                    .cursor_pointer()
                    .child(div().overflow_hidden().truncate().child(*label))
                    // One detent dot per stop in a fixed
                    // seat, so the label never shifts: the
                    // current stop wears the accent at
                    // 5 pt, the rest stay quiet at 3.6 pt.
                    .child(
                        div().h(px(5.0)).flex().items_center().justify_center().child(
                            div().size(px(if selected { 5.0 } else { 3.6 })).rounded_full().bg(
                                if selected {
                                    theme.colors.accent
                                } else {
                                    theme.colors.text_faint
                                }
                                .gpui(),
                            ),
                        ),
                    ),
            )
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action, cx);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                let key = event.keystroke.key.as_str();
                if row_key_activates(key) {
                    cx.stop_propagation();
                    on_action(this, action, cx);
                } else if let Some(target_action) = match key {
                    "right" | "down" => Some(next_action),
                    "left" | "up" => Some(prev_action),
                    _ => None,
                } {
                    cx.stop_propagation();
                    on_action(this, target_action, cx);
                }
            }))
            .into_any_element()
        });
    div()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s2))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_color(theme.colors.text_secondary.gpui())
                        .text_size(px(theme.type_scale.body2))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .child(
                    div()
                        .text_color(theme.colors.accent.gpui())
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(current),
                ),
        )
        .child(
            div()
                .h(px(48.0))
                .rounded(px(theme.radius.panel))
                .bg(theme.colors.bg_search.gpui())
                .p(px(theme.spacing.s1))
                .flex()
                .gap(px(theme.spacing.s2))
                .children(segments),
        )
        .into_any_element()
}

/// Read-only label and value line (storage buckets).
fn value_row(theme: Theme, label: &'static str, value: String) -> AnyElement {
    div()
        .min_h(px(44.0))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_size(px(theme.type_scale.body)).child(label))
        .child(
            div()
                .text_color(theme.colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(value),
        )
        .into_any_element()
}

/// Section header above a group: semibold at the body2 step
/// in the secondary tone, the native settings section line.
fn section_label(theme: Theme, label: &'static str) -> Div {
    div()
        .px(px(theme.spacing.s4))
        .pt(px(theme.spacing.s5))
        .pb(px(theme.spacing.s2))
        .text_color(theme.colors.text_secondary.gpui())
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

/// Body prose at the page inset, secondary ink.
/// The native checkbox: a 20 pt rounded square, accent
/// filled with the check glyph while standing.
pub(crate) const CHECKBOX_SIZE: f32 = 20.0;
pub(crate) const CHECKBOX_RADIUS: f32 = 4.0;

pub(crate) fn checkbox(theme: Theme, checked: bool) -> Div {
    let colors = theme.colors;
    let mut cell =
        div().flex_none().size(px(CHECKBOX_SIZE)).rounded(px(CHECKBOX_RADIUS)).flex().items_center().justify_center();
    if checked {
        cell = cell.bg(colors.accent.gpui()).child(icons::element(
            Icon::Check,
            icons::SIZE_BADGE,
            colors.on_accent,
            true,
        ));
    } else {
        cell = cell.border_2().border_color(colors.text_faint.gpui());
    }
    cell
}

fn prose(theme: Theme, text: &str) -> Div {
    div()
        .w_full()
        .min_w(px(0.0))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .text_color(theme.colors.text_secondary.gpui())
        .text_size(px(theme.type_scale.body2))
        .line_height(px(theme.type_scale.leading_body2))
        .child(text.to_string())
}

/// Hairline at the page inset between row groups.
fn divider(theme: Theme) -> Div {
    div()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .child(div().h(px(1.0)).w_full().bg(theme.colors.border.gpui()))
}

/// Empty state: title and caption centred, native wording
/// supplied by the page.
fn empty_state(theme: Theme, title: &'static str, caption: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s2))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s6))
        .child(
            div()
                .text_color(theme.colors.text_primary.gpui())
                .text_size(px(theme.type_scale.body))
                .child(title),
        )
        .when(!caption.is_empty(), |block| {
            block.child(
                div()
                    .text_color(theme.colors.text_secondary.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .child(caption),
            )
        })
}

/// Title over subtitle, the two-line row rhythm.
fn text_block(theme: Theme, title: String, subtitle: String) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.half))
        .child(
            div()
                .text_size(px(theme.type_scale.body))
                .line_height(px(theme.type_scale.leading_body))
                .overflow_hidden()
                .truncate()
                .child(title),
        )
        .when(!subtitle.is_empty(), |block| {
            block.child(
                div()
                    .text_color(theme.colors.text_secondary.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .line_height(px(theme.type_scale.leading_body2))
                    .overflow_hidden()
                    .truncate()
                    .child(subtitle),
            )
        })
}

/// Icon seat on the shared axis, secondary ink: the vector
/// icon at menu size, or the letter mark at body size.
fn icon_seat(theme: Theme, mark: RowMark) -> Div {
    icon_seat_sized(theme, mark, 24.0, icons::SIZE_MENU)
}

/// The icon seat at a named width and glyph edge:
/// the root rows widen it on the mobile construction
/// so the text seat lands where the phone frame
/// stands it, every other row keeps the panel seat.
fn icon_seat_sized(theme: Theme, mark: RowMark, seat_w: f32, icon_size: f32) -> Div {
    let seat = div().w(px(seat_w)).flex_none().flex().justify_center();
    match mark {
        RowMark::Vector(icon) => {
            seat.child(icons::element_resting(icon, icon_size, theme.colors.text_secondary))
        }
        RowMark::Letter(letter) => seat
            .text_color(theme.colors.text_secondary.gpui())
            .text_size(px(theme.type_scale.body))
            .child(letter),
    }
}

/// One adaptive raster mark: the black raster on
/// light grounds and its white twin on dark, the
/// ui-kit brand rule both shells paint from. The
/// bytes are the packaged rasters the egui shell
/// paints, never a drawn stand-in; a sniff failure
/// keeps the empty seat rather than improvising a
/// glyph, the egui decode-failure rule.
fn adaptive_mark(theme: Theme, light: &[u8], dark: &[u8], size: f32) -> AnyElement {
    // A stray mark size rests finite instead of
    // painting the seat without bound.
    let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
    let bytes = if theme.scheme == Scheme::Light { light } else { dark };
    match crate::avatar::photo_source(bytes) {
        Some(source) => img(source)
            .w(px(size))
            .h(px(size))
            .flex_none()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => div().size(px(size)).flex_none().into_any_element(),
    }
}

/// The app's own mark at the Help identity block's
/// 44 pt, the egui `brand_texture` seat.
fn brand_mark(theme: Theme) -> AnyElement {
    adaptive_mark(
        theme,
        include_bytes!("../../../packaging/icons/whatnext-256.png"),
        include_bytes!("../../../packaging/icons/whatnext-white-256.png"),
        44.0,
    )
}

/// The GitHub mark at the egui row size, 16 pt
/// (`SIZE_ROW`), beside the repository link.
fn github_mark(theme: Theme) -> AnyElement {
    adaptive_mark(
        theme,
        include_bytes!("../../../packaging/icons/github-256.png"),
        include_bytes!("../../../packaging/icons/github-white-256.png"),
        16.0,
    )
}

fn chevron(theme: Theme) -> Div {
    div().flex_none().child(icons::element_resting(
        Icon::ChevronRight,
        icons::SIZE_MENU,
        theme.colors.text_faint,
    ))
}

/// The button pill on an action row's right edge:
/// the egui button whole, 40 pt tall with 16 pt of
/// side padding and the label medium at the body2
/// step, so the row reads as an action to run rather
/// than a page to drill into. The quiet kind carries
/// no fill of its own and a hairline ring, the egui
/// `Btn::Quiet`; the secondary kind rests filled on
/// the search rung with no ring, the egui
/// `Btn::Secondary`.
fn row_button(theme: Theme, label: &'static str, secondary: bool) -> Div {
    let pill = div()
        .flex_none()
        .h(px(40.0))
        .px(px(16.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme.colors.text_primary.gpui())
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::MEDIUM)
        .child(label);
    if secondary {
        pill.bg(theme.colors.bg_search.gpui())
    } else {
        pill.border_1().border_color(theme.colors.hairline.gpui())
    }
}

/// The external-link address on an action row's
/// right edge: the egui link action whole, accent
/// text medium at the 15 pt row step inside its
/// 28 pt hit seat with 8 pt of side padding, so the
/// row reads as a door out of the app rather than a
/// page to drill into. The address truncates before
/// it can paint over the title at narrow widths;
/// the egui row stacks it under the title there.
fn link_action(theme: Theme, address: String) -> Div {
    div()
        .min_w(px(0.0))
        .h(px(28.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .text_color(theme.colors.accent.gpui())
        .text_size(px(15.0))
        .font_weight(FontWeight::MEDIUM)
        .child(div().overflow_hidden().truncate().child(address))
}

/// The native switch: a 46 by 26 capsule, accent track
/// when on and the tone-step track when off, the 20 pt
/// thumb inset 3 pt riding the active end (ui-kit
/// `switch_paint`).
pub(crate) fn switch(theme: Theme, on: bool) -> Div {
    div()
        .flex_none()
        .w(px(theme.layout.switch_w))
        .h(px(theme.layout.switch_h))
        .rounded_full()
        .px(px(3.0))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end())
        .bg(if on { theme.colors.accent } else { theme.switch_off_track() }.gpui())
        .child(
            div().size(px(theme.layout.switch_thumb)).rounded_full().bg(if on {
                theme.colors.on_accent
            } else {
                theme.switch_off_thumb()
            }
            .gpui()),
        )
}

/// The mobile switch track green: the desktop
/// accent, and in the dark construction the
/// frozen frame's measured #5CBD6C (92, 189,
/// 108) over the saturated #21C063 the capture
/// painted, the chat list unread green's own
/// register. A custom accent stands: only the
/// native dark accent takes the measured
/// green. Light keeps its accent, no light
/// phone frame stands to measure against.
fn mobile_switch_green(theme: Theme) -> Color {
    if theme.is_dark() && theme.colors.accent.hex == 0x21_c063 {
        Color::opaque(0x5c_bd6c)
    } else {
        theme.colors.accent
    }
}

/// The mobile switch off grey: in the dark
/// construction the frozen frame's measured
/// #6D7578 (109, 117, 120) for the thumb and
/// the track outline, over the portrait faint
/// ink the capture painted 43 units brighter.
/// The same native dark guard as the measured
/// green stands: a custom accent and light keep
/// the faint ink whole.
fn mobile_switch_grey(theme: Theme) -> Color {
    if theme.is_dark() && theme.colors.accent.hex == 0x21_c063 {
        Color::opaque(0x6d_7578)
    } else {
        theme.colors.text_faint
    }
}

/// The mobile switch off track fill: in the
/// dark construction the frozen frame's
/// measured #13181C (19, 24, 28) inside the
/// grey outline, a step under the panel
/// ground the capture left showing through.
/// The same native dark guard as the measured
/// green and grey stands: a custom accent and
/// light keep the panel ground whole.
fn mobile_switch_off_fill(theme: Theme) -> Color {
    if theme.is_dark() && theme.colors.accent.hex == 0x21_c063 {
        Color::opaque(0x13_181c)
    } else {
        theme.colors.bg_panel
    }
}

/// The mobile switch the frozen chat settings
/// frame paints: a 56 by 34 capsule, the
/// measured green track with a dark check
/// thumb while on, the outlined track with a
/// grey minus thumb while off, seated 17.5 pt
/// from the right edge by the row pad. The
/// thumb stands 26 pt inside a 4.5 pt inset at
/// either end, the frame's disc over the 28 pt
/// disc the capture painted to the track edge,
/// and the check and minus glyphs stand 18 pt,
/// the frame's bolder ink. The off outline
/// rides inside the inset, so the off pad is
/// the inset less the outline and the on pad
/// is the inset whole.
fn mobile_switch(theme: Theme, on: bool) -> Div {
    let colors = theme.colors;
    let green = mobile_switch_green(theme);
    let grey = mobile_switch_grey(theme);
    let thumb = div()
        .size(px(MOBILE_SWITCH_THUMB))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(if on { colors.bg_panel } else { grey }.gpui())
        .child(icons::element(
            if on { Icon::Check } else { Icon::Minus },
            18.0,
            if on { green } else { colors.bg_panel },
            true,
        ));
    div()
        .flex_none()
        .w(px(56.0))
        .h(px(34.0))
        .rounded_full()
        .px(px(mobile_switch_pad(on)))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end())
        .when(on, |track| track.bg(green.gpui()))
        .when(!on, |track| {
            track
                .bg(mobile_switch_off_fill(theme).gpui())
                .border_2()
                .border_color(grey.gpui())
        })
        .child(thumb)
}

/// The native radio: a 20 pt ring with a 2 pt stroke and
/// a 10 pt accent centre when standing, never a filled
/// disc with a pale dot.
pub(crate) fn radio(theme: Theme, selected: bool) -> Div {
    div()
        .flex_none()
        .size(px(theme.layout.radio))
        .rounded_full()
        .border_2()
        .border_color(if selected { theme.colors.accent } else { theme.colors.text_faint }.gpui())
        .flex()
        .items_center()
        .justify_center()
        .when(selected, |ring| {
            ring.child(
                div()
                    .size(px(theme.layout.radio_dot))
                    .rounded_full()
                    .bg(theme.colors.accent.gpui()),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Scheme;

    #[test]
    fn primitive_geometry_stands_the_native_measures() {
        // The switch, checkbox and radio measures whole:
        // the 46 by 26 switch capsule with its 20 pt
        // thumb inset 3 pt at either end, the 20 pt
        // checkbox square at a 4 pt corner, and the
        // 20 pt radio ring around its 10 pt centre.
        // The mobile switch keeps its own frozen-frame
        // 56 by 34 measure beside them, never blended.
        let theme = Theme::dark();
        assert_eq!(theme.layout.switch_w, 46.0);
        assert_eq!(theme.layout.switch_h, 26.0);
        assert_eq!(theme.layout.switch_thumb, 20.0);
        assert_eq!((theme.layout.switch_h - theme.layout.switch_thumb) / 2.0, 3.0);
        assert_eq!(CHECKBOX_SIZE, 20.0);
        assert_eq!(CHECKBOX_RADIUS, 4.0);
        assert_eq!(theme.layout.radio, 20.0);
        assert_eq!(theme.layout.radio_dot, 10.0);
        assert_eq!(CHECKBOX_SIZE, theme.layout.radio);
    }

    #[test]
    fn mobile_chat_rows_stand_the_frame_seats() {
        // The frozen chat settings frame: 65 pt
        // title-only rows, 68.5 pt with one
        // subtitle line and 84 pt with two, the
        // trailing seat 17.5 pt from the right
        // edge, the icon group and divider gaps,
        // and the measured switch green and off
        // grey in dark only.
        assert_eq!(MOBILE_CHAT_ROW_MIN_H, 65.0);
        assert_eq!(MOBILE_CHAT_ROW_PAD_Y, 17.0);
        assert_eq!(
            MOBILE_CHAT_ROW_PAD_Y * 2.0 + MOBILE_CHAT_TITLE_LH + MOBILE_CHAT_SUBTITLE_LH,
            68.5
        );
        assert_eq!(
            MOBILE_CHAT_ROW_PAD_Y * 2.0 + MOBILE_CHAT_TITLE_LH + MOBILE_CHAT_SUBTITLE_LH * 2.0,
            84.0
        );
        assert_eq!(MOBILE_CHAT_TRAILING_PAD, 17.5);
        // The caption tracking that holds the
        // Indonesian enter caption on its one frame
        // line at the standing size and line height.
        assert_eq!(MOBILE_CHAT_SUBTITLE_TRACKING, -0.7);
        assert_eq!(MOBILE_CHAT_GROUP_GAP, 11.5);
        assert_eq!(MOBILE_CHAT_ICON_GROUP_GAP, 13.5);
        assert_eq!(MOBILE_CHAT_DIVIDER_GAP, 9.0);
        assert_eq!(MOBILE_CHAT_DIVIDER_H, 0.5);
        // The default reactions marks paint at the
        // frame ink widths: the smiley 21.5 pt in
        // its seat and the filled diamond badge
        // 18 pt with its 7 pt star cut out at the
        // trailing seat, each glyph times its
        // asset ink fraction landing on the width,
        // and the unmeasured chat marks keep the
        // standing glyph edge.
        for (icon, glyph, ink_w) in [
            (Icon::Smile, mobile_chat_row_glyph(Icon::Smile), 21.5),
            (
                Icon::Diamond,
                mobile_ink_glyph(Icon::Diamond, MOBILE_CHAT_BADGE_INK_W),
                MOBILE_CHAT_BADGE_INK_W,
            ),
            (
                Icon::Star,
                mobile_ink_glyph(Icon::Star, MOBILE_CHAT_BADGE_STAR_INK_W),
                MOBILE_CHAT_BADGE_STAR_INK_W,
            ),
        ] {
            let (min_x, _, max_x, _) = icons::ink_bounds(icon, false).expect("chat ink");
            let painted = glyph * icon.optical() * (max_x - min_x) / icons::VIEW_BOX;
            assert!((painted - ink_w).abs() < 0.01, "{icon:?} ink {painted}");
        }
        assert_eq!(mobile_chat_row_glyph(Icon::Update), MOBILE_ICON_SIZE);
        assert_eq!(MOBILE_CHAT_BADGE_MR, 0.9);
        assert_eq!(MOBILE_CHAT_BADGE_MT, -1.6);
        // The switch thumb stands the same inset
        // at either end: the on pad is the inset
        // whole and the off pad plus its outline
        // is the inset, so neither disc rests
        // nearer its track edge than the other.
        assert_eq!(MOBILE_SWITCH_THUMB, 26.0);
        assert_eq!(MOBILE_SWITCH_THUMB_INSET, 4.5);
        assert_eq!(mobile_switch_pad(true), 4.5);
        assert_eq!(
            mobile_switch_pad(false) + MOBILE_SWITCH_OFF_BORDER,
            4.5
        );
        assert_eq!(
            mobile_divider_ink(Theme::dark()),
            Color::opaque(0x23_282c)
        );
        assert_eq!(
            mobile_divider_ink(Theme::light()),
            Theme::light().colors.hairline
        );
        assert_eq!(
            mobile_switch_grey(Theme::dark()),
            Color::opaque(0x6d_7578)
        );
        assert_eq!(
            mobile_switch_grey(Theme::light()),
            Theme::light().colors.text_faint
        );
        assert_eq!(
            mobile_switch_green(Theme::dark()),
            Color::opaque(0x5c_bd6c)
        );
        assert_eq!(
            mobile_switch_green(Theme::light()),
            Theme::light().colors.accent
        );
        let mut custom = Theme::dark();
        custom.colors.accent = Color::opaque(0x11_2233);
        assert_eq!(mobile_switch_green(custom), Color::opaque(0x11_2233));
        assert_eq!(mobile_switch_grey(custom), custom.colors.text_faint);
        assert_eq!(
            mobile_switch_off_fill(Theme::dark()),
            Color::opaque(0x13_181c)
        );
        assert_eq!(
            mobile_switch_off_fill(Theme::light()),
            Theme::light().colors.bg_panel
        );
        assert_eq!(mobile_switch_off_fill(custom), custom.colors.bg_panel);
    }

    #[test]
    fn pages_drill_and_whatnext_stays_separate() {
        assert_eq!(SettingsPage::Root.parent(), None);
        assert_eq!(
            SettingsPage::PrivacyAudience(AudienceKind::Status).parent(),
            Some(SettingsPage::Privacy)
        );
        assert_eq!(SettingsPage::Wallpaper.parent(), Some(SettingsPage::Appearance));
        assert_eq!(SettingsPage::Storage.parent(), Some(SettingsPage::Chats));
        assert_eq!(SettingsPage::CustomTheme.parent(), Some(SettingsPage::Advanced));
        assert_eq!(SettingsPage::AppLockSetup.parent(), Some(SettingsPage::Advanced));
        for page in [SettingsPage::Advanced, SettingsPage::CustomTheme, SettingsPage::AppLockSetup]
        {
            assert!(page.is_whatnext(), "{page:?} is a WhatNext page");
        }
        for page in [
            SettingsPage::Profile,
            SettingsPage::Privacy,
            SettingsPage::Chats,
            SettingsPage::Appearance,
            SettingsPage::AppIcon,
            SettingsPage::Wallpaper,
        ] {
            assert!(!page.is_whatnext(), "{page:?} is a WhatsApp page");
        }
        // The root rows stand in the egui panel order
        // whole, one flat list: no Account, Storage,
        // Custom theme or App lock row, Linked devices
        // closing the WhatsApp rows, and Advanced
        // between it and Help. Profile
        // and Keyboard shortcuts open their surfaces
        // directly, the egui rows with no page behind
        // them; no shortcuts page stands to drill into.
        let root_actions: Vec<SettingsAction> =
            ROOT_ROWS.iter().map(|entry| entry.action).collect();
        assert_eq!(
            root_actions,
            [
                SettingsAction::EditProfile,
                SettingsAction::OpenPage(SettingsPage::Privacy),
                SettingsAction::OpenPage(SettingsPage::Chats),
                SettingsAction::OpenPage(SettingsPage::Notifications),
                SettingsAction::OpenShortcutsDialog,
                SettingsAction::OpenPage(SettingsPage::LinkedDevices),
                SettingsAction::OpenPage(SettingsPage::Advanced),
                SettingsAction::OpenPage(SettingsPage::Help),
            ]
        );
        // The dialog ask settles nothing here: the
        // caller owns the modal, and the standing page
        // never moves behind it.
        let mut state = SettingsDeepState::default();
        assert!(!state.apply(SettingsAction::OpenShortcutsDialog));
        assert_eq!(state.page, SettingsPage::Root);
    }

    #[test]
    fn shared_pages_back_through_the_door_that_opened_them() {
        // The wallpaper picker is the one page both
        // families drill into: Appearance on the
        // WhatsApp side, Custom theme on the WhatNext
        // side. Back through the wrong door would land
        // a Custom theme reader on the WhatsApp
        // Appearance page they never visited, mixing
        // the two families the module keeps apart.
        let mut state =
            SettingsDeepState { page: SettingsPage::CustomTheme, ..Default::default() };
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::Wallpaper)));
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::CustomTheme);
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Advanced);
        let mut state =
            SettingsDeepState { page: SettingsPage::Appearance, ..Default::default() };
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::Wallpaper)));
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Appearance);
        // Storage drills from Chats on the desktop panel
        // and from the mobile root; each door gets its
        // own Back, and a direct landing with no door
        // recorded keeps the parent rule.
        let mut state = SettingsDeepState::default();
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::Storage)));
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Root);
        let mut state = SettingsDeepState { page: SettingsPage::Chats, ..Default::default() };
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::Storage)));
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Chats);
        let mut state = SettingsDeepState { page: SettingsPage::Wallpaper, ..Default::default() };
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Appearance);
        // A stale door never reroutes a later page: the
        // origin clears on the next open and on Back.
        let mut state = SettingsDeepState { page: SettingsPage::CustomTheme, ..Default::default() };
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::Wallpaper)));
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::Chats)));
        assert_eq!(state.page_origin, None);
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Root);
    }

    #[test]
    fn whatnext_rows_stay_off_whatsapp_pages_and_version_has_one_source() {
        // The WhatNext controls (renderer statement,
        // render scale, frame cap, animations, increase
        // contrast, debug
        // logging, media quality, cache size, language)
        // paint on Advanced alone; no WhatsApp page
        // body names one, and Advanced names no
        // WhatsApp account control in return.
        let whole = include_str!(concat!("settings_deep", ".rs"));
        let src =
            whole.split(concat!("#[cfg(test)]", "\nmod tests")).next().expect("production source");
        let body_of = |start: &str, end: &str| {
            let from = src.find(start).expect("body start");
            let to = from + src[from..].find(end).expect("body end");
            &src[from..to]
        };
        let advanced = body_of("fn advanced_body", "fn gradient_stop_editor");
        for row in [
            "settings-advanced-render-scale",
            "settings-advanced-frame-cap",
            "settings-advanced-animations",
            "settings-advanced-high-contrast",
            "settings-advanced-debug",
            "settings-advanced-media-quality",
            "settings-advanced-cache",
            "\"advanced_page.renderer\"",
            "\"advanced_page.debug\"",
            "\"advanced_page.media_quality\"",
        ] {
            assert!(advanced.contains(row), "{row} stands on Advanced");
            assert_eq!(src.matches(row).count(), 1, "{row} paints nowhere else");
        }
        for gone in [
            "SettingToggle::EnterToSend",
            "SettingToggle::ReadReceipts",
            "SettingToggle::ChatDoodle",
            "SettingsPage::Privacy",
            "SettingsPage::Chats",
            "SettingsPage::Notifications",
        ] {
            assert!(!advanced.contains(gone), "{gone} stays off Advanced");
        }
        // The About version has one source: the caller
        // feeds the crate version, the Help index and
        // the About sub-page both read that prop, and
        // no version literal stands in this module to
        // drift from the Cargo version on a bump.
        let help = body_of("fn help_body", "fn advanced_body");
        assert_eq!(help.matches(concat!("props.", "version")).count(), 2, "index and About read the prop");
        let shell = include_str!(concat!("shell", ".rs"));
        assert!(
            shell.contains(concat!("props.version = Some(env!(\"CARGO_PKG_", "VERSION\"))")),
            "the shell feeds the crate version"
        );
        assert!(
            shell.contains(concat!("current_version: env!(\"CARGO_PKG_", "VERSION\")")),
            "the update dialog reads the same crate version"
        );
        assert!(
            !src.contains(concat!("\"0.", "2.0\"")),
            "no hardcoded version literal in production"
        );
        // The About facts stay honest: MIT, the public
        // author name, GPUI named as the interface, and
        // the unofficial note keeping the two owners
        // apart on the WhatsApp help page.
        for fact in [
            "\"MIT\"",
            "\"t3z4\"",
            concat!("GPUI for the ", "interface"),
            concat!("not affiliated with, endorsed by, or ", "sponsored by"),
            concat!("not this ", "app."),
        ] {
            assert!(help.contains(fact), "{fact} stands on the Help pages");
        }
    }

    #[test]
    fn mobile_root_rows_stand_in_the_frozen_frame_order() {
        // The landing frame rows then the scrolled frame
        // rows, whole, with Help and Advanced closing.
        let titles: Vec<&str> = MOBILE_ROOT_ROWS.iter().map(|entry| entry.title).collect();
        assert_eq!(
            titles,
            [
                "Subscription",
                "Linked devices",
                "Account",
                "Privacy",
                "Lists",
                "Chats",
                "Appearance",
                "Broadcasts",
                "Events",
                "Notifications",
                "Storage and data",
                "Parental controls",
                "Accessibility",
                "App language",
                "Help and feedback",
                "Advanced",
            ]
        );
        // Every row carries its own stop id, so the
        // Advanced doors never share a focus stop.
        let mut ids: Vec<&str> = MOBILE_ROOT_ROWS.iter().map(|entry| entry.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), MOBILE_ROOT_ROWS.len());
        // The unbacked doors drill to their unavailable
        // page and back to the root.
        for kind in RootDoorKind::ALL {
            let page = SettingsPage::RootDoor(kind);
            assert_eq!(page.parent(), Some(SettingsPage::Root));
            assert_eq!(page.title(), kind.title());
            assert!(!page.is_whatnext());
        }
        // The scrolled offset clears the account block
        // and four 78 pt rows, keeping the Privacy
        // subtitle sliver over Lists.
        assert!(MOBILE_ROOT_SCROLLED_OFFSET > 4.0 * MOBILE_PANEL_ROW_H);
        assert!(MOBILE_ROOT_SCROLLED_OFFSET < 5.0 * MOBILE_PANEL_ROW_H + 239.5);
    }

    #[test]
    fn wired_root_doors_stand_on_real_data() {
        // The Lists, Broadcasts and QR doors paint the
        // backend's own rows and code, the Account rows
        // state their specific reasons, and only
        // Subscription, Events and Parental controls
        // keep the generic unavailable line.
        assert_eq!(
            contact_qr_payload("+1 000-000-0000").as_deref(),
            Some("https://wa.me/10000000000"),
            "the contact code encodes the digits alone"
        );
        assert_eq!(contact_qr_payload(""), None, "no number, no code");
        assert_eq!(contact_qr_payload("no digits"), None);
        let src = include_str!("settings_deep.rs");
        let start = src.find("fn root_door_body").expect("root door body");
        let end = start + src[start..].find("fn contact_qr_card").expect("qr card");
        let body = &src[start..end];
        for paint in [
            "props.custom_lists",
            "SettingsAction::OpenList(index)",
            "SettingsAction::CreateList",
            "props.broadcast_lists",
            "SettingsAction::OpenBroadcasts",
            "contact_qr_payload",
            "SettingsAction::DoorNotice(notice_key)",
            "shell.settings_two_step_unavailable",
            "SettingToggle::SecurityNotifications",
            "settings.security_notifications_local",
        ] {
            assert!(body.contains(paint), "{paint} stands on its door page");
        }
        assert_eq!(
            body.matches("settings.door_unavailable").count(),
            1,
            "the generic line stands only on the unbacked doors"
        );
    }

    #[test]
    fn appearance_door_opens_the_native_page_not_custom_theme() {
        // The mobile root Appearance row opens the
        // native page, never the WhatNext Custom theme
        // page inside Advanced.
        let entry = MOBILE_ROOT_ROWS
            .iter()
            .find(|entry| entry.id == "settings-root-appearance")
            .expect("appearance root row");
        assert_eq!(
            entry.action,
            SettingsAction::OpenPage(SettingsPage::Appearance)
        );
        assert_eq!(SettingsPage::Appearance.parent(), Some(SettingsPage::Root));
        assert_eq!(SettingsPage::Appearance.title(), "Appearance");
        assert_eq!(
            SettingsPage::Appearance.title_key(),
            "settings.mobile_appearance"
        );
        assert_eq!(SettingsPage::AppIcon.parent(), Some(SettingsPage::Appearance));
        assert_eq!(SettingsPage::AppIcon.title(), "App icon");
        // The page stands the root subtitle order whole
        // (chat theme, app icon, app theme) over the
        // standing levers, and no custom theme control
        // rides it.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let start = src.find("fn appearance_body").expect("appearance body");
        let end = start + src[start..].find("fn app_icon_body").expect("app icon body");
        let body = &src[start..end];
        let order = [
            "settings-appearance-chat-theme",
            "settings-appearance-app-icon",
            "settings-appearance-app-theme",
        ];
        let positions: Vec<usize> =
            order.iter().map(|id| body.find(id).expect("row stands")).collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "subtitle order");
        assert!(body.contains("SettingsPage::Wallpaper"), "chat theme drills");
        assert!(body.contains("SettingsPage::AppIcon"), "app icon drills");
        assert!(body.contains("OpenThemeDialog"), "app theme opens the dialog");
        for gone in ["CustomTheme", "Gradient", "AccentChoice", "RadiusPreset"] {
            assert!(!body.contains(gone), "{gone} stays off the native page");
        }
        // The mobile panel paints the mobile row
        // anatomy, not the desktop nav row: the gate
        // stands in the body, and the mobile rows
        // carry no chevron, the notifications page
        // construction beside it.
        assert!(body.contains("mobile_panel(props.theme)"), "mobile gate stands");
        let mobile_start = body.find("fn mobile_appearance_body").expect("mobile body");
        let mobile = &body[mobile_start..];
        assert_eq!(mobile.matches("mobile_chat_row(").count(), 3, "three mobile rows");
        assert_eq!(mobile.matches("Trailing::None").count(), 3, "no chevron rows");
        assert!(!mobile.contains("nav_row("), "no desktop nav row on mobile");
        assert!(!mobile.contains("Chevron"), "no chevron on mobile");
        // Back walks Wallpaper to Appearance to Root,
        // and the theme dialog ask settles nothing here.
        let mut state =
            SettingsDeepState { page: SettingsPage::Wallpaper, ..Default::default() };
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Appearance);
        assert!(!state.apply(SettingsAction::OpenThemeDialog));
        assert_eq!(state.page, SettingsPage::Appearance);
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Root);
    }

    #[test]
    fn mobile_root_glyph_subset_paints_real_paths_at_the_frame_seats() {
        // Every mobile root row mark paints real
        // registry paths in both states, ink inside the
        // shared grid: the WDS marks read their verbatim
        // SVG files and the rest read the extracted
        // Material outlines, no traced path and no glyph
        // fallback. The measured rows land their ink on
        // the frozen frame widths the seat table names.
        let measured = [
            (Icon::Diamond, 20.5),
            (Icon::Devices, 21.5),
            (Icon::Key, 24.5),
            (Icon::Lock, 17.5),
            (Icon::SwitchAccount, 22.0),
            (Icon::ChatLines, 23.0),
            (Icon::Palette, 21.5),
            (Icon::BroadcastMessage, 22.5),
            (Icon::CalendarMonth, 19.5),
            (Icon::Bell, 17.5),
            (Icon::DataUsage, 21.5),
            (Icon::ShieldPerson, 17.5),
            (Icon::AccessibilityNew, 19.0),
            (Icon::Language, 22.0),
        ];
        for entry in MOBILE_ROOT_ROWS {
            let icon = entry.icon;
            for selected in [false, true] {
                let paths = icon.paths(selected);
                assert!(!paths.is_empty(), "{icon:?} paths stand");
                assert!(
                    paths.iter().all(|path| !path.data.is_empty()),
                    "{icon:?} path data stands"
                );
                let (min_x, min_y, max_x, max_y) =
                    icons::ink_bounds(icon, selected).expect("ink bounds stand");
                assert!(
                    min_x >= 0.0 && min_y >= 0.0 && max_x <= icons::VIEW_BOX
                        && max_y <= icons::VIEW_BOX && max_x > min_x && max_y > min_y,
                    "{icon:?} ink inside the grid"
                );
            }
            if icon.is_wds() {
                let bytes = icon.svg_bytes(false).expect("WDS svg bytes stand");
                let stem = icon.svg_stem(false).expect("WDS stem stands");
                let text = std::str::from_utf8(bytes).expect("WDS svg is text");
                assert!(text.contains(stem), "{icon:?} file names its stem");
            }
        }
        for (icon, ink_w) in measured {
            let (min_x, _, max_x, _) = icons::ink_bounds(icon, false).expect("ink");
            let painted =
                mobile_root_row_glyph(icon) * icon.optical() * (max_x - min_x) / icons::VIEW_BOX;
            assert!((painted - ink_w).abs() < 0.01, "{icon:?} ink {painted}");
        }
    }

    #[test]
    fn linked_devices_page_drills_and_log_out_stays_with_the_caller() {
        assert_eq!(SettingsPage::LinkedDevices.parent(), Some(SettingsPage::Root));
        assert_eq!(SettingsPage::LinkedDevices.title(), "Linked devices");
        assert_eq!(SettingsPage::LinkedDevices.title_key(), "connect.linked_devices");
        assert!(!SettingsPage::LinkedDevices.is_whatnext());
        // The log out tap settles nothing here: the
        // caller confirms and runs the backend log out,
        // so the standing page never moves behind it.
        let mut state =
            SettingsDeepState { page: SettingsPage::LinkedDevices, ..Default::default() };
        assert!(!state.apply(SettingsAction::LogOutLinkedDevice(0)));
        assert_eq!(state.page, SettingsPage::LinkedDevices);
        // Loading, empty and the standing list are the
        // three paints, named in the body whole: no
        // device row stands behind the first two.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let start = src.find("fn linked_devices_body").expect("linked devices body");
        let end = start + src[start..].find("fn linked_device_row").expect("device row");
        let body = &src[start..end];
        for paint in ["settings.linked_loading", "settings.linked_none", "linked_device_row"] {
            assert!(body.contains(paint), "{paint} stands on the page");
        }
        assert!(body.contains("settings.linked_other_note"), "the phone note closes the page");
    }

    #[test]
    fn profile_editor_validates_name_and_about_counter() {
        assert_eq!(SettingsPage::Profile.parent(), Some(SettingsPage::Root));
        assert_eq!(SettingsPage::Profile.title(), "Profile");
        let mut editor = ProfileEditorState::default();
        editor.seed("Alex", "Hey there");
        assert_eq!(editor.validation_error(ProfileField::Name), None);
        assert_eq!(editor.validation_error(ProfileField::About), None);
        editor.name = "   ".to_owned();
        assert_eq!(
            editor.validation_error(ProfileField::Name),
            Some(("profile.my_name_empty", "Your name cannot be empty."))
        );
        editor.about = "x".repeat(ABOUT_MAX_CHARS);
        assert_eq!(editor.validation_error(ProfileField::About), None);
        editor.about.push('x');
        assert_eq!(
            editor.validation_error(ProfileField::About),
            Some(("profile.my_about_too_long", "About is limited to 50 characters."))
        );
        // An empty About is a clear, never a refusal.
        editor.about.clear();
        assert_eq!(editor.validation_error(ProfileField::About), None);
    }

    #[test]
    fn about_dialog_seeds_and_duration_line_reads_the_native_form() {
        let mut editor = ProfileEditorState::default();
        editor.seed("Alex", "Hey there");
        editor.seed_about("\u{1f525}", Some(3_600));
        editor.open_about_dialog();
        let dialog = editor.about_dialog.as_ref().unwrap();
        assert_eq!(dialog.emoji, "\u{1f525}");
        assert_eq!(dialog.expiry_secs, Some(3_600));
        assert!(!dialog.emoji_open && !dialog.duration_open);
        assert_eq!(ABOUT_DURATIONS.len(), 6);
        assert_eq!(ABOUT_DURATIONS[5], (None, "profile.my_about_duration", "Until I change it"));
        assert_eq!(ABOUT_PRESETS.len(), 5);
        // No expiry reads the native standing line; an
        // hour from a Thursday noon reads its until form.
        assert_eq!(about_duration_line(None, 0, Locale::En), "Until I change it");
        let thursday_noon = 12 * 60;
        assert_eq!(
            about_duration_line(Some(3_600), thursday_noon, Locale::En),
            "Until Thursday at 13:00"
        );
        assert_eq!(
            about_duration_line(Some(86_400), thursday_noon, Locale::En),
            "Until Friday at 12:00"
        );
        assert_eq!(about_duration_line(None, 0, Locale::Id), "Sampai saya ubah");
    }

    #[test]
    fn at_page_moves_only_the_page() {
        // The door entry points paint a named page from the
        // standing values: the page moves, nothing else does,
        // and the caller's own state keeps standing where it
        // was.
        let state = SettingsDeepState {
            theme_choice: ThemeChoice::Dark,
            app_lock_enabled: true,
            app_lock_stage: AppLockStage::Create,
            pin_len: 3,
            ..SettingsDeepState::default()
        };
        for page in [SettingsPage::Chats, SettingsPage::CustomTheme, SettingsPage::AppLockSetup] {
            let moved = state.at_page(page);
            assert_eq!(moved.page, page);
            assert_eq!(moved.theme_choice, ThemeChoice::Dark);
            assert!(moved.app_lock_enabled);
            assert_eq!(moved.app_lock_stage, AppLockStage::Create);
            assert_eq!(moved.pin_len, 3);
        }
        assert_eq!(state.page, SettingsPage::Root, "the standing state never moved");
    }

    #[test]
    fn audience_options_follow_the_native_pickers() {
        assert!(!AudienceKind::Status.options().contains(&Audience::Everyone));
        assert!(!AudienceKind::Status.options().contains(&Audience::Nobody));
        assert!(!AudienceKind::Groups.options().contains(&Audience::Nobody));
        assert!(AudienceKind::LastSeen.options().contains(&Audience::Nobody));
        assert!(Audience::MyContactsExcept.needs_list());
        assert!(!Audience::Everyone.needs_list());
        assert_eq!(Audience::Nobody.to_model(), Privacy::Nobody);
        assert_eq!(Audience::OnlyShareWith.to_model(), Privacy::MyContacts);
        // The egui calladd set whole, in its order: known
        // contacts stands between everyone and my contacts
        // and writes its own wire value.
        assert_eq!(
            AudienceKind::Calls.options(),
            &[Audience::Everyone, Audience::KnownContacts, Audience::MyContacts]
        );
        assert_eq!(Audience::KnownContacts.wire(), Some("known"));
        assert_eq!(Audience::from_wire("known"), Some(Audience::KnownContacts));
        assert_ne!(Audience::from_wire("known"), Some(Audience::MyContacts));
        assert_eq!(Audience::MyContactsExcept.wire(), None, "list audiences never write bare");
        assert_eq!(Audience::from_wire("some_future_value"), None);
        // The online pair round-trips through its wire
        // spellings, match_last_seen included.
        for online in OnlineAudience::ALL {
            assert_eq!(OnlineAudience::from_wire(online.wire()), Some(online));
        }
        assert_eq!(OnlineAudience::from_wire("contacts"), None);
    }

    #[test]
    fn status_audience_value_reads_the_egui_count_lines() {
        assert_eq!(status_audience_value(Audience::MyContacts, 7, Locale::En), "My contacts");
        assert_eq!(
            status_audience_value(Audience::MyContactsExcept, 7, Locale::En),
            "7 contacts excluded"
        );
        assert_eq!(
            status_audience_value(Audience::OnlyShareWith, 3, Locale::En),
            "Only share with 3 contacts"
        );
        assert_eq!(status_audience_value(Audience::CloseFriends, 2, Locale::En), "2 included");
        assert_eq!(
            status_audience_value(Audience::MyContactsExcept, 7, Locale::Id),
            "7 kontak dikecualikan"
        );
        // The cross-post tap is the caller's to write.
        let mut state = SettingsDeepState::default();
        assert!(!state.apply(SettingsAction::ToggleStatusCrossPost { facebook: true }));
    }

    #[test]
    fn unfetched_audiences_read_the_unknown_mark() {
        // The egui privacy rows paint "-" for a category
        // the session has not fetched yet and its picker
        // checks no radio; the default state here claimed
        // Everyone on every row instead. The status
        // audience stands unfetched the same way: an
        // unobserved record is not the my-contacts
        // default, and its page stands down whole.
        let mut state = SettingsDeepState::default();
        for kind in [
            AudienceKind::LastSeen,
            AudienceKind::ProfilePhoto,
            AudienceKind::About,
            AudienceKind::Status,
            AudienceKind::Groups,
            AudienceKind::Calls,
        ] {
            assert_eq!(state.audience(kind), None, "{kind:?} stands unfetched");
            assert_eq!(audience_value(state.audience(kind), Locale::En), "-");
        }
        assert_eq!(state.online, None);
        assert_eq!(audience_value(Some(Audience::Nobody), Locale::En), "Nobody");
        // A pick lands as the known audience the row and
        // the picker then read.
        assert!(state.apply(SettingsAction::SetAudience {
            kind: AudienceKind::ProfilePhoto,
            audience: Audience::MyContacts,
        }));
        assert_eq!(state.audience(AudienceKind::ProfilePhoto), Some(Audience::MyContacts));
        assert!(state.apply(SettingsAction::SetOnlineAudience(OnlineAudience::SameAsLastSeen)));
        assert_eq!(state.online, Some(OnlineAudience::SameAsLastSeen));
    }

    #[test]
    fn sync_paused_row_stands_only_unsearched_and_interrupted() {
        // The egui root panel paints the warning row under
        // the account block only while the drain stands
        // interrupted and the search query is empty; this
        // panel painted no row at all, so an interrupted
        // sync read as caught up here.
        assert!(sync_paused_row_stands(true, ""));
        assert!(sync_paused_row_stands(true, "   "), "spaces filter nothing");
        assert!(!sync_paused_row_stands(true, "privacy"));
        assert!(!sync_paused_row_stands(false, ""));
        let (title, subtitle) = sync_paused_lines(Locale::En);
        assert_eq!(title, "Sync paused");
        assert_eq!(
            subtitle,
            "Some chats have not finished syncing. Sync continues when the connection returns."
        );
        let (title_id, subtitle_id) = sync_paused_lines(Locale::Id);
        assert_eq!(title_id, "Sinkronisasi dijeda");
        assert!(!subtitle_id.is_empty() && subtitle_id != subtitle);
    }

    #[test]
    fn apply_settles_local_actions_and_hands_back_the_rest() {
        let mut state = SettingsDeepState::default();
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::Privacy)));
        assert_eq!(state.page, SettingsPage::Privacy);
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Root);
        assert!(!state.apply(SettingsAction::Back), "root has nowhere to step back to");
        assert!(state.apply(SettingsAction::Toggle(SettingToggle::ReadReceipts)));
        assert!(!state.read_receipts);
        assert!(state.apply(SettingsAction::SetAudience {
            kind: AudienceKind::Status,
            audience: Audience::OnlyShareWith,
        }));
        assert_eq!(state.status_audience, Some(Audience::OnlyShareWith));
        assert!(!state.apply(SettingsAction::ClearAllChats));
        assert!(!state.apply(SettingsAction::UnblockContact(0)));
        assert!(!state.apply(SettingsAction::OpenHelpCenter));
    }

    #[test]
    fn spell_personal_parses_like_egui() {
        assert_eq!(
            parse_spell_personal("WhatNext, folk  WhatNext\nSpringfield,"),
            vec!["Springfield", "WhatNext", "folk"]
        );
        assert!(parse_spell_personal(" , ").is_empty());
    }

    #[test]
    fn row_and_segment_a11y_seams() {
        let switch = row_a11y("Spell check", "Check spelling as you type", &Trailing::Switch(true));
        assert_eq!(switch.role, Some(Role::Switch));
        assert_eq!(switch.toggled, Some(a11y::TriState::On));
        assert_eq!(switch.label.as_deref(), Some("Spell check"));
        assert_eq!(switch.description.as_deref(), Some("Check spelling as you type"));
        assert!(switch.validate().is_empty());
        let radio = row_a11y("Dark", "", &Trailing::Radio(false));
        assert_eq!(radio.role, Some(Role::RadioButton));
        assert_eq!(radio.toggled, Some(a11y::TriState::Off));
        let nav = row_a11y("Theme", "Dark", &Trailing::Chevron);
        assert_eq!(nav.role, Some(Role::Button));
        let action = row_a11y("Send a test notification", "", &Trailing::Button("Send"));
        assert_eq!(action.role, Some(Role::Button));
        assert_eq!(action.label.as_deref(), Some("Send a test notification"));
        assert_eq!(action.description.as_deref(), Some("Send"));
        assert!(action.validate().is_empty());
        // A link row speaks its address and a filled
        // button row its button label, the words the
        // trailing control paints beside the title.
        let link =
            row_a11y("Help Center", "", &Trailing::Link(["faq", "whatsapp", "com"].join(".")));
        assert_eq!(link.role, Some(Role::Button));
        assert_eq!(link.label.as_deref(), Some("Help Center"));
        assert_eq!(
            link.description.as_deref(),
            Some(["faq", "whatsapp", "com"].join(".").as_str())
        );
        assert!(link.validate().is_empty());
        let filled = row_a11y("Contact us", "", &Trailing::SecondaryButton("Report a bug"));
        assert_eq!(filled.role, Some(Role::Button));
        assert_eq!(filled.label.as_deref(), Some("Contact us"));
        assert_eq!(filled.description.as_deref(), Some("Report a bug"));
        assert!(filled.validate().is_empty());
        // The marked repository link speaks its
        // address the same way; the mark beside it
        // adds no words.
        let marked =
            row_a11y("GitHub", "", &Trailing::GitHubLink(["github", "com/example"].join(".")));
        assert_eq!(marked.role, Some(Role::Button));
        assert_eq!(marked.label.as_deref(), Some("GitHub"));
        assert_eq!(
            marked.description.as_deref(),
            Some(["github", "com/example"].join(".").as_str())
        );
        assert!(marked.validate().is_empty());
        assert!(row_key_activates("enter"));
        assert!(row_key_activates("space"));
        assert!(!row_key_activates("tab"));
        assert_eq!(segment_arrow_target("right", 2, 3), Some(0));
        assert_eq!(segment_arrow_target("left", 0, 3), Some(2));
        assert_eq!(segment_arrow_target("down", 0, 3), Some(1));
        assert_eq!(segment_arrow_target("enter", 0, 3), None);
        // The collector dedups by id and keeps painted
        // order; a segment stop arrows from its
        // selected segment. The dedup guard stands
        // before the label read, so a duplicate and a
        // paint collecting nothing read no caller
        // wording and intern no pair.
        let labels = std::cell::Cell::new(0);
        register_button_stop(
            "c",
            || {
                labels.set(labels.get() + 1);
                "C"
            },
            SettingsAction::Back,
        );
        register_indexed_button_stop(
            "row",
            1,
            || {
                labels.set(labels.get() + 1);
                "Row"
            },
            SettingsAction::Back,
        );
        assert_eq!(labels.get(), 0, "no collection reads no caller wording");
        let ((), stops) = collect_focus_stops(SettingsFocusStops::default(), None, || {
            register_button_stop(
                "c",
                || {
                    labels.set(labels.get() + 1);
                    "C"
                },
                SettingsAction::Back,
            );
            register_button_stop(
                "c",
                || {
                    labels.set(labels.get() + 1);
                    "C again"
                },
                SettingsAction::Back,
            );
            register_indexed_button_stop(
                "row",
                1,
                || {
                    labels.set(labels.get() + 1);
                    "Row"
                },
                SettingsAction::Back,
            );
            register_indexed_button_stop(
                "row",
                1,
                || {
                    labels.set(labels.get() + 1);
                    "Row again"
                },
                SettingsAction::Back,
            );
            register_indexed_button_stop("row", 10, || "Row ten", SettingsAction::Back);
        });
        assert_eq!(labels.get(), 2, "each duplicate reads no caller wording");
        assert_eq!(
            stops.iter().map(|s| &*s.id).collect::<Vec<_>>(),
            ["c", "row-1", "row-10"]
        );
        assert!(indexed_id_matches("row-1", "row", 1));
        assert!(indexed_id_matches("row-0", "row", 0));
        assert!(!indexed_id_matches("row-01", "row", 1), "no leading zero");
        assert!(!indexed_id_matches("row-edit-1", "row", 1), "no longer prefix");
        assert!(!indexed_id_matches("row-", "row", 0));
        // The indexed id hashes its prefix, dash
        // and digits in spelling order under the
        // one hash its whole spelling seats under,
        // the zero and the two-digit index
        // included, and a prefix past every stack
        // spelling matches and builds exact from
        // its parts with nothing formatted whole
        // ahead of the guard.
        assert_eq!(&*StopId::Indexed("row", 0).build(), "row-0");
        assert_eq!(&*StopId::Indexed("row", 10).build(), "row-10");
        assert_eq!(StopId::Indexed("row", 10).hash(), hash_id("row-10"));
        assert!(StopId::Indexed("row", 10).matches("row-10"));
        assert!(!StopId::Indexed("row", 10).matches("row-1"));
        let wide = "p".repeat(240);
        assert_eq!(&*StopId::Indexed(&wide, 7).build(), format!("{wide}-7"));
        assert_eq!(StopId::Indexed(&wide, 7).hash(), hash_id(&format!("{wide}-7")));
        assert!(StopId::Indexed(&wide, 7).matches(&format!("{wide}-7")));
        // The formatted label joins its parts whole
        // into the registry allocation, the colon
        // pair and the dial digit alike, a template
        // naming its digit twice joins every seat,
        // and a wide name or template inside the
        // stack spelling still lands exact in the
        // one registry allocation, with no concat
        // or replace string built whole.
        assert_eq!(&*joined_label(&["Copy", ": ", "+62 812"]), "Copy: +62 812");
        assert_eq!(&*digit_label_parts("Digit {digit} of {digit}", "7"), "Digit 7 of 7");
        assert_eq!(&*digit_label_parts("Digit", "7"), "Digit");
        let wide_name = "n".repeat(200);
        assert_eq!(
            &*joined_label(&[&wide_name, ": ", "Unblock"]),
            format!("{wide_name}: Unblock")
        );
        let wide_template = format!("{} {{digit}}", "t".repeat(200));
        assert_eq!(
            &*digit_label_parts(&wide_template, "7"),
            format!("{} 7", "t".repeat(200))
        );
        // Past the narrow stack tiers the wide
        // label, dial template and indexed spelling
        // land part by part on the stack spelling
        // tiered to their width and copy once into
        // the one exact registry allocation, no
        // standing scratch growing on the first
        // wide spelling or one wider than retained,
        // reserving past it, standing empty between
        // labels or borrowed across the join, and
        // still read back exact whole at every tier
        // edge and a narrower width past a wider
        // one alike.
        for width in [64usize, 65, 256, 257, 512, 513, 1024] {
            let name = "n".repeat(width - 9);
            assert_eq!(
                &*joined_label(&[&name, ": ", "Unblock"]),
                format!("{name}: Unblock"),
                "the tiered spelling joins exact at {width} bytes"
            );
        }
        let wider_name = "n".repeat(600);
        assert_eq!(
            &*joined_label(&[&wider_name, ": ", "Unblock"]),
            format!("{wider_name}: Unblock")
        );
        let wider_template = format!("{} {{digit}}", "t".repeat(600));
        assert_eq!(
            &*digit_label_parts(&wider_template, "7"),
            format!("{} 7", "t".repeat(600))
        );
        let wider_prefix = "p".repeat(600);
        assert_eq!(
            &*StopId::Indexed(&wider_prefix, 7).build(),
            format!("{wider_prefix}-7")
        );
        let wide_again = "n".repeat(520);
        assert_eq!(
            &*joined_label(&[&wide_again, ": ", "Unblock"]),
            format!("{wide_again}: Unblock")
        );
        // A spelling past the stack width joins in
        // one exact string standing as the boxed
        // spelling the registry allocation
        // converts from whole on every repeat,
        // the dial template and indexed spelling
        // past the width alike, and the next wide
        // spelling under it joins on the tiered
        // stack whole behind them.
        let huge_name = "n".repeat(1500);
        for _ in 0..2 {
            assert_eq!(
                &*joined_label(&[&huge_name, ": ", "Unblock"]),
                format!("{huge_name}: Unblock")
            );
        }
        let huge_template = format!("{} {{digit}}", "t".repeat(1500));
        assert_eq!(
            &*digit_label_parts(&huge_template, "7"),
            format!("{} 7", "t".repeat(1500))
        );
        let huge_prefix = "p".repeat(1500);
        assert_eq!(
            &*StopId::Indexed(&huge_prefix, 7).build(),
            format!("{huge_prefix}-7")
        );
        assert_eq!(
            &*joined_label(&[&wide_again, ": ", "Unblock"]),
            format!("{wide_again}: Unblock")
        );
        // A replayed page shares each admitted stop's
        // standing interned id and label pair whole,
        // the joined, dial and wide labels included,
        // instead of copying the pair into fresh
        // registry allocations each frame.
        let paint = |person_word: &'static str, button_word: &'static str| {
            register_button_stop("c", || button_word, SettingsAction::Back);
            register_indexed_joined_button_stop(
                "person",
                0,
                &["Ana", ": ", person_word],
                SettingsAction::Back,
            );
            register_digit_button_stop(
                "settings-app-lock-digit",
                7,
                Locale::En,
                7,
                SettingsAction::PinDigit(7),
            );
            register_indexed_joined_button_stop(
                "device",
                0,
                &[wide_name.as_str(), ": ", "Log out"],
                SettingsAction::Back,
            );
        };
        let ((), first) =
            collect_focus_stops(SettingsFocusStops::default(), None, || paint("Block", "C"));
        assert_eq!(&*first[1].label, "Ana: Block");
        assert_eq!(&*first[2].label, "Digit 7");
        let first_pairs: Vec<_> =
            first.iter().map(|stop| (stop.id.clone(), stop.label.clone())).collect();
        let ((), replay) = collect_focus_stops(first, None, || paint("Block", "C"));
        for (stop, (id, label)) in replay.iter().zip(&first_pairs) {
            assert!(std::rc::Rc::ptr_eq(&stop.id, id), "the replay shares the id");
            assert!(std::rc::Rc::ptr_eq(&stop.label, label), "the replay shares the label");
        }
        // A moved label keeps its standing id and
        // interns its new words, the joined label
        // alike, while the stops behind it still
        // share whole.
        let ((), moved) = collect_focus_stops(replay, None, || paint("Unblock", "C moved"));
        assert!(std::rc::Rc::ptr_eq(&moved[0].id, &first_pairs[0].0));
        assert!(!std::rc::Rc::ptr_eq(&moved[0].label, &first_pairs[0].1));
        assert_eq!(&*moved[0].label, "C moved");
        assert!(std::rc::Rc::ptr_eq(&moved[1].id, &first_pairs[1].0));
        assert!(!std::rc::Rc::ptr_eq(&moved[1].label, &first_pairs[1].1));
        assert_eq!(&*moved[1].label, "Ana: Unblock");
        assert!(std::rc::Rc::ptr_eq(&moved[2].label, &first_pairs[2].1));
        // A stop landing ahead of the standing stops
        // on its first frame shares the standing pair
        // behind it whole off the index, with no scan
        // spending itself to the standing end and no
        // fresh intern for a stop already standing.
        let ((), landed) = collect_focus_stops(moved, None, || {
            register_button_stop("new", || "New", SettingsAction::Back);
            paint("Unblock", "C moved");
        });
        assert_eq!(&*landed[0].id, "new");
        assert!(
            std::rc::Rc::ptr_eq(&landed[1].id, &first_pairs[0].0),
            "the stops behind a landing share"
        );
        let landed_pairs: Vec<_> =
            landed.iter().map(|stop| (stop.id.clone(), stop.label.clone())).collect();
        let ((), settled) = collect_focus_stops(landed, None, || {
            register_button_stop("new", || "New", SettingsAction::Back);
            paint("Unblock", "C moved");
        });
        for (stop, (id, label)) in settled.iter().zip(&landed_pairs) {
            assert!(std::rc::Rc::ptr_eq(&stop.id, id), "the settled page shares the id");
            assert!(
                std::rc::Rc::ptr_eq(&stop.label, label),
                "the settled page shares the label"
            );
        }
        // A page step naming the standing stops in
        // another order shares each pair whole off
        // the index the same way.
        let ((), stepped) = collect_focus_stops(settled, None, || {
            paint("Unblock", "C moved");
            register_button_stop("new", || "New", SettingsAction::Back);
        });
        assert!(std::rc::Rc::ptr_eq(&stepped[0].id, &landed_pairs[1].0));
        assert!(std::rc::Rc::ptr_eq(&stepped[4].id, &landed_pairs[0].0));
        assert!(std::rc::Rc::ptr_eq(&stepped[4].label, &landed_pairs[0].1));
        // The dial label reads its catalog template
        // in either locale through the registration
        // itself.
        let ((), dial) = collect_focus_stops(SettingsFocusStops::default(), None, || {
            register_digit_button_stop(
                "settings-app-lock-digit",
                0,
                Locale::Id,
                0,
                SettingsAction::PinDigit(0),
            );
        });
        assert_eq!(&*dial[0].label, "Angka 0");
        // The dedup index answers whole past a long
        // run, a literal and an indexed spelling of
        // one id standing as the same stop, and the
        // joined wording reads from the label the
        // registry holds, a duplicate and a paint
        // collecting nothing joining their own parts.
        let (wording, indexed) = collect_focus_stops(SettingsFocusStops::default(), None, || {
            for index in 0..80 {
                register_indexed_button_stop("row", index, || "Row", SettingsAction::Back);
            }
            register_button_stop("row-79", || "Literal again", SettingsAction::Back);
            register_indexed_button_stop("row", 0, || "Row again", SettingsAction::Back);
            register_joined_button_stop(
                "person-row",
                &["Ana", ": ", "Block"],
                SettingsAction::Back,
            )
        });
        assert_eq!(indexed.len(), 81, "the index admits each id once");
        assert_eq!(&*wording, "Ana: Block");
        assert_eq!(&*indexed[80].label, &*wording);
        assert_eq!(indexed[80].word.as_deref(), Some(&*wording));
        assert!(indexed[0].word.is_none(), "a stop no row stamps converts no wording");
        let (duplicate, _) = collect_focus_stops(indexed, None, || {
            register_joined_button_stop(
                "person-row",
                &["Ana", ": ", "Block"],
                SettingsAction::Back,
            );
            register_joined_button_stop(
                "person-row",
                &["Ana", ": ", "Unblock"],
                SettingsAction::Back,
            )
        });
        assert_eq!(&*duplicate, "Ana: Unblock", "a duplicate joins its own parts");
        assert_eq!(
            &*register_joined_button_stop(
                "person-row",
                &["Ana", ": ", "Block"],
                SettingsAction::Back
            ),
            "Ana: Block",
            "a paint collecting nothing joins its own parts"
        );
        // A duplicate naming other wide words and
        // a paint collecting nothing join their
        // parts straight into the wording
        // allocation itself, on the tiered stack
        // spelling at or under the stack width and
        // in the exact string it converts from past
        // it alike, no intermediate exact joined
        // string standing as that allocation under
        // the width and no scratch standing beside
        // the wording past it, the duplicate still
        // joining its own parts whole every call.
        let wide_word_name = "w".repeat(600);
        let (wide_duplicate, wide_duplicate_stops) =
            collect_focus_stops(SettingsFocusStops::default(), None, || {
                register_joined_button_stop(
                    "person-wide",
                    &["Ana", ": ", "Block"],
                    SettingsAction::Back,
                );
                register_joined_button_stop(
                    "person-wide",
                    &[wide_word_name.as_str(), ": ", "Unblock"],
                    SettingsAction::Back,
                )
            });
        assert_eq!(wide_duplicate_stops.len(), 1, "the wide duplicate admits once");
        assert_eq!(&*wide_duplicate, format!("{wide_word_name}: Unblock"));
        for width in [1024usize, 1025] {
            let name = "w".repeat(width - 8);
            assert_eq!(
                &*register_joined_button_stop(
                    "person-wide",
                    &[name.as_str(), ": ", "Block"],
                    SettingsAction::Back
                ),
                format!("{name}: Block"),
                "the duplicate wording joins exact at {width} bytes"
            );
        }
        let huge_word_name = "w".repeat(1500);
        for _ in 0..2 {
            assert_eq!(
                &*register_joined_button_stop(
                    "person-wide",
                    &[huge_word_name.as_str(), ": ", "Block"],
                    SettingsAction::Back
                ),
                format!("{huge_word_name}: Block"),
                "a paint collecting nothing joins its huge parts whole"
            );
        }
        // A literal landing ahead of its first paint
        // hands the collector its ring allocation,
        // and the stop it names shares that allocation
        // whole instead of interning a second copy,
        // the stops behind it standing as they did.
        let ring: std::rc::Rc<str> = "settings-deep-search".into();
        let ((), mut landed_ring) =
            collect_focus_stops(SettingsFocusStops::default(), Some(&ring), || {
                register_button_stop("settings-deep-back", || "Back", SettingsAction::Back);
                register_button_stop("settings-deep-search", || "Search", SettingsAction::Back);
            });
        assert!(
            std::rc::Rc::ptr_eq(&landed_ring[1].id, &ring),
            "the first paint shares the landing allocation"
        );
        assert_eq!(&*landed_ring[0].id, "settings-deep-back");
        // A literal landing on a standing stop reads
        // its allocation direct off the index, and a
        // literal standing nowhere names none.
        let landed_id = standing_stop_id(&landed_ring, "settings-deep-search")
            .expect("the standing stop answers");
        assert!(std::rc::Rc::ptr_eq(&landed_id, &ring));
        assert!(standing_stop_id(&landed_ring, "settings-deep-nowhere").is_none());
        // A stop replaced in the standing buffer
        // reseats its one index behind the replace:
        // the dropped literal answers none off the
        // probe, and the literal standing there
        // hits its allocation direct.
        landed_ring.replace(
            0,
            SettingsFocusStop::new(
                "settings-deep-other".into(),
                "Other".into(),
                SettingsAction::Back,
                None,
            ),
        );
        assert!(standing_stop_id(&landed_ring, "settings-deep-back").is_none());
        let other_id = standing_stop_id(&landed_ring, "settings-deep-other")
            .expect("the reseated index seats the standing stop");
        assert!(std::rc::Rc::ptr_eq(&other_id, &landed_ring[0].id));
        // A second same-length replace reseats its
        // one index the same way and answers the
        // replaced-in literal first, sharing the
        // standing allocation instead of interning
        // fresh, and the next collection shares
        // both replaced pairs whole.
        landed_ring.replace(
            1,
            SettingsFocusStop::new(
                "settings-deep-third".into(),
                "Third".into(),
                SettingsAction::Back,
                None,
            ),
        );
        let third_id = standing_stop_id(&landed_ring, "settings-deep-third")
            .expect("the replaced-in stop answers its standing allocation");
        assert!(std::rc::Rc::ptr_eq(&third_id, &landed_ring[1].id));
        let replaced_pairs: Vec<_> = landed_ring
            .iter()
            .map(|stop| (stop.id.clone(), stop.label.clone()))
            .collect();
        let ((), replaced) = collect_focus_stops(landed_ring, None, || {
            register_button_stop("settings-deep-other", || "Other", SettingsAction::Back);
            register_button_stop("settings-deep-third", || "Third", SettingsAction::Back);
        });
        for (stop, (id, label)) in replaced.iter().zip(&replaced_pairs) {
            assert!(
                std::rc::Rc::ptr_eq(&stop.id, id),
                "the replaced-in stop shares its id"
            );
            assert!(
                std::rc::Rc::ptr_eq(&stop.label, label),
                "the replaced-in stop shares its label"
            );
        }
        // A literal standing nowhere answers none
        // off the index probe alone behind the
        // registry version the entry stands
        // stamped with, validating no standing
        // seat whole, and a same-length replace
        // naming that same literal between two
        // calls restamps the registry and reseats
        // its one index behind the replace, so the
        // entry stands stamped with the fresh
        // sequence before any read names it: a hit
        // naming another literal first leaves that
        // stamp standing whole, a nowhere behind
        // that hit probes alone with no whole
        // validation by pointer, and the replaced-in
        // literal answers its standing allocation
        // direct instead of the nowhere the earlier
        // version stood under.
        let ((), mut nowhere_ring) = collect_focus_stops(SettingsFocusStops::default(), None, || {
            register_button_stop("settings-deep-back", || "Back", SettingsAction::Back);
            register_button_stop("settings-deep-search", || "Search", SettingsAction::Back);
        });
        assert!(standing_stop_id(&nowhere_ring, "settings-deep-nowhere").is_none());
        assert!(standing_stop_id(&nowhere_ring, "settings-deep-nowhere").is_none());
        let entry_stamp = |stops: &SettingsFocusStops| {
            FOCUS_CACHE.with(|cache| {
                cache
                    .borrow()
                    .iter()
                    .find(|entry| entry.buffer == stops.as_ptr() as usize)
                    .map(|entry| entry.version)
                    .expect("the nowhere cache stands")
            })
        };
        let stamped = entry_stamp(&nowhere_ring);
        assert_eq!(stamped, nowhere_ring.version, "the entry seats the standing version");
        nowhere_ring.replace(
            0,
            SettingsFocusStop::new(
                "settings-deep-nowhere".into(),
                "Nowhere".into(),
                SettingsAction::Back,
                None,
            ),
        );
        assert_ne!(stamped, nowhere_ring.version, "the replace restamps the registry");
        assert_eq!(
            entry_stamp(&nowhere_ring),
            nowhere_ring.version,
            "the replace reseats and restamps the entry behind it"
        );
        let hit_id = standing_stop_id(&nowhere_ring, "settings-deep-search")
            .expect("another literal hits under the fresh stamp");
        assert!(std::rc::Rc::ptr_eq(&hit_id, &nowhere_ring[1].id));
        assert_eq!(
            entry_stamp(&nowhere_ring),
            nowhere_ring.version,
            "the hit leaves the entry stamped whole"
        );
        assert!(
            standing_stop_id(&nowhere_ring, "settings-deep-back").is_none(),
            "a nowhere behind the hit probes alone"
        );
        let nowhere_id = standing_stop_id(&nowhere_ring, "settings-deep-nowhere")
            .expect("the replaced-in literal answers direct behind the reseat");
        assert!(std::rc::Rc::ptr_eq(&nowhere_id, &nowhere_ring[0].id));
        // A replace landing a duplicate shares the
        // seat the stop it names already holds, the
        // first of the pair answering its allocation,
        // and a replace behind that duplicate
        // reseats its one index alone and still
        // answers the stop standing there and the
        // duplicate left standing alike.
        nowhere_ring.replace(
            1,
            SettingsFocusStop::new(
                "settings-deep-nowhere".into(),
                "Nowhere again".into(),
                SettingsAction::Back,
                None,
            ),
        );
        let duplicate_id = standing_stop_id(&nowhere_ring, "settings-deep-nowhere")
            .expect("the duplicate shares its seat");
        assert!(std::rc::Rc::ptr_eq(&duplicate_id, &nowhere_ring[0].id));
        nowhere_ring.replace(
            0,
            SettingsFocusStop::new(
                "settings-deep-back".into(),
                "Back".into(),
                SettingsAction::Back,
                None,
            ),
        );
        let back_id = standing_stop_id(&nowhere_ring, "settings-deep-back")
            .expect("the stop behind the duplicate answers");
        assert!(std::rc::Rc::ptr_eq(&back_id, &nowhere_ring[0].id));
        let left_id = standing_stop_id(&nowhere_ring, "settings-deep-nowhere")
            .expect("the duplicate left standing answers");
        assert!(std::rc::Rc::ptr_eq(&left_id, &nowhere_ring[1].id));
        // A replace behind standing duplicates
        // reseats its one index alone through the
        // share counts, the head share, a later
        // share and a triple share alike, landing
        // and leaving duplicates with the duplicate
        // seat count exact behind each replace and
        // no refresh whole over the stops standing,
        // the stale seat a landed duplicate retired
        // standing in the table behind it.
        let entry_state = |stops: &SettingsFocusStops| {
            FOCUS_CACHE.with(|cache| {
                cache
                    .borrow()
                    .iter()
                    .find(|entry| entry.buffer == stops.as_ptr() as usize)
                    .map(|entry| {
                        (
                            entry.version,
                            entry.index.occupied,
                            entry.index.duplicate_seats,
                            entry.index.duplicate_seats > 0,
                        )
                    })
                    .expect("the duplicate cache stands")
            })
        };
        let stop = |id: &str, label: &str| {
            SettingsFocusStop::new(id.into(), label.into(), SettingsAction::Back, None)
        };
        let mut dup_ring = SettingsFocusStops::new(vec![
            stop("settings-deep-dup", "Dup first"),
            stop("settings-deep-dup", "Dup second"),
            stop("settings-deep-other", "Other"),
        ]);
        let dup_id = standing_stop_id(&dup_ring, "settings-deep-dup")
            .expect("the first duplicate answers");
        assert!(std::rc::Rc::ptr_eq(&dup_id, &dup_ring[0].id));
        assert_eq!(entry_state(&dup_ring), (dup_ring.version, 2, 1, true));
        dup_ring.replace(0, stop("settings-deep-third", "Third"));
        let dup_id = standing_stop_id(&dup_ring, "settings-deep-dup")
            .expect("the duplicate left standing answers behind its head");
        assert!(std::rc::Rc::ptr_eq(&dup_id, &dup_ring[1].id));
        assert_eq!(entry_state(&dup_ring), (dup_ring.version, 3, 0, false));
        dup_ring.replace(2, stop("settings-deep-dup", "Dup third"));
        let dup_id = standing_stop_id(&dup_ring, "settings-deep-dup")
            .expect("the landed duplicate shares its seat");
        assert!(std::rc::Rc::ptr_eq(&dup_id, &dup_ring[1].id));
        assert!(standing_stop_id(&dup_ring, "settings-deep-other").is_none());
        assert_eq!(
            entry_state(&dup_ring),
            (dup_ring.version, 3, 1, true),
            "the retired seat stands stale behind the reseat, no refresh whole"
        );
        dup_ring.replace(2, stop("settings-deep-fourth", "Fourth"));
        let dup_id = standing_stop_id(&dup_ring, "settings-deep-dup")
            .expect("the head duplicate answers behind a later share");
        assert!(std::rc::Rc::ptr_eq(&dup_id, &dup_ring[1].id));
        assert_eq!(entry_state(&dup_ring).2, 0);
        assert!(!entry_state(&dup_ring).3);
        dup_ring.replace(1, stop("settings-deep-dup", "Dup fresh"));
        let dup_id = standing_stop_id(&dup_ring, "settings-deep-dup")
            .expect("the same id under a fresh allocation answers");
        assert!(std::rc::Rc::ptr_eq(&dup_id, &dup_ring[1].id));
        dup_ring.replace(0, stop("settings-deep-dup", "Dup head"));
        let dup_id = standing_stop_id(&dup_ring, "settings-deep-dup")
            .expect("the landed head duplicate answers");
        assert!(std::rc::Rc::ptr_eq(&dup_id, &dup_ring[0].id));
        assert_eq!(entry_state(&dup_ring).2, 1);
        dup_ring.replace(0, stop("settings-deep-fifth", "Fifth"));
        let dup_id = standing_stop_id(&dup_ring, "settings-deep-dup")
            .expect("the duplicate behind the landed head answers");
        assert!(std::rc::Rc::ptr_eq(&dup_id, &dup_ring[1].id));
        assert_eq!(entry_state(&dup_ring).2, 0);
        let mut triple_ring = SettingsFocusStops::new(vec![
            stop("settings-deep-triple", "Triple first"),
            stop("settings-deep-triple", "Triple second"),
            stop("settings-deep-triple", "Triple third"),
        ]);
        let triple_id = standing_stop_id(&triple_ring, "settings-deep-triple")
            .expect("the first triple share answers");
        assert!(std::rc::Rc::ptr_eq(&triple_id, &triple_ring[0].id));
        triple_ring.replace(1, stop("settings-deep-middle", "Middle"));
        let triple_id = standing_stop_id(&triple_ring, "settings-deep-triple")
            .expect("the triple head answers behind its middle share");
        assert!(std::rc::Rc::ptr_eq(&triple_id, &triple_ring[0].id));
        triple_ring.replace(0, stop("settings-deep-head", "Head"));
        let triple_id = standing_stop_id(&triple_ring, "settings-deep-triple")
            .expect("the last triple share answers behind its head");
        assert!(std::rc::Rc::ptr_eq(&triple_id, &triple_ring[2].id));
        assert_eq!(entry_state(&triple_ring).2, 0);
        // A quadruple share reads its next share
        // off the seat list direct behind a middle
        // and a head replace alike, with no scan
        // over the standing slot list whole, and
        // the last share answers whole behind them.
        let mut quad_ring = SettingsFocusStops::new(vec![
            stop("settings-deep-quad", "Quad first"),
            stop("settings-deep-quad", "Quad second"),
            stop("settings-deep-quad", "Quad third"),
            stop("settings-deep-quad", "Quad fourth"),
        ]);
        assert!(standing_stop_id(&quad_ring, "settings-deep-quad").is_some());
        quad_ring.replace(1, stop("settings-deep-middle", "Middle"));
        let quad_id = standing_stop_id(&quad_ring, "settings-deep-quad")
            .expect("the quad head answers behind its middle share");
        assert!(std::rc::Rc::ptr_eq(&quad_id, &quad_ring[0].id));
        quad_ring.replace(0, stop("settings-deep-head", "Head"));
        let quad_id = standing_stop_id(&quad_ring, "settings-deep-quad")
            .expect("the third quad share answers behind its head");
        assert!(std::rc::Rc::ptr_eq(&quad_id, &quad_ring[2].id));
        quad_ring.replace(2, stop("settings-deep-third", "Third"));
        let quad_id = standing_stop_id(&quad_ring, "settings-deep-quad")
            .expect("the last quad share answers whole");
        assert!(std::rc::Rc::ptr_eq(&quad_id, &quad_ring[3].id));
        assert_eq!(entry_state(&quad_ring).2, 0);
        // A replace landing while the cache stands
        // borrowed stands owed beside it instead of
        // leaving its entry under the earlier stamp:
        // a hit naming another literal first reseats
        // that one index and takes the standing
        // stamp there, a nowhere behind that hit
        // probes alone with no whole validation by
        // pointer, and the replaced-in literal
        // answers its standing allocation direct,
        // behind standing duplicates and into the
        // next collection alike.
        let ((), mut borrowed_ring) =
            collect_focus_stops(SettingsFocusStops::default(), None, || {
                register_button_stop("settings-deep-back", || "Back", SettingsAction::Back);
                register_button_stop("settings-deep-search", || "Search", SettingsAction::Back);
            });
        assert!(standing_stop_id(&borrowed_ring, "settings-deep-back").is_some());
        FOCUS_CACHE.with(|cache| {
            let _borrowed = cache.borrow_mut();
            borrowed_ring.replace(0, stop("settings-deep-nowhere", "Nowhere"));
        });
        assert_ne!(
            entry_stamp(&borrowed_ring),
            borrowed_ring.version,
            "the owed maintenance stands beside the borrowed cache"
        );
        let hit_id = standing_stop_id(&borrowed_ring, "settings-deep-search")
            .expect("another literal hits behind the owed reseat");
        assert!(std::rc::Rc::ptr_eq(&hit_id, &borrowed_ring[1].id));
        assert_eq!(
            entry_stamp(&borrowed_ring),
            borrowed_ring.version,
            "the hit reseats the owed index and takes the stamp"
        );
        assert!(
            standing_stop_id(&borrowed_ring, "settings-deep-back").is_none(),
            "a nowhere behind the hit probes alone"
        );
        let nowhere_id = standing_stop_id(&borrowed_ring, "settings-deep-nowhere")
            .expect("the replaced-in literal answers behind the owed reseat");
        assert!(std::rc::Rc::ptr_eq(&nowhere_id, &borrowed_ring[0].id));
        let mut borrowed_dup = SettingsFocusStops::new(vec![
            stop("settings-deep-dup", "Dup first"),
            stop("settings-deep-dup", "Dup second"),
            stop("settings-deep-other", "Other"),
        ]);
        assert!(standing_stop_id(&borrowed_dup, "settings-deep-dup").is_some());
        FOCUS_CACHE.with(|cache| {
            let _borrowed = cache.borrow_mut();
            borrowed_dup.replace(0, stop("settings-deep-third", "Third"));
        });
        let hit_id = standing_stop_id(&borrowed_dup, "settings-deep-other")
            .expect("another literal hits behind the owed duplicate reseat");
        assert!(std::rc::Rc::ptr_eq(&hit_id, &borrowed_dup[2].id));
        assert_eq!(entry_stamp(&borrowed_dup), borrowed_dup.version);
        let dup_id = standing_stop_id(&borrowed_dup, "settings-deep-dup")
            .expect("the duplicate left standing answers behind the owed reseat");
        assert!(std::rc::Rc::ptr_eq(&dup_id, &borrowed_dup[1].id));
        FOCUS_CACHE.with(|cache| {
            let _borrowed = cache.borrow_mut();
            borrowed_ring.replace(1, stop("settings-deep-third", "Third"));
        });
        let borrowed_pairs: Vec<_> = borrowed_ring
            .iter()
            .map(|stop| (stop.id.clone(), stop.label.clone()))
            .collect();
        let ((), borrowed_replay) = collect_focus_stops(borrowed_ring, None, || {
            register_button_stop("settings-deep-nowhere", || "Nowhere", SettingsAction::Back);
            register_button_stop("settings-deep-third", || "Third", SettingsAction::Back);
        });
        for (stop, (id, label)) in borrowed_replay.iter().zip(&borrowed_pairs) {
            assert!(
                std::rc::Rc::ptr_eq(&stop.id, id),
                "the owed reseat shares its id into the collection"
            );
            assert!(
                std::rc::Rc::ptr_eq(&stop.label, label),
                "the owed reseat shares its label into the collection"
            );
        }
        // One hash answers the read and the record
        // behind it: each id seats whole under its
        // own spelling, an id standing nowhere
        // seats none, a fresh seat settles into the
        // standing seat the next collection reads
        // by the generation alone, and an id the
        // paint drops seats none behind the settle,
        // its stale slot standing for reuse.
        let seat_stops = vec![
            SettingsFocusStop::new("alpha".into(), "Alpha".into(), SettingsAction::Back, None),
            SettingsFocusStop::new("beta".into(), "Beta".into(), SettingsAction::Back, None),
            SettingsFocusStop::new("gamma".into(), "Gamma".into(), SettingsAction::Back, None),
        ];
        let mut seat_index = StopIndex::over(&seat_stops);
        assert!(matches!(seat_index.seat("alpha"), Some(Seat::Standing(0))));
        assert!(matches!(seat_index.seat("beta"), Some(Seat::Standing(1))));
        assert!(matches!(seat_index.seat("gamma"), Some(Seat::Standing(2))));
        assert!(seat_index.seat("delta").is_none());
        seat_index.record(seat_stops[1].id.clone(), 0);
        assert!(matches!(seat_index.seat("beta"), Some(Seat::Fresh(0))));
        seat_index.settle();
        assert!(matches!(seat_index.seat("beta"), Some(Seat::Standing(0))));
        assert!(seat_index.seat("alpha").is_none(), "a dropped stop leaves the index");
        // A reseat behind fresh stops admitted
        // beside the standing ones stands whole
        // where neither seat names a fresh stop,
        // the fresh seat standing beside it, and a
        // reseat naming a fresh stop or a seat a
        // fresh stop took leaves the index whole
        // for the caller to refresh instead.
        let fresh_standing = vec![
            stop("settings-deep-one", "One"),
            stop("settings-deep-two", "Two"),
            stop("settings-deep-three", "Three"),
        ];
        let mut fresh_index = StopIndex::over(&fresh_standing);
        fresh_index.record("settings-deep-fresh".into(), 0);
        let mut fresh_stops = fresh_standing.clone();
        fresh_stops[1] = stop("settings-deep-landed", "Landed");
        assert!(
            fresh_index.reseat_standing(1, &fresh_stops),
            "the reseat stands beside the fresh stop"
        );
        assert!(matches!(
            fresh_index.seat("settings-deep-fresh"),
            Some(Seat::Fresh(0))
        ));
        assert!(matches!(
            fresh_index.seat("settings-deep-landed"),
            Some(Seat::Standing(1))
        ));
        assert!(fresh_index.seat("settings-deep-two").is_none());
        let mut fresh_named = fresh_stops.clone();
        fresh_named[2] = stop("settings-deep-fresh", "Fresh named");
        assert!(
            !fresh_index.reseat_standing(2, &fresh_named),
            "a reseat naming the fresh stop refreshes whole instead"
        );
        assert!(matches!(
            fresh_index.seat("settings-deep-three"),
            Some(Seat::Standing(2))
        ));
        // Past the load line a record compacts only
        // where stale seats stand to leave whole:
        // with none standing the table grows direct
        // behind the line, and with stale seats
        // standing the compaction seats the record
        // at the standing capacity instead.
        let load_stops: Vec<_> = (0..6)
            .map(|index| stop(&format!("settings-deep-load-{index}"), "Load"))
            .collect();
        let mut load_index = StopIndex::over(&load_stops);
        assert_eq!(load_index.capacity(), 8);
        assert_eq!(load_index.stale_seats, 0);
        load_index.record("settings-deep-load-new".into(), 0);
        assert_eq!(load_index.capacity(), 16, "no stale seat, the growth stands direct");
        assert_eq!(load_index.stale_seats, 0);
        let mut stale_index = StopIndex::over(&load_stops);
        stale_index.record(load_stops[0].id.clone(), 0);
        stale_index.record(load_stops[1].id.clone(), 1);
        stale_index.settle();
        assert_eq!(stale_index.stale_seats, 4);
        stale_index.record("settings-deep-load-new".into(), 2);
        assert_eq!(stale_index.capacity(), 8, "the stale seats compact at capacity");
        assert_eq!(stale_index.stale_seats, 0);
        assert!(matches!(
            stale_index.seat("settings-deep-load-new"),
            Some(Seat::Fresh(2))
        ));
        // The chunk fold seats an id under one
        // hash however its spelling stands in
        // parts, across a chunk boundary
        // included, tells neighbours apart on
        // their last byte short or past one
        // chunk, and stands still on the same
        // id whole, so an indexed stop and its
        // spelled form probe the one seat.
        assert_eq!(hash_id("settings-deep-12"), hash_id_parts(&["settings-deep", "-", "12"]));
        assert_eq!(hash_id("abcdefghij"), hash_id_parts(&["abc", "defgh", "ij"]));
        assert_eq!(hash_id("abcdefghij"), hash_id_parts(&["abcdefgh", "ij"]));
        assert_ne!(hash_id("stop-0"), hash_id("stop-1"));
        assert_ne!(hash_id("settings-deep-load-0"), hash_id("settings-deep-load-1"));
        assert_eq!(hash_id("settings-deep"), hash_id("settings-deep"));
        // Sequential ids sharing one prefix scatter
        // over the home slots under the final mix
        // instead of gathering where their last
        // digits left the fold's low bits, the
        // privacy rows and the plain stops alike.
        for prefix in ["settings-privacy-", "stop-"] {
            let mut homes = std::collections::HashSet::new();
            for at in 0..96 {
                homes.insert(hash_id(&format!("{prefix}{at}")) & 127);
            }
            assert!(
                homes.len() > 60,
                "sequential {prefix} ids scatter over the home slots"
            );
        }
        // A replace naming the id standing there
        // reseats that seat alone, behind
        // duplicates sharing it included, the
        // seat taking the fresh allocation where
        // the replaced index names it first.
        let mut same_stops = vec![
            stop("settings-deep-same", "Same"),
            stop("settings-deep-same", "Same again"),
            stop("settings-deep-other", "Other"),
        ];
        let mut same_index = StopIndex::over(&same_stops);
        same_stops[1] = stop("settings-deep-same", "Same relabelled");
        assert!(same_index.reseat_standing(1, &same_stops));
        assert!(matches!(
            same_index.seat("settings-deep-same"),
            Some(Seat::Standing(0))
        ));
        same_stops[0] = stop("settings-deep-same", "Same head");
        assert!(same_index.reseat_standing(0, &same_stops));
        assert!(matches!(
            same_index.seat("settings-deep-same"),
            Some(Seat::Standing(0))
        ));
        assert_eq!(same_index.duplicate_seats, 1);
        // Owed notes fold where a later note for
        // the same buffer settles them whole: a
        // build note leaves the notes before it
        // beside it, a same-index replace chain
        // folds under the stamp it replaced, a
        // note already standing stands once, and
        // the cap evicts the oldest buffer whole
        // past sixteen owing at once.
        let owed_len = || PENDING_MAINTAINS.with(|cell| cell.borrow().len());
        assert_eq!(owed_len(), 0, "no owed note stands ahead of the fold");
        queue_pending_maintain(usize::MAX - 1, 11, 3, Some((1, 10)));
        queue_pending_maintain(usize::MAX - 1, 12, 3, Some((1, 11)));
        queue_pending_maintain(usize::MAX - 1, 12, 3, Some((1, 11)));
        assert_eq!(owed_len(), 1, "the same-index chain folds to one note");
        let folded = take_pending_maintains(usize::MAX - 1);
        assert_eq!(folded.len(), 1);
        assert_eq!(folded[0].version, 12);
        assert_eq!(folded[0].replaced, Some((1, 10)));
        queue_pending_maintain(usize::MAX - 1, 13, 3, Some((0, 12)));
        queue_pending_maintain(usize::MAX - 2, 21, 2, Some((0, 20)));
        queue_pending_maintain(usize::MAX - 1, 14, 4, None);
        assert_eq!(owed_len(), 2, "the build note settles its buffer notes whole");
        assert_eq!(take_pending_maintains(usize::MAX - 1)[0].replaced, None);
        discard_pending_maintains(usize::MAX - 2);
        for buffer in 0..20usize {
            queue_pending_maintain(usize::MAX - 100 - buffer, 100 + buffer as u64, 1, None);
        }
        assert_eq!(owed_len(), PENDING_MAINTAIN_MAX);
        assert!(
            take_pending_maintains(usize::MAX - 100).is_empty(),
            "the oldest owed buffer leaves whole past the cap"
        );
        // A discard, a take and a build settle
        // compact the standing list direct in
        // place, so its capacity stands whole
        // behind each instead of a taken list
        // reallocating where the notes left
        // standing land.
        let owed_capacity = || PENDING_MAINTAINS.with(|cell| cell.borrow().capacity());
        let standing_capacity = owed_capacity();
        assert!(standing_capacity >= PENDING_MAINTAIN_MAX);
        discard_pending_maintains(usize::MAX - 110);
        assert_eq!(owed_capacity(), standing_capacity, "the discard keeps the capacity");
        assert_eq!(take_pending_maintains(usize::MAX - 111).len(), 1);
        assert_eq!(owed_capacity(), standing_capacity, "the take keeps the capacity");
        queue_pending_maintain(usize::MAX - 112, 999, 1, None);
        assert_eq!(
            owed_capacity(),
            standing_capacity,
            "the build settle keeps the capacity"
        );
        // Interleaved notes take and leave
        // direct in their standing order: the
        // notes one buffer owes land in the
        // taken list in the order they queued
        // behind another buffer's notes, and
        // the notes left standing keep theirs
        // behind the take and a discard alike.
        queue_pending_maintain(usize::MAX - 201, 31, 3, Some((0, 30)));
        queue_pending_maintain(usize::MAX - 202, 41, 2, Some((0, 40)));
        queue_pending_maintain(usize::MAX - 201, 33, 3, Some((1, 32)));
        queue_pending_maintain(usize::MAX - 203, 51, 1, Some((0, 50)));
        queue_pending_maintain(usize::MAX - 202, 43, 2, Some((1, 42)));
        let interleaved = take_pending_maintains(usize::MAX - 201);
        assert_eq!(interleaved.len(), 2, "both interleaved notes take whole");
        assert_eq!(interleaved[0].version, 31, "the earlier note takes first");
        assert_eq!(interleaved[1].version, 33, "the later note takes behind it");
        discard_pending_maintains(usize::MAX - 203);
        assert_eq!(
            take_pending_maintains(usize::MAX - 203).len(),
            0,
            "the discarded note leaves whole"
        );
        let standing = take_pending_maintains(usize::MAX - 202);
        assert_eq!(standing.len(), 2, "the standing notes keep whole");
        assert_eq!(standing[0].version, 41, "the standing order holds first");
        assert_eq!(standing[1].version, 43, "the standing order holds behind it");
        PENDING_MAINTAINS.with(|cell| cell.borrow_mut().clear());
        // A take stages its notes in the one
        // compaction walk instead of counting
        // them ahead of it: a take naming no
        // standing note leaves the standing
        // notes put and allocates nothing, a
        // take at the cap stages every note
        // standing and lands them in their order
        // in a list at their count or wider
        // behind a retained buffer, and a take
        // behind it names nothing standing.
        queue_pending_maintain(usize::MAX - 301, 61, 1, None);
        let absent = take_pending_maintains(usize::MAX - 302);
        assert!(absent.is_empty(), "a take naming no note takes nothing");
        assert_eq!(absent.capacity(), 0, "a take naming no note allocates nothing");
        assert_eq!(owed_len(), 1, "the standing note stays put behind it");
        assert_eq!(
            take_pending_maintains(usize::MAX - 301).len(),
            1,
            "the standing note takes whole behind it"
        );
        for version in 1..=PENDING_MAINTAIN_MAX as u64 {
            queue_pending_maintain(
                usize::MAX - 303,
                version,
                1,
                Some((version as usize, version - 1)),
            );
        }
        assert_eq!(owed_len(), PENDING_MAINTAIN_MAX, "the cap stages whole");
        let capped = take_pending_maintains(usize::MAX - 303);
        assert_eq!(capped.len(), PENDING_MAINTAIN_MAX, "every capped note takes");
        assert!(
            capped.capacity() >= PENDING_MAINTAIN_MAX,
            "the taken list stands at its count or wider"
        );
        for (at, note) in capped.iter().enumerate() {
            assert_eq!(
                note.version,
                at as u64 + 1,
                "the capped notes land in their order"
            );
        }
        assert_eq!(owed_len(), 0, "no capped note stands behind the take");
        assert!(
            take_pending_maintains(usize::MAX - 303).is_empty(),
            "a take behind the cap take names nothing"
        );
        // The buffer a drain emptied stands
        // back beside the cache, so the next
        // take naming standing notes lands in
        // that same buffer at its standing
        // capacity instead of allocating fresh.
        let capped_ptr = capped.as_ptr();
        let capped_capacity = capped.capacity();
        let mut capped = capped;
        capped.clear();
        PENDING_TAKEN_SPARE.with(|cell| *cell.borrow_mut() = capped);
        queue_pending_maintain(usize::MAX - 304, 71, 1, None);
        let reused = take_pending_maintains(usize::MAX - 304);
        assert_eq!(reused.len(), 1, "the standing note takes whole");
        assert_eq!(reused[0].version, 71, "the reused buffer names it");
        assert!(
            std::ptr::eq(reused.as_ptr(), capped_ptr),
            "the take lands in the buffer stood back"
        );
        assert_eq!(
            reused.capacity(),
            capped_capacity,
            "the reused buffer keeps its capacity"
        );
        assert_eq!(owed_len(), 0, "no note stands behind the reuse");
        // The drain itself stands its emptied
        // buffer back beside the cache whole:
        // a build note settles its entry and
        // leaves the buffer empty at its paid
        // capacity, an empty drain leaves that
        // spare put, chained replace notes
        // settle in their order behind a wider
        // buffer, a narrower drain behind it
        // lands in that same wider buffer and
        // stands it back at its standing
        // capacity, and a note chained on no
        // standing stamp or naming the standing
        // stamp drops whole with the entry and
        // the spare standing put behind it.
        PENDING_TAKEN_SPARE.with(|cell| *cell.borrow_mut() = Vec::new());
        let drain_stops = vec![
            stop("settings-deep-drain-a", "Drain A"),
            stop("settings-deep-drain-b", "Drain B"),
        ];
        let mut drain_entry = FocusCache {
            buffer: usize::MAX - 305,
            len: drain_stops.len(),
            version: 80,
            spare: None,
            index: StopIndex::over(&drain_stops),
        };
        let spare_state = || {
            PENDING_TAKEN_SPARE.with(|cell| {
                let spare = cell.borrow();
                (spare.as_ptr(), spare.capacity(), spare.len())
            })
        };
        queue_pending_maintain(usize::MAX - 305, 81, 2, None);
        drain_pending_maintains(&mut drain_entry, &drain_stops, 81);
        assert_eq!(drain_entry.version, 81, "the build note settles its entry");
        assert_eq!(drain_entry.len, 2, "the settled entry names its length");
        assert_eq!(owed_len(), 0, "no note stands behind the drain");
        let (drain_ptr, drain_capacity, drain_len) = spare_state();
        assert!(drain_capacity >= 1, "the drain stands its buffer back");
        assert_eq!(drain_len, 0, "the stood back buffer stands empty");
        drain_pending_maintains(&mut drain_entry, &drain_stops, 81);
        assert_eq!(drain_entry.version, 81, "an empty drain settles nothing");
        assert_eq!(
            spare_state(),
            (drain_ptr, drain_capacity, 0),
            "an empty drain leaves the spare put"
        );
        queue_pending_maintain(usize::MAX - 305, 82, 2, Some((0, 81)));
        queue_pending_maintain(usize::MAX - 305, 83, 2, Some((1, 82)));
        queue_pending_maintain(usize::MAX - 305, 84, 2, Some((0, 83)));
        assert_eq!(owed_len(), 3, "the chained notes stand whole");
        drain_pending_maintains(&mut drain_entry, &drain_stops, 84);
        assert_eq!(drain_entry.version, 84, "the chained drain settles in order");
        assert_eq!(owed_len(), 0, "no chained note stands behind the drain");
        let (wide_ptr, wide_capacity, wide_len) = spare_state();
        assert!(wide_capacity >= 3, "the wider drain stands its buffer back");
        assert_eq!(wide_len, 0, "the wider buffer stands empty behind it");
        queue_pending_maintain(usize::MAX - 305, 85, 2, None);
        drain_pending_maintains(&mut drain_entry, &drain_stops, 85);
        assert_eq!(drain_entry.version, 85, "the narrower drain settles whole");
        assert_eq!(
            spare_state(),
            (wide_ptr, wide_capacity, 0),
            "the narrower drain stands the wider buffer back"
        );
        queue_pending_maintain(usize::MAX - 305, 90, 2, Some((0, 999)));
        drain_pending_maintains(&mut drain_entry, &drain_stops, 85);
        assert_eq!(drain_entry.version, 85, "an unchained note settles nothing");
        assert_eq!(owed_len(), 0, "the unchained note drops whole");
        assert_eq!(
            spare_state(),
            (wide_ptr, wide_capacity, 0),
            "the unchained drain stands the wider buffer back"
        );
        queue_pending_maintain(usize::MAX - 305, 85, 2, None);
        drain_pending_maintains(&mut drain_entry, &drain_stops, 85);
        assert_eq!(drain_entry.version, 85, "the standing stamp settles nothing");
        assert_eq!(owed_len(), 0, "the standing stamp note drops whole");
        assert_eq!(
            spare_state(),
            (wide_ptr, wide_capacity, 0),
            "the standing stamp drain leaves the spare put"
        );
        PENDING_TAKEN_SPARE.with(|cell| *cell.borrow_mut() = Vec::new());
        // The cap drops the oldest owed note off
        // the front of the deque with no note
        // behind it shifting and its capacity
        // standing whole: interleaved notes for
        // one buffer standing behind three
        // evictions take in their queued order, a
        // discard and a build settle compact the
        // deque behind its moved front, the
        // evicted buffers take nothing, and the
        // notes left standing keep whole behind
        // them all.
        for offset in 0..PENDING_MAINTAIN_MAX {
            queue_pending_maintain(usize::MAX - 400 - offset, 100 + offset as u64, 1, None);
        }
        assert_eq!(owed_len(), PENDING_MAINTAIN_MAX, "the cap stands whole");
        let eviction_capacity = owed_capacity();
        queue_pending_maintain(usize::MAX - 405, 205, 1, Some((1, 105)));
        queue_pending_maintain(usize::MAX - 416, 116, 1, None);
        queue_pending_maintain(usize::MAX - 405, 305, 1, Some((2, 205)));
        assert_eq!(owed_len(), PENDING_MAINTAIN_MAX, "the evictions hold the cap");
        assert_eq!(
            owed_capacity(),
            eviction_capacity,
            "the evictions keep the capacity"
        );
        discard_pending_maintains(usize::MAX - 404);
        let wrapped = take_pending_maintains(usize::MAX - 405);
        assert_eq!(wrapped.len(), 3, "the interleaved notes take whole");
        assert_eq!(wrapped[0].version, 105, "the first interleaved note takes first");
        assert_eq!(wrapped[1].version, 205, "the second interleaved note takes behind it");
        assert_eq!(wrapped[2].version, 305, "the third interleaved note takes last");
        for offset in 0..3 {
            assert!(
                take_pending_maintains(usize::MAX - 400 - offset).is_empty(),
                "the evicted buffer takes nothing"
            );
        }
        assert_eq!(
            take_pending_maintains(usize::MAX - 403)[0].version,
            103,
            "the oldest standing note keeps whole"
        );
        assert_eq!(
            take_pending_maintains(usize::MAX - 416)[0].version,
            116,
            "the note behind the evictions keeps whole"
        );
        queue_pending_maintain(usize::MAX - 406, 999, 1, None);
        let settled = take_pending_maintains(usize::MAX - 406);
        assert_eq!(settled.len(), 1, "the build note stands once behind the front");
        assert_eq!(settled[0].version, 999, "the build note settles its buffer whole");
        for offset in 7..PENDING_MAINTAIN_MAX {
            let standing = take_pending_maintains(usize::MAX - 400 - offset);
            assert_eq!(standing.len(), 1, "the standing note keeps whole");
            assert_eq!(
                standing[0].version,
                100 + offset as u64,
                "the standing note names its stamp"
            );
        }
        assert_eq!(owed_len(), 0, "no note stands behind the evictions");
        assert_eq!(
            owed_capacity(),
            eviction_capacity,
            "the deque keeps its capacity whole"
        );
        // Page after page of new ids at one page
        // size reuses and compacts the stale seats
        // the settles dropped instead of growing
        // the table past the capacity the page
        // sized, and each page still shares whole
        // on its replay.
        let mut churn = SettingsFocusStops::default();
        let mut churn_capacity = 0;
        for page in 0..12 {
            let paint_page = || {
                for index in 0..40 {
                    register_indexed_button_stop(
                        &format!("page{page}"),
                        index,
                        || "Seat",
                        SettingsAction::Back,
                    );
                }
            };
            let ((), stops) = collect_focus_stops(churn, None, paint_page);
            assert_eq!(stops.len(), 40);
            assert_eq!(&*stops[0].id, format!("page{page}-0"));
            let capacity = FOCUS_CACHE.with(|cache| {
                cache
                    .borrow()
                    .iter()
                    .find(|entry| entry.buffer == stops.as_ptr() as usize)
                    .map(|entry| entry.index.capacity())
                    .expect("the churn cache stands")
            });
            if page == 1 {
                churn_capacity = capacity;
            }
            if page >= 1 {
                assert_eq!(capacity, churn_capacity, "stale seats grow no table");
            }
            churn = stops;
        }
        // A duplicate naming the admitted words
        // shares the wide joined wording by
        // refcount, a wide indexed prefix included,
        // joining and formatting nothing whole
        // behind the guard.
        let wide_prefix = "w".repeat(160);
        let (wording, wide_stops) = collect_focus_stops(SettingsFocusStops::default(), None, || {
            register_indexed_joined_button_stop(
                &wide_prefix,
                3,
                &[wide_name.as_str(), ": ", "Block"],
                SettingsAction::Back,
            )
        });
        assert_eq!(&*wide_stops[0].id, format!("{wide_prefix}-3"));
        let (duplicate_wording, duplicate_stops) = collect_focus_stops(wide_stops, None, || {
            let first = register_indexed_joined_button_stop(
                &wide_prefix,
                3,
                &[wide_name.as_str(), ": ", "Block"],
                SettingsAction::Back,
            );
            let duplicate = register_indexed_joined_button_stop(
                &wide_prefix,
                3,
                &[wide_name.as_str(), ": ", "Block"],
                SettingsAction::Back,
            );
            (first, duplicate)
        });
        assert_eq!(duplicate_stops.len(), 1, "the wide duplicate admits once");
        assert!(
            std::ptr::eq(wording.as_ptr(), duplicate_wording.0.as_ptr()),
            "the replay shares the wide wording"
        );
        assert!(
            std::ptr::eq(duplicate_wording.0.as_ptr(), duplicate_wording.1.as_ptr()),
            "the duplicate shares the wide wording"
        );
        // The fresh buffer and the index stand shared
        // across collections per surface, and the joined
        // wording shares the standing label's shared
        // form by refcount on a replay: the buffer a
        // collection returns answers as the fresh
        // buffer two collections on, the spare index
        // keeps the capacity the long run sized, and
        // a long joined name's wording pointer stands
        // whole across the replay.
        let long_name = "Ana Maria ".repeat(8);
        let paint_long = || {
            for index in 0..40 {
                register_indexed_button_stop("seat", index, || "Seat", SettingsAction::Back);
            }
            register_joined_button_stop(
                "person-long",
                &[long_name.as_str(), ": ", "Block"],
                SettingsAction::Back,
            )
        };
        let (first_wording, buffer_first) =
            collect_focus_stops(SettingsFocusStops::default(), None, paint_long);
        assert_eq!(buffer_first.len(), 41);
        assert!(buffer_first[0].word.is_none(), "an unstamped stop converts nothing");
        assert!(std::ptr::eq(
            first_wording.as_ptr(),
            buffer_first[40].word.as_ref().expect("the stamped row").as_ptr()
        ));
        let buffer_ptr = buffer_first.as_ptr();
        let (replay_wording, buffer_replay) = collect_focus_stops(buffer_first, None, paint_long);
        assert!(
            std::ptr::eq(first_wording.as_ptr(), replay_wording.as_ptr()),
            "the replay shares the joined wording by refcount"
        );
        let ((), buffer_again) = collect_focus_stops(buffer_replay, None, || {
            let _ = paint_long();
        });
        assert_eq!(buffer_again.len(), 41);
        assert!(
            std::ptr::eq(buffer_ptr, buffer_again.as_ptr()),
            "the fresh buffer stands shared across collections"
        );
        let spare_capacity = FOCUS_CACHE.with(|cache| {
            cache
                .borrow()
                .iter()
                .find(|entry| entry.buffer == buffer_again.as_ptr() as usize)
                .map(|entry| {
                    (
                        entry.spare.as_ref().map_or(0, Vec::capacity),
                        entry.spare.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
                        entry.index.capacity(),
                    )
                })
        });
        let (spare_buffer, spare_ptr, spare_index) = spare_capacity.expect("the spare stands");
        assert!(spare_buffer >= 41, "the spare fresh buffer keeps its capacity");
        assert!(spare_index >= 41, "the spare index keeps its capacity");
        // An About collection standing between two
        // settings collections leaves the largest
        // settings buffer and index whole: the next
        // settings collection paints into that spare
        // at its standing capacity and grows neither.
        let paint_about = || {
            register_button_stop("about-field", || "About", SettingsAction::Back);
            register_button_stop("about-close", || "Close", SettingsAction::Back);
            register_button_stop("about-save", || "Save", SettingsAction::Back);
        };
        let ((), about_first) =
            collect_focus_stops(SettingsFocusStops::default(), None, paint_about);
        let ((), mut about_replay) = collect_focus_stops(about_first, None, paint_about);
        assert_eq!(about_replay.len(), 3);
        let ((), buffer_through_about) = collect_focus_stops(buffer_again, None, || {
            let _ = paint_long();
        });
        assert_eq!(buffer_through_about.len(), 41);
        assert!(
            std::ptr::eq(spare_ptr, buffer_through_about.as_ptr()),
            "the largest settings buffer stands through About"
        );
        assert_eq!(
            buffer_through_about.capacity(),
            spare_buffer,
            "the next settings collection grows no buffer"
        );
        // The About dialog cleared while it stood
        // closed and reopened behind the settings
        // page takes its own spare back whole, the
        // buffer alone keying the cache where its
        // cleared length names no seated length,
        // and the largest settings spare stands
        // through the clear and the reopen alike:
        // the next settings collection paints into
        // that spare at its standing capacity and
        // grows neither buffer nor index.
        let spare_of = |buffer: *const SettingsFocusStop| {
            FOCUS_CACHE.with(|cache| {
                cache
                    .borrow()
                    .iter()
                    .find(|entry| entry.buffer == buffer as usize)
                    .map(|entry| {
                        (
                            entry.spare.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
                            entry.spare.as_ref().map_or(0, Vec::capacity),
                            entry.index.capacity(),
                        )
                    })
                    .expect("the surface cache stands")
            })
        };
        let (about_spare_ptr, _, _) = spare_of(about_replay.as_ptr());
        let (settings_spare_ptr, settings_spare_buffer, settings_spare_index) =
            spare_of(buffer_through_about.as_ptr());
        about_replay.clear();
        let ((), about_reopened) = collect_focus_stops(about_replay, None, paint_about);
        assert_eq!(about_reopened.len(), 3);
        assert!(
            std::ptr::eq(about_spare_ptr, about_reopened.as_ptr()),
            "the reopened About paints into its standing spare"
        );
        let ((), buffer_through_reopen) = collect_focus_stops(buffer_through_about, None, || {
            let _ = paint_long();
        });
        assert_eq!(buffer_through_reopen.len(), 41);
        assert!(
            std::ptr::eq(settings_spare_ptr, buffer_through_reopen.as_ptr()),
            "the largest settings buffer stands through the About clear and reopen"
        );
        assert_eq!(
            buffer_through_reopen.capacity(),
            settings_spare_buffer,
            "the settings collection behind the reopen grows no buffer"
        );
        assert_eq!(
            spare_of(buffer_through_reopen.as_ptr()).2,
            settings_spare_index,
            "the settings collection behind the reopen grows no index"
        );
        // A row that stops stamping its stop drops
        // the standing wording whole on that
        // transition, and the row stamping it again
        // builds the wording once there.
        let long_label = format!("{long_name}: Block");
        let ((), unstamped) = collect_focus_stops(buffer_through_reopen, None, || {
            register_button_stop("person-long", || long_label.as_str(), SettingsAction::Back);
        });
        assert_eq!(unstamped.len(), 1);
        assert!(unstamped[0].word.is_none(), "a stop no row stamps carries no wording");
        let (restamped_wording, restamped) = collect_focus_stops(unstamped, None, || {
            register_joined_button_stop(
                "person-long",
                &[long_name.as_str(), ": ", "Block"],
                SettingsAction::Back,
            )
        });
        assert_eq!(&*restamped_wording, long_label.as_str());
        assert!(std::ptr::eq(
            restamped_wording.as_ptr(),
            restamped[0].word.as_ref().expect("the stamped row").as_ptr()
        ));
        let group = SettingsFocusStop::new(
            "group".into(),
            "Group".into(),
            SettingsAction::Back,
            Some(SegmentFocus::new(
                &[
                    SettingsAction::Back,
                    SettingsAction::ClearSearch,
                    SettingsAction::EditSpellPersonal,
                ],
                2,
            )),
        );
        assert_eq!(
            group.segment.as_ref().expect("group").actions(),
            [
                SettingsAction::Back,
                SettingsAction::ClearSearch,
                SettingsAction::EditSpellPersonal
            ]
            .as_slice(),
            "the inline seats read back in painted order"
        );
        assert_eq!(group.arrow_action("right"), Some(SettingsAction::Back), "wraps");
        assert_eq!(group.arrow_action("left"), Some(SettingsAction::ClearSearch));
    }

    #[test]
    fn radius_slider_steps_presets_and_reset() {
        let mut state = SettingsDeepState::default();
        assert_eq!(state.radius_slider.value, 1.0);
        assert!(state.apply(SettingsAction::RadiusStep(1)));
        assert!((state.radius_slider.value - 1.05).abs() < 0.001);
        assert!(state.apply(SettingsAction::RadiusPreset(200)));
        assert_eq!(state.radius_slider.value, RADIUS_MAX);
        assert!(state.apply(SettingsAction::RadiusStep(1)));
        assert_eq!(state.radius_slider.value, RADIUS_MAX, "clamped at the ceiling");
        state.custom_theme_enabled = true;
        state.accent = AccentChoice::Pink;
        assert!(state.apply(SettingsAction::ResetCustomTheme));
        assert!(!state.custom_theme_enabled);
        assert_eq!(state.accent, AccentChoice::Green);
        assert_eq!(state.radius_slider.value, 1.0);
    }

    #[test]
    fn gradient_stop_hex_parses_only_full_colors() {
        assert_eq!(parse_hex_stop("#7C3AED"), Some(0x7c_3aed));
        assert_eq!(parse_hex_stop("db2777"), Some(0xdb_2777));
        assert_eq!(parse_hex_stop(" #00FF00 "), Some(0x00_ff00));
        for bad in ["", "#", "#12345", "#1234567", "#GGGGGG", "red", "#12 456"] {
            assert_eq!(parse_hex_stop(bad), None, "{bad} must refuse");
        }
        let editor = GradientEditorState::open(true, 0x7c_3aed);
        assert_eq!(editor.draft, "#7C3AED");
        assert_eq!(editor.parsed(), Some(0x7c_3aed));
    }

    #[test]
    fn wallpaper_keys_round_trip_and_unknown_rests_native() {
        for choice in WallpaperChoice::ALL.into_iter().chain([WallpaperChoice::Photo]) {
            assert_eq!(WallpaperChoice::from_key(choice.key()), choice);
        }
        assert_eq!(WallpaperChoice::from_key("bogus"), WallpaperChoice::Default);
        assert_eq!(WallpaperChoice::from_key(""), WallpaperChoice::Default);
    }

    #[test]
    fn chat_preview_wears_the_portrait_rungs_on_the_mobile_ground() {
        // Desktop dark keeps its table exactly: the preview
        // bubble is the desktop raised rung.
        let desktop = Theme::dark();
        assert_eq!(preview_theme(desktop).colors, desktop.colors);
        assert_eq!(preview_theme(desktop).colors.bubble_in.hex, 0x24_2626);
        // A dark theme whose panel stands on the mobile
        // ground is a portrait surface: the preview derives
        // the same rungs the conversation paints there, so
        // the incoming bubble cannot lag on the desktop tone
        // even if the caller grounded only the panel.
        let mut grounded = Theme::dark();
        grounded.colors.bg_panel = grounded.colors.bg_mobile_ground;
        let portrait = preview_theme(grounded);
        assert_eq!(portrait.colors.bg_chat.hex, 0x0b_1014);
        assert_eq!(portrait.colors.bg_panel_alt.hex, 0x1a_1f22);
        assert_eq!(portrait.colors.bg_search.hex, 0x24_282c);
        assert_eq!(portrait.colors.bubble_in.hex, 0x1a_1f22);
        assert_eq!(portrait.colors.bubble_in, portrait.colors.bg_panel_alt);
        // The wallpaper grounds follow the same rungs.
        assert_eq!(WallpaperChoice::Default.ground(portrait).hex, 0x0b_1014);
        assert_eq!(WallpaperChoice::SolidPanel.ground(portrait).hex, 0x0b_1014);
        assert_eq!(WallpaperChoice::SolidRaised.ground(portrait).hex, 0x1a_1f22);
        // Idempotent: the shell already hands the full
        // portrait overlay, and re-deriving steps nowhere.
        assert_eq!(preview_theme(portrait).colors, portrait.colors);
        // Light never moves, portrait ground or not: its
        // panel and mobile ground are the same white and the
        // chat cream and white bubble stand in every shape.
        let light = Theme::light();
        assert_eq!(preview_theme(light).colors, light.colors);
        assert_eq!(preview_theme(light).colors.bubble_in.hex, 0xff_ffff);
        assert_eq!(preview_theme(light).colors.bg_chat.hex, 0xf5_f1eb);
    }

    #[test]
    fn accent_pick_clears_the_gradient() {
        let mut state = SettingsDeepState { gradient_enabled: true, ..Default::default() };
        assert!(state.apply(SettingsAction::SetAccent(AccentChoice::Blue)));
        assert_eq!(state.accent, AccentChoice::Blue);
        assert!(!state.gradient_enabled);
        // Green is the scheme accent untouched, both schemes.
        for scheme in [Scheme::Dark, Scheme::Light] {
            let theme = Theme::for_scheme(scheme);
            assert_eq!(AccentChoice::Green.color(theme), theme.colors.accent);
            assert_ne!(AccentChoice::Blue.color(theme), theme.colors.accent);
        }
    }

    #[test]
    fn app_lock_setup_counts_digits_and_never_flips_directly() {
        let mut state = SettingsDeepState::default();
        assert!(state.apply(SettingsAction::Toggle(SettingToggle::AppLockEnabled)));
        assert!(!state.app_lock_enabled, "the switch starts setup, it does not flip");
        assert_eq!(state.app_lock_stage, AppLockStage::Create);
        for digit in [1, 2, 3] {
            assert!(state.apply(SettingsAction::PinDigit(digit)));
        }
        assert!(state.apply(SettingsAction::PinContinue));
        assert_eq!(state.app_lock_stage, AppLockStage::Create, "too short to continue");
        assert!(state.apply(SettingsAction::PinDigit(4)));
        assert!(state.apply(SettingsAction::PinContinue));
        assert_eq!(state.app_lock_stage, AppLockStage::Confirm);
        assert_eq!(state.pin_len, 0);
        for digit in [1, 2, 3, 4] {
            state.apply(SettingsAction::PinDigit(digit));
        }
        assert!(state.apply(SettingsAction::PinContinue));
        assert!(!state.app_lock_enabled, "confirm settles with the caller who holds the entry");
        assert_eq!(state.app_lock_stage, AppLockStage::Confirm);
        // The caller verified and flipped the standing
        // state; turning off goes through its own prompt.
        state.app_lock_enabled = true;
        state.app_lock_stage = AppLockStage::Idle;
        assert!(state.apply(SettingsAction::Toggle(SettingToggle::AppLockEnabled)));
        assert_eq!(state.app_lock_stage, AppLockStage::Disable);
        assert!(state.app_lock_enabled);
        assert!(state.apply(SettingsAction::CancelAppLockSetup));
        assert_eq!(state.app_lock_stage, AppLockStage::Idle);
        assert!(state.app_lock_enabled, "cancel keeps the standing state");
    }

    #[test]
    fn chats_page_matches_the_egui_anatomy() {
        // The egui Chat panel whole: header reads Chat,
        // Display holds theme then doodle, Chat settings
        // holds spell, replace, enter, autoplay in that
        // order, and no wallpaper, font size, backup or
        // history row stands on the page. The theme set
        // is the egui dialog order, and the wallpaper
        // drills from Appearance, its native home.
        assert_eq!(SettingsPage::Chats.title(), "Chat");
        assert_eq!(SettingsPage::Chats.title_key(), "chats_page.title");
        assert_eq!(ThemeChoice::ALL, [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System]);
        // The theme row opens the chooser dialog, the
        // egui destination; no theme page stands behind
        // it, the ask settles nothing here, and the
        // dialog card is the egui 272 pt content inside
        // its frame, yielding on a narrow window.
        let mut state = SettingsDeepState { page: SettingsPage::Chats, ..Default::default() };
        assert!(!state.apply(SettingsAction::OpenThemeDialog));
        assert_eq!(state.page, SettingsPage::Chats);
        assert_eq!(theme_dialog_width(1440.0), 320.0);
        assert_eq!(theme_dialog_width(320.0), 288.0);
        assert_eq!(SettingsPage::Wallpaper.parent(), Some(SettingsPage::Appearance));
        // The wallpaper swatch grid wraps inside the panel
        // and each label ellipsizes in its tile column, so
        // no choice clips off the page edge.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let wall_start = src.find("fn wallpaper_body").expect("wallpaper body");
        let wall_end =
            wall_start + src[wall_start..].find("fn notifications_body").expect("notifications");
        let wall = &src[wall_start..wall_end];
        assert!(wall.contains(concat!("flex_", "wrap()")), "the swatch grid wraps");
        assert!(wall.contains(concat!("trun", "cate()")), "swatch labels ellipsize");
        // The drilled chat theme page stands the mobile
        // row anatomy under the swatches at the mobile
        // framing, like the Appearance page above it:
        // the doodle switch and the choose a photo row
        // ride the mobile construction behind the mobile
        // gate, and the desktop rows stand beside them.
        assert!(wall.contains("mobile_panel(theme)"), "wallpaper mobile gate stands");
        assert!(wall.contains("mobile_chat_row("), "wallpaper mobile rows stand");
        assert!(
            wall.contains(concat!("Trailing::", "MobileSwitch")),
            "the doodle row carries the mobile switch"
        );
        let doodle_at = wall.find("settings-wallpaper-doodle").expect("doodle row stands");
        let photo_at = wall.find("settings-wallpaper-photo").expect("photo row stands");
        assert!(doodle_at < photo_at, "doodle stands above choose a photo");
        let start = src.find("fn chats_body").expect("chats body");
        let end = start + src[start..].find("fn mobile_chats_body").expect("mobile chats body");
        let body = &src[start..end];
        let order = [
            "settings-chats-theme",
            "settings-chats-doodle",
            "settings-chats-spell",
            "settings-chats-emoticons",
            "settings-chats-enter",
            "settings-chats-autoplay",
        ];
        let positions: Vec<usize> =
            order.iter().map(|id| body.find(id).expect("row stands")).collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "egui row order");
        assert!(body.contains("OpenThemeDialog"), "the theme row opens the dialog");
        for gone in [
            concat!("settings-chats-", "wallpaper"),
            concat!("settings-chats-", "font-size"),
            concat!("settings-chats-", "backup"),
            concat!("settings-chats-", "history"),
            concat!("chats_page.", "keep_archived"),
        ] {
            assert!(!body.contains(gone), "{gone} stays off the Chat panel");
        }
        // The mobile body stands the frozen frame
        // row set whole, in frame order, behind
        // the mobile construction gate.
        assert!(body.contains("mobile_panel(theme)"), "mobile gate stands");
        let mstart = src.find("fn mobile_chats_body").expect("mobile chats body");
        let mend = mstart
            + src[mstart..]
                .find("fn mobile_section_label")
                .expect("mobile section label");
        let mobile = &src[mstart..mend];
        let mobile_order = [
            "settings-chats-enter",
            "settings-chats-media-visibility",
            "settings-chats-font-size",
            "settings-chats-default-reactions",
            "settings-chats-voice-transcripts",
            "settings-chats-sticker-suggestions",
            "settings-chats-keep-archived",
            "settings-chats-backup",
            "settings-chats-transfer",
            "settings-chats-history",
        ];
        let positions: Vec<usize> = mobile_order
            .iter()
            .map(|id| mobile.find(id).expect("mobile row stands"))
            .collect();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "frozen mobile row order"
        );
        for kind in ChatDoorKind::ALL {
            let page = SettingsPage::ChatDoor(kind);
            assert_eq!(page.parent(), Some(SettingsPage::Chats));
            assert_eq!(page.title(), kind.title());
        }
        assert_eq!(SettingsPage::FontSize.parent(), Some(SettingsPage::Chats));
        let mut font_state =
            SettingsDeepState { page: SettingsPage::FontSize, ..Default::default() };
        assert!(font_state.apply(SettingsAction::SetFontSize(FontSizeChoice::Small)));
        assert_eq!(font_state.font_size, FontSizeChoice::Small);
        assert!(font_state.apply(SettingsAction::Back));
        assert_eq!(font_state.page, SettingsPage::Chats);
        // The root subtitle is the egui panel line, and
        // wallpaper no longer matches the Chats root row.
        let chats_root = &ROOT_ROWS[2];
        assert_eq!(chats_root.subtitle, "Theme, chat settings");
        assert!(!root_entry_matches(chats_root, "chats wallpaper", Locale::En));
    }

    #[test]
    fn notifications_page_matches_the_egui_anatomy() {
        // The egui page whole: four category rows in
        // Messages, Groups, Status, Calls order drilling
        // into one-switch pages, preview before sound
        // before outgoing sound, and no master switch or
        // section label above them. The defaults are the
        // egui defaults, status and preview resting off.
        let titles: Vec<&str> = NotifyCategory::ALL.iter().map(|kind| kind.title()).collect();
        assert_eq!(titles, ["Messages", "Groups", "Status", "Calls"]);
        let state = SettingsDeepState::default();
        assert!(state.notify_messages && state.notify_groups && state.notify_calls);
        assert!(!state.notify_status && !state.notification_preview && !state.outgoing_sound);
        assert!(state.notification_sound);
        for kind in NotifyCategory::ALL {
            let page = SettingsPage::NotificationCategory(kind);
            assert_eq!(page.parent(), Some(SettingsPage::Notifications));
            assert_eq!(page.title(), kind.title());
            assert_eq!(page.title_key(), kind.title_key());
        }
        // Drilling in and back lands on the home page,
        // and the category switch flips only its own
        // category.
        let mut state = SettingsDeepState { page: SettingsPage::Notifications, ..state };
        let status_page = SettingsPage::NotificationCategory(NotifyCategory::Status);
        assert!(state.apply(SettingsAction::OpenPage(status_page)));
        assert!(state.apply(SettingsAction::Toggle(NotifyCategory::Status.toggle())));
        assert!(state.notify_status);
        assert!(state.notify_messages && state.notify_groups && state.notify_calls);
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Notifications);
        // The home body paints no invented chrome and
        // keeps the egui switch order; the sound switch
        // stands once, on the home page only.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let home_start = src.find("fn notifications_body").expect("home body");
        let home_end = home_start
            + src[home_start..].find("fn notification_category_body").expect("category body");
        let home = &src[home_start..home_end];
        assert!(!home.contains(concat!("notifications", ".notify_about")));
        assert!(!home.contains(concat!("notifications", ".sound_preview")));
        assert!(!home.contains(concat!("notifications", ".show_caption")));
        let order = [
            "settings-notifications-preview",
            "settings-notifications-sound",
            "settings-notifications-outgoing",
            "settings-notifications-test",
        ];
        let positions: Vec<usize> =
            order.iter().map(|id| home.find(id).expect("row stands")).collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "egui row order");
        // The sound switch stands once per page
        // construction, desktop and mobile, and never
        // on a category page.
        assert_eq!(src.matches(concat!("notifications", ".sound\"")).count(), 2);
        // The test row runs an action, it drills nowhere:
        // the egui row paints its title beside the quiet
        // Send button, with no bell seat and no chevron
        // promising a page behind it. Only the category
        // rows above it are nav rows.
        assert!(home.contains(concat!("notifications", ".test_send\"")), "the Send button label");
        assert!(home.contains(concat!("Trailing::", "Button")), "the button trailing");
        assert_eq!(home.matches("nav_row(").count(), 1, "only the category rows drill");
        // The mobile body stands the same row set in
        // the mobile row anatomy behind the mobile
        // panel gate: category rows drill with the
        // state word under the title and no chevron,
        // the three switches ride the mobile switch
        // on the standing toggles, and the test row
        // keeps its Send button. The category page
        // paints its one switch the same way.
        assert!(home.contains("mobile_panel(props.theme)"), "mobile gate stands");
        let mstart = src.find("fn mobile_notifications_body").expect("mobile body");
        let mend = mstart
            + src[mstart..]
                .find("fn notification_category_body")
                .expect("category body");
        let mobile = &src[mstart..mend];
        let mobile_order = [
            "settings-notifications-preview",
            "settings-notifications-sound",
            "settings-notifications-outgoing",
            "settings-notifications-test",
        ];
        let positions: Vec<usize> =
            mobile_order.iter().map(|id| mobile.find(id).expect("mobile row stands")).collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "mobile row order");
        assert!(mobile.contains("mobile_chat_row("), "mobile rows stand");
        assert!(mobile.contains("Trailing::MobileSwitch"), "the mobile switch stands");
        assert!(mobile.contains("Trailing::None"), "no chevron on the drill rows");
        assert!(!mobile.contains("nav_row("), "no desktop nav row on mobile");
        assert!(!mobile.contains("switch_row("), "no desktop switch row on mobile");
        for toggle in [
            "SettingToggle::NotificationPreview",
            "SettingToggle::NotificationSound",
            "SettingToggle::OutgoingSound",
        ] {
            assert!(mobile.contains(toggle), "{toggle} settles on mobile");
        }
        let cstart = mend;
        let cend = cstart
            + src[cstart..].find("fn storage_bar_widths").expect("storage body");
        let category = &src[cstart..cend];
        assert!(category.contains("mobile_panel(props.theme)"), "category mobile gate");
        assert!(category.contains("Trailing::MobileSwitch"), "category mobile switch");
        // Storage keeps its drill: manage stands under
        // Storage and data, never at the root.
        assert_eq!(SettingsPage::ManageStorage.parent(), Some(SettingsPage::Storage));
    }

    #[test]
    fn blocked_page_matches_the_egui_anatomy() {
        // The egui blocked page whole: the add action
        // is the header's trailing person-add icon
        // button, never a nav row over the list, and
        // the empty state is the block glyph in its
        // disc over the title and caption. Rows carry
        // a divider between them, never over the
        // first.
        assert_eq!(SettingsPage::BlockedContacts.title(), "Blocked contacts");
        assert_eq!(SettingsPage::BlockedContacts.title_key(), concat!("privacy", ".blocked"));
        assert_eq!(SettingsPage::BlockedContacts.parent(), Some(SettingsPage::Privacy));
        assert_eq!(BLOCKED_ADD_HIT, 28.0);
        assert_eq!(BLOCKED_EMPTY_DISC, 72.0);
        let src = include_str!(concat!("settings_deep", ".rs"));
        let header_start = src.find("fn header<T").expect("header");
        let header_end =
            header_start + src[header_start..].find("struct RootEntry").expect("root entry");
        let header = &src[header_start..header_end];
        assert!(header.contains("settings-blocked-add"), "the add stop stands in the header");
        assert!(header.contains("Icon::PersonAdd"), "the egui add-contact glyph");
        assert!(header.contains("SettingsAction::BlockContact"), "the standing action");
        assert!(header.contains(concat!("privacy", ".block_contact")), "the spoken label");
        let empty_start = src.find("fn blocked_empty_state").expect("empty state");
        let body_start = src.find("fn blocked_body").expect("blocked body");
        let empty = &src[empty_start..body_start];
        assert!(empty.contains("BLOCKED_EMPTY_DISC"), "the disc measure");
        assert!(empty.contains("Icon::Block"), "the block glyph");
        assert!(empty.contains("icons::SIZE_TAB"), "the glyph at tab size");
        assert!(empty.contains("bg_panel_alt"), "the disc fill");
        assert!(empty.contains(concat!("privacy", ".blocked_none")), "the empty title");
        let body_end = body_start + src[body_start..].find("fn locked_body").expect("locked body");
        let body = &src[body_start..body_end];
        assert!(!body.contains("settings-blocked-add"), "no add row over the list");
        assert!(!body.contains("nav_row("), "no nav row on the page");
        assert!(body.contains("blocked_empty_state(props)"), "the composed empty state");
        assert!(body.contains("if index > 0"), "dividers between rows only");
    }

    #[test]
    fn learn_more_link_matches_the_egui_anatomy() {
        // The egui link previews row carries Learn
        // more as the accent link at the description's
        // size; this page painted it as a full
        // primary-ink nav row instead. The link now
        // stands under the switch row in that anatomy,
        // keeping its stop, label and Help Center
        // action whole.
        assert_eq!(LEARN_MORE_HIT, 28.0);
        let src = include_str!(concat!("settings_deep", ".rs"));
        let privacy_start = src.find("fn privacy_body").expect("privacy body");
        let privacy_end =
            privacy_start + src[privacy_start..].find("fn learn_more_link").expect("link");
        let privacy = &src[privacy_start..privacy_end];
        assert!(
            privacy.contains("learn_more_link(props, cx, on_action)"),
            "the link stands under the switch row"
        );
        assert!(
            privacy.find("settings-privacy-link-previews\"").expect("switch row")
                < privacy.find("learn_more_link(props").expect("link call"),
            "the switch row stands first"
        );
        let link_end =
            privacy_end + src[privacy_end..].find("const STATUS_AUDIENCE_ROW_H").expect("status");
        let link = &src[privacy_end..link_end];
        assert!(link.contains(concat!("colors", ".accent")), "the accent ink");
        assert!(link.contains(concat!("type_scale", ".body2")), "the description rung");
        assert!(link.contains("LEARN_MORE_HIT"), "the compact hit height");
        assert!(link.contains("register_button_stop"), "the registry stop stands");
        assert!(link.contains("settings-privacy-link-previews-learn"), "the standing stop id");
        assert!(link.contains(concat!("privacy", ".learn_more")), "the spoken label");
        assert!(link.contains("SettingsAction::OpenHelpCenter"), "the standing action");
        assert!(!link.contains("Trailing::"), "never a nav row again");
    }

    #[test]
    fn privacy_nav_rows_ellipsize_on_one_line() {
        // The native row anatomy the root rows already
        // paint through their text block: title and
        // value each stand on one line. The shared row
        // wrapped both, so a long audience value (last
        // seen with its online line) grew the Privacy
        // row taller in a narrow panel instead of
        // ellipsizing. Switch captions are prose and
        // keep wrapping whole, so only the chevron
        // value line takes the one-line rule.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let row_start = src.find("fn row<T").expect("shared row");
        let row_end = row_start + src[row_start..].find("fn nav_row").expect("nav row");
        let row = &src[row_start..row_end];
        assert_eq!(row.matches(concat!(".trun", "cate()")).count(), 2, "title and value lines");
        assert!(
            row.contains(concat!("matches!(trailing, Trailing::", "Chevron)")),
            "only the chevron value line ellipsizes"
        );
        let privacy_start = src.find("fn privacy_body").expect("privacy body");
        let privacy_end =
            privacy_start + src[privacy_start..].find("fn learn_more_link").expect("link");
        let privacy = &src[privacy_start..privacy_end];
        assert!(privacy.contains("settings-privacy-last-seen"), "the audience rows stand");
        assert!(privacy.contains("switch_row("), "the caption rows keep the switch grammar");
    }

    #[test]
    fn status_audience_rows_match_the_egui_anatomy() {
        // The egui status section whole: each audience
        // stands in its disc (person, person-remove,
        // person with the check badge, the purple
        // heart) over the Edit subline, never as a plain
        // radio row, so the settings page and the Status
        // panel page read identical.
        assert_eq!(STATUS_AUDIENCE_ROW_H, 64.0);
        assert_eq!(STATUS_AUDIENCE_DISC, 40.0);
        assert_eq!(STATUS_AUDIENCE_BADGE, 14.0);
        assert_eq!(
            AudienceKind::Status
                .options()
                .iter()
                .map(|audience| status_audience_mark(*audience))
                .collect::<Vec<_>>(),
            [
                Some((Icon::Person, false, false)),
                Some((Icon::PersonRemove, false, false)),
                Some((Icon::Person, true, false)),
                Some((Icon::Heart, false, true)),
            ]
        );
        assert_eq!(status_audience_mark(Audience::Everyone), None);
        let src = include_str!(concat!("settings_deep", ".rs"));
        let row_start = src.find("fn status_audience_row").expect("status row");
        let body_start = src.find("fn audience_body").expect("audience body");
        let row = &src[row_start..body_start];
        assert!(row.contains("STATUS_AUDIENCE_DISC"), "the disc measure");
        assert!(row.contains("icons::SIZE_MENU"), "the glyph at menu size");
        assert!(row.contains("CLOSE_FRIENDS_PURPLE"), "the close-friends ink");
        assert!(row.contains("Icon::Check"), "the share-with badge glyph");
        assert!(row.contains(concat!("common", ".edit")), "the Edit subline");
        assert!(row.contains("settings-audience-edit"), "the Edit stop stands");
        assert!(row.contains("register_indexed_joined_button_stop"), "the Edit registry stop");
        let body_end =
            body_start + src[body_start..].find("fn privacy_contacts_body").expect("contacts");
        let body = &src[body_start..body_end];
        assert!(body.contains("status_audience_row("), "status rows take the anatomy");
        assert!(body.contains("if index > 0"), "space between rows only");
    }

    #[test]
    fn help_page_matches_the_egui_anatomy() {
        // The egui Help page whole: an index over About,
        // the project and WhatsApp help in that order,
        // each drilling inside Help and back to the
        // index. The About row carries the version and
        // opens its sub-page; the flat page wired it to
        // the update check and mixed both owners' doors
        // with a terms row and a contact row the egui
        // page does not carry.
        let titles: Vec<&str> = HelpKind::ALL.iter().map(|kind| kind.title()).collect();
        assert_eq!(titles, ["About", "The WhatNext project", "WhatsApp help"]);
        for kind in HelpKind::ALL {
            let page = SettingsPage::HelpSub(kind);
            assert_eq!(page.parent(), Some(SettingsPage::Help));
            assert_eq!(page.title(), kind.title());
            assert_eq!(page.title_key(), kind.title_key());
        }
        let mut state = SettingsDeepState { page: SettingsPage::Help, ..Default::default() };
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::HelpSub(HelpKind::About))));
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Help);
        let src = include_str!(concat!("settings_deep", ".rs"));
        let start = src.find("fn help_body").expect("help index");
        let end = start + src[start..].find("fn advanced_body").expect("advanced body");
        let body = &src[start..end];
        let order = [
            "settings-help-about",
            "settings-help-project",
            "settings-help-whatsapp",
            "settings-help-updates",
            "settings-help-repository",
            "settings-help-releases",
            "settings-help-report",
            "settings-help-center",
            "settings-help-privacy-policy",
        ];
        let positions: Vec<usize> =
            order.iter().map(|id| body.find(id).expect("row stands")).collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "egui row order");
        for gone in [
            concat!("help_page.", "terms"),
            concat!("help_page.", "unofficial_note"),
            concat!("SettingsAction::", "ContactUs"),
            concat!("SettingsAction::", "OpenTerms"),
        ] {
            assert!(!body.contains(gone), "{gone} stays off the Help page");
        }
        // The index About row drills; only the About
        // sub-page's updates row checks for updates.
        assert_eq!(body.matches("CheckForUpdates").count(), 1);
        // The Updates group opens on its status row,
        // the egui row above the check: the phase line
        // stands before the action it describes, and a
        // failure paints it in the danger ink.
        let status_at = body.find("update_status_row(props),").expect("status row stands");
        let check_at = body.find("settings-help-updates").expect("check row stands");
        assert!(status_at < check_at, "status row above the check row");
        assert!(body.contains(concat!("theme.colors.", "danger")));
        // The About built-with line names this build's
        // interface toolkit, never the egui shell's: the
        // copied summary claimed egui and eframe here
        // while the Advanced renderer row states GPUI.
        assert!(body.contains(concat!("GPUI for the ", "interface")));
        assert!(!body.contains(concat!("egui and ", "eframe")));
        // The project and WhatsApp doors leave the app,
        // they drill nowhere: the egui rows paint the
        // title beside its accent link address, and the
        // contact title beside the filled Report a bug
        // button, with no icon seat and no chevron
        // promising a page behind them. Only the About
        // updates row above them is a nav row.
        assert_eq!(body.matches("nav_row(").count(), 1, "only the updates row drills");
        assert_eq!(body.matches("help_link_row(").count(), 4, "four link rows");
        assert!(body.contains(concat!("Trailing::", "Link")), "the link trailing");
        assert!(body.contains(concat!("Trailing::", "GitHubLink")), "the marked link trailing");
        // The identity block paints the app's own
        // raster mark at the egui seat, never an
        // initial disc standing in for it.
        assert!(body.contains(concat!("brand_", "mark(theme)")), "the brand mark stands");
        assert!(!body.contains(concat!("avatar_", "disc")), "no initial disc on the Help identity");
        assert!(
            body.contains(concat!("Trailing::", "SecondaryButton")),
            "the filled button trailing"
        );
        for gone in [
            concat!("Icon::", "Document"),
            concat!("Icon::", "BugReport"),
            concat!("Icon::", "Shield"),
        ] {
            assert!(!body.contains(gone), "{gone} stays off the Help doors");
        }
    }

    #[test]
    fn storage_math_and_byte_formatting() {
        let usage = StorageUsage {
            chats_bytes: 512,
            downloads_bytes: 1024,
            video_cache_bytes: 512,
            other_bytes: 0,
        };
        assert_eq!(usage.total(), 2048);
        let (chats, media, other) = usage.shares();
        assert!((chats - 0.25).abs() < 0.001);
        assert!((media - 0.75).abs() < 0.001);
        assert_eq!(other, 0.0);
        assert_eq!(StorageUsage::default().shares(), (0.0, 0.0, 0.0));
        let full = StorageUsage {
            chats_bytes: u64::MAX,
            downloads_bytes: u64::MAX,
            video_cache_bytes: 1,
            other_bytes: 1,
        };
        assert_eq!(full.total(), u64::MAX);
        assert_eq!(full.media_bytes(), u64::MAX);
        let (chats, media, other) = full.shares();
        assert!((chats + media + other - 1.0).abs() < 0.001);
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn storage_bar_segments_end_on_the_page_inset() {
        // Segments and the gaps between them together
        // fill the bar exactly: the shares split only
        // what the gaps leave, never the whole width
        // plus gaps past the inset.
        let widths = storage_bar_widths([0.25, 0.75, 0.0], 408.0, 2.0);
        assert_eq!(widths[2], 0.0, "a zero share stands no segment");
        let total: f32 = widths.iter().sum::<f32>() + 2.0;
        assert!((total - 408.0).abs() < 0.001, "one gap between two segments: {total}");
        assert!((widths[0] - 101.5).abs() < 0.001);
        assert!((widths[1] - 304.5).abs() < 0.001);
        // Three standing segments claim two gaps.
        let widths = storage_bar_widths([0.5, 0.25, 0.25], 408.0, 2.0);
        let total: f32 = widths.iter().sum::<f32>() + 4.0;
        assert!((total - 408.0).abs() < 0.001, "two gaps: {total}");
        // One standing segment takes the whole bar and
        // claims no gap; an empty store stands nothing
        // and the page paints the empty track.
        assert_eq!(storage_bar_widths([1.0, 0.0, 0.0], 408.0, 2.0), [408.0, 0.0, 0.0]);
        assert_eq!(storage_bar_widths([0.0, 0.0, 0.0], 408.0, 2.0), [0.0, 0.0, 0.0]);
        // The bucket rows carry the legend dot in the
        // segment colour they count, downloads and
        // cached videos sharing the media segment.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let start = src.find("fn storage_body").expect("storage body");
        let end = start + src[start..].find("fn help_body").expect("help body");
        let body = &src[start..end];
        assert!(body.contains("storage_bucket_row(theme, label, bytes, color)"));
        assert_eq!(body.matches(concat!("theme.colors.", "tick_read")).count(), 3);
        assert!(body.contains("segments.is_empty()"), "the empty track stands");
    }

    #[test]
    fn root_panel_and_advanced_match_the_egui_anatomy() {
        // The root panel whole: the egui rows in order,
        // no section label, and the retired root doors
        // drilling from their pages instead, Account
        // nowhere: the egui panel carries no Account
        // page, so no door stands for it either.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let root_start = src.find("fn root_body").expect("root body");
        let root_end = root_start + src[root_start..].find("fn search_field").expect("search");
        let root = &src[root_start..root_end];
        assert!(!root.contains(concat!("section_", "label")), "no root section label");
        // The retired doors stay off the desktop root
        // rows whole. The mobile root rows carry
        // Account and Storage and data in the frozen
        // Android order, so the ban reads the desktop
        // table alone, never the whole file.
        let desktop_start = src.find("const ROOT_ROWS").expect("desktop root rows");
        let desktop_end =
            desktop_start + src[desktop_start..].find("const MOBILE_ROOT_ROWS").expect("mobile rows");
        let desktop = &src[desktop_start..desktop_end];
        for gone in [
            concat!("settings-root-", "account"),
            concat!("settings-root-", "storage"),
            concat!("settings-root-", "custom-theme"),
            concat!("settings-root-", "app-lock"),
        ] {
            assert!(!desktop.contains(gone), "{gone} stays off the desktop root panel");
        }
        // Privacy closes on the link previews group and
        // the app lock pointer, no Account door behind
        // them; Storage drills from Chats, closing it.
        let privacy_start = src.find("fn privacy_body").expect("privacy body");
        let privacy_end =
            privacy_start + src[privacy_start..].find("fn audience_body").expect("audience");
        let privacy = &src[privacy_start..privacy_end];
        assert!(!privacy.contains(concat!("settings-privacy-", "account")));
        assert!(
            privacy.find("app_lock.privacy_pointer_deep").expect("app lock pointer")
                > privacy.find("settings-privacy-link-previews").expect("link previews"),
            "app lock pointer closes Privacy"
        );
        let chats_start = src.find("fn chats_body").expect("chats body");
        let chats_end =
            chats_start + src[chats_start..].find("fn spell_personal_editor").expect("spell");
        let chats = &src[chats_start..chats_end];
        assert!(
            chats.find("settings-chats-storage").expect("storage door")
                > chats.find("settings-chats-autoplay").expect("autoplay"),
            "storage door closes Chats"
        );
        // Advanced in the egui order: Custom theme and
        // App lock at the head, language after them,
        // behavior and media after the frame rate.
        let adv_start = src.find("fn advanced_body").expect("advanced body");
        let adv_end =
            adv_start + src[adv_start..].find("fn gradient_stop_editor").expect("gradient");
        let advanced = &src[adv_start..adv_end];
        let order = [
            "settings-advanced-custom-theme",
            "settings-advanced-app-lock",
            "settings-advanced-language",
            "settings-advanced-render-scale",
            "settings-advanced-frame-cap",
            "settings-advanced-animations",
            "settings-advanced-high-contrast",
            "settings-advanced-debug",
            "settings-advanced-media-quality",
            "settings-advanced-cache",
        ];
        let positions: Vec<usize> =
            order.iter().map(|id| advanced.find(id).expect("row stands")).collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "egui Advanced order");
        // Language is the egui dropdown field with its
        // menu, never a segmented track: the field
        // toggles the menu and a menu row picks.
        assert!(advanced.contains("language_dropdown"), "language dropdown stands");
        assert!(advanced.contains("ToggleLanguageMenu"), "the field toggles its menu");
        assert!(
            !advanced.contains(concat!(
                "segmented(",
                "\n            props,\n            \"settings-advanced-language\""
            )),
            "no language segmented track"
        );
        // Back steps land on the door pages.
        let mut state =
            SettingsDeepState { page: SettingsPage::BlockedContacts, ..Default::default() };
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Privacy);
        state.page = SettingsPage::Storage;
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Chats);
        state.page = SettingsPage::CustomTheme;
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Advanced);
        state.page = SettingsPage::AppLockSetup;
        assert!(state.apply(SettingsAction::Back));
        assert_eq!(state.page, SettingsPage::Advanced);
    }

    #[test]
    fn root_head_matches_the_egui_account_block() {
        // The egui panel head whole: the account name
        // titles the root, the thought bubble carries
        // the About or the native placeholder, and the
        // avatar disc spans a third of the panel over
        // the retired 56 pt profile row. The block asks
        // the caller for the account menu and settles
        // nothing itself; the Profile row stays the
        // editor's door.
        let state = SettingsDeepState::default();
        let theme = Theme::for_scheme(Scheme::Dark);
        let mut props = SettingsDeepProps::new(theme, &state);
        props.profile_name = "Alex";
        props.about = "  Hey there  ";
        assert_eq!(root_title(&props), "Alex");
        assert_eq!(thought_bubble_text(&props), "Hey there");
        props.about = "   ";
        assert_eq!(thought_bubble_text(&props), "Share a thought");
        props.profile_name = "  ";
        assert_eq!(root_title(&props), "Settings");
        let drilled = SettingsDeepState { page: SettingsPage::Chats, ..Default::default() };
        let mut props = SettingsDeepProps::new(theme, &drilled);
        props.profile_name = "Alex";
        assert_eq!(root_title(&props), "Chat", "drilled pages keep their title");
        assert!((ROOT_AVATAR_D - WIDTH / 3.0).abs() < 0.001);
        assert_eq!(ROOT_BUBBLE_H, 34.0);
        // The block reserves bubble, dots, disc and pad
        // whole, so it can never collapse over the rows
        // below in the scrolling root column.
        let block_h = account_block_height(theme.spacing.s3);
        assert!(block_h > ROOT_BUBBLE_H + ROOT_AVATAR_D + theme.spacing.s3);
        assert!((block_h - 229.72).abs() < 0.01, "block height {block_h}");
        let mut state = SettingsDeepState::default();
        assert!(!state.apply(SettingsAction::OpenAccountMenu));
        assert_eq!(state.page, SettingsPage::Root);
        let src = include_str!(concat!("settings_deep", ".rs"));
        let block_start = src.find("fn account_block").expect("account block");
        let block_end = block_start + src[block_start..].find("fn root_row").expect("root row");
        let block = &src[block_start..block_end];
        assert!(block.contains("OpenAccountMenu"), "the block opens the account menu");
        assert!(block.contains("ROOT_AVATAR_D"), "the disc paints at the native measure");
        // A long About ellipsizes inside the bubble pill
        // instead of clipping at its edge: the text seat
        // may shrink below its content width.
        assert!(
            block.contains(concat!("min_w(px(0.0)).overflow_hidden().", "truncate()")),
            "the bubble line ellipsizes"
        );
        assert!(!block.contains(concat!("Edit", "Profile")), "the block never opens the editor");
    }

    #[test]
    fn mobile_root_rows_stand_at_the_measured_phone_pitch() {
        // The frozen Android settings frame at the
        // 405 pt measure: two-line rows 77.8 pt apart,
        // the icon glyph centred 38.5 pt from the left
        // edge and the text seat at 78 pt. The desktop
        // panel keeps its 56 pt rows and 57 pt seat.
        let desktop = Theme::for_scheme(Scheme::Dark);
        assert!(!mobile_panel(desktop));
        assert_eq!(root_row_measures(desktop), (PANEL_ROW_H, 24.0, icons::SIZE_MENU));
        assert_eq!(desktop.spacing.s4 + 24.0 + desktop.spacing.s4, 56.0);
        let mut mobile = desktop.portrait_ground();
        mobile.layout.chat_list = 405.0;
        assert!(mobile_panel(mobile));
        let (row_h, seat_w, icon_size) = root_row_measures(mobile);
        assert_eq!((row_h, seat_w, icon_size), (78.0, 46.0, 24.0));
        // Side pad plus seat plus gap is the text
        // seat; the glyph centres half a point past
        // the frame's 38.5 pt.
        assert_eq!(mobile.spacing.s4 + seat_w + mobile.spacing.s4, 78.0);
        assert_eq!(mobile.spacing.s4 + seat_w / 2.0, 39.0);
        // The portrait ground the shell hands the
        // panel in portrait mode carries the measured
        // phone tokens, never the desktop panel rung.
        assert_eq!(mobile.colors.bg_panel.hex, 0x0b_1014);
        assert_eq!(mobile.colors.bg_search.hex, 0x24_282c);
        assert_eq!(mobile.colors.text_primary.hex, 0xfc_feff);
        assert_eq!(mobile.colors.text_secondary.hex, 0x98_9ca0);
        // The mobile root head stands the landing
        // frame: the 128 pt disc, the centred name
        // line under it, and no search pill at rest
        // (the header seat is the door; a standing
        // query brings the pill back editable). The
        // desktop panel keeps its pill and disc.
        assert_eq!(MOBILE_ROOT_AVATAR_D, 128.0);
        assert!(!root_search_pill_stands(true, ""));
        assert!(root_search_pill_stands(true, "priv"));
        assert!(root_search_pill_stands(false, ""));
        let mobile_block_h =
            account_block_height_for(MOBILE_ROOT_AVATAR_D, mobile.spacing.s3, MOBILE_ROOT_NAME_H);
        assert!(mobile_block_h > ROOT_BUBBLE_H + MOBILE_ROOT_AVATAR_D + MOBILE_ROOT_NAME_H);
        assert!(MOBILE_ROOT_DOODLE_H > ROOT_BUBBLE_H + MOBILE_ROOT_AVATAR_D / 2.0);
        // The head seats measured off the landing
        // frame: the doodle band ends at 166 pt with
        // the header phase, the disc top stands at
        // 99.5 pt under the bubble, the bubble caps
        // near the frame width, and the header glyph
        // discs seat their ink centres on the frame
        // centres with the QR disc centred between
        // search and edit.
        assert_eq!(mobile.layout.header + MOBILE_ROOT_DOODLE_H, 166.0);
        assert_eq!(mobile.layout.header + MOBILE_ROOT_DISC_TOP, 99.5);
        assert_eq!(MOBILE_ROOT_BUBBLE_MAX_W, 132.0);
        // The mobile bubble stands the frame pill:
        // 38 pt tall lifted 1.5 pt over the block top
        // under the 64 pt header, so its top stands
        // near 62.5 pt and its bottom near 100.5 pt,
        // and its caption line inside 16 pt pads
        // fills the cap to the frame ink width.
        assert_eq!(MOBILE_ROOT_BUBBLE_H, 38.0);
        assert_eq!(mobile.layout.header - MOBILE_ROOT_BUBBLE_LIFT, 62.5);
        assert_eq!(
            mobile.layout.header - MOBILE_ROOT_BUBBLE_LIFT + MOBILE_ROOT_BUBBLE_H,
            100.5
        );
        assert_eq!(MOBILE_ROOT_BUBBLE_MAX_W - 2.0 * mobile.spacing.s4, 100.0);
        assert_eq!(mobile.type_scale.caption, 12.0);
        // The name ink seat measured off the landing
        // frame: the name line lifts 26 pt over the
        // disc spacer and the username stands 6 pt
        // under it; the collapsed title ink starts
        // at 61.5 pt on the scrolled frame.
        assert_eq!(MOBILE_ROOT_NAME_LIFT, 26.0);
        assert_eq!(MOBILE_ROOT_USERNAME_GAP, 6.0);
        // The username flow sums to the reserved name
        // measure, so the block stands the same height
        // with the line painted or absent and the row
        // seats below never move.
        assert_eq!(
            -MOBILE_ROOT_NAME_LIFT
                + MOBILE_ROOT_NAME_H
                + MOBILE_ROOT_USERNAME_GAP
                + mobile.type_scale.leading_body2,
            MOBILE_ROOT_NAME_H
        );
        assert_eq!(account_block_name_h(true), MOBILE_ROOT_NAME_H);
        assert_eq!(account_block_name_h(false), 0.0);
        assert!((MOBILE_ROOT_SEAT_EDGE + 40.0 + MOBILE_ROOT_TITLE_ML - 61.5).abs() < 0.01);
        assert_eq!(MOBILE_ROOT_SCROLLED_OFFSET, 536.5);
        assert_eq!(MOBILE_ROOT_GLYPH, 24.0);
        assert!((MOBILE_ROOT_SEAT_EDGE + 20.0 - 25.8).abs() < 0.01);
        assert!((405.0 - MOBILE_ROOT_SEAT_EDGE - 20.0 - 379.2).abs() < 0.01);
        assert!(
            (405.0
                - MOBILE_ROOT_SEAT_EDGE
                - 40.0
                - MOBILE_ROOT_SEAT_GAP
                - 40.0
                - MOBILE_ROOT_SEAT_GAP
                - 20.0
                - 276.0)
                .abs()
                < 0.01
        );
        // The QR disc centre stands midway between
        // the search and edit centres, on the frame
        // seat near 327.3 pt. The half point over the
        // measured search centre keeps the painted
        // search ink on its frame seat at capture
        // scale, where the exact centre painted it
        // half a point left.
        assert!(
            (405.0 - MOBILE_ROOT_SEAT_EDGE - 40.0 - MOBILE_ROOT_SEAT_GAP - 20.0 - 327.6).abs()
                < 0.01
        );
        // The header and row marks paint at the
        // frames' ink widths, not one glyph edge: each
        // seated glyph times its asset ink fraction and
        // optical bump lands on the measured width, and
        // the unmeasured Help and Advanced marks keep
        // the standing edge.
        for (icon, ink_w) in [
            (Icon::ArrowBack, 18.0),
            (Icon::Search, 19.5),
            (Icon::QrCode, 20.0),
            (Icon::Edit, 20.0),
        ] {
            let (min_x, _, max_x, _) = icons::ink_bounds(icon, false).expect("header ink");
            let painted =
                mobile_root_header_glyph(icon) * icon.optical() * (max_x - min_x) / icons::VIEW_BOX;
            assert!((painted - ink_w).abs() < 0.01, "{icon:?} ink {painted}");
        }
        for (icon, ink_w) in [
            (Icon::Diamond, 20.5),
            (Icon::Devices, 21.5),
            (Icon::Key, 24.5),
            (Icon::Lock, 17.5),
            (Icon::SwitchAccount, 22.0),
            (Icon::ChatLines, 23.0),
            (Icon::Palette, 21.5),
            (Icon::BroadcastMessage, 22.5),
            (Icon::CalendarMonth, 19.5),
            (Icon::Bell, 17.5),
            (Icon::DataUsage, 21.5),
            (Icon::ShieldPerson, 17.5),
            (Icon::AccessibilityNew, 19.0),
            (Icon::Language, 22.0),
        ] {
            let (min_x, _, max_x, _) = icons::ink_bounds(icon, false).expect("row ink");
            let painted =
                mobile_root_row_glyph(icon) * icon.optical() * (max_x - min_x) / icons::VIEW_BOX;
            assert!((painted - ink_w).abs() < 0.01, "{icon:?} ink {painted}");
        }
        assert_eq!(mobile_root_row_glyph_offset("settings-root-broadcasts"), (0.0, 0.0));
        assert_eq!(mobile_root_row_glyph_offset("settings-root-parental"), (0.0, -1.5));
        assert_eq!(mobile_root_row_glyph_offset("settings-root-lists"), (0.0, 0.0));
        assert_eq!(mobile_root_row_glyph(Icon::Help), MOBILE_ICON_SIZE);
        assert_eq!(mobile_root_row_glyph(Icon::Settings), MOBILE_ICON_SIZE);
        // The name chevron ink centres on the frame
        // seat, 37 pt in from the right edge at the
        // name line's 251 pt under the 64 pt header,
        // and the name caps short of it.
        assert_eq!(MOBILE_ROOT_CHEVRON_INK_W, 12.0);
        assert_eq!(405.0 - MOBILE_ROOT_CHEVRON_RIGHT, 368.0);
        assert_eq!(mobile.layout.header + MOBILE_ROOT_CHEVRON_TOP, 251.0);
        assert_eq!(405.0 - MOBILE_ROOT_NAME_MAX_TRIM, 285.0);
    }

    #[test]
    fn mobile_page_header_stands_at_the_measured_toolbar() {
        // The frozen Android chat settings frame at
        // the 405 pt measure: the back arrow ink
        // 18 pt wide at x 17 pt, the title ink
        // at x 56.5 pt and the divider under the
        // back row at y 53.5 pt, where the desktop
        // panel header stood 64 pt with the title
        // seat 69 pt in. The mobile root keeps its
        // landing construction and the desktop
        // panel its standing header whole.
        let (glyph, button_x, title_gap) = mobile_page_back_seat();
        let (min_x, _, max_x, _) =
            icons::ink_bounds(Icon::ArrowBack, false).expect("the back arrow ink bounds stand");
        let ink_x =
            button_x + (MOBILE_PAGE_BACK_DISC - glyph) / 2.0 + glyph * min_x / icons::VIEW_BOX;
        let ink_w = glyph * (max_x - min_x) / icons::VIEW_BOX;
        assert!((ink_x - 17.0).abs() < 0.01, "back ink x {ink_x}");
        assert!((ink_w - 18.0).abs() < 0.01, "back ink width {ink_w}");
        assert!((button_x + MOBILE_PAGE_BACK_DISC + title_gap - 55.5).abs() < 0.01, "title seat");
        assert_eq!(MOBILE_PAGE_HEADER_H, 53.5);
        assert_eq!(MOBILE_PAGE_BACK_DISC, 40.0);
        let desktop = Theme::for_scheme(Scheme::Dark);
        assert!(!mobile_panel(desktop));
        assert_eq!(desktop.layout.header, 64.0);
        let mut mobile = desktop.portrait_ground();
        mobile.layout.chat_list = 405.0;
        assert!(mobile_panel(mobile));
        assert!(SettingsPage::Chats.parent().is_some());
        assert!(SettingsPage::Root.parent().is_none());
    }

    #[test]
    fn profile_avatar_placeholder_matches_the_egui_editor() {
        // The egui editor branches on a standing photo:
        // photo under the 28 pt camera badge, otherwise
        // the dark teal camera-plus placeholder disc
        // (glyph 0.95 radii) with no badge and no own
        // silhouette. Undecodable bytes stand as no
        // photo, exactly as the avatar facade paints.
        assert!(!profile_photo_stands(None));
        assert!(!profile_photo_stands(Some(&[])));
        assert!(!profile_photo_stands(Some(b"not an image")));
        assert!(profile_photo_stands(Some(crate::model::DEMO_PHOTO_PNG)));
        assert_eq!(PROFILE_AVATAR_D, 128.0);
        assert_eq!(PROFILE_BADGE_D, 28.0);
        assert_eq!(PROFILE_PLACEHOLDER_DISC, Color::opaque(0x09_2d2f));
        assert_eq!(PROFILE_PLACEHOLDER_GLYPH, Color::opaque(0x42_c7b8));
        let src = include_str!(concat!("settings_deep", ".rs"));
        let start = src.find("fn profile_avatar").expect("profile avatar");
        let end = start + src[start..].find("fn profile_field_section").expect("field section");
        let block = &src[start..end];
        assert!(block.contains("Icon::AddPhoto"), "placeholder glyph stands");
        assert!(block.contains("when(photo_stands"), "badge only over a photo");
        assert!(block.contains("when(!photo_stands"), "placeholder without a photo");
    }

    #[test]
    fn segmented_track_matches_the_egui_anatomy() {
        // The egui segmented track whole: the group
        // label semibold in the secondary tone, the
        // standing value read out in the accent, the
        // 48 pt recessed rail with the seat inset 4 pt,
        // the selected label semibold in the primary
        // tone over an accent detent dot, the rest
        // regular over a quiet dot, never the retired
        // 32 pt accent-labelled track.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let start = src.find("fn segmented").expect("segmented track");
        let end = start + src[start..].find("fn value_row").expect("value row");
        let track = &src[start..end];
        for stands in [
            ".h(px(48.0))",
            ".h(px(40.0))",
            concat!("theme.radius.", "panel"),
            concat!("theme.colors.", "chip_active"),
            concat!("theme.colors.", "text_primary"),
            concat!("theme.colors.", "text_faint"),
            "FontWeight::SEMIBOLD",
            "px(13.5)",
            "px(13.0)",
            "hover_wash",
        ] {
            assert!(track.contains(stands), "{stands} stands on the track");
        }
        for gone in [concat!(".h(px(", "32.0))"), concat!("type_scale.", "caption")] {
            assert!(!track.contains(gone), "{gone} stays off the track");
        }
        // The readout and the detent wear the accent;
        // the selected label itself never does.
        assert_eq!(track.matches(concat!("theme.colors.", "accent")).count(), 2);
    }

    #[test]
    fn root_search_filters_panel_rows_only() {
        let privacy = &ROOT_ROWS[1];
        assert!(root_entry_matches(privacy, "", Locale::En));
        assert!(root_entry_matches(privacy, "privacy blocked", Locale::En));
        assert!(!root_entry_matches(privacy, "privacy wallpaper", Locale::En));
        assert!(!root_entry_matches(privacy, "renderer", Locale::En));
        assert!(root_entry_matches(&ROOT_ROWS[6], "renderer", Locale::En));
        assert!(root_entry_matches(privacy, "privasi diblokir", Locale::Id));
        // Spaces alone filter nothing: the account block
        // stands, the egui trim rule.
        assert!(!root_search_active(""));
        assert!(!root_search_active("   "));
        assert!(root_search_active(" privacy "));
        assert!(root_entry_matches(privacy, "   ", Locale::En));
    }

    #[test]
    fn indonesian_deep_settings_labels_resolve_from_the_id_table() {
        // The Indonesian paint must stand on Indonesian
        // strings, never on the English fallback `label`
        // keeps for a key the catalog has not grown yet.
        // Every key the deep settings name through a typed
        // seam (page titles, root rows, privacy audiences)
        // plus the long prose each shot page paints is
        // looked up in the Indonesian table directly: a key
        // missing there fails here even though `label`
        // would quietly paint English, and the resolved
        // value must be the table's own, not the fallback.
        let id_table = Locale::Id.table();
        let mut pairs: Vec<(&'static str, &'static str)> = Vec::new();
        for page in [
            SettingsPage::Root,
            SettingsPage::Profile,
            SettingsPage::Privacy,
            SettingsPage::BlockedContacts,
            SettingsPage::LockedChats,
            SettingsPage::DefaultTimer,
            SettingsPage::Chats,
            SettingsPage::Wallpaper,
            SettingsPage::Notifications,
            SettingsPage::LinkedDevices,
            SettingsPage::Storage,
            SettingsPage::ManageStorage,
            SettingsPage::Help,
            SettingsPage::HelpSub(HelpKind::About),
            SettingsPage::HelpSub(HelpKind::Project),
            SettingsPage::HelpSub(HelpKind::WhatsApp),
            SettingsPage::Advanced,
            SettingsPage::CustomTheme,
            SettingsPage::AppLockSetup,
        ] {
            pairs.push((page.title_key(), page.title()));
        }
        for kind in [
            AudienceKind::LastSeen,
            AudienceKind::ProfilePhoto,
            AudienceKind::About,
            AudienceKind::Status,
            AudienceKind::Groups,
            AudienceKind::Calls,
        ] {
            pairs.push((kind.title_key(), kind.title()));
            pairs.push((
                SettingsPage::PrivacyAudience(kind).title_key(),
                SettingsPage::PrivacyAudience(kind).title(),
            ));
        }
        for audience in [
            Audience::Everyone,
            Audience::MyContacts,
            Audience::MyContactsExcept,
            Audience::OnlyShareWith,
            Audience::CloseFriends,
            Audience::Nobody,
        ] {
            pairs.push((audience.label_key(), audience.label()));
        }
        for online in OnlineAudience::ALL {
            pairs.push((online.label_key(), online.label()));
        }
        for entry in ROOT_ROWS.iter().chain(MOBILE_ROOT_ROWS) {
            pairs.push((entry.title_key, entry.title));
            pairs.push((entry.subtitle_key, entry.subtitle));
        }
        // The doors that left the root panel drill from
        // their pages now; their row keys join the sweep
        // here so the Indonesian paint of those rows
        // stays proven after the move.
        pairs.extend([
            (concat!("settings.", "storage_data"), "Storage and data"),
            (concat!("settings.", "panel_storage_sub"), "Network usage, auto-download"),
            (concat!("custom_theme.", "group"), "Custom theme"),
            (concat!("custom_theme.", "panel_sub"), "Accent, gradient, radius"),
            (concat!("app_lock.", "group"), "App lock"),
        ]);
        // The long Indonesian prose the shot pages wrap at
        // the fixed 440 pt panel width, one or more per
        // painted page, named by key with the English
        // catalog value as the fallback that must not win.
        for key in [
            "settings.panel_search",
            "privacy.read_receipts_caption",
            "privacy.last_seen_footnote",
            "chats_page.chat_settings",
            "notifications.permission_note",
            "settings.media_auto_download_note",
            "settings.storage_note",
            "settings.download_wifi_mobile",
            "about_page.unofficial_body",
            "app_lock.caption",
        ] {
            pairs.push((key, i18n::t(key, Locale::En)));
        }
        let mut checked = 0_usize;
        for (key, fallback) in pairs {
            let indonesian = id_table
                .iter()
                .find(|(candidate, _)| *candidate == key)
                .map(|(_, value)| *value)
                .unwrap_or_else(|| panic!("{key} missing from the indonesian table"));
            assert_eq!(
                label(key, fallback, Locale::Id),
                indonesian,
                "{key} resolved away from its indonesian string"
            );
            // Two cognates stand identical in both
            // catalogs by native wording, not by fallback:
            // the privacy Status row and the Chat panel
            // header. Everything else must differ from
            // the English it replaces.
            if key != "privacy.status_row" && key != "chats_page.title" {
                assert_ne!(
                    indonesian, fallback,
                    "{key} indonesian value is the english fallback standing"
                );
            }
            checked = checked.saturating_add(1);
        }
        // 67 since batch 45 retired the Account page
        // title, its Privacy door pair and the security
        // caption from the sweep.
        assert!(checked >= 67, "deep settings id sweep shrank: {checked}");
        // Named anchors, so a catalog edit that swaps a
        // value for another Indonesian string still shows.
        assert_eq!(label("nav.settings", "Settings", Locale::Id), "Pengaturan");
        assert_eq!(
            label("settings.storage_data", "Storage and data", Locale::Id),
            "Penyimpanan dan data"
        );
        assert_eq!(
            label("settings.panel_shortcuts", "Keyboard shortcuts", Locale::Id),
            "Pintasan keyboard"
        );
        assert_eq!(label("app_lock.title", "App lock", Locale::Id), "Kunci aplikasi");
        assert_eq!(label("appearance.theme", "Theme", Locale::Id), "Tema");
    }

    #[test]
    fn shortcuts_dialog_geometry_matches_the_egui_dialog() {
        // The card caps at 880 by 640 inside the window
        // margins; the 320 point window minimum leaves a
        // 232 point body in one column.
        assert_eq!(shortcuts_dialog_size(1440.0, 900.0), (880.0, 640.0));
        assert_eq!(shortcuts_dialog_size(320.0, 600.0), (288.0, 552.0));
        assert_eq!(shortcut_column_count(232.0), 1);
        assert_eq!(shortcut_column_count(719.0), 1);
        assert_eq!(shortcut_column_count(720.0), 2);
        assert_eq!(shortcut_column_count(832.0), 2);
        // Four caps for the mark-as-unread chord, gaps
        // included, beside a long label in a narrow row.
        assert_eq!(shortcut_chips_width("Ctrl+Alt+Shift+U"), 42.0 + 35.0 + 49.0 + 21.0 + 12.0);
        assert!(shortcut_row_stacks(220.0, 180.0, "Ctrl+Alt+Shift+U"));
        assert!(!shortcut_row_stacks(404.0, 180.0, "Ctrl+Alt+Shift+U"));
        assert!(!shortcut_row_stacks(220.0, 60.0, "Escape"));
        // The dialog paints the platform registry whole:
        // every bound chord stands, the Calls block last.
        assert_eq!(platform::SHORTCUTS.len(), 26);
        assert_eq!(
            platform::SHORTCUTS.iter().filter(|row| row.section == ShortcutSection::Calls).count(),
            4
        );
    }

    #[test]
    fn batch28_wire_choices_round_trip() {
        for choice in
            [TimerChoice::Off, TimerChoice::Hours24, TimerChoice::Days7, TimerChoice::Days90]
        {
            assert_eq!(TimerChoice::from_secs(choice.secs()), choice);
        }
        assert_eq!(TimerChoice::from_secs(123), TimerChoice::Off);
        assert_eq!(FontSizeChoice::from_points(14), FontSizeChoice::Small);
        assert_eq!(FontSizeChoice::from_points(16), FontSizeChoice::Medium);
        assert_eq!(FontSizeChoice::from_points(18), FontSizeChoice::Large);
        assert_eq!(FontSizeChoice::from_points(99), FontSizeChoice::Medium);
    }

    #[test]
    fn batch28_unbacked_choices_settle_nothing() {
        let mut state = SettingsDeepState::default();
        for toggle in [SettingToggle::BackupIncludeVideos, SettingToggle::BackupEncrypted] {
            assert!(!state.apply(SettingsAction::Toggle(toggle)), "{toggle:?}");
        }
        // Keep chats archived paints no switch on any page
        // (the phone owns it), so a stray toggle settles
        // nothing and the carried value stands either way.
        assert!(state.keep_chats_archived);
        assert!(!state.apply(SettingsAction::Toggle(SettingToggle::KeepChatsArchived)));
        assert!(state.keep_chats_archived);
        state.keep_chats_archived = false;
        assert!(!state.apply(SettingsAction::Toggle(SettingToggle::KeepChatsArchived)));
        assert!(!state.keep_chats_archived);
        assert!(!state.apply(SettingsAction::SetRenderer(RendererChoice::Wgpu)));
        assert!(!state.apply(SettingsAction::SetBackupFrequency(BackupFrequency::Daily)));
    }

    #[test]
    fn batch30_advanced_choices_settle_inside_the_offered_sets() {
        let mut state = SettingsDeepState::default();
        assert!(state.apply(SettingsAction::SetRenderScale(125)));
        assert_eq!(state.render_scale, 125);
        assert!(!state.apply(SettingsAction::SetRenderScale(133)), "unoffered scale");
        assert_eq!(state.render_scale, 125);
        assert!(state.apply(SettingsAction::SetFrameCap(60)));
        assert_eq!(state.frame_cap, 60);
        assert!(!state.apply(SettingsAction::SetFrameCap(45)), "unoffered cap");
        assert!(state.apply(SettingsAction::SetMediaQuality(2048)));
        assert_eq!(state.media_quality_px, 2048);
        assert!(!state.apply(SettingsAction::SetMediaQuality(4096)), "unoffered quality");
        assert!(state.apply(SettingsAction::SetCacheScale(200)));
        assert_eq!(state.cache_scale, 200);
        assert!(!state.apply(SettingsAction::SetCacheScale(150)), "unoffered cache scale");
        assert_eq!(state.cache_scale, 200, "the standing cache scale keeps painting");
        assert!(state.animations);
        assert_eq!(state.animations_choice, None, "untouched follows the system");
        assert!(state.apply(SettingsAction::Toggle(SettingToggle::Animations)));
        assert!(!state.animations);
        assert_eq!(state.animations_choice, Some(false), "the flip is the explicit choice");
        // Increase contrast rests off, so the native
        // tokens paint until the user asks for more.
        assert!(!state.high_contrast);
        assert_eq!(state.high_contrast_choice, None, "untouched follows the system");
        assert!(state.apply(SettingsAction::Toggle(SettingToggle::HighContrast)));
        assert!(state.high_contrast);
        assert_eq!(state.high_contrast_choice, Some(true));
        assert!(state.toggle_value(SettingToggle::HighContrast));
        // A radius drag settles snapped to the step grid.
        assert!(state.apply(SettingsAction::RadiusDrag(137)));
        assert!((state.radius_slider.value - 1.35).abs() < 0.001);
    }

    #[test]
    fn language_dropdown_opens_picks_and_dismisses() {
        // The egui combobox: the field toggles its menu,
        // a pick applies and closes it, and any other
        // settings action dismisses it whole.
        let mut state = SettingsDeepState { page: SettingsPage::Advanced, ..Default::default() };
        assert!(!state.language_menu_open);
        assert!(state.apply(SettingsAction::ToggleLanguageMenu));
        assert!(state.language_menu_open);
        assert_eq!(state.language, LanguageChoice::System, "opening picks nothing");
        assert!(state.apply(SettingsAction::SetLanguage(LanguageChoice::Indonesian)));
        assert_eq!(state.language, LanguageChoice::Indonesian);
        assert!(!state.language_menu_open, "the pick closes the menu");
        assert!(state.apply(SettingsAction::ToggleLanguageMenu));
        assert!(state.apply(SettingsAction::ToggleLanguageMenu));
        assert!(!state.language_menu_open, "the field closes its own menu");
        assert!(state.apply(SettingsAction::ToggleLanguageMenu));
        assert!(state.apply(SettingsAction::OpenPage(SettingsPage::CustomTheme)));
        assert!(!state.language_menu_open, "leaving Advanced dismisses the menu");
        assert_eq!(LanguageChoice::ALL.len(), 3);
        assert_eq!(
            LanguageChoice::System.label_key(),
            concat!("advanced_page.", "language_system")
        );
    }

    #[test]
    fn language_field_registers_its_title_alone() {
        // The field stop speaks the title alone in
        // either locale, matching the combobox name
        // while the choice stands as its value; the
        // menu rows keep their own choice wording.
        // Both registrations run through the helpers
        // the dropdown paints with, so the collected
        // stops are the behaviour itself and no
        // registry-side special case folds or unfolds
        // a label later. Each row wording is derived
        // from its choice exactly as the dropdown
        // derives it, never supplied by hand, while
        // the table below stays the expected wording:
        // a swapped label key or catalog entry then
        // registers the wrong wording and fails here
        // instead of passing on the hand-fed text.
        for (locale, title, expected) in [
            (Locale::En, "App language", ["System default", "English", "Bahasa Indonesia"]),
            (Locale::Id, "Bahasa aplikasi", ["Default sistem", "English", "Bahasa Indonesia"]),
        ] {
            let ((), stops) = collect_focus_stops(SettingsFocusStops::default(), None, || {
                assert_eq!(register_language_field("language", locale), title);
                for (index, choice) in LanguageChoice::ALL.iter().enumerate() {
                    let wording = label(choice.label_key(), choice.label(), locale);
                    register_language_menu_row("language", index, *choice, wording);
                }
            });
            assert_eq!(stops.len(), 1 + LanguageChoice::ALL.len());
            let field = &stops[0];
            assert_eq!(&*field.id, "language");
            assert_eq!(&*field.label, title, "the field registers its title alone");
            assert_eq!(field.action, SettingsAction::ToggleLanguageMenu);
            assert_eq!(field.segment, None);
            for (index, ((stop, choice), wording)) in
                stops[1..].iter().zip(LanguageChoice::ALL).zip(expected).enumerate()
            {
                assert_eq!(&*stop.id, format!("language-{index}"));
                assert_eq!(
                    &*stop.label, wording,
                    "menu rows register the wording derived from their choice"
                );
                assert_ne!(&*stop.label, title, "a menu row never registers the title");
                assert_eq!(stop.action, SettingsAction::SetLanguage(choice));
                assert_eq!(stop.segment, None);
            }
        }
        // A duplicate row registers nothing twice:
        // the indexed guard admits the pair once, so
        // the second paint of the same row formats
        // no id and copies no wording for the
        // registry to drop.
        let ((), stops) = collect_focus_stops(SettingsFocusStops::default(), None, || {
            register_language_menu_row("language", 1, LanguageChoice::English, "English");
            register_language_menu_row("language", 1, LanguageChoice::English, "English");
        });
        assert_eq!(stops.len(), 1, "the duplicate language row builds nothing");
        assert_eq!(&*stops[0].id, "language-1");
        // The dropdown wires those helpers in, checked
        // with every whitespace run dropped so a
        // reformat of the call sites cannot break it.
        let src = include_str!(concat!("settings_deep", ".rs"));
        let start = src.find("fn language_dropdown").expect("language dropdown");
        let end = start + src[start..].find("fn gradient_stop_editor").expect("next editor");
        let compact: String = src[start..end].chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(
            compact.contains("lettitle=register_language_field(id,props.locale);"),
            "the dropdown registers the field through its helper"
        );
        assert!(
            compact.contains(
                ".map(|choice|(choice,label(choice.label_key(),choice.label(),props.locale)))"
            ),
            "the dropdown derives each row wording from its choice"
        );
        assert!(
            compact.contains("register_language_menu_row(id,index,choice,text);"),
            "the dropdown registers menu rows through their helper"
        );
        assert!(
            compact.contains("letfocused=stop_focused_indexed(props,id,index);"),
            "the menu row ring reads the standing stop without formatting its id"
        );
    }
}

#[cfg(test)]
mod batch11_shortcuts_tests {
    use super::*;

    #[test]
    fn stray_window_rests_empty_and_stacks() {
        assert_eq!(shortcuts_dialog_size(f32::NAN, f32::INFINITY), (0.0, 0.0));
        assert_eq!(shortcuts_dialog_size(1200.0, 800.0), (880.0, 640.0));
        assert!(shortcut_row_stacks(f32::NAN, 100.0, "Ctrl+K"));
        assert!(!shortcut_row_stacks(600.0, 100.0, "Ctrl+K"));
    }
}

#[cfg(test)]
mod batch12_storage_bar_tests {
    use super::*;

    #[test]
    fn stray_shares_rest_empty() {
        let widths = storage_bar_widths([f32::INFINITY, 0.5, f32::NAN], 100.0, 4.0);
        assert_eq!(widths, [0.0, 50.0, 0.0]);
        assert_eq!(storage_bar_widths([0.5, 0.5, 0.0], f32::NAN, 4.0), [0.0; 3]);
        assert_eq!(storage_bar_widths([2.0, 2.0, 0.0], 104.0, 4.0), [50.0, 50.0, 0.0]);
        assert_eq!(storage_bar_widths([1e38, 1e38, 0.0], 104.0, 4.0), [50.0, 50.0, 0.0]);
    }
}
