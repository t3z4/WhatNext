//! Chat list panel: the 440 pt native list column.
//!
//! Anatomy ported from the settled egui shell
//! (`crates/app/src/chatlist/` plus the shared list-row, chip,
//! search-pill and entry-row widgets in ui-kit), not invented:
//! panel inset 16; at the native panel width a semibold 22
//! title with the 32 pt kebab and the green 40 pt new-chat
//! disc at the right edge, a 40 pt search pill and one
//! 28 pt filter-chip row (All, Unread, Favorites, Groups,
//! the web counted labels); below that width the mobile
//! construction measured against the frozen Android chat
//! list frame: bold 24 title, plain 40 pt header seats
//! with the camera and the kebab at the right edge and
//! no green disc, the green 60 pt new-chat floating
//! button seated 17.5 pt from the right and bottom edges
//! over the rows (in portrait the panel ends above the
//! bottom navigation bar, so the button floats over
//! that bar), the header row at the panel top with a
//! 52 pt search pill 11 pt under it on a 13 pt side
//! margin and one 32 pt chip row 26 pt under the pill
//! (All plain, Unread and Groups counted, Favorites
//! plain, the Android counted labels) scrolling
//! sideways with no lists chevron disc, the custom
//! lists riding the strip behind Groups as their own
//! chips, the next chip resting cut at the right edge
//! under its fade, where
//! the native panel width keeps the lists chevron fixed
//! at the row's right end; the mobile strip carries a
//! right edge fade and a trailing pad
//! at least the fade's width below the native width so no
//! chip rests hard cut at the panel edge, the Archived
//! entry row on the plain list only, seated 16 pt under
//! the chips in a 48 pt row where the desktop row stands
//! 4 pt under them in 44 pt, then the rows.
//! Below that width the rows take the same frame's
//! measured anatomy too: an 82 pt pitch, a 51.5 pt avatar
//! seated 12 pt from the left edge with the text column
//! at 76.5 pt and the preview pulled up under the title
//! to the frame's ink gap, no selected or hover wash
//! on the plain ground, a 16 pt right seat for the
//! time and badge,
//! the preview in the frame's grey ink and the unread
//! time and badge in its lighter green, with no divider
//! between rows. Those row measures read from the panel
//! edges themselves, so the row list alone pulls out of
//! the panel's 16 pt side pad to the full panel width
//! below the native width; the header, search pill,
//! chips and Archived entry above it keep the pad seats
//! they were measured on, untouched. Filter `Archived`
//! is a destination,
//! not a chip:
//! the header swaps to the filtered back row (28 pt back disc,
//! medium 15 title, the egui back-row measures), the search pill
//! and chip row leave, and the archived explainer stands above
//! the rows, exactly the egui filtered construction.
//!
//! Rows render through GPUI's variable-height `list` (docs.rs
//! gpui-ce, lists-and-scrolling guide): a plain row is
//! [`ROW_H`] tall and, at the native width, a community
//! subgroup row carrying its parent line is
//! [`PARENT_ROW_H`] tall, the egui three-line construction,
//! so one height cannot serve both. Below the native width
//! the frozen phone frame rests every row at the plain
//! pitch with no parent line, subgroup rows included. The
//! callback builds only the viewport plus overdraw, and the
//! caller-owned [`ChatListState`] keeps the list state across
//! frames, synced to the row sequence's identity and parent
//! flags each render the way the guide requires. Row data is
//! snapshotted into owned [`RowData`] once per render because
//! the `list` callback runs during layout, after the model
//! borrow has ended; the snapshot is shared into the callback
//! with `Rc`, so a frame clones strings once per visible-model
//! row, never per painted row.
//!
//! The facade is one render function plus one action enum. The
//! caller entity owns the model, the theme scheme and
//! [`ChatListState`]; every interaction reports back as a
//! [`ChatListAction`] through a plain function pointer, the same
//! ownership contract as `primitives`. Text editing in the search
//! pill belongs to the caller (the composer module owns editors);
//! the pill paints the query, offers the native clear disc, and
//! reports [`ChatListAction::FocusSearch`].
//!
//! Honesty notes: icons paint through the `icons` facade (WDS
//! SVG for ChatPlus, Material glyphs for the rest), core strings
//! resolve through `i18n` for the caller's locale, interactive
//! nodes carry `a11y` roles and labels, the avatar paints
//! through the shared avatar facade (a delivered photo as
//! itself, the plain loading disc while its fetch is in
//! flight, otherwise the native default form, the Meta AI
//! gradient flower included),
//! a standing search query marks its matches in the accent
//! ink on the title and the preview alone, the egui
//! `paint_highlighted` rule (typing and draft lines and the
//! community parent line stay unmarked),
//! hover and selected washes are derived from the theme rungs by
//! [`row_washes`] because the theme table carries no dedicated
//! row-wash tokens (UNVERIFIED against a native capture), and
//! font weights need the bundled families registered before the
//! medium/semibold steps paint as measured. An empty list
//! paints the egui shell's existing raster illustration for
//! its cause bare at the egui display size, never a glyph on
//! a disc; while the live roster is still syncing and no
//! chat has landed, the list is loading, not empty, and
//! paints the one centred spinner in its 120 pt block, no
//! skeleton rows and no empty copy.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    canvas, div, list, prelude::*, px, Context, Div, FontWeight, HighlightStyle, Role,
    SharedString, Stateful, StyledText, Toggled, WeakEntity,
};

use crate::a11y;
use crate::i18n::{self, Locale};
use crate::icons::{self, Icon};
use crate::model::{
    civil_from_wall_minutes, format_clock, Chat, ChatFilter, ChatId, DemoModel, Message,
    MessageKind, MessageStatus, PhotoBytes, Sender,
};
use crate::rowmenu::{self, BulkAction, ChatSelection};
use crate::theme::{Color, Theme};

/// Chat row height. The theme's 49 pt list avatar plus the
/// native vertical breathing room; the egui shell's compact pass
/// (64 pt row, 44 pt avatar) is superseded here by the theme
/// layout table this rewrite slices against.
pub const ROW_H: f32 = 72.0;
/// Parent-line row height: a community subgroup carries its
/// community's name as a line above its own, with the
/// timestamp on that line and the badge stack risen to the
/// title line (the native three-line arrangement). The egui
/// row stands 81 against its 64 plain row; the theme's plain
/// row stands 8 taller than the egui one, so the parent row
/// keeps the egui 17 pt step over [`ROW_H`].
pub const PARENT_ROW_H: f32 = ROW_H + 17.0;
/// Archived entry row height: one line, no snippet slot
/// (ui-kit `ENTRY_ROW_H`).
pub const ENTRY_ROW_H: f32 = 44.0;
/// Mobile Archived entry row height: batch 115
/// measures the frozen frame's archive ink at
/// y 204 to 223.5 pt, its label ink top at 207.5
/// and its count ink at 209.5 to 217.5, where the
/// batch 114 capture rested the whole entry 1.5 pt
/// high (ink 202.5 to 222, label top 206, count
/// 208 to 216) while the first avatar already stood
/// on its frame seat. The entry box therefore
/// stands 45 pt tall under a 21 pt seat, over the
/// 48 pt row under 19.5 pt it stood: the centre
/// drops the measured 1.5 pt and the box foot, and
/// with it every chat row below, stands whole.
const MOBILE_ENTRY_ROW_H: f32 = 45.0;
/// Mobile Archived entry seat under the chip row:
/// the batch 96 anatomy put the entry centre
/// 40.25 pt under the chip row's foot against the
/// frame's 43.75 pt and seated the row 19.5 pt
/// under the chips, leaving the centre at 212.25 pt
/// against the frame's 213.75 with the last 1.5 pt
/// riding in the chip row's own foot. Batch 115
/// seats that stack whole (the chip height below),
/// so the row stands 21 pt under the chips and its
/// centre drops a nominal 43.5 pt from the chip
/// foot at 170.5 pt to 214 pt, painting at the
/// frame's 213.75 pt centre.
const MOBILE_ENTRY_TOP_GAP: f32 = 21.0;
/// Mobile Archived entry icon seat width: the frozen
/// frame's archive mark centres 38 pt from the panel
/// edge, where the desktop text column seat centred it
/// near 50 pt at phone width, so below the native
/// width the mark centres in a 44 pt seat past the
/// panel's 16 pt side pad.
const MOBILE_ENTRY_ICON_SEAT: f32 = 44.0;
/// Mobile Archived entry glyph box: the frame's
/// archive ink stands 20 by 20 pt, where the desktop
/// menu step painted it near 16 by 15 pt, the asset's
/// ink spanning 18.4 of its 24 grid units, so a 26 pt
/// box paints the ink at the measured 20 pt.
const MOBILE_ENTRY_GLYPH: f32 = 26.0;
/// Mobile Archived entry label gap past the icon seat:
/// the frame's label ink starts 78 pt from the panel
/// edge, where the desktop seat started it near 85 pt
/// at phone width, so the label stands 18 pt past the
/// 44 pt seat and the panel's 16 pt side pad.
const MOBILE_ENTRY_LABEL_GAP: f32 = 18.0;
/// Gap the Archived entry label keeps from its count: the
/// egui entry row ellipsizes the label 8 pt short of the
/// count, so a long localized name never paints under it.
const ENTRY_LABEL_COUNT_GAP: f32 = 8.0;
/// Filter chip height (ui-kit `CHIP_HEIGHT`).
pub const CHIP_H: f32 = 28.0;
/// Filter chip side padding inside its ring (ui-kit
/// `CHIP_PAD_X`): the painted chip measures its label
/// plus twice this, the ring standing inside the seat,
/// so the padding the layout adds beside the 1 pt ring
/// is this less the ring.
const CHIP_PAD_X: f32 = 12.0;
/// Mobile header row height below the native panel
/// width: the frozen Android frame's title row stands
/// taller than the desktop 40 pt disc row, and the
/// plain header seats centre in it.
const MOBILE_HEADER_H: f32 = 48.0;
/// Mobile search pill height: the batch 95 anatomy
/// measures the frozen frame's pill at 51.5 pt
/// against the capture's 48 pt, so the phone search
/// bar stands 52 pt at this panel's measure, over
/// the desktop 40 pt pill.
const MOBILE_SEARCH_H: f32 = 52.0;
/// Mobile search pill seat under the header row:
/// with no panel top pad below the native width the
/// 48 pt header row plus this 11 pt seat puts the
/// pill top at the frame's measured 59 pt, where
/// the desktop top pad and the old 12 pt seat left
/// it at 68 pt.
const MOBILE_SEARCH_TOP_GAP: f32 = 11.0;
/// Mobile search pill side margin: the anatomy
/// measures the frame's pill 13 pt from each panel
/// edge against the capture's 16 pt left and 17 pt
/// right, the panel side pad and its right border,
/// so the pill wrapper pulls out of the panel pad
/// to this margin on both sides.
const MOBILE_SEARCH_MARGIN: f32 = 13.0;
/// Mobile search pill side padding inside the pill:
/// the wider pill on its 13 pt margin keeps the
/// search glyph and hint at their measured seats
/// only with 24 pt inside, over the 20 pt the
/// narrower pill carried.
const MOBILE_SEARCH_PAD_X: f32 = 24.0;
/// Mobile chip row seat under the search pill: the
/// anatomy measures the frame's pill-to-chips gap
/// at 26.5 pt against the capture's 16 pt, so the
/// chip row stands 26 pt under the pill and its
/// top lands at the measured 137 pt with the pill
/// top and height above it.
const MOBILE_CHIP_TOP_GAP: f32 = 26.0;
/// Mobile filter chip height: the batch 114 capture
/// paints the chip y 137 to 168.5 pt with its label
/// ink top at 147 pt, where the frozen frame paints
/// 137 to 170 pt with the label top at 148 to
/// 148.5 pt, so the chip stands 33.5 pt tall over
/// the 32 pt it stood and the desktop 28 pt chip:
/// the foot lands on the frame's 170 pt and the
/// centred label drops toward its frame seat. The
/// entry seat and row below give the 1.5 pt back,
/// so the chat rows stand whole.
const MOBILE_CHIP_H: f32 = 33.5;
/// Mobile chip side padding inside its ring: the
/// frozen frame's selected chip seats its label
/// 14 pt from the ring, over the desktop 12 pt.
const MOBILE_CHIP_PAD_X: f32 = 14.0;
/// Mobile header glyph size: the frozen frame's
/// camera and kebab glyphs stand near 24 pt, over
/// the desktop menu step.
const MOBILE_HEADER_GLYPH: f32 = 24.0;
/// Mobile header camera glyph size: the batch 105
/// row 0 anatomy over the 9c62f57c capture rests
/// the frame's camera ink 22 by 20 pt with 931
/// bright pixels against the capture's 21 by 18 pt
/// and 786 at the shared 24 pt step, the Material
/// outline carrying a thinner stroke and a toothed
/// lens ring where the phone glyph stands a thick
/// smooth ring, and no WDS camera asset stands in
/// packaging to paint instead. The camera seat
/// alone takes the 26 pt step, projecting ink near
/// 22.75 by 19.5 pt and near the frame's ink area,
/// centred on the same seat; the kebab and search
/// glyphs keep the 24 pt step their measured ink
/// already matches.
const MOBILE_CAMERA_GLYPH: f32 = 26.0;
/// Mobile header seat gap between the camera and
/// kebab seats: the capture pitched their centres
/// 48 pt apart, the 40 pt seats over the 8 pt row
/// gap, where the frozen frame pitches them 45.5 pt,
/// so the seats stand 5.5 pt apart.
const MOBILE_HEADER_SEAT_GAP: f32 = 5.5;
/// Mobile header seat shift toward the right edge:
/// the batch 113 capture rests both header glyphs
/// exactly 1 pt right of the frozen frame at the
/// same ink width, height and top, the camera ink
/// at 325.5 to 347 pt against the frame's 324.5
/// to 346 and the kebab ink at 379.5 to 384 pt
/// against 378.5 to 383, so the header row rides
/// 12 pt into the panel's 16 pt side pad where it
/// rode 13. The kebab disc then closes 4 pt from
/// the panel edge and its centre stands 24 pt in,
/// the frame's seat, and the camera ink lands on
/// the frame's edges at the standing pitch.
const MOBILE_HEADER_SEAT_SHIFT: f32 = 12.0;
/// Mobile chat row height: the batch 101 anatomy
/// measures the frozen frame's row pitch at 81.88 pt
/// at this panel's measure against the capture's
/// 76 pt, so the nominal pitch stands 82 pt, over
/// the desktop 72 pt row.
const MOBILE_ROW_H: f32 = 82.0;
/// Mobile avatar diameter: the same anatomy measures
/// the frame's avatar at 51.45 pt against the
/// capture's 48 pt, so the nominal diameter stands
/// 51.5 pt, seated with its left edge 12 pt from
/// the row's left edge, the frame's 12.75 pt seat
/// once the row's own border stands inside it.
const MOBILE_AVATAR: f32 = 51.5;
/// Mobile avatar left seat inside the row: the
/// standing 12 pt seat, held apart from the text
/// column offset below so the wider avatar and the
/// wider gap past it do not drag the avatar right
/// off its measured seat the way centring it in
/// the text column seat did.
const MOBILE_AVATAR_LEFT: f32 = 12.0;
/// Mobile text column offset: the batch 103 anatomy
/// of the 0cf08f11 capture against the frozen frame,
/// both read at pt = px / 2 after the frame scales
/// to the capture width, rests the name and preview
/// ink at 80.5 pt against the frame's 77.5 pt, the
/// avatar closing at 64.5 pt against 65 pt. The
/// column therefore stands 2.5 pt left of the batch
/// 102 seat, so the ink lands on the frame's seat
/// past the row border and the gap past the avatar
/// stands 13 pt against the measured 12.5 pt.
const MOBILE_TEXT_X: f32 = 76.5;
/// Mobile preview pull under the title: the batch
/// 103 anatomy measures the title-to-preview ink
/// gap at 5.5 pt on the 0cf08f11 capture against
/// the frozen frame's 9.5 pt, the batch 102 pull
/// overshooting the frame. The snippet line alone
/// pulls up 3.5 pt below the native width, landing
/// the ink gap near 9.5 pt with the title and
/// preview sizes and line heights standing whole;
/// the centred column reseats the title 2 pt up
/// and the pin and badge ride the preview line.
const MOBILE_SNIPPET_PULL: f32 = -3.5;
/// Mobile row text lift: batch 120 full-scope anatomy
/// seats the name and preview ink 2.5 to 3 pt under
/// the frozen frame on every row below the first
/// (the first row 2 pt), while the avatar seat is
/// exact, so the centred text column stands 2 pt
/// high against the avatar centre on the frame.
/// The column alone lifts 2 pt below the native
/// width; the desktop column keeps its seat whole.
const MOBILE_ROW_TEXT_LIFT: f32 = -2.0;
/// Mobile right seat: the frame's time, badge and
/// preview ink ends 38 px short of the right edge,
/// 16 pt at this measure, over the desktop 6 pt pad
/// that left the trailing cluster hugging the edge.
const MOBILE_ROW_PAD_RIGHT: f32 = 16.0;
/// Mobile new-chat floating button side: measured
/// 137 px square on the frozen frame, the 60 pt phone
/// button at this panel's measure (137 of 921 frame
/// pixels across the 405 pt panel), over the desktop
/// header's 40 pt green disc.
const MOBILE_FAB_SIZE: f32 = 60.0;
/// Mobile floating button corner radius: the frame's
/// green shape reaches its full width about 36 px
/// below its flat top edge, a 16 pt circular corner at
/// this measure, never the desktop disc's full round.
const MOBILE_FAB_RADIUS: f32 = 16.0;
/// Mobile floating button seat from the panel's right
/// and bottom edges: the frame's green shape ends
/// 17.5 pt from the right edge and 17.5 pt above its
/// navigation divider, its ink spanning 327.5 to
/// 387.5 pt across and 555 to 615.5 pt down the
/// bottom-aligned frame. The 17 pt seat this replaces
/// landed the shape half a point right and low on
/// both axes. In portrait the panel ends above the
/// bottom navigation bar, so the seat floats the
/// button over that bar.
const MOBILE_FAB_INSET: f32 = 17.5;
/// Mobile floating button glyph size: the filled WDS
/// chat-plus mark on a 25 pt box, so its ink stands
/// 21.5 pt wide and 16.5 pt tall inside the 60 pt
/// green shape, the dark bubble the Android button
/// carries measured on the frozen frame. The 28 pt
/// box this replaces painted the ink 25 by 18.5 pt,
/// a sixth over the frame on both axes, and centred
/// on its ink a point right of the frame seat; the
/// mark now stands on its design grid, whose ink
/// centre sits half a point left of the button
/// centre as the frame's does, landing the ink on
/// the frame bbox whole.
const MOBILE_FAB_GLYPH: f32 = 25.0;
/// Minimum mobile touch target: the Android 48 pt
/// floor. Several painted mobile controls stand
/// under it on purpose, the frozen frame's own
/// anatomy (33.5 pt chips, 40 pt header seats, the
/// 45 pt Archived entry, the 24 pt search clear
/// seat), so their hit boxes grow to this floor
/// around the painted shape while every painted
/// seat, size and pitch stands whole. Controls
/// already at or over the floor (the 60 pt
/// floating button, the 82 pt rows, the 52 pt
/// search pill) keep their painted box as the hit
/// box. The desktop construction keeps its own
/// 32 pt hit floor and never reads this.
pub(crate) const MOBILE_TOUCH_MIN: f32 = 48.0;
/// The hit size for one painted mobile control:
/// the painted size raised to the touch floor.
/// Desktop controls pass `mobile` false and keep
/// the painted size exactly.
fn touch_hit(painted: f32, mobile: bool) -> f32 {
    if mobile { painted.max(MOBILE_TOUCH_MIN) } else { painted }
}
/// The chip hit height: the touch floor plus
/// half a point on mobile. The painted pill
/// stands 33.5 pt, so a 48 pt box centred on it
/// seats its top a quarter point off the device
/// pixel grid at the capture scale and the pill
/// rasterizes half a pixel high; 48.5 pt grows
/// by a whole 15 pt, half of it a clean 7.5, and
/// the pill paints on its measured seat whole.
fn chip_hit_h(theme: Theme) -> f32 {
    let (chip_h, _) = chip_measures(theme);
    if mobile_panel(theme) { MOBILE_TOUCH_MIN + 0.5 } else { chip_h }
}
/// Lists chevron disc diameter: the egui dropdown
/// button's 28 pt disc at the chip row's right end.
const CHEVRON_DISC: f32 = 28.0;
/// Width of the mobile chip strip's right edge fade:
/// the counted chips outgrow the portrait strip, so
/// the chip resting at the right edge fades into the
/// panel ground instead of
/// resting hard cut, and the strip's trailing pad
/// lets it scroll whole clear of the fade.
const CHIP_STRIP_FADE_W: f32 = 24.0;
/// The fade's eight stepped alpha bands, left to
/// right: no gradient paint stands in this shell, so
/// the panel ground steps in over the clipped chip.
/// Eight bands at 3 pt each step finer than the four
/// 6 pt bands that read as stripes over the cut chip,
/// and the last band stands opaque so the chip
/// dissolves into the ground at the strip edge
/// instead of resting hard cut under a translucent
/// band, the `c25b18ec` mobile frame.
const CHIP_STRIP_FADE_ALPHAS: [u8; 8] = [32, 64, 96, 128, 160, 192, 224, 255];
/// Width of the chip strip's trailing pad: at least
/// the fade's width, so the last chip scrolls whole
/// clear of the fade instead of resting under its
/// stepped bands.
const CHIP_STRIP_END_PAD: f32 = 24.0;
/// The native list panel width the shell paints at
/// full measure; below it the panel is the portrait
/// phone or a yielded window and the chip row takes
/// the mobile construction.
const NATIVE_PANEL_W: f32 = 440.0;
/// Whether a panel painted at this width takes the
/// mobile construction: below the native panel width
/// the panel is the portrait phone or a yielded
/// window, the same rule the chip strip's lists
/// chevron seat already follows. The shell's focus
/// registry reads this same rule over the painted
/// panel width, so its header tab order follows the
/// painted seats at every width, not the layout mode.
pub(crate) fn mobile_panel_width(panel_width: f32) -> bool {
    panel_width < NATIVE_PANEL_W
}
/// Whether the panel paints the mobile construction
/// at the theme's list measure.
fn mobile_panel(theme: Theme) -> bool {
    mobile_panel_width(theme.layout.chat_list)
}
/// The chip height and side seat for the panel's
/// construction, one seam for the counted chips, the
/// label chip, the strip fade and the trailing pad.
fn chip_measures(theme: Theme) -> (f32, f32) {
    if mobile_panel(theme) {
        (MOBILE_CHIP_H, MOBILE_CHIP_PAD_X)
    } else {
        (CHIP_H, CHIP_PAD_X)
    }
}

/// The panel's top pad for the panel's construction,
/// one seam for the panel painter and its tests.
/// Below the native width the header row stands at
/// the panel top itself, the frozen frame's seat
/// under the cropped status bar, so the title and
/// header glyphs centre at the measured drop and
/// the search pill top lands at 59 pt with its own
/// seat; the desktop top pad stands byte for byte
/// at the native width.
fn panel_top_pad(theme: Theme) -> f32 {
    if mobile_panel(theme) { 0.0 } else { theme.spacing.s2 }
}

/// The Archived entry row's measures whole: its seat
/// under the chips, its height, the icon seat width,
/// the glyph box and the label gap past the seat, one
/// seam for the row painter and its tests. At the
/// native width every desktop measure stands byte for
/// byte: the 4 pt seat over a 44 pt row, the mark
/// centred in the text column seat at the menu step,
/// the label hard past that seat.
fn entry_measures(theme: Theme) -> (f32, f32, f32, f32, f32) {
    if mobile_panel(theme) {
        (
            MOBILE_ENTRY_TOP_GAP,
            MOBILE_ENTRY_ROW_H,
            MOBILE_ENTRY_ICON_SEAT,
            MOBILE_ENTRY_GLYPH,
            MOBILE_ENTRY_LABEL_GAP,
        )
    } else {
        (theme.spacing.s1, ENTRY_ROW_H, TEXT_X, icons::SIZE_MENU, 0.0)
    }
}
/// The Archived entry label ink: the desktop primary
/// token at the native width, and below it the mobile
/// secondary register through [`preview_ink`], the
/// frozen frame's grey label over the primary ink the
/// desktop seat carried at phone width. A custom
/// secondary stands in either scheme.
fn entry_label_ink(theme: Theme) -> Color {
    if mobile_panel(theme) {
        preview_ink(theme)
    } else {
        theme.colors.text_primary
    }
}
/// The chip and Archived entry label weight: medium
/// at the native width, and below it the frozen
/// frame's regular weight, whose chip stems measure
/// 2 px and Archived stems 2 px at the capture scale
/// against the 3 px and 4 px medium painted there.
/// One seam for the counted chips, the label and
/// list chips, and the Archived entry, so the home
/// chrome changes weight at one width.
fn home_label_weight(theme: Theme) -> FontWeight {
    if mobile_panel(theme) {
        FontWeight::NORMAL
    } else {
        FontWeight::MEDIUM
    }
}
/// The selected chip's ink: the desktop accent, and
/// in the mobile dark construction the frozen
/// frame's pale green label ink (measured
/// #EAFFED) over the accent, which reads far too
/// saturated at phone measure. A custom accent
/// stands: only the native dark accent takes the
/// measured ink. Light keeps the accent, no light
/// phone frame stands to measure against.
fn chip_selected_ink(theme: Theme) -> Color {
    if mobile_panel(theme) && theme.is_dark() && theme.colors.accent.hex == 0x21_c063 {
        Color::opaque(0xea_ffed)
    } else {
        theme.colors.accent
    }
}
/// The unselected chip's ink: the desktop secondary
/// token, and in the mobile dark construction the
/// frozen frame's measured #9BA0A4 (155,160,164),
/// a step brighter than the shared #989CA0
/// (152,156,160) secondary and faint rungs the
/// search hint and the Archived label paint true
/// on, so the chip alone takes its measured ink
/// and the shared tokens do not move. A custom
/// faint token stands: only the native dark faint
/// rung, the desktop #8F8F8F or the portrait
/// ground's #989CA0, takes the measured ink. Light
/// keeps its secondary token, no light phone frame
/// stands to measure against.
fn chip_unselected_ink(theme: Theme) -> Color {
    if mobile_panel(theme)
        && theme.is_dark()
        && matches!(theme.colors.text_faint.hex, 0x8f_8f8f | 0x98_9ca0)
    {
        Color::opaque(0x9b_a0a4)
    } else if mobile_panel(theme) && theme.is_dark() {
        theme.colors.text_faint
    } else {
        theme.colors.text_secondary
    }
}
/// The Archived entry icon ink: the secondary token
/// at the native width and in light, and in the
/// mobile dark construction the frozen frame's
/// measured #949A9E (148,154,158), a step darker
/// than the shared #989CA0 (152,156,160) secondary
/// rung the search hint and the entry label paint
/// true on, so the mark alone takes its measured
/// ink and the shared token does not move. A custom
/// secondary stands: only the native dark secondary
/// rung, the desktop #B0B0B0 or the portrait
/// ground's #989CA0, takes the measured ink.
fn entry_icon_ink(theme: Theme) -> Color {
    if mobile_panel(theme)
        && theme.is_dark()
        && matches!(theme.colors.text_secondary.hex, 0xb0_b0b0 | 0x98_9ca0)
    {
        Color::opaque(0x94_9a9e)
    } else {
        theme.colors.text_secondary
    }
}

/// The plain row height for the panel's construction:
/// the desktop measure at the native width, the frozen
/// frame's pitch below it. The shell's page step and
/// menu anchor fallback read this same rule, so a
/// narrow panel pages by the rows it paints.
#[must_use]
pub fn row_h(mobile: bool) -> f32 {
    if mobile { MOBILE_ROW_H } else { ROW_H }
}

/// The row measures for the panel's construction: row
/// height, avatar diameter, text column offset and
/// right seat, one seam for the row painter, the
/// avatar seat and their tests. At the native width
/// every desktop measure stands byte for byte.
pub(crate) fn row_measures(theme: Theme) -> (f32, f32, f32, f32) {
    if mobile_panel(theme) {
        (MOBILE_ROW_H, MOBILE_AVATAR, MOBILE_TEXT_X, MOBILE_ROW_PAD_RIGHT)
    } else {
        (ROW_H, theme.layout.avatar_list, TEXT_X, theme.spacing.s1_5)
    }
}

/// The avatar's left seat inside its text column
/// width, one seam for the avatar painter and its
/// tests. At the native width the avatar stands
/// centred in the seat, its left edge at half the
/// slack, byte for byte. Below it the avatar holds
/// its measured 12 pt seat while the text column
/// stands wider past it, so the measured gap past
/// the avatar stands without the avatar itself
/// drifting right off the frame's seat.
pub(crate) fn avatar_left(theme: Theme) -> f32 {
    if mobile_panel(theme) {
        MOBILE_AVATAR_LEFT
    } else {
        (TEXT_X - theme.layout.avatar_list) / 2.0
    }
}

/// The snippet line's top margin for the panel's
/// construction, one seam for the snippet painter
/// and its tests. At the native width no margin
/// stands and the desktop title-to-preview rhythm
/// paints byte for byte; below it the preview
/// pulls up to the frame's measured ink gap.
pub(crate) fn snippet_top_margin(theme: Theme) -> f32 {
    if mobile_panel(theme) {
        MOBILE_SNIPPET_PULL
    } else {
        0.0
    }
}

/// The row list's side margins for the panel's
/// construction, one seam for the list painter and
/// its tests. The mobile row measures above read
/// from the panel edges themselves, the frozen
/// frame's seats, but the list rested inside the
/// panel's 16 pt side pad, so the pad counted
/// twice: the batch 99 anatomy measured the avatar
/// 29 pt from the left edge against the frame's
/// 12.75 pt, the time 34.5 pt from the right edge
/// against 18 pt and the badge 34 pt against
/// 17 pt, the title carried the same pad right.
/// Below the native width the list alone pulls out
/// of the pad, left by the pad and right by the
/// pad and the panel's right border, so the rows
/// stand at the full panel width and their
/// measures read absolute, the row's own 1 pt
/// border inside them. The header, search pill,
/// chips and Archived entry above keep the pad
/// seats they were measured on; no chrome seat
/// moves. At the native width both margins stand
/// at zero and the desktop list keeps its seat
/// inside the pad byte for byte.
fn row_list_margins(theme: Theme) -> (f32, f32) {
    if mobile_panel(theme) {
        (-theme.spacing.s4, -theme.spacing.s4 - 1.0)
    } else {
        (0.0, 0.0)
    }
}

/// The preview ink: the desktop secondary token, and in
/// the mobile dark construction the frozen frame's
/// measured grey (core near #8E9397) over the far
/// brighter desktop secondary, which read as a second
/// title line at phone measure. A custom secondary
/// stands: only the native dark token takes the
/// measured ink. Light keeps its token, no light phone
/// frame stands to measure against.
pub(crate) fn preview_ink(theme: Theme) -> Color {
    if mobile_panel(theme) && theme.is_dark() && theme.colors.text_secondary.hex == 0xb0_b0b0 {
        Color::opaque(0x8e_9397)
    } else {
        theme.colors.text_secondary
    }
}

/// The unread green: the desktop accent and badge fill,
/// and in the mobile dark construction the frozen
/// frame's measured lighter green (badge core near
/// #5CBD6C, the unread time in the same register) over
/// the saturated desktop accent. A custom accent or
/// badge fill stands: only the native dark tokens take
/// the measured green. Light keeps its tokens, no
/// light phone frame stands to measure against.
pub(crate) fn unread_green(theme: Theme, native: Color) -> Color {
    if mobile_panel(theme) && theme.is_dark() && native.hex == 0x21_c063 {
        Color::opaque(0x5c_bd6c)
    } else {
        native
    }
}

/// Unread badge height and minimum width (ui-kit `BADGE_HEIGHT`).
pub const BADGE_H: f32 = 20.0;
/// Muted bell glyph size: the egui row draws `BellOff` at
/// the icon grid's row step beside the timestamp.
const MUTE_BELL_SIZE: f32 = icons::SIZE_ROW;
/// Pin glyph size: the egui row draws `Pin` at the icon
/// grid's badge step, resting (unfilled), in the faint ink.
const PIN_GLYPH_SIZE: f32 = icons::SIZE_BADGE;
/// Delivery tick glyph size: the egui row shares the
/// bubble meta glyph size, the icon grid's row step, for
/// the ticks and the sending clock alike.
const TICK_GLYPH_SIZE: f32 = icons::SIZE_ROW;
/// Header row height and the green new-chat disc diameter:
/// ui-kit `green_circle_button` stands 40 pt, and the row
/// keeps that height in the Archived back form too.
const HEADER_DISC: f32 = 40.0;
/// Header kebab disc diameter: ui-kit `panel_kebab` is the
/// shared icon button at 32 pt, the hit-target floor, not
/// a second 40 pt disc beside the new-chat circle. Its
/// glyph stays the menu step, the egui snap of 32 x 0.58.
const KEBAB_DISC: f32 = 32.0;
/// New-chat glyph size inside the green disc: ui-kit
/// `green_circle_button` draws its mark at 22 pt, above
/// the menu grid step the plain header discs carry.
const NEW_CHAT_GLYPH: f32 = 22.0;
/// Search clear seat: the ui-kit search pill keeps a
/// 24 pt slot inside the 40 pt field so the pill geometry
/// never moves when a query lands.
const SEARCH_CLEAR_SEAT: f32 = 24.0;
/// Search clear wash disc inside its seat: the ui-kit
/// pill paints the hover and focus disc at radius 11,
/// not across the whole 24 pt slot.
const SEARCH_CLEAR_DISC: f32 = 22.0;
/// Search clear glyph size: the ui-kit pill draws the
/// cross at 15 pt inside that disc.
const SEARCH_CLEAR_GLYPH: f32 = 15.0;
/// Hover group for the search clear disc, so the wash
/// lights from the whole seat, the egui expanded hit
/// rect's reach, not only from the painted disc.
const SEARCH_CLEAR_GROUP: &str = "chat-list-search-clear-group";
/// Archived back disc diameter: the egui filtered back
/// row's 28 pt icon button, smaller than the plain
/// header's action discs because the destination header
/// carries no actions of its own.
const BACK_DISC: f32 = 28.0;
/// Text column offset from the row's left edge (ui-kit `TEXT_X`):
/// the 49 pt avatar ends at 56.5, the text starts at 68.
const TEXT_X: f32 = 68.0;
/// The hover chevron's square, the egui `hover_menu_rect`
/// measure, and the snippet reserve it keeps: the square
/// ends 4 pt short of the row's right edge, so its left
/// edge stands 32 pt short, and the preview truncates
/// 6 pt short of that, 38 pt short of the row's right
/// edge, the egui right limit while the chevron stands.
pub const CHEVRON_SIZE: f32 = 28.0;
/// The preview truncation reserve while the chevron stands.
pub const CHEVRON_RESERVE: f32 = 38.0;

/// Focus stop ids for the header, the search pill, the
/// filter chips, the Archived entry, the empty-state link
/// and the selection bar, the same strings the elements
/// stamp, so the shell registry, the painted ring and the
/// keyboard activation cannot disagree about identity.
/// Every painted control the egui list makes focusable
/// stands here: the back chevron, the kebab, the new-chat
/// disc and its mobile floating-button form, the mobile
/// header camera seat, the search
/// editor and its clear disc, the four
/// chips, the standing label chip, the desktop lists
/// chevron, the Archived entry and the empty-state
/// link, beside the selection bar and the row list.
pub const FOCUS_BACK: &str = "chat-list-back";
/// The header kebab's stop.
pub const FOCUS_KEBAB: &str = "chat-list-menu";
/// The green new-chat disc's stop, shared by the
/// mobile floating button that replaces the disc
/// below the native panel width, so the label, the
/// keyboard door and the action name one control.
pub const FOCUS_NEW_CHAT: &str = "chat-list-new-chat";
/// The mobile header camera seat's stop.
pub const FOCUS_CAMERA: &str = "chat-list-camera";
/// The search pill's stop: landing on it edits the
/// query, the egui editor's own focus.
pub const FOCUS_SEARCH: &str = "chat-list-search";
/// The search clear disc's stop, while a query stands.
pub const FOCUS_SEARCH_CLEAR: &str = "chat-list-search-clear";
/// The standing label chip's stop.
pub const FOCUS_LABEL_CHIP: &str = "chat-list-label-chip";
/// The filter row's lists chevron stop, desktop only:
/// the mobile chip row paints no chevron disc.
pub const FOCUS_FILTER_CHEVRON: &str = "chat-list-filter-chevron";
/// The Archived entry row's stop.
pub const FOCUS_ARCHIVED_ENTRY: &str = "chat-list-archived";
/// The selection bar's close stop.
pub const FOCUS_SELECTION_CLOSE: &str = "chat-list-selection-close";
/// The selection bar's archive stop.
pub const FOCUS_SELECTION_ARCHIVE: &str = "chat-list-selection-archive";
/// The selection bar's mute stop.
pub const FOCUS_SELECTION_MUTE: &str = "chat-list-selection-mute";
/// The selection bar's mark-read stop.
pub const FOCUS_SELECTION_READ: &str = "chat-list-selection-read";
/// The selection bar's delete stop.
pub const FOCUS_SELECTION_DELETE: &str = "chat-list-selection-delete";
/// The empty-state link's stop, while a link stands.
pub const FOCUS_EMPTY_LINK: &str = "chat-list-empty-link";
/// The row list's own stop.
pub const FOCUS_LIST: &str = "chat-list";

/// The focus stop one filter chip stands on, so the
/// painted chip, the shell registry and the keyboard
/// record agree. `None` for a filter with no chip: the
/// Archived destination is an entry row, not a chip.
#[must_use]
pub fn chip_focus_stop(filter: ChatFilter) -> Option<&'static str> {
    match filter {
        ChatFilter::All => Some("chat-list-chip-all"),
        ChatFilter::Unread => Some("chat-list-chip-unread"),
        ChatFilter::Favorites => Some("chat-list-chip-favorites"),
        ChatFilter::Groups => Some("chat-list-chip-groups"),
        ChatFilter::Archived => None,
    }
}

/// The focus stop one custom-list chip stands on in
/// the mobile strip, its list id behind the prefix so
/// the painted chip, the shell registry and the
/// keyboard pick name the same list.
#[must_use]
pub fn list_chip_stop(id: &str) -> String {
    format!("chat-list-list-chip-{id}")
}

/// The custom lists the mobile strip paints behind
/// the four built-in chips, in the model's list
/// order: id, name and whether the list filter
/// stands on it. Built-in kinds and predefined
/// labels keep their own doors and paint no chip,
/// the lists dropdown rule. The desktop strip
/// paints only the standing list's chip beside its
/// chevron, so this set is the mobile construction
/// alone.
#[must_use]
pub fn mobile_list_chips(model: &DemoModel) -> Vec<(String, String, bool)> {
    model
        .labels()
        .into_iter()
        .filter(|label| label.is_custom_list())
        .map(|label| {
            (
                label.id.clone(),
                label.name.clone(),
                model.label_filter() == Some(label.id.as_str()),
            )
        })
        .collect()
}

/// The strip index one focused stop stands at, in painted
/// chip order with the standing label chip behind the
/// four, so the reveal scrolls to the child the ring
/// paints on. `None` for every stop outside the strip, a
/// label stop whose chip no longer stands and the lists
/// chevron included: the chevron stands fixed beside
/// the strip on desktop and paints no disc at all on
/// mobile, so it never rides the strip.
fn chip_focus_index(focused_stop: Option<&str>, label_count: usize) -> Option<usize> {
    let stop = focused_stop?;
    if label_count > CHIPS.len() && stop == FOCUS_LABEL_CHIP {
        return Some(CHIPS.len());
    }
    CHIPS.iter().position(|&(filter, _)| chip_focus_stop(filter) == Some(stop))
}

/// The action one header, search, chip, entry or
/// selection-bar focus stop activates on Enter or Space,
/// the keyboard door to the same picks the pointer makes.
/// `None` for any other stop, the row list and the
/// empty-state link included: the list walk owns the
/// list's Enter, and the link's pick follows the empty
/// cause, so [`empty_link`] resolves it instead.
#[must_use]
pub fn control_action(stop: &str) -> Option<ChatListAction> {
    match stop {
        FOCUS_BACK => Some(ChatListAction::SelectFilter(ChatFilter::All)),
        FOCUS_KEBAB => Some(ChatListAction::OpenMenu),
        FOCUS_NEW_CHAT => Some(ChatListAction::NewChat),
        FOCUS_CAMERA => Some(ChatListAction::OpenCamera),
        FOCUS_LABEL_CHIP => Some(ChatListAction::ClearLabelFilter),
        _ if stop.starts_with("chat-list-list-chip-") => Some(ChatListAction::SelectLabel(
            stop["chat-list-list-chip-".len()..].to_owned().into(),
        )),
        FOCUS_FILTER_CHEVRON => Some(ChatListAction::OpenLabelFilter),
        FOCUS_ARCHIVED_ENTRY => Some(ChatListAction::OpenArchived),
        FOCUS_SEARCH => Some(ChatListAction::FocusSearch),
        FOCUS_SEARCH_CLEAR => Some(ChatListAction::ClearSearch),
        _ if chip_focus_stop(ChatFilter::All) == Some(stop) => {
            Some(ChatListAction::SelectFilter(ChatFilter::All))
        }
        _ if chip_focus_stop(ChatFilter::Unread) == Some(stop) => {
            Some(ChatListAction::SelectFilter(ChatFilter::Unread))
        }
        _ if chip_focus_stop(ChatFilter::Favorites) == Some(stop) => {
            Some(ChatListAction::SelectFilter(ChatFilter::Favorites))
        }
        _ if chip_focus_stop(ChatFilter::Groups) == Some(stop) => {
            Some(ChatListAction::SelectFilter(ChatFilter::Groups))
        }
        FOCUS_SELECTION_CLOSE => Some(ChatListAction::SelectionClose),
        FOCUS_SELECTION_ARCHIVE => Some(ChatListAction::SelectionBulk(BulkAction::Archive)),
        FOCUS_SELECTION_MUTE => Some(ChatListAction::SelectionBulk(BulkAction::Mute)),
        FOCUS_SELECTION_READ => Some(ChatListAction::SelectionBulk(BulkAction::MarkRead)),
        FOCUS_SELECTION_DELETE => Some(ChatListAction::SelectionBulk(BulkAction::Delete)),
        _ => None,
    }
}

/// What one Escape press does to the chat search, the
/// egui two-step way out: a live query clears first and
/// the press goes no further, wherever the keyboard
/// stands on the list, and only an already-empty field
/// surrenders its edit. `None` while no query stands and
/// the field holds no edit, so the press peels the layer
/// behind the list instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchEscape {
    /// Clear the live query and stay: the edit and the
    /// ring stand where they stood, bar a ring on a
    /// control the clear unpaints.
    ClearQuery,
    /// Surrender the empty field's edit.
    SurrenderEdit,
}

/// The Escape step for the standing query and edit.
#[must_use]
pub fn search_escape(query_live: bool, editing: bool) -> Option<SearchEscape> {
    if query_live {
        Some(SearchEscape::ClearQuery)
    } else if editing {
        Some(SearchEscape::SurrenderEdit)
    } else {
        None
    }
}

/// The focus stop one selection-bar bulk action stands
/// on, so a pointer pick and the keyboard record agree.
#[must_use]
pub fn bulk_focus_stop(action: BulkAction) -> &'static str {
    match action {
        BulkAction::Archive => FOCUS_SELECTION_ARCHIVE,
        BulkAction::Mute => FOCUS_SELECTION_MUTE,
        BulkAction::MarkRead => FOCUS_SELECTION_READ,
        BulkAction::Delete => FOCUS_SELECTION_DELETE,
    }
}

/// Where the hover chevron stands inside the snippet
/// line: absolute at its right end, ending 4 pt short of
/// the row's right edge (the text column pads 6, so 2 pt
/// past the line's right edge) and centred on the line,
/// overlaying the pin and badge end exactly as the egui
/// `hover_menu_rect` overlays them. Returns the right
/// and top offsets; the chevron never stands in flow, so
/// its 28 pt square cannot raise the text column or
/// shift the title when it appears.
#[must_use]
pub fn chevron_offsets(snippet_height: f32) -> (f32, f32) {
    let height = if snippet_height.is_finite() && snippet_height > 0.0 {
        snippet_height.min(16_384.0)
    } else {
        CHEVRON_SIZE
    };
    (-2.0, (height - CHEVRON_SIZE) / 2.0)
}

/// Caller-owned list state: the variable-height list state
/// that must survive across frames for `list` to keep its
/// position and measured row heights.
#[derive(Debug, Default)]
pub struct ChatListState {
    /// Scroll position and measured heights of the row list.
    pub scroll: crate::r#virtual::VariableScroll,
    /// The row under the pointer, whose hover chevron
    /// stands (the native visible door to the row menu).
    pub hovered: Option<ChatId>,
    /// The keyboard-focused row, whose focus ring stands
    /// and whose menu the Menu key opens.
    pub focused: Option<ChatId>,
    /// The row list's painted top edge in window points,
    /// captured each frame: the keyboard walk's page size
    /// reads the real chrome height (the Archived explainer
    /// wraps), never a flat estimate. Zero until the first
    /// paint.
    pub rows_top: Rc<Cell<f32>>,
    /// Each painted row's bottom edge in window points,
    /// captured at prepaint: the Menu key anchors its menu
    /// under the focused row's real bottom, parent-line rows
    /// standing taller than plain ones, never an index times
    /// one height estimate.
    pub row_bottoms: Rc<RefCell<BTreeMap<ChatId, f32>>>,
    /// Scroll position of the filter chip strip, kept
    /// across frames so a keyboard landing can reveal
    /// the focused chip inside the sideways overflow
    /// and the strip holds its place across renders.
    pub chip_scroll: crate::r#virtual::StandingScroll,
    /// The standing keyboard landing last revealed in
    /// the chip strip: the reveal queues when focus
    /// lands on a chip and again when the strip measure
    /// or a painted label up to that chip changes under
    /// that landing, never while both stand unchanged,
    /// so a hand scroll of the strip is not fought by
    /// the ring it already shows.
    chip_revealed: RefCell<Option<ChipRevealLatch>>,
    /// The focused row landing last revealed in the row
    /// list, its chat and standing index: Tab lands on
    /// the one list stop, not on a row stop, so the
    /// landing queues the reveal the arrow walk queues
    /// for itself, and a reorder that moves the focused
    /// row to another index queues it again, never while
    /// both stand unchanged, so a hand scroll of the
    /// list is not fought by the ring it already shows.
    row_revealed: RefCell<Option<(ChatId, usize)>>,
    /// The standing chip and archived words, one
    /// seat per shipped locale and panel
    /// construction: the counts each
    /// seat was built under and the shared labels
    /// themselves, so the paint and the focus
    /// registry clone one label form instead of
    /// formatting a counted chip, copying the
    /// label chip name and joining the archived
    /// label in each phase, a replay under the
    /// same counts formats nothing at all, and a
    /// locale standing again behind the other
    /// takes its seat whole instead of rebuilding
    /// every word the move away left standing.
    chip_words: RefCell<[Option<Rc<ChipLabels>>; Locale::ALL.len() * 2]>,
    /// The tally standing under one roster
    /// stamp beside the tally seats it answers
    /// for: the all-archived tally with the
    /// selection it answers for, so the first
    /// phase of a later generation answers off
    /// the stamp while the roster stands, and a
    /// snapshot assembled fresh under a fresh
    /// stamp answers off the seats standing
    /// equal row for row, or off the same seats
    /// standing in another order behind their
    /// sorted seats, instead of hashing each
    /// chat id into the picked set again. A
    /// seat moving pays the one tally walk and
    /// stands in its place.
    standing_counts: RefCell<Option<StandingCounts>>,
    /// The frame legs one phase resolved, stamped
    /// with its paint generation and the legs they
    /// were read under: the counts and the
    /// all-archived tally, the standing label name
    /// and the empty link, resolved once by the
    /// paint or, behind no paint, by the registry,
    /// and taken whole by every later phase of the
    /// same generation while those legs stand, so
    /// no phase pays the counts pass, the label
    /// roster scan or the visible run again. A new
    /// generation resolves fresh, so no later frame
    /// reuses legs a roster move left behind.
    frame_legs: RefCell<Option<FrameLegs>>,
}

/// The chip landing one reveal queued against: the chip
/// index plus the strip width and the painted labels
/// up to and including that chip, so a resize that
/// narrows the strip, a count that widens an earlier
/// chip or the focused chip itself, or a renamed
/// focused label chip re-queues the reveal for a ring
/// the change could clip, while an unchanged landing
/// queues nothing. Labels after the focused chip stay
/// out of the key: they move neither its left edge,
/// set by the chips before it, nor its right edge,
/// set by its own width, so their change cannot clip
/// the ring and must not pull the strip back from a
/// hand scroll.
#[derive(Debug, PartialEq)]
struct ChipRevealLatch {
    index: usize,
    strip_width_bits: u32,
    label_prefix: Vec<SharedString>,
}

/// The chip and archived words standing under
/// one set of counts: the tally the phases read
/// beside the shared labels themselves, the
/// counts standing once inside those labels
/// instead of copying beside them in every
/// phase's answer, so a tally move alone, a
/// pick landing or leaving, answers fresh
/// beside labels standing whole instead of
/// rebuilding every label for a leg no label
/// names.
#[derive(Debug, Clone)]
pub struct StandingChipWords {
    /// Whether every eligible picked chat
    /// stands archived, tallied beside the
    /// counts instead of scanning the roster
    /// for the selection bar in each phase.
    pub all_archived: bool,
    /// The shared labels, standing by one
    /// refcount while the counts, locale and
    /// label chip name they name stand, the
    /// counts the phases read standing inside
    /// them whole.
    labels: Rc<ChipLabels>,
}

impl StandingChipWords {
    /// The four chips' counts in chip order,
    /// read off the shared labels the counts
    /// stand in instead of a copy beside them.
    #[must_use]
    pub fn counts(&self) -> [usize; 4] {
        self.labels.counts
    }

    /// The Archived destination's count, read
    /// off the shared labels the same way.
    #[must_use]
    pub fn archived_count(&self) -> usize {
        self.labels.archived_count
    }
}

impl std::ops::Deref for StandingChipWords {
    type Target = ChipLabels;

    fn deref(&self) -> &ChipLabels {
        &self.labels
    }
}

/// The shared chip and archived labels under
/// one set of counts and one locale: the
/// painted labels the paint clones and the
/// borrowed words the focus registry
/// registers from, built once where they move
/// and reused part by part behind a move, a
/// chip whose count stands keeping its label
/// whole while the chip beside it rebuilds,
/// and the Archived words keeping theirs
/// while the archived count stands. One seat
/// stands per locale and panel construction,
/// so either standing again takes its labels
/// whole, and the parts neither names, the
/// label chip name and the Archived count
/// word, stand
/// shared across the seats while they stand.
#[derive(Debug, Clone)]
pub struct ChipLabels {
    /// The counts the chip labels name.
    counts: [usize; 4],
    /// The Archived count the archived words
    /// name.
    archived_count: usize,
    /// The four painted chip labels in chip
    /// order.
    pub chips: [SharedString; 4],
    /// The standing label chip's painted name,
    /// while one stands.
    pub label_chip: Option<SharedString>,
    /// The Archived entry's accessible label.
    pub archived_label: SharedString,
    /// The Archived entry's painted count
    /// word.
    pub archived_count_word: SharedString,
    /// The four chips' borrowed words in chip
    /// order, for the focus registry.
    pub chip_words: [(&'static str, Option<usize>); 4],
    /// The locale the labels were built under.
    locale: Locale,
    /// Whether the labels were built under the
    /// mobile construction, whose Favorites chip
    /// stands plain where the desktop chip counts.
    mobile: bool,
}

/// The tally one roster stamp stands: the
/// all-archived tally with the selection leg
/// it answers for, its instance, pick revision
/// and count, beside the tally seats the
/// roster stood in, each row's id, eligibility
/// and archived leg in roster order. The seats
/// name the roster the tally answers for
/// whole, so a snapshot assembled fresh under
/// a fresh stamp whose seats stand equal, in
/// roster order or in another order behind
/// the sorted seats standing beside them,
/// shares the standing tally instead of
/// scanning the roster hashing each chat id
/// into the picked set again, and a seat
/// moving under equal counts, an archived leg
/// swapped between two rows the counts name
/// the same, still misses and scans whole.
/// The counts themselves stand in the model
/// and the shared labels alone, never copied
/// into this seat.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StandingCounts {
    roster_stamp: u64,
    selection: Option<(u64, u64, usize)>,
    /// The tally seats in roster order: the
    /// chat id, whether the row stands
    /// eligible for a pick and whether it
    /// stands archived, the three legs the
    /// tally reads and no other.
    seats: Vec<(ChatId, bool, bool)>,
    /// The same tally seats in sorted order,
    /// standing beside the roster order seats
    /// so a roster standing again in another
    /// order names the same seats whole by
    /// binary search instead of missing on
    /// its first moved row and paying the
    /// tally walk and its seat allocation
    /// again. The reordered walk writes the
    /// roster order seats in place as it
    /// names each row, so the roster standing
    /// again in that order answers row for
    /// row behind the seats standing leg.
    sorted_seats: Vec<(ChatId, bool, bool)>,
    /// Whether the roster order seats name a
    /// roster whole. The leg stands cleared
    /// ahead of the reordered walk writing
    /// those seats in place and stands again
    /// only once the walk and the settle
    /// behind it stand whole, so a miss or a
    /// panic mid-walk leaves the row for row
    /// read answering nothing off the seats
    /// standing part written, while the
    /// sorted seats still name the standing
    /// seats whole for the next walk.
    seats_standing: bool,
    /// The eligible picked rows and the
    /// archived among them under the
    /// selection leg, so the next revision
    /// settles by its one toggled pick.
    tally: (usize, usize),
    all_archived: bool,
}

/// The legs one phase of a generation resolved:
/// the counts, the all-archived tally, the
/// standing label name and the empty link, with
/// the generation and legs they stand under, for
/// every later phase of that generation to take
/// whole. The counts stand only where a phase
/// read them; an empty link resolved ahead of
/// them leaves that leg standing open for the
/// phase that asks.
#[derive(Debug, Clone, PartialEq)]
struct FrameLegs {
    generation: u64,
    /// The roster stamp the counts and tally
    /// answer under, so a count moving
    /// between phases of one generation
    /// resolves fresh instead of answering
    /// off legs the move left behind.
    roster_stamp: u64,
    locale: Locale,
    filter: ChatFilter,
    search_empty: bool,
    /// The label filter id standing, the leg the
    /// resolved label name answers for.
    label_filter: Option<String>,
    /// The standing label's resolved name, while
    /// the filter names a label that stands.
    label_name: Option<String>,
    /// The selection the tally answers for: its
    /// instance, pick revision and count.
    selection: Option<(u64, u64, usize)>,
    /// Whether the counts and tally stand read:
    /// the counts stand in the model and the
    /// shared labels, so the legs name the tally
    /// alone beside this leg.
    counts_standing: bool,
    tally: (usize, usize),
    all_archived: bool,
    /// The empty link resolved, while a phase
    /// asked: the outer leg says a phase resolved
    /// it, the inner whether a link stands.
    empty_link: Option<Option<(&'static str, ChatListAction)>>,
    /// The loading leg the empty link resolved
    /// under, and whether the paint resolved it:
    /// a painted link registers in the registry
    /// whatever loading leg the registry names,
    /// while a registry resolution behind no paint
    /// answers only under its own loading leg.
    empty_loading: bool,
    empty_painted: bool,
}

impl FrameLegs {
    /// Whether the stamp stands for this
    /// generation and the legs both phases name:
    /// locale, filter, search emptiness and the
    /// label filter id, the legs the label name
    /// and the empty link answer under.
    fn stands_for(&self, model: &DemoModel, locale: Locale) -> bool {
        self.generation == crate::r#virtual::paint_generation()
            && self.locale == locale
            && self.filter == model.filter()
            && self.search_empty == model.search_query().is_empty()
            && self.label_filter.as_deref() == model.label_filter()
    }
}

impl ChatListState {
    /// A list scrolled to the top.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The standing chip words for the paint: the
    /// counts and the all-archived tally read in
    /// the one pass over the chats, chip, archived
    /// and picked together, stamped with the label
    /// name for the registry phase behind this
    /// paint, and the labels cloned from the
    /// standing words while the counts, locale and
    /// label chip name stand, built once where
    /// they move.
    #[must_use]
    pub fn paint_chip_words(
        &self,
        model: &DemoModel,
        locale: Locale,
        selection: Option<&ChatSelection>,
        mobile: bool,
    ) -> StandingChipWords {
        self.chip_words_standing(model, locale, selection, mobile)
    }

    /// The standing chip words for the focus
    /// registry: the legs the paint in this
    /// generation resolved, taken whole while they
    /// stand, so the registry pays no counts pass,
    /// no all-archived scan and no label roster
    /// scan behind the paint. Behind no such paint
    /// (a direct rebuild, a panel that did not
    /// paint) the first registry read resolves the
    /// legs in the one pass here and stamps them,
    /// so a later rebuild of the same generation
    /// takes them whole instead of paying the pass
    /// again, and the labels still clone from the
    /// standing words while they stand.
    #[must_use]
    pub fn registry_chip_words(
        &self,
        model: &DemoModel,
        locale: Locale,
        selection: Option<&ChatSelection>,
        mobile: bool,
    ) -> StandingChipWords {
        self.chip_words_standing(model, locale, selection, mobile)
    }

    fn chip_words_standing(
        &self,
        model: &DemoModel,
        locale: Locale,
        selection: Option<&ChatSelection>,
        mobile: bool,
    ) -> StandingChipWords {
        let selection_key = selection.map(|selection| {
            (selection.instance(), selection.revision(), selection.count())
        });
        // The counts stand beside the chats in
        // the model, maintained by delta and
        // carried whole by a snapshot assembled
        // fresh, so no phase pays a counts pass
        // at all, and they stand in the shared
        // labels alone beside it, no cache seat
        // copying them. The frame legs stand
        // once across the phases of a generation
        // and the standing tally answers across
        // generations behind the roster stamp, a
        // stamp an edit moving no count keeps
        // standing, and behind a fresh stamp
        // where the tally seats stand equal row
        // for row or in another order behind
        // their sorted seats, a snapshot
        // assembled fresh over the roster
        // standing, or over the same roster
        // standing again in another order,
        // sharing the tally instead of hashing
        // each chat id into the picked set
        // again. A pick move
        // behind either settles the tally by the
        // one toggled pick where the standing
        // tally names the revision before it,
        // and scans the roster whole only behind
        // a move no one pick names, a retain, a
        // clone or toggles landing between
        // phases, or a seat the standing seats
        // do not name.
        let (counts, archived_count) = model.roster_counts();
        let all_archived = {
            let mut slot = self.frame_legs.borrow_mut();
            match slot.as_mut() {
                Some(legs)
                    if legs.stands_for(model, locale)
                        && legs.counts_standing
                        && legs.roster_stamp == model.roster_stamp() =>
                {
                    if legs.selection != selection_key {
                        legs.tally = settle_tally(
                            Some((legs.selection, legs.tally)),
                            selection_key,
                            selection,
                            model,
                        );
                        legs.all_archived = legs.tally.0 > 0 && legs.tally.0 == legs.tally.1;
                        legs.selection = selection_key;
                    }
                    legs.all_archived
                }
                mut standing => {
                    let (tally, all_archived) = {
                        let mut cache = self.standing_counts.borrow_mut();
                        // The stamp standing names the
                        // roster whole with no seat
                        // walk at all. Behind a fresh
                        // stamp the seats standing
                        // equal row for row name it
                        // next, and the same seats
                        // standing in another order
                        // name it behind their sorted
                        // seats, each row naming its
                        // seat and marking it taken,
                        // so a roster standing again
                        // in another order shares the
                        // tally instead of paying the
                        // tally walk and its seat
                        // allocation whole. The walk
                        // writes the roster order
                        // seats in place as it names
                        // each row, the seats standing
                        // leg cleared ahead of it, so
                        // no second pass over the
                        // roster rewrites them behind
                        // the share and a miss or a
                        // panic mid-walk leaves the
                        // row for row read answering
                        // nothing off the part written
                        // seats. A seat the standing
                        // seats do not name in either
                        // order misses.
                        let reordered = match cache.as_mut() {
                            Some(standing)
                                if standing.roster_stamp == model.roster_stamp()
                                    || (standing.seats_standing
                                        && tally_seats_stand(&standing.seats, model)) =>
                            {
                                Some(false)
                            }
                            Some(standing)
                                if standing.sorted_seats.len() == model.chats().len() =>
                            {
                                let StandingCounts {
                                    sorted_seats,
                                    seats,
                                    seats_standing,
                                    ..
                                } = standing;
                                *seats_standing = false;
                                if tally_seats_stand_reordered(
                                    sorted_seats,
                                    Some(seats),
                                    model,
                                ) {
                                    Some(true)
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        };
                        match (cache.as_mut(), reordered) {
                            // The standing tally shares
                            // across the assemblies, a
                            // pick move settling by its
                            // one toggle behind it. The
                            // settle stands whole
                            // before any stamp, tally or
                            // seats standing leg moves,
                            // so a panic mid-settle
                            // leaves the standing seat
                            // naming the selection it
                            // named before it, the
                            // roster order seats the
                            // walk wrote standing behind
                            // their cleared leg until a
                            // walk names them whole
                            // again. A reorder standing
                            // whole stands that leg
                            // again behind the settle,
                            // the seats the walk wrote
                            // in place naming the roster
                            // in its order, so the
                            // roster standing again in
                            // that order answers row for
                            // row. No selection standing
                            // leaves the seat naming its
                            // selection and tally for
                            // the pick that stands
                            // again, the phase itself
                            // tallying nothing.
                            (Some(standing), Some(reordered)) => {
                                if selection.is_some()
                                    && standing.selection != selection_key
                                {
                                    let tally = settle_tally(
                                        Some((standing.selection, standing.tally)),
                                        selection_key,
                                        selection,
                                        model,
                                    );
                                    standing.tally = tally;
                                    standing.all_archived =
                                        tally.0 > 0 && tally.0 == tally.1;
                                    standing.selection = selection_key;
                                }
                                if reordered {
                                    standing.seats_standing = true;
                                }
                                standing.roster_stamp = model.roster_stamp();
                                if selection.is_some() {
                                    (standing.tally, standing.all_archived)
                                } else {
                                    ((0, 0), false)
                                }
                            }
                            // A seat the standing seats
                            // do not name, or no seat
                            // standing at all, scans the
                            // roster whole in the one
                            // walk that tallies the picks
                            // and stands the seats, in
                            // roster order and sorted,
                            // the next assembly shares
                            // behind. The seat is written
                            // only once that walk stands
                            // whole, so a panic mid-walk
                            // leaves the standing seat
                            // naming the roster it named
                            // before it. No selection
                            // standing pays no walk and
                            // leaves the seat standing
                            // for a roster standing again.
                            _ => match selection {
                                Some(selection) => {
                                    let (tally, seats, sorted_seats) =
                                        tally_and_seats(selection, model);
                                    let all_archived = tally.0 > 0 && tally.0 == tally.1;
                                    *cache = Some(StandingCounts {
                                        roster_stamp: model.roster_stamp(),
                                        selection: selection_key,
                                        seats,
                                        sorted_seats,
                                        seats_standing: true,
                                        tally,
                                        all_archived,
                                    });
                                    (tally, all_archived)
                                }
                                None => ((0, 0), false),
                            },
                        }
                    };
                    let label_name = match standing.as_mut() {
                        Some(legs) if legs.stands_for(model, locale) => {
                            legs.label_name.take()
                        }
                        _ => model.label_filter_label().map(|label| label.name.clone()),
                    };
                    let empty = match standing.as_ref() {
                        Some(legs) if legs.stands_for(model, locale) => {
                            (legs.empty_link.clone(), legs.empty_loading, legs.empty_painted)
                        }
                        _ => (None, false, false),
                    };
                    *slot = Some(FrameLegs {
                        generation: crate::r#virtual::paint_generation(),
                        roster_stamp: model.roster_stamp(),
                        locale,
                        filter: model.filter(),
                        search_empty: model.search_query().is_empty(),
                        label_filter: model.label_filter().map(str::to_owned),
                        label_name,
                        selection: selection_key,
                        counts_standing: true,
                        tally,
                        all_archived,
                        empty_link: empty.0,
                        empty_loading: empty.1,
                        empty_painted: empty.2,
                    });
                    all_archived
                }
            }
        };
        // The label name borrows the standing
        // stamp whole: no phase clones it to
        // compare or build the standing labels
        // behind it.
        let legs = self.frame_legs.borrow();
        let label_name = legs
            .as_ref()
            .filter(|legs| legs.stands_for(model, locale))
            .and_then(|legs| legs.label_name.as_deref());
        // One seat stands per locale and panel
        // construction, so the seat this locale
        // and construction name answers whole
        // while its counts and label name stand,
        // however often the other locale or the
        // other construction stood between, and
        // the other seats stand beside it for the
        // parts neither names. The seat is
        // written only once the labels stand
        // built whole, so a panic mid-build
        // leaves every seat naming the labels it
        // named before it.
        let seat = locale_seat(locale) * 2 + usize::from(mobile);
        let mut slot = self.chip_words.borrow_mut();
        if let Some(standing) = slot[seat].as_ref() {
            if standing.counts == counts
                && standing.archived_count == archived_count
                && standing.label_chip.as_ref().map(|name| &**name) == label_name
            {
                return StandingChipWords {
                    all_archived,
                    labels: standing.clone(),
                };
            }
        }
        // The labels rebuild part by part behind
        // a move under one locale: a chip whose
        // count stands keeps its label whole, the
        // label chip keeps its name while it
        // stands, and the Archived words keep
        // theirs while the archived count stands,
        // so one count moving rebuilds that one
        // label alone, a count moving while the
        // other locale stood rebuilding part by
        // part off this seat the same way. A
        // locale standing first rebuilds the
        // words it names, and the parts it does
        // not name, the label chip name and the
        // Archived count word, clone off the
        // other seat while they stand there.
        let standing = slot[seat].as_ref();
        let other = slot
            .iter()
            .flatten()
            .find(|standing| standing.locale != locale || standing.mobile != mobile);
        let words = std::array::from_fn(|index| {
            chip_words_counted(CHIPS[index].0, counts[index], locale, mobile)
        });
        let chips = std::array::from_fn(|index| {
            if let Some(standing) = standing {
                if standing.counts[index] == counts[index] {
                    return standing.chips[index].clone();
                }
            }
            let (name, count) = words[index];
            match count {
                Some(count) => {
                    let mut spelling = [0u8; 24];
                    let count =
                        crate::platform::count_spelling(count as u64, &mut spelling);
                    SharedString::from(format!("{name} {count}"))
                }
                None => SharedString::from(name),
            }
        });
        let label_chip = match standing {
            Some(standing)
                if standing.label_chip.as_ref().map(|name| &**name) == label_name =>
            {
                standing.label_chip.clone()
            }
            _ => match other {
                Some(other)
                    if other.label_chip.as_ref().map(|name| &**name) == label_name =>
                {
                    other.label_chip.clone()
                }
                _ => label_name.map(SharedString::from),
            },
        };
        let (archived_label, archived_count_word) = match standing {
            Some(standing) if standing.archived_count == archived_count => (
                standing.archived_label.clone(),
                standing.archived_count_word.clone(),
            ),
            _ => {
                let archived_count_word = match other {
                    Some(other) if other.archived_count == archived_count => {
                        other.archived_count_word.clone()
                    }
                    _ => {
                        let mut spelling = [0u8; 24];
                        SharedString::from(crate::platform::count_spelling(
                            archived_count as u64,
                            &mut spelling,
                        ))
                    }
                };
                (
                    SharedString::from(archived_entry_label(archived_count, locale)),
                    archived_count_word,
                )
            }
        };
        let labels = Rc::new(ChipLabels {
            counts,
            archived_count,
            chips,
            label_chip,
            archived_label,
            archived_count_word,
            chip_words: words,
            locale,
            mobile,
        });
        slot[seat] = Some(labels.clone());
        StandingChipWords {
            all_archived,
            labels,
        }
    }

    /// The empty kind and link the paint stands:
    /// resolved once for the generation from the
    /// rows the paint already holds and the label
    /// name the frame legs already resolved, so
    /// the paint pays no visible run and no label
    /// roster scan for a link it paints, and the
    /// registry behind it takes the painted answer
    /// whole.
    fn paint_empty(
        &self,
        model: &DemoModel,
        locale: Locale,
        loading_stands: bool,
        rows_empty: bool,
    ) -> (EmptyKind, Option<(&'static str, ChatListAction)>) {
        let label_name = self.frame_label_name(model, locale);
        let kind = empty_kind_with_label(model, label_name.as_deref());
        let link = self.empty_link_standing(model, locale, loading_stands, Some(rows_empty));
        (kind, link)
    }

    /// The painted empty link stamped for the
    /// registry behind the paint, rows standing or
    /// not: the paint names its rows whole, so a
    /// standing list stamps no link and the
    /// registry pays no visible run to learn it.
    fn stamp_painted_empty_link(
        &self,
        model: &DemoModel,
        locale: Locale,
        loading_stands: bool,
        rows_empty: bool,
    ) {
        self.empty_link_standing(model, locale, loading_stands, Some(rows_empty));
    }

    /// The empty link for the focus registry: the
    /// painted answer taken whole while the frame
    /// legs stand, so the registry pays no visible
    /// run and no label roster scan behind the
    /// paint. Behind no paint the first registry
    /// read resolves it in the one visible pass
    /// and stamps it, so a later rebuild of the
    /// same generation takes it whole.
    #[must_use]
    pub fn registry_empty_link(
        &self,
        model: &DemoModel,
        locale: Locale,
        loading: bool,
    ) -> Option<(&'static str, ChatListAction)> {
        self.empty_link_standing(model, locale, loading, None)
    }

    /// The standing label name for the generation:
    /// the frame legs' resolved name while they
    /// stand, resolved once against the label
    /// roster and stamped behind no standing legs,
    /// so the chip words, the empty kind and the
    /// empty link share the one resolution across
    /// the phases instead of scanning the roster
    /// in each.
    fn frame_label_name(&self, model: &DemoModel, locale: Locale) -> Option<String> {
        let mut slot = self.frame_legs.borrow_mut();
        if let Some(legs) = slot.as_ref() {
            if legs.stands_for(model, locale) {
                return legs.label_name.clone();
            }
        }
        let label_name = model.label_filter_label().map(|label| label.name.clone());
        *slot = Some(FrameLegs {
            generation: crate::r#virtual::paint_generation(),
            roster_stamp: model.roster_stamp(),
            locale,
            filter: model.filter(),
            search_empty: model.search_query().is_empty(),
            label_filter: model.label_filter().map(str::to_owned),
            label_name: label_name.clone(),
            selection: None,
            counts_standing: false,
            tally: (0, 0),
            all_archived: false,
            empty_link: None,
            empty_loading: false,
            empty_painted: false,
        });
        label_name
    }

    /// The empty link standing for the generation:
    /// a painted resolution answers the registry
    /// whole, a resolution under the same loading
    /// leg answers either phase, and behind no
    /// standing resolution the asking phase
    /// resolves it once and stamps it. The paint
    /// names its rows whole, so it pays no visible
    /// run; the registry behind no paint pays the
    /// one visible pass here.
    fn empty_link_standing(
        &self,
        model: &DemoModel,
        locale: Locale,
        loading: bool,
        painted_rows_empty: Option<bool>,
    ) -> Option<(&'static str, ChatListAction)> {
        let mut slot = self.frame_legs.borrow_mut();
        if let Some(legs) = slot.as_ref() {
            if legs.stands_for(model, locale) {
                if let Some(link) = &legs.empty_link {
                    if (legs.empty_painted && painted_rows_empty.is_none())
                        || legs.empty_loading == loading
                    {
                        return link.clone();
                    }
                }
            }
        }
        // The cause reads whether a label stands,
        // never its name: the standing stamp answers
        // it whole, and behind no stamp the roster
        // resolves the label name once here, the
        // cause reading whether it stands and the
        // stamp below taking that one resolution
        // whole instead of scanning the roster again
        // for the name it stamps.
        let (label_stands, cold_label_name) = match slot.as_ref() {
            Some(legs) if legs.stands_for(model, locale) => (legs.label_name.is_some(), None),
            _ => {
                let label_name = model.label_filter_label().map(|label| label.name.clone());
                (label_name.is_some(), label_name)
            }
        };
        let link = match painted_rows_empty {
            Some(rows_empty) => {
                (!loading && rows_empty)
                    .then(|| empty_link_for_cause(model, locale, label_stands))
                    .flatten()
            }
            None => {
                if loading || !model.visible_chats().is_empty() {
                    None
                } else {
                    empty_link_for_cause(model, locale, label_stands)
                }
            }
        };
        match slot.as_mut() {
            Some(legs) if legs.stands_for(model, locale) => {
                legs.empty_link = Some(link.clone());
                legs.empty_loading = loading;
                legs.empty_painted = painted_rows_empty.is_some();
            }
            _ => {
                *slot = Some(FrameLegs {
                    generation: crate::r#virtual::paint_generation(),
                    roster_stamp: model.roster_stamp(),
                    locale,
                    filter: model.filter(),
                    search_empty: model.search_query().is_empty(),
                    label_filter: model.label_filter().map(str::to_owned),
                    label_name: cold_label_name,
                    selection: None,
                    counts_standing: false,
                    tally: (0, 0),
                    all_archived: false,
                    empty_link: Some(link.clone()),
                    empty_loading: loading,
                    empty_painted: painted_rows_empty.is_some(),
                });
            }
        }
        link.clone()
    }

    /// Scroll the row at `index` into view with the
    /// least movement, the keyboard walk's landing: a
    /// row already fully visible does not move the list.
    pub fn reveal(&self, index: usize) {
        self.scroll.reveal(index);
    }

    /// Reveal the keyboard-focused row inside the
    /// virtual list, the chip strip's rule carried to
    /// the rows: the list stands one Tab stop for every
    /// row, so landing on it queues the least scroll
    /// that shows the focused row and its ring, however
    /// far a hand scroll, a filter or a reorder left it
    /// outside the viewport, and Enter never opens a
    /// row the ring does not show. `row_ids` are the
    /// painted rows in list order. A reorder moving the
    /// focused row to another index under a standing
    /// landing queues the reveal again; an unchanged
    /// landing queues nothing, so a hand scroll stands.
    /// Focus outside the list, no focused row, or a
    /// focused row the standing rows no longer carry
    /// clears the landing, so tabbing back reveals
    /// again. Returns the row index queued, or `None`
    /// while nothing queues. Call after the scroll
    /// state syncs to the standing row count, so the
    /// reveal answers for the rows about to paint.
    pub fn reveal_focused_row(
        &self,
        focused_stop: Option<&str>,
        row_ids: &[ChatId],
    ) -> Option<usize> {
        let index = (focused_stop == Some(FOCUS_LIST))
            .then_some(self.focused)
            .flatten()
            .and_then(|id| row_ids.iter().position(|held| *held == id).map(|index| (id, index)));
        let Some((id, index)) = index else {
            *self.row_revealed.borrow_mut() = None;
            return None;
        };
        if *self.row_revealed.borrow() == Some((id, index)) {
            return None;
        }
        *self.row_revealed.borrow_mut() = Some((id, index));
        self.reveal(index);
        Some(index)
    }

    /// Reveal the keyboard-focused filter chip inside
    /// the sideways strip, the native focus rule: a
    /// landing on a chip the overflow clips away queues
    /// the least scroll that shows the whole chip and
    /// its ring, applied against the strip the last
    /// frame painted. `labels` are the painted chip
    /// labels in strip order, the standing label chip
    /// last while it stands. A strip width change, or
    /// a label change at or before the focused chip,
    /// under a standing landing queues the reveal
    /// again, so a resize, a widened earlier or own
    /// count or a renamed focused label chip cannot
    /// leave the ring clipped where the first reveal
    /// showed it; a label change after the focused
    /// chip moves neither edge of that chip, so it
    /// queues nothing and a hand scroll stands, as an
    /// unchanged landing does. Returns the chip index
    /// queued, or `None` while focus stands outside
    /// the strip or on the landing this strip and
    /// label prefix already revealed.
    pub fn reveal_focused_chip(
        &self,
        focused_stop: Option<&str>,
        strip_width: f32,
        labels: &[SharedString],
    ) -> Option<usize> {
        let index = chip_focus_index(focused_stop, labels.len());
        self.reveal_chip_index(index, strip_width, labels)
    }

    /// The reveal above by painted strip index, for
    /// the mobile custom-list chips whose stop names
    /// a list the strip labels alone cannot place.
    pub fn reveal_chip_index(
        &self,
        index: Option<usize>,
        strip_width: f32,
        labels: &[SharedString],
    ) -> Option<usize> {
        let Some(index) = index else {
            *self.chip_revealed.borrow_mut() = None;
            return None;
        };
        let latch = ChipRevealLatch {
            index,
            strip_width_bits: strip_width.to_bits(),
            label_prefix: labels.iter().take(index + 1).cloned().collect(),
        };
        if self.chip_revealed.borrow().as_ref() == Some(&latch) {
            return None;
        }
        *self.chip_revealed.borrow_mut() = Some(latch);
        self.chip_scroll.handle().scroll_to_item(index);
        Some(index)
    }

    /// The painted bottom edge of `id`'s row in window
    /// points, when a frame has captured it.
    #[must_use]
    pub fn row_bottom(&self, id: ChatId) -> Option<f32> {
        self.row_bottoms.borrow().get(&id).copied()
    }

    /// The painted row-list top, when a frame has
    /// captured it.
    #[must_use]
    pub fn rows_top(&self) -> Option<f32> {
        let top = self.rows_top.get();
        (top > 0.0).then_some(top)
    }
}

/// Everything the panel can ask its owner to do. The owner
/// applies the mutation to the model and notifies; this module
/// never mutates anything.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatListAction {
    /// Open a chat (the owner marks it read, like a native tap).
    OpenChat(ChatId),
    /// Pick a filter chip, or return from Archived with `All`.
    SelectFilter(ChatFilter),
    /// Press the standing label chip: the label filter
    /// clears back to All, the egui chip rule.
    ClearLabelFilter,
    /// Press a custom-list chip in the mobile strip:
    /// the list filter lands on it over the All base,
    /// and pressing the standing list's chip clears
    /// back to All, the Android Lists row toggle.
    SelectLabel(SharedString),
    /// The filter row's chevron: the custom-lists
    /// dropdown, the egui Lists door.
    OpenLabelFilter,
    /// Enter the Archived destination from the entry row.
    OpenArchived,
    /// The green new-chat disc, or the mobile
    /// floating button in its place.
    NewChat,
    /// The mobile header camera seat: the capture
    /// dialog, the frozen Android frame's door beside
    /// the kebab.
    OpenCamera,
    /// The header kebab (New group, Starred, Select chats, ...).
    OpenMenu,
    /// The search pill was pressed; focus the caller's editor.
    FocusSearch,
    /// The search clear disc, or the search empty state's link.
    ClearSearch,
    /// Open the chat-row context menu at a window point:
    /// a right-click on the row, or its hover chevron.
    RowMenu(ChatId, f32, f32),
    /// The pointer entered or left a row; the owner
    /// stamps [`ChatListState::hovered`] so the hover
    /// chevron paints on that row alone.
    HoverRow(Option<ChatId>),
    /// Toggle one chat in the standing Select chats
    /// selection instead of opening it.
    ToggleSelect(ChatId),
    /// Leave Select chats from the selection bar's close.
    SelectionClose,
    /// One bulk action from the selection bar.
    SelectionBulk(BulkAction),
}

/// Callback into the caller entity, a plain function pointer so
/// the render helper stays stateless.
pub type ChatListHandler<T> = fn(&mut T, ChatListAction, &mut Context<T>);

/// The roster loading paint the caller hands in while the
/// live session is still syncing: the clock the shared
/// spinner's arc reads and whether animation stands, the
/// toast paint's own pair. `None` from the caller means
/// the roster has settled, so an empty list is truly
/// empty; a standing value over a roster that already
/// landed paints nothing, the egui syncing gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatListLoading {
    /// Caller clock in milliseconds.
    pub now_ms: u64,
    /// Whether animation stands.
    pub animated: bool,
}

/// Whether the loading spinner stands in place of the
/// empty state: the caller reports a sync in flight and
/// no chat has landed yet, the egui `draw_chat_list_empty`
/// gate whole. A search or filter over a landed roster
/// is an empty cause, never loading, and a settled empty
/// roster is the empty state, never a spinner.
#[must_use]
pub fn loading_stands(loading: Option<ChatListLoading>, model: &DemoModel) -> bool {
    loading.is_some() && model.chats().is_empty()
}

/// Render the whole panel at the theme's fixed 440 pt width.
/// `model` supplies rows, filter, search query and selection;
/// `theme` supplies every color, radius, spacing and type step,
/// so light and dark are the same tree with different tokens.
pub fn render<T: 'static>(
    theme: Theme,
    model: &DemoModel,
    state: &ChatListState,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    render_localized(
        theme,
        model,
        state,
        Locale::default(),
        None,
        Some(FOCUS_LIST),
        None,
        cx,
        on_action,
    )
}

/// [`render`] in the caller's locale: core strings and every
/// accessibility label resolve through `i18n` for `locale`.
#[allow(clippy::too_many_arguments)]
pub fn render_localized<T: 'static>(
    theme: Theme,
    model: &DemoModel,
    state: &ChatListState,
    locale: Locale,
    selection: Option<&ChatSelection>,
    focused_stop: Option<&str>,
    loading: Option<ChatListLoading>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    let archived = model.filter() == ChatFilter::Archived;
    // The focus ring stands only while the list itself
    // holds keyboard focus, the egui rule: a focused row
    // left behind by a focus move paints no ring.
    // The snapshot cache reuses the standing rows while
    // every leg they derive from stands, so a repaint
    // derives and clones no row.
    let rows: Rc<[RowData]> = snapshot(
        model,
        locale,
        selection,
        state.hovered,
        if focused_stop == Some(FOCUS_LIST) { state.focused } else { None },
    );
    let mut panel = div()
        .w(px(theme.layout.chat_list))
        .h_full()
        .flex()
        .flex_col()
        .px(px(theme.spacing.s4))
        .pt(px(panel_top_pad(theme)))
        .bg(theme.colors.bg_panel.gpui())
        // The right border separates the panel from the
        // conversation at the native width; below it the
        // panel is the whole phone screen and the frozen
        // frame paints no edge line, so the mobile
        // construction drops the border instead of
        // standing a 1 pt strip down the right edge.
        .when(!mobile_panel(theme), |panel| {
            panel.border_r_1().border_color(theme.colors.border.gpui())
        })
        .text_color(theme.colors.text_primary.gpui())
        .child(header(theme, archived, locale, focused_stop, cx, on_action));
    // The frame legs stand once for the paint and
    // the registry behind it: the counts, the
    // all-archived tally and the label name read
    // in the one pass here wherever a chip row or
    // a selection bar paints them, the labels
    // clone from the standing words, and the
    // archived gate answers off the standing count
    // instead of scanning for it again. The
    // Archived destination with no selection
    // paints neither, so it pays no counts pass
    // for words nothing names.
    let words = (!archived || selection.is_some())
        .then(|| state.paint_chip_words(model, locale, selection, mobile_panel(theme)));
    // The selection bar stands under the header while
    // Select chats stands, the egui placement: close, the
    // live count, and the bulk actions, its archive
    // label off the standing tally whole.
    if let Some(selection) = selection {
        panel = panel.child(selection_bar(
            theme,
            selection,
            words.as_ref().is_some_and(|words| words.all_archived),
            locale,
            focused_stop,
            cx,
            on_action,
        ));
    }
    if archived {
        panel = panel.child(archived_explainer(
            theme,
            locale,
            model.settings.keep_chats_archived,
        ));
    } else {
        let words = words.expect("the chip row paints its words");
        let archived_stands =
            archived_entry_words_counted(model, selection.is_some(), locale, words.archived_count())
                .is_some();
        panel = panel
            .child(search_pill(theme, model.search_query(), locale, focused_stop, cx, on_action))
            .child(filter_chips(theme, model, state, &words, locale, focused_stop, cx, on_action))
            .when(archived_stands, |panel| {
                panel.child(archived_entry(theme, &words, locale, focused_stop, cx, on_action))
            });
    }
    // The painted empty link stamps for the
    // registry behind the paint, rows standing or
    // not, so the registry resolves neither the
    // visible run nor the label name again.
    state.stamp_painted_empty_link(
        model,
        locale,
        loading_stands(loading, model),
        rows.is_empty(),
    );
    if rows.is_empty() {
        // No row paints to reveal, and the standing
        // landing leaves with the rows: when they return
        // under the same focus, the focused row reveals
        // again instead of resting wherever the empty
        // frame left the scroll.
        state.reveal_focused_row(focused_stop, &[]);
    }
    let panel = if rows.is_empty() && loading_stands(loading, model) {
        // Loading, not empty: the spinner stands where
        // the empty state would, and no empty link is
        // registered or answers behind it.
        panel.child(loading_state(theme, locale, loading.expect("gate checked")))
    } else if rows.is_empty() {
        let (kind, link) = state.paint_empty(model, locale, false, true);
        panel.child(empty_state(theme, &kind, link, locale, focused_stop, cx, on_action))
    } else {
        panel.child(row_list(
            theme,
            rows,
            state,
            locale,
            Rc::from(model.search_query()),
            focused_stop,
            cx,
            on_action,
        ))
    };
    if mobile_fab_stands(theme, archived, selection.is_some()) {
        // The floating button seats against the panel
        // edges themselves, so it paints over a plain
        // relative wrapper at the panel measure rather
        // than inside the panel's padded column, where
        // its inset would read off the padding box.
        // The wrapper stands only while the button
        // does: the desktop panel paints byte for byte
        // as it stood, green disc in the header.
        div()
            .relative()
            .w(px(theme.layout.chat_list))
            .h_full()
            .child(panel)
            .child(new_chat_fab(theme, locale, focused_stop, cx, on_action))
    } else {
        panel
    }
}

/// Whether the mobile new-chat floating button
/// stands: the mobile construction on the plain home
/// list, never in the Archived destination, whose
/// header is a back row, and never while Select chats
/// stands, whose bar owns the picks. The shell focus
/// registry reads the same three legs off its painted
/// panel flag, so the stop registers exactly where
/// the button paints.
fn mobile_fab_stands(theme: Theme, archived: bool, selecting: bool) -> bool {
    mobile_panel(theme) && !archived && !selecting
}

/// The mobile new-chat floating button whole, measured
/// against the frozen Android frame: a clean green
/// 60 pt rounded square seated 17.5 pt from the right
/// and bottom panel edges over the rows, the filled
/// WDS chat-plus bubble centred on its ink in it. No
/// preset shadow stands under it: the large shadow's
/// halo rose past the flat top edge in the capture
/// and read as a round bump at the top centre, and
/// the Android shape's silhouette is the rounded
/// square alone. No badge seat rides the button
/// either; the counts stay on the rows and the
/// navigation bar. In portrait the panel ends above
/// the bottom navigation bar, so the bottom seat
/// floats the button over that bar. The fill is the
/// frame's measured mobile green #5CBD6C in dark
/// through [`unread_green`], the accent token in
/// light and under a custom accent; the mark and the
/// focus ring take the on-accent ink, near-black in
/// dark, the green disc rule, so neither paints green
/// on green. The ring is a border inside the square,
/// never a seat past its edge. The stop, label and
/// action are the desktop disc's own.
fn new_chat_fab<T: 'static>(
    theme: Theme,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Stateful<Div> {
    let fill = unread_green(theme, theme.colors.accent);
    a11y::button(i18n::t("chats.new_chat", locale).to_owned())
        .with_accessibility_id(FOCUS_NEW_CHAT)
        .apply(
            div()
                .id(FOCUS_NEW_CHAT)
                .absolute()
                .right(px(MOBILE_FAB_INSET))
                .bottom(px(MOBILE_FAB_INSET))
                .size(px(MOBILE_FAB_SIZE))
                .rounded(px(MOBILE_FAB_RADIUS))
                .overflow_hidden()
                .bg(fill.gpui())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(focused_stop == Some(FOCUS_NEW_CHAT), |fab| {
                    fab.border_2().border_color(theme.colors.on_accent.gpui())
                })
                .hover(move |style| style.bg(fill.hover_step().gpui()))
                .child(icons::element_cutout(
                    Icon::ChatPlus,
                    MOBILE_FAB_GLYPH,
                    theme.colors.on_accent,
                    fill,
                    true,
                    (0.0, 0.0),
                )),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            // The button floats over the rows: its tap
            // stops here and never also opens the chat
            // row standing under it.
            cx.stop_propagation();
            on_action(this, ChatListAction::NewChat, cx)
        }))
}

// ----------------------------------------------------------------
// Header, search, chips, archived entry
// ----------------------------------------------------------------

fn header<T: 'static>(
    theme: Theme,
    archived: bool,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    let mobile = mobile_panel(theme);
    let (title_size, title_weight) = header_title(theme, archived, mobile);
    let title = div()
        .min_w(px(0.0))
        .overflow_hidden()
        .truncate()
        .whitespace_nowrap()
        .text_size(px(title_size))
        .font_weight(title_weight)
        .child(if archived { i18n::t("chats.filter_archived", locale) } else { "WhatNext" });
    if archived {
        // The filtered back row whole, the egui
        // construction: the 28 pt back disc with its
        // row-size glyph, one 8 pt item gap, then the
        // medium 15 destination title, centred in the
        // plain header's 40 pt row so the explainer
        // below stands where it stood. Painting the
        // destination at the brand title's 22 semibold
        // over a 40 pt disc made Archived read as a
        // second brand header instead of a sub-page.
        return div()
            .h(px(HEADER_DISC))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s2))
            .child(icon_disc(
                theme,
                FOCUS_BACK,
                Icon::ChevronLeft,
                BACK_DISC,
                touch_hit(BACK_DISC, mobile),
                icons::SIZE_ROW,
                i18n::t("common.back", locale).to_owned(),
                theme.colors.text_secondary,
                None,
                focused_stop == Some(FOCUS_BACK),
                cx,
                on_action,
                ChatListAction::SelectFilter(ChatFilter::All),
            ))
            .child(title);
    }
    if mobile {
        // The mobile header whole, measured against
        // the frozen Android frame: the bold title,
        // then plain header seats in the primary ink
        // with the kebab at the right edge, and no
        // green disc. The frame's right seats are the
        // camera and the kebab, with new chat on the
        // floating button below the list; the camera
        // seat opens the capture dialog the attach
        // Camera row opens, so the glyph and its door
        // agree. The seats ride right into the panel
        // pad at the frame's pitch, the negative right
        // margin widening this row alone, so the title
        // keeps its left seat and no other row moves.
        return div()
            .h(px(MOBILE_HEADER_H))
            .mr(px(-MOBILE_HEADER_SEAT_SHIFT))
            .flex()
            .items_center()
            .gap(px(MOBILE_HEADER_SEAT_GAP))
            .child(div().flex_1().min_w(px(0.0)).child(title))
            .child(icon_disc(
                theme,
                FOCUS_CAMERA,
                Icon::PhotoCamera,
                HEADER_DISC,
                touch_hit(HEADER_DISC, true),
                MOBILE_CAMERA_GLYPH,
                i18n::t("attach.camera", locale).to_owned(),
                theme.colors.text_primary,
                None,
                focused_stop == Some(FOCUS_CAMERA),
                cx,
                on_action,
                ChatListAction::OpenCamera,
            ))
            .child(icon_disc(
                theme,
                FOCUS_KEBAB,
                Icon::MoreVert,
                HEADER_DISC,
                touch_hit(HEADER_DISC, true),
                MOBILE_HEADER_GLYPH,
                i18n::t("conversation.more_options", locale).to_owned(),
                theme.colors.text_primary,
                None,
                focused_stop == Some(FOCUS_KEBAB),
                cx,
                on_action,
                ChatListAction::OpenMenu,
            ));
    }
    div()
        .h(px(HEADER_DISC))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s1))
        .child(div().flex_1().min_w(px(0.0)).child(title))
        .child(icon_disc(
            theme,
            FOCUS_KEBAB,
            Icon::MoreVert,
            KEBAB_DISC,
            KEBAB_DISC,
            icons::SIZE_MENU,
            i18n::t("conversation.more_options", locale).to_owned(),
            theme.colors.text_secondary,
            None,
            focused_stop == Some(FOCUS_KEBAB),
            cx,
            on_action,
            ChatListAction::OpenMenu,
        ))
        .child(icon_disc(
            theme,
            FOCUS_NEW_CHAT,
            Icon::ChatPlus,
            HEADER_DISC,
            HEADER_DISC,
            NEW_CHAT_GLYPH,
            i18n::t("chats.new_chat", locale).to_owned(),
            theme.colors.on_accent,
            Some(theme.colors.accent),
            focused_stop == Some(FOCUS_NEW_CHAT),
            cx,
            on_action,
            ChatListAction::NewChat,
        ))
}

/// The header title's size and weight: the brand title
/// at the heading step semibold on the plain list, the
/// destination title at the dialog-body step medium in
/// Archived, the egui filtered title measure
/// (`FILTERED_TITLE_SIZE`, medium) beside the plain
/// panel title's heading semibold. One seam, so the
/// painted title and its test read the same rule.
fn header_title(theme: Theme, archived: bool, mobile: bool) -> (f32, FontWeight) {
    if archived {
        (theme.type_scale.dialog_body, FontWeight::MEDIUM)
    } else if mobile {
        // The frozen Android frame's brand title
        // stands bold at the headline step, over the
        // desktop panel's semibold heading.
        (theme.type_scale.headline1, FontWeight::BOLD)
    } else {
        (theme.type_scale.heading, FontWeight::SEMIBOLD)
    }
}

/// The header disc's hover wash: the search rung for a
/// plain disc (ui-kit `icon_button`), the fill's own
/// hover step for the green disc (ui-kit
/// `green_circle_button` crossfades the accent toward
/// `hover_step(accent)`), never a mix toward the text
/// ink, which darkened the light scheme's disc toward
/// black instead of stepping the fill.
fn header_disc_hover(theme: Theme, fill: Option<Color>) -> Color {
    fill.map_or(theme.colors.bg_search, |fill| fill.hover_step())
}

/// The header disc's keyboard focus ring ink: the accent
/// for a plain disc (ui-kit `icon_button`), the on-accent
/// ink for the green disc (ui-kit `green_circle_button`
/// rings in `on_accent`), so the ring never paints green
/// on the green fill it has to stand out from.
fn header_focus_ring(theme: Theme, fill: Option<Color>) -> Color {
    fill.map_or(theme.colors.accent, |_| theme.colors.on_accent)
}

/// One header disc at its stated diameter and glyph
/// size: the 32 pt kebab and the green 40 pt new-chat
/// disc on the plain header, 28 pt with the row glyph
/// for the Archived back disc. `fill` is the green
/// new-chat disc; without it the disc is flat on the
/// panel with a hover wash. `hit` is the touch box
/// around the painted disc: on mobile it stands at
/// the 48 pt floor over the 40 pt seats and the
/// 28 pt back disc, pulled back by half the growth
/// on every side so the painted centre, the seat
/// pitch and the row height stand whole; on desktop
/// it equals the disc and nothing moves.
#[allow(clippy::too_many_arguments)]
fn icon_disc<T: 'static>(
    theme: Theme,
    id: &'static str,
    icon: Icon,
    disc: f32,
    hit: f32,
    glyph: f32,
    label: String,
    ink: Color,
    fill: Option<Color>,
    focused: bool,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
    action: ChatListAction,
) -> Stateful<Div> {
    let hover = header_disc_hover(theme, fill);
    let ring = header_focus_ring(theme, fill);
    let pull = (hit - disc) / 2.0;
    a11y::button(label)
        .with_accessibility_id(id)
        .apply(
            div()
                .id(id)
                .size(px(hit))
                .mx(px(-pull))
                .my(px(-pull))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    div()
                        .size(px(disc))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(focused, |disc| disc.border_2().border_color(ring.gpui()))
                        .when_some(fill, |disc, fill| disc.bg(fill.gpui()))
                        .hover(move |style| style.bg(hover.gpui()))
                        .child(icons::element_resting(icon, glyph, ink)),
                ),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| on_action(this, action.clone(), cx)))
}

/// The search glyph's ink: the faint rung at rest, the
/// accent while the field holds the edit, the ui-kit
/// search pill's focus crossfade (`mix(text_faint,
/// accent, focus_p)`) at its settled ends. The glyph
/// and the field ring land in the accent together,
/// never the ring alone.
fn search_glyph_ink(theme: Theme, focused: bool) -> Color {
    if focused {
        theme.colors.accent
    } else {
        theme.colors.text_faint
    }
}

/// The search pill placeholder: the frozen Android home
/// frame words it "Ask Meta AI or search", while the
/// desktop panel keeps the web wording. Only the mobile
/// home pill swaps; every other search surface keeps
/// its own hint.
fn search_hint(mobile: bool, locale: Locale) -> &'static str {
    if mobile {
        i18n::t("chats.search_hint_mobile", locale)
    } else {
        i18n::t("chats.search_hint", locale)
    }
}

fn search_pill<T: 'static>(
    theme: Theme,
    query: &str,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    let colors = theme.colors;
    let mobile = mobile_panel(theme);
    let searching = !query.is_empty();
    let focused = focused_stop == Some(FOCUS_SEARCH);
    let hint = search_hint(mobile, locale);
    let text = if searching { query.to_owned() } else { hint.to_owned() };
    // The mobile dark placeholder rests on the faint
    // rung: the frozen frame measures it near #94979C
    // beside its glyph, far under the desktop
    // secondary ink. Light keeps the secondary ink,
    // no light phone frame stands to measure against.
    let ink = if searching {
        colors.text_primary
    } else if mobile && theme.is_dark() {
        colors.text_faint
    } else {
        colors.text_secondary
    };
    let pill = a11y::search_input(i18n::t("profile.search", locale), query, hint)
        .with_accessibility_id(FOCUS_SEARCH)
        .apply(
            div()
                .id(FOCUS_SEARCH)
                .h(px(if mobile { MOBILE_SEARCH_H } else { theme.layout.search_pill }))
                .rounded_full()
                .px(px(if mobile { MOBILE_SEARCH_PAD_X } else { theme.spacing.s4 }))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .bg(colors.bg_search.gpui())
                // The editor's accent ring in its own seat,
                // the egui field ring: the seat stands in
                // the fill at rest, so the pill never shifts
                // when the ring lands, typing or tabbed to.
                .border_1()
                .border_color(if focused { colors.accent } else { colors.bg_search }.gpui())
                .cursor_pointer()
                .child(icons::element_resting(
                    Icon::Search,
                    if mobile { MOBILE_HEADER_GLYPH } else { icons::SIZE_MENU },
                    search_glyph_ink(theme, focused),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .whitespace_nowrap()
                        .text_size(px(if mobile {
                            theme.type_scale.body
                        } else {
                            theme.type_scale.dialog_body
                        }))
                        .text_color(ink.gpui())
                        .child(text),
                )
                .when(searching, |pill| {
                    pill.child(
                        a11y::button(i18n::t("search.clear", locale))
                            .with_accessibility_id(FOCUS_SEARCH_CLEAR)
                            .apply(
                                div()
                                    .id(FOCUS_SEARCH_CLEAR)
                                    .group(SEARCH_CLEAR_GROUP)
                                    // The mobile hit box
                                    // stands at the 48 pt
                                    // touch floor around
                                    // the 24 pt seat,
                                    // pulled back by half
                                    // the growth so the
                                    // pill geometry and
                                    // the painted disc
                                    // stand whole; the
                                    // desktop seat is its
                                    // own hit box.
                                    .size(px(touch_hit(SEARCH_CLEAR_SEAT, mobile)))
                                    .mx(px(-(touch_hit(SEARCH_CLEAR_SEAT, mobile)
                                        - SEARCH_CLEAR_SEAT)
                                        / 2.0))
                                    .my(px(-(touch_hit(SEARCH_CLEAR_SEAT, mobile)
                                        - SEARCH_CLEAR_SEAT)
                                        / 2.0))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(
                                        div()
                                            .size(px(SEARCH_CLEAR_DISC))
                                            .flex_none()
                                            .rounded_full()
                                            // The egui disc's accent
                                            // ring while the disc
                                            // holds the keyboard, on
                                            // the painted 22 pt disc
                                            // inside its fixed seat.
                                            .when(
                                                focused_stop == Some(FOCUS_SEARCH_CLEAR),
                                                |disc| {
                                                    disc.border_2()
                                                        .border_color(colors.accent.gpui())
                                                },
                                            )
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .group_hover(SEARCH_CLEAR_GROUP, move |style| {
                                                style.bg(colors.bg_panel_alt.gpui())
                                            })
                                            .child(icons::element_resting(
                                                Icon::X,
                                                SEARCH_CLEAR_GLYPH,
                                                colors.text_secondary,
                                            )),
                                    ),
                            )
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                // The clear tap stops
                                // here and never also
                                // refocuses the pill
                                // under it.
                                cx.stop_propagation();
                                on_action(this, ChatListAction::ClearSearch, cx);
                            })),
                    )
                }),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, ChatListAction::FocusSearch, cx);
        }));
    // The mobile pill seats 11 pt under the title
    // row on a 13 pt margin from each panel edge,
    // pulled out of the panel side pad and its right
    // border, the frozen frame's measured stack; the
    // desktop pill keeps its seat inside the pad.
    div()
        .pt(px(if mobile { MOBILE_SEARCH_TOP_GAP } else { theme.spacing.s2 }))
        .ml(px(if mobile {
            MOBILE_SEARCH_MARGIN - theme.spacing.s4
        } else {
            0.0
        }))
        .mr(px(if mobile {
            MOBILE_SEARCH_MARGIN - theme.spacing.s4 - 1.0
        } else {
            0.0
        }))
        .child(pill)
}

/// The four native chips with their counted labels. Archived is
/// not a chip; it is the entry row below.
/// Filter chips with their core i18n keys.
const CHIPS: [(ChatFilter, &str); 4] = [
    (ChatFilter::All, "chats.filter_all"),
    (ChatFilter::Unread, "chats.filter_unread"),
    (ChatFilter::Favorites, "chats.filter_favorites"),
    (ChatFilter::Groups, "chats.filter_groups"),
];

fn chip_count(model: &DemoModel, filter: ChatFilter) -> usize {
    let (counts, archived) = model.roster_counts();
    match filter {
        ChatFilter::All => counts[0],
        ChatFilter::Unread => counts[1],
        ChatFilter::Favorites => counts[2],
        ChatFilter::Groups => counts[3],
        ChatFilter::Archived => archived,
    }
}

/// The four chips' counts in chip order,
/// standing beside the chats in the model
/// and read whole with no roster pass.
fn chip_counts(model: &DemoModel) -> [usize; 4] {
    model.roster_counts().0
}

/// One row's tally seat: its id, whether it
/// stands eligible for a pick, no channel and
/// no locked row riding one, and whether it
/// stands archived, the legs the selection
/// tally reads whole and no other.
fn tally_seat(chat: &Chat) -> (ChatId, bool, bool) {
    (chat.id, !chat.locked && !chat.is_channel(), chat.archived)
}

/// Whether the standing tally seats name this
/// roster whole, row for row in roster order,
/// so a tally standing under them answers for
/// this roster behind a fresh stamp without
/// hashing each chat id into the picked set.
/// The walk reads the three seat legs alone
/// and leaves at the first seat that moved.
fn tally_seats_stand(seats: &[(ChatId, bool, bool)], model: &DemoModel) -> bool {
    seats.len() == model.chats().len()
        && seats
            .iter()
            .zip(model.chats())
            .all(|(seat, chat)| *seat == tally_seat(chat))
}

/// Whether the sorted tally seats name this
/// roster whole in another order, the same
/// seats standing as a multiset whatever
/// order the rows stand in, so a tally
/// standing under them answers for a roster
/// standing again in another order behind a
/// fresh stamp without hashing each chat id
/// into the picked set. Each row names the
/// run of seats naming it whole, id,
/// eligibility and archived leg alike, and
/// marks one seat in that run taken, so
/// duplicate rows name duplicate seats one
/// for one and a seat standing twice in the
/// roster behind one standing seat still
/// misses. The taken marks stand on the
/// stack up to 512 seats and in one word a
/// 64 seats past it, and the walk leaves at
/// the first row no standing seat names. A
/// run always marks its lowest free seat,
/// so the seats taken in it stand as its
/// prefix and the next seat it names stands
/// one past the last mark: the
/// thirty-two duplicate runs named
/// most recently stand beside the
/// walk in thirty-two fixed slots,
/// that next seat and the row each
/// was last named at standing beside
/// it, the sorted order standing
/// beside them as one thirty-two
/// entry index of one-byte slot
/// names sorted by seat, and a row
/// binary searches the index in at
/// most six partition compares plus
/// one equality compare reading each
/// compared seat through its slot, a
/// duplicate row naming one of them
/// again marking that seat direct
/// and standing its tick in its slot
/// with no entry and no index name
/// moving, no search
/// over the sorted seats and no scan
/// over the taken words from the
/// run's first word again, however
/// wide the run stands and however
/// many other seats stand between
/// its rows, while no more than
/// thirty-one other duplicate runs
/// stand named between them. A seat
/// standing once never takes a
/// place beside the walk, so a
/// roster of single seats keeps the
/// read empty whole, and a row
/// naming a seat no standing run names
/// binary searches the sorted seats for
/// the first seat naming it: a seat
/// standing once there reads its one
/// taken bit direct and misses the same
/// way where it stands named again, no
/// second partition point over the sorted
/// seats and no search over its one taken
/// word, while a duplicate run standing
/// there names its end by galloping over
/// the run whole and binary searching the
/// bracket the gallop leaves, the probes
/// standing with the run's width and not
/// the roster's, and then searches the
/// taken words over that run for its
/// lowest free seat, the run
/// inserting its one slot name at
/// its sorted place in the index
/// shifting at most thirty-one
/// one-byte index names behind it,
/// its entry written into a free
/// slot or into the slot the run
/// named least recently, the
/// smallest tick standing, leaves
/// whole behind a thirty-third
/// behind one scan of the
/// thirty-two ticks on that insert
/// alone. The taken seats in a
/// run stand as its prefix, so the
/// taken words over it
/// stand full within the run ahead of the
/// word holding its next seat and stand
/// short of full within it from that word
/// on, the neighbouring runs marking seats
/// outside the run whole and standing
/// outside its word masks, and the word
/// search lands on that word in one mask
/// compare a probe, no scan over the taken
/// words from the run's first word however
/// wide the run stands and however long it
/// stood named behind other duplicate runs.
/// The roster order seats standing beside
/// the walk take each row's seat in place
/// as the walk names it, where they stand
/// the roster's width, so a walk standing
/// whole leaves them naming the roster in
/// its order with no second pass behind it,
/// and a miss or a panic mid-walk leaves
/// them part written behind the leg the
/// caller cleared ahead of the walk, the
/// sorted seats standing whole either way.
fn tally_seats_stand_reordered(
    sorted_seats: &[(ChatId, bool, bool)],
    mut seats: Option<&mut [(ChatId, bool, bool)]>,
    model: &DemoModel,
) -> bool {
    if sorted_seats.len() != model.chats().len() {
        return false;
    }
    let words = sorted_seats.len().div_ceil(64);
    let mut stack = [0u64; 8];
    let mut heap;
    let taken: &mut [u64] = if words <= stack.len() {
        &mut stack[..words]
    } else {
        heap = vec![0u64; words];
        &mut heap
    };
    // The thirty-two duplicate runs
    // named most recently stand in
    // thirty-two fixed slots, each
    // slot carrying its seat, the
    // run's end, the next seat it
    // names, the seat one past its
    // last mark and the lowest free
    // seat in the run while one
    // stands, and the row it was last
    // named at, its tick, and the
    // sorted order stands beside them
    // as one thirty-two entry index
    // of one-byte slot names sorted
    // by seat. Slots fill in order
    // while a free slot stands and an
    // evicted slot stands reused by
    // the fresh run behind it, so the
    // standing slots always name the
    // first run_count slots. Runs
    // naming other seats mark seats
    // outside this run whole, so that
    // next seat still stands free
    // however many rows stand between
    // its own, and a hit stands its
    // tick at that row in its slot
    // with no entry and no index name
    // moving. A run leaving behind a
    // thirty-third duplicate run names
    // its lowest free seat by the word
    // search below when it stands
    // named again, the taken prefix
    // standing whole behind it either
    // way.
    let mut runs: [Option<((ChatId, bool, bool), usize, usize, usize)>; 32] = [None; 32];
    let mut run_index = [0u8; 32];
    let mut run_count = 0usize;
    for (row, chat) in model.chats().iter().enumerate() {
        let seat = tally_seat(chat);
        match seats.as_deref_mut() {
            Some(seats) if seats.len() == model.chats().len() => seats[row] = seat,
            _ => {}
        }
        // The index names the standing
        // slots sorted by seat, so the
        // row binary searches it in at
        // most six partition compares
        // plus one equality compare
        // reading each compared seat
        // through its slot, the read
        // standing empty whole while no
        // duplicate run stands beside the
        // walk. A hit marks its next seat
        // taken and stands its tick at
        // this row in its slot, no entry
        // and no index name moving, and
        // a run standing taken whole
        // misses at that row the same
        // way. The place the search
        // leaves stands where a fresh
        // duplicate run inserts its slot
        // name below, the slots and the
        // index standing unmoved behind
        // the searches between.
        let at = run_index[..run_count].partition_point(|slot| {
            matches!(&runs[*slot as usize], Some((standing, _, _, _)) if *standing < seat)
        });
        if at < run_count {
            if let Some((standing, hi, next, tick)) = &mut runs[run_index[at] as usize] {
                if *standing == seat {
                    if *next == *hi {
                        return false;
                    }
                    taken[*next / 64] |= 1u64 << (*next % 64);
                    *next += 1;
                    *tick = row;
                    continue;
                }
            }
        }
        let lo = sorted_seats.partition_point(|standing| *standing < seat);
        if lo == sorted_seats.len() || sorted_seats[lo] != seat {
            return false;
        }
        // A seat standing once names its one
        // taken bit direct: the seat beside it
        // in sorted order stands another seat
        // or no seat at all, so no second
        // partition point names the run's end
        // and no word search names its lowest
        // free seat. The bit standing taken
        // misses the same way the word search
        // over its one word missed, and the
        // seat leaves the thirty-two
        // standing runs whole, so a roster
        // of single seats keeps the read
        // above empty.
        if lo + 1 == sorted_seats.len() || sorted_seats[lo + 1] != seat {
            let bit = 1u64 << (lo % 64);
            if taken[lo / 64] & bit != 0 {
                return false;
            }
            taken[lo / 64] |= bit;
            continue;
        }
        // A duplicate run names its end by
        // galloping over the run whole: the
        // probes stand one, two, four seats
        // past its first seat while they name
        // the seat, and the first probe naming
        // another seat or standing past the
        // sorted seats leaves a bracket the
        // binary search over its seats settles
        // for the first seat naming another,
        // the run's end whole. The seat beside
        // the first stands the same seat, so
        // the bracket always names a duplicate
        // run and no second partition point
        // over the sorted seats stands behind
        // it, however wide the roster stands
        // past the run.
        let mut step = 1usize;
        while lo + step < sorted_seats.len() && sorted_seats[lo + step] == seat {
            step = step.saturating_mul(2);
        }
        let bracket = lo + step / 2;
        let past = (lo + step).min(sorted_seats.len());
        let hi = bracket
            + sorted_seats[bracket..past].partition_point(|standing| *standing == seat);
        // The taken seats in the run stand as
        // its prefix, so its taken words stand
        // full within the run ahead of the
        // word holding its lowest free seat
        // and short of full within it from
        // that word on. The masks name the
        // run's seats in its first and last
        // words whole, seats in neighbouring
        // runs standing outside them, and the
        // search over the words lands on the
        // first word short of full, or past
        // the last word where the run stands
        // taken whole and the row misses the
        // same way the scan over the whole
        // run missed.
        let first_word = lo / 64;
        let last_word = (hi - 1) / 64;
        let first_mask = u64::MAX << (lo % 64);
        let last_mask = if hi % 64 == 0 {
            u64::MAX
        } else {
            (1u64 << (hi % 64)) - 1
        };
        let mask = |word: usize| {
            if word == first_word && word == last_word {
                first_mask & last_mask
            } else if word == first_word {
                first_mask
            } else if word == last_word {
                last_mask
            } else {
                u64::MAX
            }
        };
        let mut low = first_word;
        let mut high = last_word + 1;
        while low < high {
            let mid = low + (high - low) / 2;
            if taken[mid] & mask(mid) == mask(mid) {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        if low > last_word {
            return false;
        }
        let free = !taken[low] & mask(low);
        let place = low * 64 + free.trailing_zeros() as usize;
        taken[low] |= 1u64 << free.trailing_zeros();
        // The fresh run writes its entry
        // into a free slot and inserts
        // that one slot name at the
        // sorted place the read above
        // left, shifting at most
        // thirty-one one-byte index
        // names, its tick standing at
        // this row. Behind a thirty-third
        // distinct run the slot with the
        // smallest tick, the run named
        // least recently, leaves whole
        // behind one scan of the
        // thirty-two ticks on this insert
        // alone, its slot standing reused
        // by the fresh run, its index
        // name leaving the index and the
        // fresh slot name inserting at
        // its sorted place, the names
        // between shifting at most
        // thirty-one either way and no
        // entry behind the insert moving
        // whole.
        let entry = Some((seat, hi, place + 1, row));
        if run_count < runs.len() {
            let slot = run_count;
            runs[slot] = entry;
            run_index.copy_within(at..run_count, at + 1);
            run_index[at] = slot as u8;
            run_count += 1;
        } else {
            let mut evicted = 0usize;
            let mut oldest = usize::MAX;
            for (slot, run) in runs.iter().enumerate() {
                if let Some((_, _, _, tick)) = run {
                    if *tick < oldest {
                        oldest = *tick;
                        evicted = slot;
                    }
                }
            }
            let evicted_at = run_index
                .iter()
                .position(|slot| *slot as usize == evicted)
                .expect("the evicted slot stands in the index");
            run_index.copy_within(evicted_at + 1..run_count, evicted_at);
            let insert_at = if evicted_at < at { at - 1 } else { at };
            run_index.copy_within(insert_at..run_count - 1, insert_at + 1);
            run_index[insert_at] = evicted as u8;
            runs[evicted] = entry;
        }
    }
    true
}

/// The selection tally and the tally seats
/// standing it, read in the one walk over the
/// roster: each row stands its seat in roster
/// order and a picked eligible row tallies
/// beside it, the archived among them counted
/// the same way the scanning tally counts
/// them, so the walk behind a seat miss pays
/// no second pass to stand the seats the next
/// assembly shares behind. The sorted seats
/// stand beside them in the same miss, one
/// copy sorted whole, so the next assembly
/// standing in another order shares behind
/// them instead of missing on its order.
fn tally_and_seats(
    selection: &ChatSelection,
    model: &DemoModel,
) -> (
    (usize, usize),
    Vec<(ChatId, bool, bool)>,
    Vec<(ChatId, bool, bool)>,
) {
    let mut seats = Vec::with_capacity(model.chats().len());
    let mut picked = 0usize;
    let mut archived = 0usize;
    for chat in model.chats() {
        let seat = tally_seat(chat);
        if seat.1 && selection.contains(chat.id) {
            picked += 1;
            if seat.2 {
                archived += 1;
            }
        }
        seats.push(seat);
    }
    let mut sorted_seats = seats.clone();
    sorted_seats.sort_unstable();
    ((picked, archived), seats, sorted_seats)
}

/// The selection tally settled from the
/// tally standing under the selection leg
/// before it: no selection tallies nothing,
/// the same leg answers whole, and the next
/// revision of the same selection settles by
/// the one pick it toggled, the rows naming
/// that pick read for their eligibility and
/// archived seats with no hash over the
/// roster. A move no one pick names, a
/// retain narrowing many, a clone standing
/// under its own instance or toggles landing
/// between phases, scans the roster whole
/// for the tally it cannot settle by delta.
fn settle_tally(
    standing: Option<(Option<(u64, u64, usize)>, (usize, usize))>,
    selection_key: Option<(u64, u64, usize)>,
    selection: Option<&ChatSelection>,
    model: &DemoModel,
) -> (usize, usize) {
    let Some(selection) = selection else {
        return (0, 0);
    };
    if let Some((standing_key, tally)) = standing {
        if standing_key == selection_key {
            return tally;
        }
        if let (Some((instance, revision, count)), Some((moved_revision, id, picked))) =
            (standing_key, selection.last_toggle())
        {
            let count_moves = if picked {
                selection_key.is_some_and(|key| key.2 == count + 1)
            } else {
                count > 0 && selection_key.is_some_and(|key| key.2 == count - 1)
            };
            if selection_key.is_some_and(|key| key.0 == instance)
                && moved_revision == revision.wrapping_add(1)
                && selection.revision() == moved_revision
                && count_moves
            {
                let mut eligible = 0usize;
                let mut archived = 0usize;
                for chat in model.chats() {
                    if chat.id == id && !chat.locked && !chat.is_channel() {
                        eligible += 1;
                        if chat.archived {
                            archived += 1;
                        }
                    }
                }
                return if picked {
                    (tally.0 + eligible, tally.1 + archived)
                } else {
                    (
                        tally.0.saturating_sub(eligible),
                        tally.1.saturating_sub(archived),
                    )
                };
            }
        }
    }
    rowmenu::selection_archived_tally(selection, model.chats())
}

/// The standing-labels seat one locale names, its
/// place in [`Locale::ALL`] order, so a locale
/// added to the catalogs names no seat until it
/// stands here whole.
fn locale_seat(locale: Locale) -> usize {
    match locale {
        Locale::En => 0,
        Locale::Id => 1,
    }
}

/// One chip's name beside a count already read, the
/// [`chip_words`] rule with the count handed in:
/// `None` for All, for a count standing at zero, and
/// on the mobile construction for Favorites, which
/// the Android row paints plain while Unread and
/// Groups carry their counts; the desktop row counts
/// Favorites beside them, the web row whole.
fn chip_words_counted<'a>(
    filter: ChatFilter,
    count: usize,
    locale: Locale,
    mobile: bool,
) -> (&'a str, Option<usize>) {
    let key = CHIPS
        .iter()
        .find(|(chip, _)| *chip == filter)
        .map(|(_, key)| *key)
        .expect("a chip label names a chip filter");
    let counted =
        filter != ChatFilter::All && !(mobile && filter == ChatFilter::Favorites) && count > 0;
    (i18n::t(key, locale), counted.then_some(count))
}

/// One chip's painted label: the filter name, counted
/// beside it while the count stands under the panel
/// construction's rule, [`chip_words_counted`] whole.
/// The painted chip and its keyboard focus stop read
/// this one label, so the ring never names a count
/// the chip does not paint.
#[must_use]
pub fn chip_label(
    model: &DemoModel,
    filter: ChatFilter,
    locale: Locale,
    mobile: bool,
) -> String {
    let (name, count) = chip_words(model, filter, locale, mobile);
    match count {
        Some(count) => format!("{name} {}", count_label(count as u64)),
        None => name.to_owned(),
    }
}

/// One chip's painted words before they join: its
/// name and the count standing beside it, `None`
/// where the construction paints the chip plain,
/// the [`chip_label`] rule read borrowed, so the
/// shell focus registry compares its standing label
/// against the parts and builds the joined words
/// only while they moved.
#[must_use]
pub fn chip_words<'a>(
    model: &DemoModel,
    filter: ChatFilter,
    locale: Locale,
    mobile: bool,
) -> (&'a str, Option<usize>) {
    chip_words_counted(filter, chip_count(model, filter), locale, mobile)
}

/// The four chips' painted labels in chip order, for the
/// shell focus registry, their counts read in the
/// one [`chip_counts`] pass.
#[must_use]
pub fn chip_labels(model: &DemoModel, locale: Locale, mobile: bool) -> [String; 4] {
    let counts = chip_counts(model);
    std::array::from_fn(|index| {
        let (name, count) =
            chip_words_counted(CHIPS[index].0, counts[index], locale, mobile);
        match count {
            Some(count) => format!("{name} {}", count_label(count as u64)),
            None => name.to_owned(),
        }
    })
}

/// The four chips' painted words in chip order, the
/// borrowed [`chip_words`] read the shell focus
/// registry registers from, their counts read in
/// the one [`chip_counts`] pass.
#[must_use]
pub fn chip_word_list<'a>(
    model: &DemoModel,
    locale: Locale,
    mobile: bool,
) -> [(&'a str, Option<usize>); 4] {
    let counts = chip_counts(model);
    std::array::from_fn(|index| {
        chip_words_counted(CHIPS[index].0, counts[index], locale, mobile)
    })
}

/// The Archived entry's painted accessible label while
/// the entry stands, `None` while it does not: the shell
/// focus registry registers the stop exactly while this
/// answers, the painted gate and the keyboard gate one
/// rule.
#[must_use]
pub fn archived_entry_focus_label(
    model: &DemoModel,
    selection_active: bool,
    locale: Locale,
) -> Option<String> {
    archived_entry_words(model, selection_active, locale)
        .map(|(name, count)| format!("{name}, {}", count_label(count as u64)))
}

/// The Archived entry's painted words before they
/// join while the entry stands: its name and the
/// count at its right edge, the
/// [`archived_entry_focus_label`] rule read
/// borrowed, so the shell focus registry builds
/// the joined words only while they moved.
#[must_use]
pub fn archived_entry_words<'a>(
    model: &DemoModel,
    selection_active: bool,
    locale: Locale,
) -> Option<(&'a str, usize)> {
    show_archived_entry(model, selection_active)
        .then(|| (archived_entry_name(locale), model.archived_count()))
}

/// The Archived entry's borrowed words while
/// the entry stands, for the paint gate and
/// the focus registry: the plain unnarrowed
/// list with no selection standing and an
/// archived count already read, the
/// show_archived_entry rule with no scan
/// behind the count the caller hands in.
#[must_use]
pub fn archived_entry_words_counted(
    model: &DemoModel,
    selection_active: bool,
    locale: Locale,
    archived_count: usize,
) -> Option<(&'static str, usize)> {
    (model.filter() == ChatFilter::All
        && model.label_filter().is_none()
        && model.search_query().is_empty()
        && !selection_active
        && archived_count > 0)
        .then(|| (archived_entry_name(locale), archived_count))
}

fn archived_entry_name<'a>(locale: Locale) -> &'a str {
    i18n::t("nav.archived", locale)
}

/// The Archived entry's accessible label: its name and
/// the count it paints at its right edge.
fn archived_entry_label(count: usize, locale: Locale) -> String {
    format!("{}, {}", archived_entry_name(locale), count_label(count as u64))
}

/// The one count form the badges and counted entries
/// on this surface paint, the egui `format_count` rule
/// whole: exact below a thousand, then a floored `K+`
/// or `M+` form,
/// so a busy group's unread pill, a counted filter
/// chip and the Archived entry all state their count
/// the way the settled shell states it, through the
/// shared badge formatter the rail already reads.
fn count_label(count: u64) -> String {
    crate::platform::format_count(count)
}

/// One filter chip whole: the painted pill at the
/// measured chip height inside its hit box. On
/// mobile the hit box stands 48.5 pt tall and
/// 12 pt wider than the pill, over the Android
/// touch floor on both axes,
/// around the 33.5 pt pill; the strip seats the
/// taller box and gives the growth back in its
/// own seat and foot margin, so the pill top,
/// foot and pitch paint whole. On desktop the hit
/// box is the 28 pt pill itself. The keyboard ring
/// wears the accent inside the pill's own ring
/// seat, the egui chip focus rule, so the pill
/// never shifts when the ring lands.
#[allow(clippy::too_many_arguments)]
fn filter_chip<T: 'static>(
    theme: Theme,
    id: gpui::ElementId,
    label: SharedString,
    selected: bool,
    focused: bool,
    fill: Color,
    ink: Color,
    hover: Color,
    ring: Color,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
    action: ChatListAction,
) -> Stateful<Div> {
    let mobile = mobile_panel(theme);
    let (chip_h, chip_pad_x) = chip_measures(theme);
    let hit_h = chip_hit_h(theme);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_toggled(if selected { Toggled::True } else { Toggled::False })
        .h(px(hit_h))
        // The mobile hit box also stands 6 pt wider
        // than the pill on both sides, pulled back
        // by the same 6 pt of negative margin, so a
        // short label's pill (the 44 pt All chip)
        // answers on over 48 pt wide while its
        // painted seat and the next chip's pitch
        // stand whole; the growth rides in the
        // 8 pt gap between chips.
        .when(mobile, |chip| chip.mx(px(-6.0)).px(px(6.0)))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(
            div()
                .h(px(chip_h))
                .flex_none()
                .px(px(chip_pad_x - 1.0))
                .rounded_full()
                .flex()
                .items_center()
                .bg(fill.gpui())
                .border_1()
                .border_color(if focused { theme.colors.accent } else { ring }.gpui())
                .text_size(px(theme.type_scale.body2))
                .font_weight(home_label_weight(theme))
                .text_color(ink.gpui())
                .hover(move |style| style.bg(hover.gpui()))
                .child(label),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }))
}

fn filter_chips<T: 'static>(
    theme: Theme,
    model: &DemoModel,
    state: &ChatListState,
    words: &StandingChipWords,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    // A keyboard landing on a chip outside the strip's
    // sideways viewport scrolls the strip to it before
    // this frame paints, and a resize or a label
    // change up to that chip under a standing landing
    // queues that reveal again, so the focus ring is
    // shown again rather than left clipped away at the
    // strip edge. A label change after the chip moves
    // neither edge of it and queues nothing, so a hand
    // scroll of the strip stands.
    let label = &words.label_chip;
    // The mobile construction paints every custom
    // list as its own chip behind Groups, the frozen
    // Android frame's Lists row; the desktop strip
    // keeps only the standing list's chip beside the
    // chevron. The set reads off the model whole, so
    // a list created, renamed or deleted moves the
    // strip with it.
    let mobile_lists = if theme.layout.chat_list < NATIVE_PANEL_W {
        mobile_list_chips(model)
    } else {
        Vec::new()
    };
    // The painted labels stand shared whole in the
    // standing words: the strip latch, the
    // accessibility name and the painted child
    // clone that one form cheaply, and no counted
    // chip formats or label chip copies again while
    // the counts and name stand.
    let mut strip_labels: Vec<SharedString> = words.chips.to_vec();
    if mobile_lists.is_empty() {
        if let Some(label) = label {
            strip_labels.push(label.clone());
        }
    } else {
        strip_labels.extend(
            mobile_lists
                .iter()
                .map(|(_, name, _)| SharedString::from(name.clone())),
        );
    }
    // Below the native panel width the row is the
    // mobile construction and paints no lists chevron
    // disc at all, the frozen Android frame: the chip
    // strip scrolls sideways across the panel's whole
    // inner width and the next chip rests cut at the
    // right edge under the fade. At the native width
    // the chips fit beside the fixed chevron exactly
    // as the settled shell paints them.
    let mobile = theme.layout.chat_list < NATIVE_PANEL_W;
    let (chip_h, _) = chip_measures(theme);
    let chip_hit_h = chip_hit_h(theme);
    let chip_growth = chip_hit_h - chip_h;
    // The strip viewport: the panel measure less its
    // side pads and, at the native width, its right
    // border and the fixed desktop chevron with the
    // row gap beside it. The mobile panel paints no
    // right border, so its strip keeps that point.
    let mut strip_width = theme.layout.chat_list - 2.0 * theme.spacing.s4;
    if !mobile {
        strip_width -= 1.0 + theme.spacing.s2 + CHEVRON_DISC;
    }
    let focused_index = focused_stop.and_then(|stop| {
        CHIPS
            .iter()
            .position(|&(filter, _)| chip_focus_stop(filter) == Some(stop))
            .or_else(|| {
                mobile_lists
                    .iter()
                    .position(|(id, _, _)| list_chip_stop(id) == stop)
                    .map(|at| CHIPS.len() + at)
            })
            .or_else(|| {
                (strip_labels.len() > CHIPS.len() && stop == FOCUS_LABEL_CHIP)
                    .then_some(CHIPS.len())
            })
    });
    state.reveal_chip_index(focused_index, strip_width, &strip_labels);
    let colors = theme.colors;
    // The unselected chip's inset ring: the panel mixed toward
    // the ink, 10 percent in dark and 20 in light (ui-kit chip).
    let ring = colors.bg_panel.mix(colors.text_primary, if theme.is_dark() { 0.10 } else { 0.20 });
    let chips: Vec<Stateful<Div>> = CHIPS
        .iter()
        .enumerate()
        .map(|(index, &(filter, _key))| {
            let selected = model.filter() == filter && model.label_filter().is_none();
            let label = strip_labels[index].clone();
            let stop = chip_focus_stop(filter).expect("a chip filter stands a stop");
            let focused = focused_stop == Some(stop);
            // The mobile dark unselected label takes
            // its own measured #9BA0A4 ink through
            // the chip seam, a step brighter than
            // the shared #989CA0 rung, and the
            // selected label takes the pale measured
            // ink; the desktop row keeps its
            // secondary and accent inks whole.
            let (fill, ink, hover) = if selected {
                (
                    colors.chip_active,
                    chip_selected_ink(theme),
                    colors.chip_active.mix(colors.text_primary, 0.06),
                )
            } else {
                (
                    colors.bg_panel,
                    chip_unselected_ink(theme),
                    colors.bg_panel_alt,
                )
            };
            filter_chip(
                theme,
                stop.into(),
                label,
                selected,
                focused,
                fill,
                ink,
                hover,
                ring,
                cx,
                on_action,
                ChatListAction::SelectFilter(filter),
            )
        })
        .collect();
    let mut chips = chips;
    // The active label rides in the same chip row, the
    // native Lists construction: pressing it clears the
    // label filter back to All. A label deleted under the
    // filter paints no chip; the shell clears the stale id.
    if label.is_some() && mobile_lists.is_empty() {
        // The label chip's name is the strip label
        // already standing shared behind the chips.
        let name = strip_labels[4].clone();
        chips.push(filter_chip(
            theme,
            FOCUS_LABEL_CHIP.into(),
            name,
            true,
            focused_stop == Some(FOCUS_LABEL_CHIP),
            colors.chip_active,
            chip_selected_ink(theme),
            colors.chip_active.mix(colors.text_primary, 0.06),
            ring,
            cx,
            on_action,
            ChatListAction::ClearLabelFilter,
        ));
    }
    // The mobile custom-list chips whole, in list
    // order behind Groups: the standing list wears
    // the selected fill and pale ink, the rest the
    // unselected ring and ink, and a press toggles
    // the list filter through the owner. No count
    // rides a list chip, the frame's plain list name
    // where the built-in Unread and Groups count.
    for (at, (id, _name, selected)) in mobile_lists.iter().enumerate() {
        let stop = list_chip_stop(id);
        let focused = focused_stop == Some(stop.as_str());
        let (fill, ink, hover) = if *selected {
            (
                colors.chip_active,
                chip_selected_ink(theme),
                colors.chip_active.mix(colors.text_primary, 0.06),
            )
        } else {
            (
                colors.bg_panel,
                chip_unselected_ink(theme),
                colors.bg_panel_alt,
            )
        };
        let name = strip_labels[CHIPS.len() + at].clone();
        let pick = SharedString::from(id.clone());
        chips.push(filter_chip(
            theme,
            stop.into(),
            name,
            *selected,
            focused,
            fill,
            ink,
            hover,
            ring,
            cx,
            on_action,
            ChatListAction::SelectLabel(pick),
        ));
    }
    // The chevron is the egui dropdown button whole
    // (28 pt disc on the alt panel, chevron down) on
    // desktop alone: at the native width it stands at
    // the row's fixed right end outside the strip,
    // always on screen. The mobile construction paints
    // no disc after the Groups chip, the frozen Android
    // frame: its lists ride the scrolling chip row
    // itself, the next chip resting cut at the edge.
    let fixed_chevron = (!mobile).then(|| {
        a11y::button(i18n::t("lists.filter_by_list", locale).to_owned())
            .with_accessibility_id(FOCUS_FILTER_CHEVRON)
            .apply(
                div()
                    .id(FOCUS_FILTER_CHEVRON)
                    .size(px(CHEVRON_DISC))
                    .flex_none()
                    .rounded_full()
                    .when(focused_stop == Some(FOCUS_FILTER_CHEVRON), |disc| {
                        disc.border_2().border_color(colors.focus_ring.gpui())
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(colors.bg_panel_alt.gpui())
                    .cursor_pointer()
                    .hover(|style| {
                        style.bg(colors.bg_panel_alt.mix(colors.text_primary, 0.06).gpui())
                    })
                    .child(icons::element_resting(
                        Icon::ChevronDown,
                        icons::SIZE_ROW,
                        colors.text_secondary,
                    )),
            )
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, ChatListAction::OpenLabelFilter, cx);
            }))
    });
    // The mobile strip's right edge fade, in the panel
    // ground the chips rest on: below the native width
    // the counted chips outgrow the strip, so the next
    // chip resting cut at the right edge fades into the
    // ground, the phone construction. At the native
    // width the chevron stands fixed beside the strip
    // and no fade paints.
    let fade = div()
        .absolute()
        .top(px(chip_growth / 2.0))
        .right(px(0.0))
        .w(px(CHIP_STRIP_FADE_W))
        .h(px(chip_h))
        .flex()
        .children(CHIP_STRIP_FADE_ALPHAS.map(|alpha| {
            div()
                .flex_1()
                .h_full()
                .bg(Color::with_alpha(colors.bg_panel.hex, alpha).gpui())
        }));
    div()
        // The chip row keeps its whole height when the
        // panel foot is the portrait bottom bar: the row
        // list below absorbs the shrink, never the chips.
        .flex_none()
        // The mobile chip row seats 26 pt under the
        // search pill, the frozen frame's measured
        // gap, over the desktop row's tight seat.
        // The 48 pt hit box stands taller than the
        // painted pill, so the seat gives half the
        // growth back above and the foot margin the
        // other half below: the pill top and foot
        // and everything under the row paint whole.
        .pt(px(if mobile {
            MOBILE_CHIP_TOP_GAP - chip_growth / 2.0
        } else {
            theme.spacing.s1_5
        }))
        .mb(px(-chip_growth / 2.0))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .child(
                    // One row that scrolls sideways when the panel
                    // is too narrow for the counted chips and the
                    // standing label chip behind them: the row
                    // never wraps and no chip is clipped away
                    // unreachable. At the native width the chevron
                    // stands outside the strip so it never scrolls
                    // away; below it no chevron disc stands at
                    // all, so the strip takes the panel's whole
                    // inner width and the next chip rests cut at
                    // the right edge under the fade, the frozen
                    // Android frame. A trailing pad at least the
                    // fade's width closes the strip, so the last
                    // chip scrolls whole clear of the right edge
                    // fade instead of resting under its bands.
                    div()
                        .id("chat-list-filter-chips")
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.s2))
                        .overflow_x_scroll()
                        .track_scroll(state.chip_scroll.handle())
                        .children(chips)
                        .child(
                            div()
                                .id("chat-list-filter-chips-end")
                                .flex_none()
                                .w(px(CHIP_STRIP_END_PAD))
                                .h(px(chip_hit_h)),
                        ),
                )
                .children(mobile.then_some(fade)),
        )
        .children(fixed_chevron)
}

/// The Archived entry stands only on the plain, unnarrowed list
/// while archived chats exist (egui `archived_entry_shown`):
/// a label filter or a search narrows the list just as a chip
/// does, and while Select chats stands a navigation row above
/// the toggling rows would leave the mode behind on a panel
/// it was not made in.
fn show_archived_entry(model: &DemoModel, selection_active: bool) -> bool {
    model.filter() == ChatFilter::All
        && model.label_filter().is_none()
        && model.search_query().is_empty()
        && !selection_active
        && model.archived_count() > 0
}

fn archived_entry<T: 'static>(
    theme: Theme,
    words: &StandingChipWords,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let (hover, _) = row_washes(theme);
    // The accessible label and the count child clone
    // the standing words whole, so the paint joins
    // no label and spells no count again while the
    // archived count stands.
    let count_word = words.archived_count_word.clone();
    // The seat under the chips, the row height, the
    // icon seat, the glyph box and the label gap take
    // the mobile construction below the native width,
    // the frozen frame's airier drop to the entry row
    // and its left seated archive mark; at the native
    // width every desktop measure stands.
    let (entry_top_gap, entry_h, entry_icon_seat, entry_glyph, entry_label_gap) =
        entry_measures(theme);
    // The mobile hit box stands at the 48 pt touch
    // floor around the painted 45 pt entry, the
    // seat and foot margin giving the growth back
    // so the painted top, foot and the rows below
    // stand whole; the desktop entry is its own
    // hit box.
    let entry_hit_h = touch_hit(entry_h, mobile_panel(theme));
    let entry_growth = entry_hit_h - entry_h;
    div()
        .id(FOCUS_ARCHIVED_ENTRY)
        .role(Role::Button)
        .aria_label(words.archived_label.clone())
        .mt(px(entry_top_gap - entry_growth / 2.0))
        .mb(px(-entry_growth / 2.0))
        .h(px(entry_hit_h))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(
            div()
                .w_full()
                .h(px(entry_h))
                .flex()
                .items_center()
                .rounded(px(theme.radius.small))
                .border_1()
                .border_color(
                    if focused_stop == Some(FOCUS_ARCHIVED_ENTRY) {
                        colors.accent
                    } else {
                        colors.bg_panel
                    }
                    .gpui(),
                )
                .hover(move |style| style.bg(hover.gpui()))
                .child(
            div()
                .w(px(entry_icon_seat))
                .flex_none()
                .flex()
                .justify_center()
                .child(icons::element_resting(
                    Icon::Archive,
                    entry_glyph,
                    entry_icon_ink(theme),
                )),
        )
        .child(
            div()
                .flex_1()
                .ml(px(entry_label_gap))
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body))
                .font_weight(home_label_weight(theme))
                .text_color(entry_label_ink(theme).gpui())
                .child(i18n::t("nav.archived", locale)),
        )
        .child(
            div()
                .ml(px(ENTRY_LABEL_COUNT_GAP))
                .pr(px(theme.spacing.s1_5))
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_faint.gpui())
                .child(count_word),
        ),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, ChatListAction::OpenArchived, cx);
        }))
}

/// The Archived destination explainer, the native panel's
/// whole header note. No keep-chats-archived switch stands
/// here or in Chat settings (its home is Settings > Chats
/// on the phone, the egui ruling), so the line names the
/// behavior the standing persisted value drives: kept on,
/// chats stay archived on a new message; off, they move
/// back to the chat list.
fn archived_explainer(theme: Theme, locale: Locale, keep_chats_archived: bool) -> Div {
    div()
        .py(px(theme.spacing.s1))
        .text_size(px(theme.type_scale.caption))
        .line_height(px(theme.type_scale.leading_caption))
        .text_color(theme.colors.text_secondary.gpui())
        .child(i18n::archived_explainer(keep_chats_archived, locale))
}

// ----------------------------------------------------------------
// Rows
// ----------------------------------------------------------------

/// One row's owned paint data, snapshotted from the model.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RowData {
    id: ChatId,
    name: String,
    /// Group rows wear the group glyph in the avatar facade,
    /// direct rows the person form; the kind is the chat's
    /// fact, snapshotted with the rest of the row.
    group: bool,
    /// A channel row, standing only in the Archived
    /// destination: it carries no Select chats pick,
    /// so it paints no check disc and no checkbox
    /// node, and its row menu is the unarchive door
    /// its state folder owes it.
    channel: bool,
    /// The chat stands archived: an archived channel
    /// row keeps its hover chevron and right-click
    /// menu, the way back out of the folder.
    archived: bool,
    /// The Meta AI bot row wears the gradient flower
    /// avatar; the flag is the chat's fact (bot address in
    /// live data, the labelled demo fixture in demo data),
    /// never the display name.
    meta_ai: bool,
    /// The verified badge stands beside the title: the
    /// chat's fact (asserted top tier, channel server
    /// flag, or the bot), snapshotted with the row.
    verified: bool,
    /// The account's own self chat: the title already
    /// carries the "(You)" form and the avatar wears
    /// the neutral own form, the egui row dispatch.
    own: bool,
    /// Encoded profile photo bytes and the avatar tint
    /// seed, snapshotted with the row so the facade paints
    /// the delivered picture and a photo-less identity
    /// keeps its backend seed.
    photo: Option<crate::model::PhotoBytes>,
    /// The profile picture fetch is still in flight, the
    /// chat's fact snapshotted with the row: with no
    /// delivered bytes yet the avatar paints the plain
    /// loading disc, never the default form, the egui
    /// `paint_chat_avatar_state` dispatch.
    photo_loading: bool,
    avatar_seed: u8,
    /// The community this group belongs to, when it stands
    /// as a joined subgroup: its name paints as the parent
    /// line above the title and its avatar behind the
    /// group's in the composite, the egui parent-line row.
    /// The announcement (parent) group itself carries none:
    /// it is the community, not a subgroup of it.
    parent: Option<ParentData>,
    preview: String,
    /// Delivery ticks for an outgoing last message: icon plus
    /// whether it wears the read blue. A failed send wears the
    /// cancel icon instead of ticks.
    ticks: Option<(Icon, bool)>,
    /// Someone is typing: the accent typing line replaces
    /// the snippet outright, ahead of a standing draft,
    /// with no ticks beside it (the egui row state rule).
    typing: bool,
    /// A standing draft replaces the preview, native
    /// style. A blank draft never stands here, so the
    /// preview keeps the snippet, the egui row-state rule.
    draft: Option<String>,
    time: String,
    unread: u32,
    /// An unread mention stands in the tail: the @
    /// circle paints beside the count pill, stepped
    /// left past it, the egui badge-stack rule. The
    /// count itself never paints; native shows the
    /// circle alone.
    mentioned: bool,
    pinned: bool,
    muted: bool,
    selected: bool,
    /// Select chats stands: a click toggles, the avatar
    /// wears its check disc, the row menu stays shut.
    selecting: bool,
    /// Picked in the standing selection.
    picked: bool,
    /// The pointer stands on this row: its hover chevron
    /// paints at the snippet line's right end.
    hovered: bool,
    /// Keyboard focus stands on this row.
    focused: bool,
}

/// One parent line's owned paint data: the community's
/// name, and its avatar inputs (the announcement chat's
/// delivered photo, loading flag and seed when the roster
/// carries it, otherwise the name's stable facade seed
/// and no fetch standing, the same inputs the communities
/// tile paints from).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParentData {
    name: String,
    photo: Option<crate::model::PhotoBytes>,
    /// The announcement chat's picture fetch is still in
    /// flight: with no delivered bytes yet the composite
    /// square paints the plain loading square, never the
    /// glyph form, the egui composite dispatch.
    photo_loading: bool,
    avatar_seed: u8,
}

/// One parent line's data from the community's name and
/// its announcement chat when the roster carries it.
fn parent_data(name: &str, announcement: Option<&Chat>) -> ParentData {
    ParentData {
        name: name.to_owned(),
        photo: announcement.and_then(|chat| chat.photo.clone()),
        photo_loading: announcement.is_some_and(|chat| chat.photo_loading),
        avatar_seed: announcement
            .map_or_else(|| crate::avatar::seed_for(name), |chat| chat.avatar_seed),
    }
}

/// The parent a chat row carries, the egui
/// `chat_has_parent_line` condition over the GPUI model: a
/// group chat standing in a named community's joined
/// subgroups. The announcement chat never carries its own
/// community as a parent line.
#[cfg(test)]
fn parent_of(model: &DemoModel, chat: &Chat) -> Option<ParentData> {
    if !chat.is_group() {
        return None;
    }
    let community = model.communities().iter().find(|community| {
        !community.name.trim().is_empty()
            && community.announcement_chat != Some(chat.id)
            && community.groups.contains(&chat.id)
    })?;
    let announcement = community.announcement_chat.and_then(|id| model.chat(id));
    Some(parent_data(&community.name, announcement))
}

/// The model walks standing in front of the snapshot
/// cache, answered once for the whole visible run:
/// each row's last message and its community parent
/// line. Label membership paints no row furniture: a
/// custom list stands in the filter chip strip alone,
/// the native chat list anatomy, so no tag leg stands
/// in front of the snapshot.
/// The per-row reads these replace scanned the whole
/// message run and walked every community's subgroup
/// list for every row, on the cache hit's content pass
/// and twice more on a
/// miss (the rebuild and the key), so the front walk
/// stood rows-times-model in front of the key walk
/// itself. One front now serves the content pass and,
/// on a miss, the rebuild and the key together, each
/// leg answering exactly the per-row read it replaces:
/// the last message by the model's one-pass index,
/// the parent from the first named community
/// whose joined subgroups carry the group, its own
/// announcement chat never carrying it.
struct SnapshotFront<'a> {
    last: HashMap<ChatId, &'a Message>,
    parents: HashMap<ChatId, ParentData>,
}

impl<'a> SnapshotFront<'a> {
    /// The front for one visible run, built in one
    /// pass over each model roster it reads.
    fn build(model: &'a DemoModel, visible: &[&Chat]) -> Self {
        let visible_ids: HashSet<ChatId> = visible.iter().map(|chat| chat.id).collect();
        let mut last = model.last_messages_by_chat();
        last.retain(|id, _| visible_ids.contains(id));
        let group_ids: HashSet<ChatId> = visible
            .iter()
            .filter(|chat| chat.is_group())
            .map(|chat| chat.id)
            .collect();
        let mut parents: HashMap<ChatId, ParentData> = HashMap::new();
        if !group_ids.is_empty() {
            // The announcement seats resolve through
            // one roster index, built only when a
            // contributing community names one, never
            // a roster scan per community.
            let mut announcement_chats: Option<HashMap<ChatId, &'a Chat>> = None;
            for community in model.communities() {
                if community.name.trim().is_empty() {
                    continue;
                }
                let mut data: Option<ParentData> = None;
                for group in &community.groups {
                    if !group_ids.contains(group)
                        || community.announcement_chat == Some(*group)
                        || parents.contains_key(group)
                    {
                        continue;
                    }
                    let parent = match &data {
                        Some(data) => data.clone(),
                        None => {
                            let announcement =
                                community.announcement_chat.and_then(|id| {
                                    let chats = announcement_chats.get_or_insert_with(|| {
                                        // First chat under a repeated id
                                        // stands, the roster scan's answer.
                                        let mut chats: HashMap<ChatId, &Chat> = HashMap::new();
                                        for chat in model.chats() {
                                            chats.entry(chat.id).or_insert(chat);
                                        }
                                        chats
                                    });
                                    chats.get(&id).copied()
                                });
                            let built = parent_data(&community.name, announcement);
                            data = Some(built.clone());
                            built
                        }
                    };
                    parents.insert(*group, parent);
                }
            }
        }
        Self { last, parents }
    }

    /// The front for one row alone, through the
    /// per-row reads, so a single-row build pays no
    /// whole-roster index.
    #[cfg(test)]
    fn single(model: &'a DemoModel, chat: &Chat) -> Self {
        let mut front = Self {
            last: HashMap::new(),
            parents: HashMap::new(),
        };
        if let Some(message) = model.last_message(chat.id) {
            front.last.insert(chat.id, message);
        }
        if let Some(parent) = parent_of(model, chat) {
            front.parents.insert(chat.id, parent);
        }
        front
    }

    fn last(&self, id: ChatId) -> Option<&'a Message> {
        self.last.get(&id).copied()
    }

    fn parent(&self, chat: &Chat) -> Option<&ParentData> {
        if chat.is_group() {
            self.parents.get(&chat.id)
        } else {
            None
        }
    }
}

/// Whether two photo seats hold the one picture: the
/// same delivered bytes allocation, or no picture on
/// either side. A fresh allocation rebuilds rather than
/// risking a stale tile.
fn photo_same(a: &Option<PhotoBytes>, b: &Option<PhotoBytes>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => std::sync::Arc::ptr_eq(x, y),
        _ => false,
    }
}

/// One last message as the snapshot cache key reads it:
/// every leg the row preview and ticks derive from, the
/// sender, kind and body whole with its display form
/// and mention spans, the document name, the sealed
/// flags, the voice and video-note legs, and the
/// delivery rung. Standing whole, the key over-reads on
/// purpose: a leg the standing kind never paints still
/// rebuilds once rather than risking a preview the key
/// forgot.
struct LastMessageKey {
    sender: Option<String>,
    kind: MessageKind,
    body: String,
    display_body: Option<String>,
    mention_spans: Vec<(String, std::ops::Range<usize>)>,
    document_name: Option<String>,
    deleted: bool,
    view_once: bool,
    voice_secs: u32,
    video_note: bool,
    status: MessageStatus,
}

/// One row as the snapshot cache key reads it: every
/// input the row derives from, in painted order. The
/// chat legs stand whole, the parent line, the roster
/// preview behind a missing cached message, the last
/// message, the draft, and the standing
/// selection, hover and focus the row paints under.
struct SnapshotRowKey {
    id: ChatId,
    name: String,
    group: bool,
    channel: bool,
    archived: bool,
    meta_ai: bool,
    verified: bool,
    own: bool,
    photo: Option<PhotoBytes>,
    photo_loading: bool,
    avatar_seed: u8,
    parent: Option<ParentData>,
    preview: String,
    preview_sender: Option<String>,
    preview_delivery: Option<MessageStatus>,
    last: Option<LastMessageKey>,
    typing: bool,
    draft: Option<String>,
    last_activity: i64,
    unread: u32,
    mentions: u32,
    pinned: bool,
    muted: bool,
    selected: bool,
    selecting: bool,
    picked: bool,
    hovered: bool,
    focused: bool,
}

/// The snapshot cache key: the rows whole under the
/// locale, the own profile name behind the self title,
/// and the standing local day behind the row stamps,
/// the only leg of the clock a stamp reads. The key
/// stands whole and compares whole, never hashed, so a
/// hit reuses exactly the rows the standing model
/// would snapshot.
struct SnapshotKey {
    locale: Locale,
    profile_name: String,
    now_day: i64,
    rows: Vec<SnapshotRowKey>,
}

thread_local! {
    /// The last row snapshot: one list's key and its
    /// rows, so a frame that repaints the standing list
    /// (scroll, ring move, a chrome repaint) hands the
    /// window closure the standing rows instead of
    /// deriving and cloning every row again. One entry
    /// bounds it; another list evicts and rebuilds
    /// once.
    static SNAPSHOT: RefCell<Option<(SnapshotKey, Rc<[RowData]>)>> =
        const { RefCell::new(None) };
}

fn snapshot_row_key(
    model: &DemoModel,
    front: &SnapshotFront<'_>,
    chat: &Chat,
    selection: Option<&ChatSelection>,
    hovered: Option<ChatId>,
    focused: Option<ChatId>,
) -> SnapshotRowKey {
    SnapshotRowKey {
        id: chat.id,
        name: chat.name.clone(),
        group: chat.is_group(),
        channel: chat.is_channel(),
        archived: chat.archived,
        meta_ai: chat.meta_ai,
        verified: chat.verified,
        own: chat.own,
        photo: chat.photo.clone(),
        photo_loading: chat.photo_loading,
        avatar_seed: chat.avatar_seed,
        parent: front.parent(chat).cloned(),
        preview: chat.preview.clone(),
        preview_sender: chat.preview_sender.clone(),
        preview_delivery: chat.preview_delivery,
        last: front.last(chat.id).map(|message| LastMessageKey {
            sender: match &message.sender {
                Sender::Me => None,
                Sender::Other(sender) => Some(sender.clone()),
            },
            kind: message.kind,
            body: message.body.clone(),
            display_body: message.display_body.clone(),
            mention_spans: message
                .mention_spans
                .iter()
                .map(|span| (span.text.clone(), span.range.clone()))
                .collect(),
            document_name: message.document_name.clone(),
            deleted: message.deleted,
            view_once: message.view_once,
            voice_secs: message.voice_secs,
            video_note: message.video_note,
            status: message.status,
        }),
        typing: chat.typing,
        draft: model.draft_preview(chat.id).map(str::to_owned),
        last_activity: chat.last_activity,
        unread: chat.unread_count,
        mentions: chat.mention_count,
        pinned: chat.pinned,
        muted: chat.muted,
        selected: model.selected_chat() == Some(chat.id),
        selecting: selection.is_some(),
        picked: !chat.is_channel()
            && selection.is_some_and(|selection| selection.contains(chat.id)),
        hovered: hovered == Some(chat.id),
        focused: focused == Some(chat.id),
    }
}

#[cfg(test)]
fn snapshot_key(
    model: &DemoModel,
    locale: Locale,
    visible: &[&Chat],
    selection: Option<&ChatSelection>,
    hovered: Option<ChatId>,
    focused: Option<ChatId>,
) -> SnapshotKey {
    snapshot_key_with_front(
        model,
        &SnapshotFront::build(model, visible),
        locale,
        visible,
        selection,
        hovered,
        focused,
    )
}

fn snapshot_key_with_front(
    model: &DemoModel,
    front: &SnapshotFront<'_>,
    locale: Locale,
    visible: &[&Chat],
    selection: Option<&ChatSelection>,
    hovered: Option<ChatId>,
    focused: Option<ChatId>,
) -> SnapshotKey {
    SnapshotKey {
        locale,
        profile_name: model.settings.profile_name.clone(),
        now_day: model.now_minutes().div_euclid(24 * 60),
        rows: visible
            .iter()
            .map(|chat| snapshot_row_key(model, front, chat, selection, hovered, focused))
            .collect(),
    }
}

fn parent_same(cached: &Option<ParentData>, standing: Option<&ParentData>) -> bool {
    match (cached, standing) {
        (None, None) => true,
        (Some(cached), Some(standing)) => {
            // Cheap legs first: the photo identity, the
            // scalar legs and the name length answer
            // before the name content compares.
            photo_same(&cached.photo, &standing.photo)
                && cached.photo_loading == standing.photo_loading
                && cached.avatar_seed == standing.avatar_seed
                && cached.name.len() == standing.name.len()
                && cached.name == standing.name
        }
        _ => false,
    }
}

fn snapshot_cheap_matches(
    key: &SnapshotKey,
    model: &DemoModel,
    locale: Locale,
    visible: &[&Chat],
    selection: Option<&ChatSelection>,
    hovered: Option<ChatId>,
    focused: Option<ChatId>,
) -> bool {
    // Cheap legs first, whole list: locale, the profile
    // name length, the standing day, the row count and
    // per row the id, the scalar legs, the photo
    // identity and the string lengths answer before any
    // string content compares and before the front
    // index builds, so a hover move or a moved count
    // misses without scanning a community, a message
    // run or a label roster at all. The content pass
    // then compares whole, never hashed, exactly the
    // key equality it replaces, the harvest walk rule
    // carried to the snapshot in front of the window.
    if key.locale != locale
        || key.profile_name.len() != model.settings.profile_name.len()
        || key.now_day != model.now_minutes().div_euclid(24 * 60)
        || key.rows.len() != visible.len()
    {
        return false;
    }
    let cheap = key.rows.iter().zip(visible.iter()).all(|(cached, chat)| {
        cached.id == chat.id
            && cached.group == chat.is_group()
            && cached.channel == chat.is_channel()
            && cached.archived == chat.archived
            && cached.meta_ai == chat.meta_ai
            && cached.verified == chat.verified
            && cached.own == chat.own
            && photo_same(&cached.photo, &chat.photo)
            && cached.photo_loading == chat.photo_loading
            && cached.avatar_seed == chat.avatar_seed
            && cached.typing == chat.typing
            && cached.last_activity == chat.last_activity
            && cached.unread == chat.unread_count
            && cached.mentions == chat.mention_count
            && cached.pinned == chat.pinned
            && cached.muted == chat.muted
            && cached.preview_delivery == chat.preview_delivery
            && cached.selected == (model.selected_chat() == Some(chat.id))
            && cached.selecting == selection.is_some()
            && cached.picked
                == (!chat.is_channel()
                    && selection.is_some_and(|selection| selection.contains(chat.id)))
            && cached.hovered == (hovered == Some(chat.id))
            && cached.focused == (focused == Some(chat.id))
            && cached.name.len() == chat.name.len()
            && cached.preview.len() == chat.preview.len()
            && cached.preview_sender.as_ref().map(String::len)
                == chat.preview_sender.as_ref().map(String::len)
            && cached.draft.as_ref().map(String::len)
                == model.draft_preview(chat.id).map(str::len)
    });
    if !cheap {
        return false;
    }
    if key.profile_name != model.settings.profile_name {
        return false;
    }
    true
}

/// The snapshot key's content pass, behind the cheap
/// legs: every string whole and the front legs (the
/// parent line and the last message)
/// answered from the one front index instead of a
/// model walk per row.
fn snapshot_content_matches(
    key: &SnapshotKey,
    model: &DemoModel,
    front: &SnapshotFront<'_>,
    visible: &[&Chat],
) -> bool {
    key.rows.iter().zip(visible.iter()).all(|(cached, chat)| {
        if cached.name != chat.name
            || cached.preview != chat.preview
            || cached.preview_sender != chat.preview_sender
            || cached.draft.as_deref() != model.draft_preview(chat.id)
            || !parent_same(&cached.parent, front.parent(chat))
        {
            return false;
        }
        let last = match (&cached.last, front.last(chat.id)) {
            (None, None) => true,
            (Some(cached), Some(message)) => {
                cached.kind == message.kind
                    && cached.deleted == message.deleted
                    && cached.view_once == message.view_once
                    && cached.voice_secs == message.voice_secs
                    && cached.video_note == message.video_note
                    && cached.status == message.status
                    && cached.mention_spans.len() == message.mention_spans.len()
                    && cached.sender.as_ref().map(String::len)
                        == match &message.sender {
                            Sender::Me => None,
                            Sender::Other(sender) => Some(sender.len()),
                        }
                    && cached.body.len() == message.body.len()
                    && cached.display_body.as_ref().map(String::len)
                        == message.display_body.as_ref().map(String::len)
                    && cached.document_name.as_ref().map(String::len)
                        == message.document_name.as_ref().map(String::len)
                    && cached
                        .mention_spans
                        .iter()
                        .zip(message.mention_spans.iter())
                        .all(|(cached, span)| {
                            cached.0.len() == span.text.len() && cached.1 == span.range
                        })
                    && cached.sender.as_deref()
                        == match &message.sender {
                            Sender::Me => None,
                            Sender::Other(sender) => Some(sender.as_str()),
                        }
                    && cached.body == message.body
                    && cached.display_body == message.display_body
                    && cached.mention_spans.iter().zip(message.mention_spans.iter()).all(
                        |(cached, span)| cached.0 == span.text,
                    )
                    && cached.document_name == message.document_name
            }
            _ => false,
        };
        last
    })
}

/// The whole snapshot key match, cheap legs first
/// and the front index built only behind them.
#[cfg(test)]
fn snapshot_matches(
    key: &SnapshotKey,
    model: &DemoModel,
    locale: Locale,
    visible: &[&Chat],
    selection: Option<&ChatSelection>,
    hovered: Option<ChatId>,
    focused: Option<ChatId>,
) -> bool {
    snapshot_cheap_matches(key, model, locale, visible, selection, hovered, focused)
        && snapshot_content_matches(
            key,
            model,
            &SnapshotFront::build(model, visible),
            visible,
        )
}

/// The standing rows owned for the window closure,
/// derived only when the snapshot key moved, the
/// harvest caches' rule carried to the snapshot that
/// stands in front of the chat list window.
fn snapshot(
    model: &DemoModel,
    locale: Locale,
    selection: Option<&ChatSelection>,
    hovered: Option<ChatId>,
    focused: Option<ChatId>,
) -> Rc<[RowData]> {
    // The visible run stands once for the match, the
    // rebuild and the key, so a repaint filters and
    // sorts it one time instead of once per leg. The
    // front index stands the same way: built only
    // behind the cheap legs, it answers the content
    // pass and, on a miss, the rebuild and the key
    // together, so no frame walks the model per row
    // more than the one pass.
    let visible = model.visible_chats();
    let standing = SNAPSHOT.with(|slot| slot.borrow_mut().take());
    let mut front: Option<SnapshotFront<'_>> = None;
    if let Some((key, rows)) = standing {
        if snapshot_cheap_matches(&key, model, locale, &visible, selection, hovered, focused) {
            let built = SnapshotFront::build(model, &visible);
            if snapshot_content_matches(&key, model, &built, &visible) {
                SNAPSHOT.with(|slot| *slot.borrow_mut() = Some((key, rows.clone())));
                return rows;
            }
            front = Some(built);
        }
    }
    let front = front.unwrap_or_else(|| SnapshotFront::build(model, &visible));
    let rows: Rc<[RowData]> = visible
        .iter()
        .map(|chat| {
            RowData::from_chat_front(model, &front, chat, locale, selection, hovered, focused)
        })
        .collect::<Vec<_>>()
        .into();
    SNAPSHOT.with(|slot| {
        *slot.borrow_mut() = Some((
            snapshot_key_with_front(model, &front, locale, &visible, selection, hovered, focused),
            rows.clone(),
        ));
    });
    rows
}

/// Flatten a composed preview into the one-line snippet
/// the row paints and speaks, the egui core
/// `flatten_preview` rule whole.
fn flatten_preview(text: &str) -> String {
    // One pass into one buffer sized by the input
    // already standing: a large last message must not
    // also allocate a word-pointer vector per row
    // snapshot before the join allocates the snippet.
    let mut flat = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !flat.is_empty() {
            flat.push(' ');
        }
        flat.push_str(word);
    }
    flat
}

impl RowData {
    #[cfg(test)]
    fn from_chat(
        model: &DemoModel,
        chat: &Chat,
        locale: Locale,
        selection: Option<&ChatSelection>,
        hovered: Option<ChatId>,
        focused: Option<ChatId>,
    ) -> Self {
        Self::from_chat_front(
            model,
            &SnapshotFront::single(model, chat),
            chat,
            locale,
            selection,
            hovered,
            focused,
        )
    }

    fn from_chat_front(
        model: &DemoModel,
        front: &SnapshotFront<'_>,
        chat: &Chat,
        locale: Locale,
        selection: Option<&ChatSelection>,
        hovered: Option<ChatId>,
        focused: Option<ChatId>,
    ) -> Self {
        let last = front.last(chat.id);
        let preview = match last {
            // Group rows name the sender whole, the egui
            // `chat_preview_line` prefix the roster path
            // below already paints: a cached message must
            // not shorten the name the roster stated, tilde
            // form included. Our own messages wear ticks
            // instead of a name.
            Some(message) if chat.is_group() => match &message.sender {
                Sender::Other(sender) => {
                    format!("{sender}: {}", message.preview_in(locale))
                }
                Sender::Me => message.preview_in(locale),
            },
            Some(message) => message.preview_in(locale),
            // No cached message yet: the roster preview
            // the backend stated paints instead of a
            // blank line, a group row prefixing its
            // stated sender whole, the egui
            // `chat_preview_line` construction. Ticks
            // beside it read the filed preview rung
            // below, never a rung the roster invented.
            None => match (&chat.preview_sender, chat.is_group()) {
                (Some(sender), true) => format!("{sender}: {}", chat.preview),
                _ => chat.preview.clone(),
            },
        };
        // The snippet is one line by construction, the
        // egui `flatten_preview` rule: every whitespace
        // run (newlines included) collapses to one space
        // and the ends trim, on the cached-message and
        // roster paths alike, so a multi-line last
        // message never reaches the fixed-height row
        // with its line breaks intact. The stored body
        // and the parked draft keep their breaks; only
        // the row's preview and draft lines flatten.
        let preview = flatten_preview(&preview);
        // Ticks read the cached last message when one
        // stands; a roster-only row (no cached message
        // behind it yet) reads the preview delivery rung
        // the adapter filed with the preview, so an own
        // last message keeps its ticks across a restart
        // seed and a cache that never paged the chat in.
        let tick_status = match last {
            Some(message) if message.is_outgoing() => Some(message.status),
            Some(_) => None,
            None => chat.preview_delivery,
        };
        let ticks = tick_status.map(|status| match status {
            // The native clock while the send is pending.
            MessageStatus::Sending => (Icon::Schedule, false),
            MessageStatus::Sent => (Icon::Done, false),
            MessageStatus::Delivered => (Icon::DoneAll, false),
            MessageStatus::Read => (Icon::DoneAll, true),
            MessageStatus::Failed => (Icon::Cancel, false),
        });
        Self {
            id: chat.id,
            name: display_title(chat, &model.settings.profile_name, locale),
            group: chat.is_group(),
            channel: chat.is_channel(),
            archived: chat.archived,
            meta_ai: chat.meta_ai,
            verified: chat.verified,
            own: chat.own,
            photo: chat.photo.clone(),
            photo_loading: chat.photo_loading,
            avatar_seed: chat.avatar_seed,
            parent: front.parent(chat).cloned(),
            preview,
            ticks,
            typing: chat.typing,
            // The model's draft-preview rule, the egui
            // `row_state_for` trim gate: a whitespace-only
            // composer is no draft row, so the preview,
            // ticks keep the snippet instead of
            // a blank line under the draft prefix. The
            // line flattens like the preview, so a
            // multi-line draft paints and speaks as the
            // one snippet line the fixed-height row has
            // room for; the parked draft itself keeps
            // its breaks for the composer.
            draft: model.draft_preview(chat.id).map(flatten_preview),
            time: time_label(chat.last_activity, model.now_minutes(), locale),
            unread: chat.unread_count,
            mentioned: chat.mention_count > 0,
            pinned: chat.pinned,
            muted: chat.muted,
            selected: model.selected_chat() == Some(chat.id),
            selecting: selection.is_some(),
            picked: !chat.is_channel()
                && selection.is_some_and(|selection| selection.contains(chat.id)),
            hovered: hovered == Some(chat.id),
            focused: focused == Some(chat.id),
        }
    }
}

impl RowData {
    /// Whether this row takes a Select chats pick: the
    /// mode stands and the row is no channel, the same
    /// gate the shell's toggle door answers.
    fn pickable(&self) -> bool {
        self.selecting && !self.channel
    }

    /// Whether the hover chevron paints: the pointer
    /// stands on a row whose menu can open, never
    /// while Select chats stands. The archived
    /// channel keeps its chevron: its menu is the
    /// unarchive door out of the state folder.
    fn shows_chevron(&self) -> bool {
        self.hovered && !self.selecting && (!self.channel || self.archived)
    }

    /// Whether a right-click opens this row's menu:
    /// the chevron's own gate, so the two doors can
    /// never disagree about a row.
    fn menu_door(&self) -> bool {
        !self.channel || self.archived
    }

    /// Whether the community parent line paints at the
    /// panel's construction, one seam for the row
    /// height, the text column, the trailing clusters
    /// and the avatar form. At the native width the
    /// egui three-line row stands whole. Below it the
    /// frozen phone frame rests every chat row on the
    /// plain two-line construction at the 82 pt pitch,
    /// group rows included, with no community line
    /// over the name, so a subgroup row paints plain
    /// there and its community stands in the
    /// communities surface and the conversation, not
    /// as a third list line.
    fn parent_line_paints(&self, mobile: bool) -> bool {
        self.parent.is_some() && !mobile
    }

    /// The row's painted height at the panel's
    /// construction: the parent-line row stands taller
    /// by the egui step over the plain row where the
    /// parent line paints, every other row plain, the
    /// mobile subgroup row included. The list sync
    /// revision carries the mobile flag beside the
    /// parent flag and the row painter reads this one
    /// rule, so a row's lines, its allocated height
    /// and a resize across the native width cannot
    /// disagree.
    fn height(&self, mobile: bool) -> f32 {
        if self.parent_line_paints(mobile) {
            row_h(mobile) + (PARENT_ROW_H - ROW_H)
        } else {
            row_h(mobile)
        }
    }
}

/// The title every surface paints for a chat: the
/// stored name for every chat but the self chat, whose
/// title is the own name plus the localized "(You)"
/// suffix, the egui `self_chat_title` over
/// `display_chat_title`, shared by the chat list row,
/// the conversation header and the info dock so the
/// self chat never drops its suffix between surfaces.
/// The
/// base is the known own profile name when one stands,
/// else the chat's stored title (the own number before
/// a profile read-back names it); the settings default
/// "You" is a demo placeholder, not a known name, so it
/// never stands as the base over a real stored title
/// and the row never reads "You (You)". The stored
/// chat is never renamed by this display rule.
pub(crate) fn display_title(chat: &Chat, profile_name: &str, locale: Locale) -> String {
    if !chat.own {
        return chat.name.clone();
    }
    let own_name = profile_name.trim();
    let base = if own_name.is_empty() || own_name == "You" {
        let stored = chat.name.trim();
        if stored.is_empty() {
            own_name
        } else {
            stored
        }
    } else {
        own_name
    };
    format!("{base} {}", i18n::t("chat.you_suffix", locale))
}

/// Today reads as the clock, yesterday as the word, a day
/// inside the past week as its weekday name and anything
/// older (or ahead, under clock skew) as its calendar
/// date, the native row stamp and the call-history row's
/// relative-day rule with the clock in today's seat. The
/// model's day label names no date at all past yesterday,
/// so a chat idle two days painted its epoch day count
/// ("Day 1" in the demo roster, a five-digit count on a
/// live account) where the weekday stands. Decided on the
/// wall-clock day grid, never by matching a formatter's
/// words.
fn time_label(minutes: i64, now: i64, locale: Locale) -> String {
    let day = minutes.div_euclid(24 * 60);
    match day.saturating_sub(now.div_euclid(24 * 60)) {
        0 => format_clock(minutes),
        -1 => i18n::t("time.yesterday", locale).to_owned(),
        // Epoch day 0 was a Thursday; names index from Sunday.
        -6..=-2 => i18n::weekday_name(locale, day.saturating_add(4).rem_euclid(7) as u32).to_owned(),
        _ => {
            let (year, month, date) = civil_from_wall_minutes(minutes);
            format!("{date:02}/{month:02}/{year}")
        }
    }
}

/// Hover and selected row washes. Dark steps from the
/// ground the row rests on toward the ink, never read
/// off the desktop search rung: the shell moves the
/// panel rung itself to the measured mobile ground in
/// the portrait shape, so a wash derived from the panel
/// follows the phone ground there while a wash naming
/// `bg_search` kept painting the desktop grey slab over
/// it, and the steps land on the measured desktop rungs
/// exactly (hover and selected reproduce the old
/// panel-to-search derivation unit for unit), so the
/// desktop list does not move. Light keeps the old
/// derivation exactly, hover halfway from the panel to
/// the search rung and selected on that rung: the light
/// ground is white in both shapes, so the measured
/// search tint already rests correctly on either, and
/// stepping toward the ink only moved the desktop
/// selected wash off its measured rung.
fn row_washes(theme: Theme) -> (Color, Color) {
    let colors = theme.colors;
    if !theme.is_dark() {
        return (colors.bg_panel.mix(colors.bg_search, 0.55), colors.bg_search);
    }
    (colors.bg_panel.mix(colors.text_primary, 0.06), colors.bg_panel.mix(colors.text_primary, 0.11))
}

/// The Select chats picked wash: accent at low alpha
/// composited over the row's own surface, so a picked
/// open chat keeps its selected fill under the wash and
/// stays distinct from any other picked row, the egui
/// overlay-after-the-row rule.
fn picked_wash(theme: Theme, selected: bool) -> Color {
    let colors = theme.colors;
    let (_, selected_fill) = row_washes(theme);
    let under = if selected { selected_fill } else { colors.bg_panel };
    colors.accent.mix(under, 0.89)
}

#[allow(clippy::too_many_arguments)]
fn row_list<T: 'static>(
    theme: Theme,
    rows: Rc<[RowData]>,
    state: &ChatListState,
    locale: Locale,
    query: Rc<str>,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    let count = rows.len();
    // The variable-height state follows the data: the row
    // sequence's ids and parent flags are the revision, so a
    // reorder, a filter change or a subgroup gaining its
    // parent line remeasures instead of painting stale
    // heights, while the scroll position stands (the guide's
    // splice and remeasure rule, through the shared
    // VariableScroll sync the secondary lists use).
    let mobile = mobile_panel(theme);
    let revision: Vec<(u32, bool, bool)> = rows
        .iter()
        .map(|row| (row.id.0, row.parent.is_some(), mobile))
        .collect();
    state.scroll.sync_keyed(count, "chat-list-rows", revision);
    // Tab lands on the one list stop, not on a row
    // stop, so the landing reveals the focused row
    // here, against the count just synced: a row a hand
    // scroll or a reorder left outside the viewport
    // scrolls into view under its ring, the arrow
    // walk's reveal for the Tab door.
    let row_ids: Vec<ChatId> = rows.iter().map(|row| row.id).collect();
    state.reveal_focused_row(focused_stop, &row_ids);
    // The captured bottoms describe the last painted frame
    // alone: a row scrolled away since must not anchor a
    // menu at its stale position, so each render starts the
    // map empty and the painted rows refill it at prepaint.
    state.row_bottoms.borrow_mut().clear();
    let weak = cx.entity().downgrade();
    let row_bottoms = state.row_bottoms.clone();
    let rows_top = state.rows_top.clone();
    let (row_ml, row_mr) = row_list_margins(theme);
    div()
        .relative()
        .flex_1()
        .min_w(px(0.0))
        // The list viewport shrinks to the panel seat
        // instead of running past its foot: the portrait
        // bottom bar stands in flow below the page, so
        // the seat already ends above the bar and the
        // last row rests tight over it at the scroll
        // end, with no spacer counting the bar twice.
        .min_h(px(0.0))
        .w_full()
        .pt(px(theme.spacing.s1))
        // The mobile list runs to the navigation
        // divider: the 8 pt bottom pad clipped the
        // last visible row 8 pt above the divider
        // (batch 120 full-scope anatomy, avatar and
        // preview cut at 625 pt against the 633 pt
        // divider), where the frame paints rows
        // tight to the bar. Desktop keeps its pad.
        .pb(px(if mobile { 0.0 } else { theme.spacing.s2 }))
        // Below the native width the list pulls out
        // of the panel side pad to the panel edges
        // themselves, its measured row seats reading
        // absolute there; the width stands at the
        // panel measure whole, over the full width
        // of the padded seat, so the right seat
        // expands to the edge instead of shifting
        // left with the avatar. The chrome above
        // keeps its pad seats, and at the native
        // width both margins stand at zero over the
        // desktop full width.
        .ml(px(row_ml))
        .mr(px(row_mr))
        .when(mobile, |list| list.w(px(theme.layout.chat_list)))
        .child(
            canvas(
                move |bounds, _window, _cx| {
                    rows_top.set(f32::from(bounds.origin.y));
                },
                |_bounds, _state, _window, _cx| {},
            )
            .absolute()
            .top(px(theme.spacing.s1))
            .left(px(0.0))
            .size(px(1.0)),
        )
        .child(
            list(state.scroll.state(), move |index, _window, _app| {
                chat_row(
                    theme,
                    &rows[index],
                    index,
                    count,
                    locale,
                    &query,
                    &weak,
                    &row_bottoms,
                    on_action,
                )
                .into_any_element()
            })
            .size_full(),
        )
}

/// The row's spoken description, following the painted
/// snippet precedence whole: typing first, then the
/// draft under its painted prefix with the draft text
/// trimmed, the egui snippet label, then the preview
/// whole. A draft read without its
/// prefix announced as a received preview, so the
/// prefix stands in speech exactly as it paints.
fn row_description<'a>(row: &'a RowData, locale: Locale) -> std::borrow::Cow<'a, str> {
    if row.typing {
        std::borrow::Cow::Borrowed(i18n::t("chats.typing", locale))
    } else if let Some(draft) = &row.draft {
        std::borrow::Cow::Owned(format!("{} {}", i18n::t("chats.draft", locale), draft.trim()))
    } else {
        std::borrow::Cow::Borrowed(&row.preview)
    }
}

/// The row's assistive node. While Select chats stands
/// the row is a checkable pick, not an opener, so its
/// node carries the picked state the check disc paints;
/// the snippet description stands either way, because
/// the egui row keeps its accessible snippet label
/// under the selection overlay, which only adds the
/// disc and the picked wash. An empty description
/// stands on neither node, the plain row's rule.
fn row_node(row: &RowData, locale: Locale, index: usize, count: usize) -> a11y::A11y {
    let description = row_description(row, locale);
    if row.pickable() {
        let node = a11y::checkbox(
            a11y::chat_row_label(
                &row.name,
                row.unread,
                row.mentioned,
                row.muted,
                row.pinned,
                locale,
            ),
            if row.picked { a11y::TriState::On } else { a11y::TriState::Off },
        );
        match description.trim() {
            "" => node,
            trimmed => node.with_description(trimmed.to_owned()),
        }
    } else {
        a11y::chat_row(
            &row.name,
            Some(&description),
            row.unread,
            row.mentioned,
            row.muted,
            row.pinned,
            row.selected,
            index + 1,
            count,
            locale,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn chat_row<T: 'static>(
    theme: Theme,
    row: &RowData,
    index: usize,
    count: usize,
    locale: Locale,
    query: &str,
    weak: &WeakEntity<T>,
    row_bottoms: &Rc<RefCell<BTreeMap<ChatId, f32>>>,
    on_action: ChatListHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let (hover, selected_fill) = row_washes(theme);
    // Below the native width the frozen frame rests
    // every row on the plain ground: the open chat
    // carries no selected wash and no hover wash
    // stands, the phone list's own construction.
    // The picked wash in Select chats still paints,
    // over the ground there, and the spoken selected
    // state stands whole in both constructions.
    let mobile = mobile_panel(theme);
    let selected_paint = row.selected && !mobile;
    let hover = if selected_paint {
        selected_fill.mix(colors.text_primary, 0.05)
    } else {
        hover
    };
    let id = row.id;
    let selecting = row.selecting;
    let pickable = row.pickable();
    let menu_door = row.menu_door();
    let node = row_node(row, locale, index, count);
    // The surface the row stands on, for the composite
    // avatar's ring and the hover chevron's seat: the
    // picked wash over the selected fill, the hover wash
    // while the pointer stands, else the panel.
    let surface = if row.picked {
        picked_wash(theme, selected_paint)
    } else if selected_paint {
        selected_fill
    } else if row.hovered && !mobile {
        hover
    } else {
        colors.bg_panel
    };
    let hover = if mobile { surface } else { hover };
    let captured_bottoms = row_bottoms.clone();
    node.apply(
        div()
            .id(("chat-list-row", id.0 as usize))
            .relative()
            // Full panel width with a shrinkable text column:
            // without both, the row shrink-wraps to its longest
            // line, the preview runs past the right edge on a
            // narrow panel and the trailing time and badge are
            // pushed out with it (batch 9 media lane finding).
            // min_w(0) lets name and preview truncate instead,
            // the same rule the communities overview rows use.
            .w_full()
            .min_w(px(0.0))
            .h(px(row.height(mobile_panel(theme))))
            .flex()
            .items_center()
            .rounded(px(theme.radius.small))
            .border_1()
            .border_color(if row.focused { colors.accent } else { colors.bg_panel }.gpui())
            .when(selected_paint, |row| row.bg(selected_fill.gpui()))
            .when(row.picked, |div| div.bg(picked_wash(theme, selected_paint).gpui()))
            .cursor_pointer()
            .hover(move |style| style.bg(hover.gpui()))
            .child(
                canvas(
                    move |bounds, _window, _cx| {
                        captured_bottoms
                            .borrow_mut()
                            .insert(id, f32::from(bounds.origin.y + bounds.size.height));
                    },
                    |_bounds, _state, _window, _cx| {},
                )
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .size_full(),
            )
            .child(avatar(theme, row, surface))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .pr(px(row_measures(theme).3))
                    .flex()
                    .flex_col()
                    .when(mobile_panel(theme), |column| {
                        column.mt(px(MOBILE_ROW_TEXT_LIFT))
                    })
                    .gap(px(theme.spacing.half))
                    .when_some(
                        row.parent
                            .clone()
                            .filter(|_| row.parent_line_paints(mobile)),
                        |column, parent| {
                            column.child(parent_line(theme, row, &parent))
                        },
                    )
                    .child(title_line(theme, row, query))
                    .child(snippet_line(theme, row, surface, locale, query, weak, on_action)),
            ),
    )
    .on_hover({
        let weak = weak.clone();
        move |hovered: &bool, _window, app| {
            let hovered = *hovered;
            let _ = weak.update(app, |this, cx| {
                on_action(this, ChatListAction::HoverRow(hovered.then_some(id)), cx);
            });
        }
    })
    .on_mouse_down(gpui::MouseButton::Right, {
        let weak = weak.clone();
        move |event: &gpui::MouseDownEvent, _window, app| {
            // A right-click opens the row menu at the
            // pointer; while Select chats stands the menu
            // stays shut and the click toggles nothing,
            // the egui rule.
            if !selecting && menu_door {
                let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
                let _ = weak.update(app, |this, cx| {
                    on_action(this, ChatListAction::RowMenu(id, x, y), cx);
                });
            }
        }
    })
    .on_click({
        let weak = weak.clone();
        move |_event, _window, app| {
            // A channel row in Select chats is inert: no
            // pick stands for it and the mode keeps every
            // row from opening, the toggle door's refusal
            // painted honestly.
            let _ = weak.update(app, |this, cx| {
                if pickable {
                    on_action(this, ChatListAction::ToggleSelect(id), cx);
                } else if !selecting {
                    on_action(this, ChatListAction::OpenChat(id), cx);
                }
            });
        }
    })
}

/// The picture state a plain row paints from its
/// snapshotted bytes and loading flag, the egui
/// `paint_chat_avatar_state` dispatch whole: delivered
/// bytes win over a stale loading flag, no bytes with
/// the fetch in flight is loading, and no bytes with no
/// fetch standing is known-absent.
fn avatar_photo_state(
    photo: Option<&crate::model::PhotoBytes>,
    photo_loading: bool,
) -> crate::avatar::AvatarPhotoBytes {
    crate::avatar::avatar_photo_state(photo, photo_loading)
}

/// The two picture states a parent-line row paints, the
/// community square's first and the group circle's
/// second, each whole from its own snapshotted bytes and
/// loading flag: delivered bytes win over a stale flag on
/// either element, and a fetch in flight on either paints
/// that element's loading shape, never its glyph form,
/// the egui `paint_community_composite_state` dispatch.
fn parent_line_photo_states(
    row: &RowData,
    parent: &ParentData,
) -> (crate::avatar::AvatarPhotoBytes, crate::avatar::AvatarPhotoBytes) {
    (
        avatar_photo_state(parent.photo.as_ref(), parent.photo_loading),
        avatar_photo_state(row.photo.as_ref(), row.photo_loading),
    )
}

/// The avatar in its seat (49 pt at the native width,
/// the measured 51.5 pt below it), through the shared facade:
/// a delivered profile photo paints as itself, a fetch
/// still in flight paints the plain loading disc whatever
/// the kind (on a parent-line row, each composite element
/// loads in its own shape, the square and the circle),
/// otherwise a person known to have no picture paints
/// the silhouette in the identity tint pair, named or a
/// bare number alike, a group the group silhouette on
/// its circle in its pair, a channel the channel glyph
/// and the self chat the silhouette in the neutral pair,
/// and the Meta AI bot its official avatar form, the WDS
/// flower in its measured gradient filling the white
/// disc. On a parent-line row the community element
/// keeps its rounded square behind the group circle,
/// the one special shape. The seat keeps the text
/// column at [`TEXT_X`] at the native width and at
/// the measured mobile offset below it, the avatar
/// centred in the seat at the native width and on
/// its measured left seat below it.
fn avatar(theme: Theme, row: &RowData, surface: Color) -> Div {
    let (_, avatar_size, text_x, _) = row_measures(theme);
    // The egui dispatch order whole: Meta AI, group,
    // channel, the own account's neutral form, person.
    let kind = if row.meta_ai {
        crate::avatar::AvatarKind::MetaAi
    } else if row.group {
        crate::avatar::AvatarKind::Group
    } else if row.channel {
        crate::avatar::AvatarKind::Channel
    } else if row.own {
        crate::avatar::AvatarKind::Own
    } else {
        crate::avatar::AvatarKind::Person
    };
    // A parent-line row wears the community composite: the
    // community square behind, the group circle over its
    // bottom right, ringed in the row's surface. Below the
    // native width no parent line paints, so the subgroup
    // row wears the plain group circle on the measured
    // avatar seat like every other phone row.
    let mark = match &row
        .parent
        .as_ref()
        .filter(|_| row.parent_line_paints(mobile_panel(theme)))
    {
        Some(parent) => {
            let (community_photo, group_photo) = parent_line_photo_states(row, parent);
            crate::avatar::community_composite_state(
                theme,
                &parent.name,
                &community_photo,
                parent.avatar_seed,
                &row.name,
                &group_photo,
                row.avatar_seed,
                avatar_size,
                surface,
            )
            .into_any_element()
        }
        None => crate::avatar::seeded_bytes_state(
            theme,
            &row.name,
            kind,
            &avatar_photo_state(row.photo.as_ref(), row.photo_loading),
            avatar_size,
            row.avatar_seed,
        ),
    };
    let seat = div()
        .w(px(text_x))
        .flex_none()
        .flex()
        .pl(px(avatar_left(theme)))
        .child(mark);
    if !row.pickable() {
        return seat;
    }
    // The check disc over the avatar's lower right while
    // Select chats stands: accent filled with the check
    // when picked, panel filled with a faint ring when
    // not, the egui overlay's 22 pt disc.
    let colors = theme.colors;
    div().relative().child(seat).child(
        div()
            .absolute()
            .left(px(avatar_left(theme) + avatar_size / 2.0 + 4.0))
            // Centre at the avatar centre +15/+15, r 11,
            // the egui disc: the disc left sits at the
            // avatar's left seat plus avatar/2 + 15 - 11
            // and its top at avatar/2 + 15 - 11 inside
            // the seat, either construction.
            .top(px(avatar_size / 2.0 + 4.0))
            .size(px(22.0))
            .rounded_full()
            .border_1()
            .border_color(if row.picked { colors.accent } else { colors.text_faint }.gpui())
            .bg(if row.picked { colors.accent } else { colors.bg_panel }.gpui())
            .flex()
            .items_center()
            .justify_center()
            .when(row.picked, |disc| {
                disc.child(icons::element_resting(Icon::Check, 14.0, colors.on_accent))
            }),
    )
}

/// The timestamp and muted bell cluster, on the title line
/// of a plain row and on the parent line of a subgroup row.
fn time_cluster(theme: Theme, row: &RowData) -> Div {
    let colors = theme.colors;
    let time_ink = if row.unread > 0 && !row.muted {
        unread_green(theme, colors.accent)
    } else {
        colors.text_faint
    };
    div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .flex_none()
        .child(
            div()
                .flex_none()
                .text_size(px(theme.type_scale.caption))
                .text_color(time_ink.gpui())
                .child(row.time.clone()),
        )
        .when(row.muted, |line| {
            line.child(icons::element_resting(Icon::BellOff, MUTE_BELL_SIZE, colors.text_faint))
        })
}

/// The mention circle and unread pill, in reading order:
/// on the snippet line of a plain row, risen to the title
/// line of a parent-line row, the native arrangement.
fn badge_stack(theme: Theme, row: &RowData) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.s1_5))
        .flex_none()
        .when(row.mentioned, |line| line.child(mention_badge(theme)))
        .when(row.unread > 0, |line| line.child(unread_badge(theme, row)))
}

/// The parent line itself: the community's name at the
/// preview text size, secondary, truncating into the width
/// left of the timestamp that shares its line.
fn parent_line(theme: Theme, row: &RowData, parent: &ParentData) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(preview_ink(theme).gpui())
                .child(parent.name.clone()),
        )
        .child(time_cluster(theme, row))
}

/// Name with its verified badge, then the timestamp and
/// the muted bell at the right edge. The name keeps one
/// weight read or unread; unread is carried by the
/// timestamp color and the badge (native rule). The
/// verified badge is the 14 pt WDS check disc in the
/// badge fill, 6 pt past the title ink, and the title
/// truncates into the width the badge and the trailing
/// cluster leave, the egui row geometry. The title
/// never wraps: a long group or chat name ellipsizes
/// on this one line, the native row. On a parent-line
/// row the timestamp stands on the parent line instead
/// and the badge stack takes this line's right edge.
fn title_line(theme: Theme, row: &RowData, query: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .whitespace_nowrap()
                        .text_size(px(theme.type_scale.body))
                        .line_height(px(theme.type_scale.leading_body))
                        .font_weight(FontWeight::MEDIUM)
                        .child(highlighted_text(theme, &row.name, query)),
                )
                .when(row.verified, |line| {
                    line.child(div().flex_none().child(icons::element(
                        Icon::Verified,
                        14.0,
                        theme.colors.badge_bg,
                        true,
                    )))
                }),
        )
        .child(if row.parent_line_paints(mobile_panel(theme)) {
            badge_stack(theme, row)
        } else {
            time_cluster(theme, row)
        })
}

/// Ticks or draft prefix, the preview, then pin, mention circle
/// and unread badge at the right edge, pin stepped left of the stack.
#[allow(clippy::too_many_arguments)]
fn snippet_line<T: 'static>(
    theme: Theme,
    row: &RowData,
    surface: Color,
    locale: Locale,
    query: &str,
    weak: &WeakEntity<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    let colors = theme.colors;
    // Relative, so the hover chevron can stand absolute
    // over the line's right end without raising it.
    let mut line = div()
        .relative()
        .flex()
        .items_center()
        .gap(px(theme.spacing.s1_5))
        .mt(px(snippet_top_margin(theme)));
    if row.typing {
        line = line.child(
            preview_text(theme, i18n::t("chats.typing", locale).to_owned(), "")
                .text_color(colors.accent.gpui()),
        );
    } else if let Some(draft) = &row.draft {
        line = line
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.type_scale.body2))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.accent.gpui())
                    .child(i18n::t("chats.draft", locale)),
            )
            .child(preview_text(theme, draft.clone(), ""));
    } else {
        if let Some((icon, read)) = row.ticks {
            let ink = row_tick_ink(theme, icon, read);
            line = line.child(icons::element_resting(icon, TICK_GLYPH_SIZE, ink));
        }
        // No label pill stands on the row: native lists
        // surface in the filter chip strip alone and the
        // snippet is ticks plus preview, Select chats
        // included, because the selection overlay paints
        // over the row and never strips the snippet.
        line = line.child(preview_text(theme, row.preview.clone(), query));
    }
    if row.shows_chevron() {
        // The hover chevron absolute at the snippet
        // line's right end, the visible door to the same
        // menu a right-click opens; the pin and badge
        // rest covered under it while it stands, as in
        // the reference, and the preview keeps its
        // truncation reserve through a zero-height spacer
        // where the square overlays: the spacer plus the
        // 6 pt flex gap plus the text column's right
        // seat (6 pt at the native width, the measured
        // 16 pt below it) clears the square either way,
        // so the spacer stands 2 pt narrower than the
        // square. In flow the 28 pt
        // square raised the text column and shifted the
        // title 4 pt on hover; absolute, nothing moves.
        // Its click anchors the menu under the chevron
        // and never opens the chat.
        line = line.child(div().w(px(CHEVRON_RESERVE - 12.0)).h(px(0.0)).flex_none());
        let (chevron_right, chevron_top) = chevron_offsets(theme.type_scale.leading_body2);
        let id = row.id;
        // The chevron's painted bounds, captured at
        // prepaint: the menu anchors at the chevron
        // rect's left-bottom exactly, wherever inside
        // the 28 pt seat the click lands, the egui rule.
        let chevron_anchor: Rc<Cell<(f32, f32)>> = Rc::new(Cell::new((0.0, 0.0)));
        let captured = chevron_anchor.clone();
        line = line.child(
            a11y::button(i18n::t("conversation.more_options", locale))
                .apply(
                    div()
                        .id(("chat-list-row-menu", id.0 as usize))
                        .absolute()
                        .right(px(chevron_right))
                        .top(px(chevron_top))
                        .size(px(CHEVRON_SIZE))
                        .flex_none()
                        .rounded(px(theme.radius.micro))
                        .bg(surface.gpui())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(
                            canvas(
                                move |bounds, _window, _cx| {
                                    captured.set((
                                        f32::from(bounds.origin.x),
                                        f32::from(bounds.origin.y + bounds.size.height),
                                    ));
                                },
                                |_bounds, _state, _window, _cx| {},
                            )
                            .absolute()
                            .top(px(0.0))
                            .left(px(0.0))
                            .size_full(),
                        )
                        .child(icons::element_resting(
                            Icon::ChevronDown,
                            icons::SIZE_MENU,
                            colors.text_secondary,
                        )),
                )
                .on_click({
                    let weak = weak.clone();
                    move |event: &gpui::ClickEvent, _window, app| {
                        let (x, y) = chevron_anchor.get();
                        let (x, y) = if x > 0.0 || y > 0.0 {
                            (x, y)
                        } else {
                            let position = event.position();
                            (f32::from(position.x) - 14.0, f32::from(position.y) + 14.0)
                        };
                        let _ = weak.update(app, |this, cx| {
                            on_action(this, ChatListAction::RowMenu(id, x, y), cx);
                            cx.stop_propagation();
                        });
                    }
                }),
        );
        return line;
    }
    // The pin keeps the snippet line's right end on every
    // row; the badge stack joins it there on a plain row,
    // the mobile subgroup row included, risen to the
    // title line only where the parent line paints, so
    // the snippet keeps the full width there.
    if row.pinned {
        line = line.child(icons::element_resting(Icon::Pin, PIN_GLYPH_SIZE, colors.text_faint));
    }
    if !row.parent_line_paints(mobile_panel(theme)) && (row.mentioned || row.unread > 0) {
        line = line.child(badge_stack(theme, row));
    }
    line
}

fn preview_text(theme: Theme, text: String, query: &str) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .truncate()
        .text_size(px(theme.type_scale.body2))
        .line_height(px(theme.type_scale.leading_body2))
        .text_color(preview_ink(theme).gpui())
        .child(highlighted_text(theme, &text, query))
}

/// One row text run with the standing search query's
/// matches in the accent ink and the rest in the line's
/// own ink, the egui `paint_highlighted` construction:
/// case-folded, every query word marked in text order,
/// through the shared search match rule. No wash and no
/// weight step, unlike the global search page. The
/// parent div truncates the styled run as one line, so a
/// match cut off by the ellipsis simply does not paint,
/// the egui painted-text rule.
fn highlighted_text(theme: Theme, text: &str, query: &str) -> StyledText {
    let ranges = highlight_ranges(text, query);
    if ranges.is_empty() {
        return StyledText::new(text.to_owned());
    }
    let highlight = HighlightStyle {
        color: Some(gpui::rgb_to_hsla(theme.colors.accent.gpui())),
        ..Default::default()
    };
    StyledText::new(text.to_owned())
        .with_highlights(ranges.into_iter().map(|range| (range, highlight)))
}

/// The byte ranges of `text` the standing query marks:
/// the shared search match rule, named here so the row
/// paint and its test read one rule.
fn highlight_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    crate::search::match_ranges(text, query)
}

/// The mention circle beside the count pill: the badge
/// component's circle form at the pill's height, badge
/// fill and ink even on a muted chat (the egui
/// `paint_mention_badge` never greys it), stepped left
/// past the pill by the snippet line's gap. The pin
/// steps left of the whole stack.
fn mention_badge(theme: Theme) -> Div {
    let colors = theme.colors;
    div()
        .size(px(BADGE_H))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(unread_green(theme, colors.badge_bg).gpui())
        .text_size(px(theme.type_scale.caption))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.badge_text.gpui())
        .child("@")
}

/// The row tick ink whole: the failed cancel mark wears
/// the danger token, the same ink the conversation's
/// failed disc and meta line carry, so a failed send
/// never rests as a faint grey mark the eye reads as a
/// settled rung; every other rung takes the tick ink.
fn row_tick_ink(theme: Theme, icon: Icon, read: bool) -> Color {
    if icon == Icon::Cancel {
        theme.colors.danger
    } else {
        tick_ink(theme, read)
    }
}

/// The tick ink: the read token once read, the faint ink
/// while sending, sent or delivered, the egui row rule.
fn tick_ink(theme: Theme, read: bool) -> Color {
    if read {
        theme.colors.tick_read
    } else {
        theme.colors.text_faint
    }
}

/// The unread badge pair: the badge tokens standing, the
/// muted derivation (ui-kit `muted_badge`) on a muted chat.
fn unread_badge_colors(theme: Theme, muted: bool) -> (Color, Color) {
    if muted {
        theme.colors.muted_badge()
    } else {
        (unread_green(theme, theme.colors.badge_bg), theme.colors.badge_text)
    }
}

/// The unread count pill. Muted chats wear the grey variant:
/// the count is still there, it just does not shout.
fn unread_badge(theme: Theme, row: &RowData) -> Div {
    let (fill, ink) = unread_badge_colors(theme, row.muted);
    div()
        .h(px(BADGE_H))
        .min_w(px(BADGE_H))
        .flex_none()
        .px(px(theme.spacing.s1_5))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(fill.gpui())
        .text_size(px(theme.type_scale.caption))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink.gpui())
        .child(count_label(u64::from(row.unread)))
}

/// The selection bar under the header while Select chats
/// stands: close, the live count, and the bulk actions as
/// icon buttons at the right edge (archive, mute, mark
/// read, delete in reading order). The buttons stand only
/// while something is picked; delete's label arms on the
/// first click and names the confirmation on the second,
/// the egui bar's discipline. Escape leaves the mode
/// through the shell's layer peel.
fn selection_bar<T: 'static>(
    theme: Theme,
    selection: &ChatSelection,
    all_archived: bool,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    let colors = theme.colors;
    let count = selection.count();
    let mut bar = div()
        .mt(px(theme.spacing.s1))
        .px(px(theme.spacing.s2))
        .py(px(theme.spacing.s1))
        .rounded(px(theme.radius.small))
        .bg(colors.bg_panel_alt.gpui())
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(selection_button(
            theme,
            FOCUS_SELECTION_CLOSE,
            Icon::X,
            i18n::t("common.close", locale).to_owned(),
            focused_stop == Some(FOCUS_SELECTION_CLOSE),
            cx,
            on_action,
            ChatListAction::SelectionClose,
        ))
        .child(div().flex_1().min_w(px(0.0)).text_size(px(theme.type_scale.caption)).child(
            i18n::tf("conversation.selected_count", locale, &[("count", &count.to_string())]),
        ));
    if count > 0 {
        let delete_label = i18n::t(
            if selection.delete_armed() {
                "chats.delete_selected_confirm"
            } else {
                "chats.delete_selected"
            },
            locale,
        )
        .to_owned();
        bar = bar
            .child(selection_button(
                theme,
                FOCUS_SELECTION_ARCHIVE,
                Icon::Archive,
                i18n::t(rowmenu::archive_label_key(all_archived), locale).to_owned(),
                focused_stop == Some(FOCUS_SELECTION_ARCHIVE),
                cx,
                on_action,
                ChatListAction::SelectionBulk(BulkAction::Archive),
            ))
            .child(selection_button(
                theme,
                FOCUS_SELECTION_MUTE,
                Icon::BellOff,
                i18n::t("chats.mute_selected", locale).to_owned(),
                focused_stop == Some(FOCUS_SELECTION_MUTE),
                cx,
                on_action,
                ChatListAction::SelectionBulk(BulkAction::Mute),
            ))
            .child(selection_button(
                theme,
                FOCUS_SELECTION_READ,
                Icon::CheckCircle,
                i18n::t("chats.mark_read_selected", locale).to_owned(),
                focused_stop == Some(FOCUS_SELECTION_READ),
                cx,
                on_action,
                ChatListAction::SelectionBulk(BulkAction::MarkRead),
            ))
            .child(selection_button(
                theme,
                FOCUS_SELECTION_DELETE,
                Icon::Delete,
                delete_label,
                focused_stop == Some(FOCUS_SELECTION_DELETE),
                cx,
                on_action,
                ChatListAction::SelectionBulk(BulkAction::Delete),
            ));
    }
    bar
}

/// One 28 pt icon button of the selection bar.
#[allow(clippy::too_many_arguments)]
fn selection_button<T: 'static>(
    theme: Theme,
    id: &'static str,
    icon: Icon,
    label: String,
    focused: bool,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
    action: ChatListAction,
) -> Stateful<Div> {
    let colors = theme.colors;
    a11y::button(label)
        .with_accessibility_id(id)
        .apply(
            div()
                .id(id)
                .size(px(28.0))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(focused, |button| button.border_2().border_color(colors.focus_ring.gpui()))
                .hover(move |style| style.bg(colors.bg_search.gpui()))
                .child(icons::element_resting(icon, icons::SIZE_MENU, colors.text_secondary)),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| on_action(this, action.clone(), cx)))
}

// ----------------------------------------------------------------
// Empty states
// ----------------------------------------------------------------

/// Why the list is empty; each cause names itself and offers its
/// own way out, the egui empty-state discipline.
#[derive(Debug, Clone, PartialEq, Eq)]
enum EmptyKind {
    /// No chats at all, nothing narrowed.
    Roster,
    /// A search matched nothing.
    Search(String),
    /// A named filter matched nothing.
    Filter(ChatFilter),
    /// A label filter matched nothing; the label's name.
    Label(String),
    /// The Archived destination is empty.
    Archived,
}

#[cfg(test)]
fn empty_kind(model: &DemoModel) -> EmptyKind {
    empty_kind_with_label(
        model,
        model.label_filter_label().map(|label| label.name.as_str()),
    )
}

/// The empty kind with the standing label name
/// already resolved, so a phase holding the frame
/// legs names the cause without scanning the
/// label roster again.
fn empty_kind_with_label(model: &DemoModel, label_name: Option<&str>) -> EmptyKind {
    // A narrowing names itself ahead of the destination
    // it narrows, the egui empty discipline: a query or a
    // label standing over Archived hides rows the
    // destination still holds, so the empty state names
    // the narrowing and offers its way out instead of
    // claiming no archived chats stand, in a panel whose
    // header carries no search pill or chip row to clear
    // the narrowing from.
    if !model.search_query().is_empty() {
        EmptyKind::Search(model.search_query().to_owned())
    } else if let Some(name) = label_name {
        EmptyKind::Label(name.to_owned())
    } else if model.filter() == ChatFilter::Archived {
        EmptyKind::Archived
    } else if model.chats().is_empty() {
        EmptyKind::Roster
    } else {
        EmptyKind::Filter(model.filter())
    }
}

/// The empty state's illustration: the egui shell's
/// existing raster artwork for the cause, at the egui
/// pictogram display size, painted bare with no glyph
/// disc behind it, the egui `composed_icon` anatomy. A
/// search names the search artwork, a named filter its
/// own (Favorites the star, Groups the people, Archived
/// the box), a label filter the label artwork, and the
/// roster and the plain list the chat artwork. Returns
/// the embedded bytes and the display size in points.
fn empty_illustration(kind: &EmptyKind) -> (&'static [u8], f32, f32) {
    match kind {
        EmptyKind::Search(_) => {
            (include_bytes!("../../app/assets/empty-states/search.png"), 168.0, 164.0)
        }
        EmptyKind::Archived | EmptyKind::Filter(ChatFilter::Archived) => {
            (include_bytes!("../../app/assets/empty-states/archive.png"), 168.0, 155.0)
        }
        EmptyKind::Filter(ChatFilter::Favorites) => {
            (include_bytes!("../../app/assets/empty-states/star.png"), 168.0, 163.0)
        }
        EmptyKind::Filter(ChatFilter::Groups) => {
            (include_bytes!("../../app/assets/empty-states/group.png"), 168.0, 141.0)
        }
        EmptyKind::Label(_) => {
            (include_bytes!("../../app/assets/empty-states/label.png"), 168.0, 155.0)
        }
        EmptyKind::Roster | EmptyKind::Filter(ChatFilter::All | ChatFilter::Unread) => {
            (include_bytes!("../../app/assets/empty-states/chat.png"), 168.0, 150.0)
        }
    }
}

/// The illustration size fitted to the panel, the egui
/// `fit_pictogram` rule: the display size stands whole
/// while it fits the panel less its 32 pt reserve, and
/// scales down keeping its aspect inside a narrower
/// panel, so the artwork never clips at either edge.
fn empty_illustration_size(kind: &EmptyKind, panel_width: f32) -> (f32, f32) {
    // A stray panel width rests finite instead of
    // scaling the artwork to a non-finite seat.
    let panel_width = if panel_width.is_finite() { panel_width.clamp(0.0, 16_384.0) } else { 0.0 };
    let (_, width, height) = empty_illustration(kind);
    let cap = (panel_width - 32.0).max(0.0);
    if width <= cap || width <= 0.0 {
        (width, height)
    } else {
        (cap, height * (cap / width))
    }
}

/// The empty state's copy for its cause: the title and
/// the caption under it while one stands, in the
/// caller's locale, from the catalog lines the egui
/// shell already carries. Each cause names itself: a
/// dead search names the query and offers no filter
/// caption for a list nobody filtered, the plain All
/// list with every chat archived keeps the filter
/// caption, and a named filter or label names itself
/// with no caption, the egui filter form.
fn empty_copy(kind: &EmptyKind, locale: Locale) -> (String, Option<&'static str>) {
    match kind {
        EmptyKind::Roster => (i18n::t("chats.none_yet", locale).to_owned(), None),
        EmptyKind::Search(query) => (
            format!("{} \u{201c}{query}\u{201d}", i18n::t("search.no_results", locale)),
            None,
        ),
        // All with every chat archived: the entry row above is
        // the way out, so no link back to All is offered.
        EmptyKind::Filter(ChatFilter::All) => (
            i18n::t("chats.no_match", locale).to_owned(),
            Some(i18n::t("chats.no_match_caption", locale)),
        ),
        EmptyKind::Filter(filter) => {
            // Exhaustive over the filter enum, so the name
            // always resolves through its catalog key and
            // no English fallback stands behind a filter
            // the chips do not carry (Archived).
            let name = i18n::t(
                match filter {
                    ChatFilter::All => "chats.filter_all",
                    ChatFilter::Unread => "chats.filter_unread",
                    ChatFilter::Favorites => "chats.filter_favorites",
                    ChatFilter::Groups => "chats.filter_groups",
                    ChatFilter::Archived => "chats.filter_archived",
                },
                locale,
            );
            (i18n::tf("chats.no_chats_in_filter", locale, &[("filter", name)]), None)
        }
        EmptyKind::Label(name) => {
            (i18n::tf("chats.no_chats_in_filter", locale, &[("filter", name)]), None)
        }
        EmptyKind::Archived => (i18n::t("chats.archived_empty", locale).to_owned(), None),
    }
}

/// The empty state's link while one stands: its painted
/// label and the pick it makes, the one rule the paint,
/// the shell focus registry and the keyboard activation
/// share, so the ring never names a link the panel does
/// not paint and Enter never fires a pick for a cause
/// that left. `None` while rows stand, while the roster
/// is still loading (the spinner paints no link, so the
/// registry and the keyboard must not name one), in the
/// unnarrowed Archived destination, and on the plain All
/// list with every chat archived, where the entry row
/// above is the way out. A query or label narrowing
/// Archived keeps its own link, the one door out of a
/// narrowing the destination header cannot clear.
#[must_use]
pub fn empty_link(
    model: &DemoModel,
    locale: Locale,
    loading: bool,
) -> Option<(String, ChatListAction)> {
    empty_link_parts(model, locale, loading)
        .map(|(label, action)| (label.to_owned(), action))
}

/// The empty link's painted label borrowed, the
/// [`empty_link`] rule without its owned copy, so
/// the shell focus registry shares its standing
/// label while the words stand and builds them
/// only while they moved.
#[must_use]
pub fn empty_link_label<'a>(
    model: &DemoModel,
    locale: Locale,
    loading: bool,
) -> Option<&'a str> {
    empty_link_parts(model, locale, loading).map(|(label, _action)| label)
}

fn empty_link_parts<'a>(
    model: &DemoModel,
    locale: Locale,
    loading: bool,
) -> Option<(&'a str, ChatListAction)> {
    empty_link_parts_with_label(
        model,
        locale,
        loading,
        model.label_filter_label().map(|label| label.name.as_str()),
    )
}

/// The empty link with the standing label name
/// already resolved: the visible run answers
/// whether rows stand, and the cause names the
/// link off the resolved name instead of scanning
/// the label roster again.
fn empty_link_parts_with_label<'a>(
    model: &DemoModel,
    locale: Locale,
    loading: bool,
    label_name: Option<&str>,
) -> Option<(&'a str, ChatListAction)> {
    if loading || !model.visible_chats().is_empty() {
        return None;
    }
    empty_link_for_cause(model, locale, label_name.is_some())
}

/// The link the empty cause names, rows already
/// standing empty and no loading gate over them:
/// the paint names its rows whole and pays no
/// visible run for the answer, and the cause
/// reads whether a label stands, never its name.
fn empty_link_for_cause<'a>(
    model: &DemoModel,
    locale: Locale,
    label_stands: bool,
) -> Option<(&'a str, ChatListAction)> {
    if !model.search_query().is_empty() {
        Some((i18n::t("search.clear", locale), ChatListAction::ClearSearch))
    } else if label_stands {
        Some((
            i18n::t("chats.view_all_chats", locale),
            ChatListAction::ClearLabelFilter,
        ))
    } else if model.filter() == ChatFilter::Archived {
        None
    } else if model.chats().is_empty() {
        Some((i18n::t("chats.new_chat", locale), ChatListAction::NewChat))
    } else if model.filter() == ChatFilter::All {
        None
    } else {
        Some((
            i18n::t("chats.view_all_chats", locale),
            ChatListAction::SelectFilter(ChatFilter::All),
        ))
    }
}

fn empty_state<T: 'static>(
    theme: Theme,
    kind: &EmptyKind,
    link: Option<(&'static str, ChatListAction)>,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ChatListHandler<T>,
) -> Div {
    let colors = theme.colors;
    let (bytes, _, _) = empty_illustration(kind);
    let (art_width, art_height) = empty_illustration_size(kind, theme.layout.chat_list);
    // The link label stands borrowed whole: the
    // accessibility name and the painted child read
    // the one slice, building no owned copy.
    let (title, caption) = empty_copy(kind, locale);
    // The illustration bare and centred, the egui
    // anatomy: no disc, no wash behind the artwork. A
    // decode failure paints the bare seat at the same
    // size, never a substitute glyph.
    let artwork = match crate::avatar::photo_source(bytes) {
        Some(source) => gpui::img(source)
            .w(px(art_width))
            .h(px(art_height))
            .flex_none()
            .object_fit(gpui::ObjectFit::Contain)
            .into_any_element(),
        None => div().w(px(art_width)).h(px(art_height)).flex_none().into_any_element(),
    };
    let mut column = div()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s3))
        .px(px(theme.spacing.s5))
        .child(artwork)
        .child(
            // The title names the standing query or
            // label, either of which can run unbroken
            // past the panel: it ellipsizes in its seat
            // instead of clipping at both edges.
            div()
                .w_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .text_center()
                .text_size(px(theme.type_scale.body))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.text_primary.gpui())
                .child(title),
        );
    if let Some(caption) = caption {
        column = column.child(
            div()
                .max_w_full()
                .text_center()
                .text_size(px(theme.type_scale.body2))
                .text_color(colors.text_secondary.gpui())
                .child(caption),
        );
    }
    if let Some((label, action)) = link {
        column = column.child(
            div()
                .id(FOCUS_EMPTY_LINK)
                .role(Role::Link)
                .aria_label(label)
                .px(px(theme.spacing.s2))
                .py(px(theme.spacing.s1))
                .rounded(px(theme.radius.small))
                .border_1()
                .border_color(
                    if focused_stop == Some(FOCUS_EMPTY_LINK) {
                        colors.accent
                    } else {
                        colors.bg_panel
                    }
                    .gpui(),
                )
                .text_size(px(theme.type_scale.body2))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.accent.gpui())
                .cursor_pointer()
                .child(label)
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, action.clone(), cx);
                })),
        );
    }
    column
}

/// The loading paint while the roster syncs and no chat
/// has landed: one centred spinner in a 120 pt block
/// under the list chrome, the egui `loading_rows` form
/// whole. No skeleton rows, no empty copy, no painted
/// label; the progress node alone speaks the wait, in
/// the connect screen's own words.
fn loading_state(theme: Theme, locale: Locale, loading: ChatListLoading) -> Stateful<Div> {
    let label = i18n::t("chats.loading", locale);
    a11y::progress(label, None).apply(
        div()
            .id("chat-list-loading")
            .h(px(120.0))
            .flex()
            .items_center()
            .justify_center()
            .child(crate::primitives::spinner(
                theme.colors.text_primary,
                24.0,
                loading.now_ms,
                loading.animated,
            )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ChatId;

    #[test]
    fn flatten_preview_collapses_whitespace_in_one_pass() {
        assert_eq!(flatten_preview("  first\n\nsecond \t third  "), "first second third");
        assert_eq!(flatten_preview(""), "");
        assert_eq!(flatten_preview(" \n\t "), "");
        let large = "word ".repeat(10_000);
        assert_eq!(flatten_preview(&large), large.trim_end());
    }

    #[test]
    fn snapshot_match_answers_the_whole_key() {
        // The cheap pass never stands for the key: a
        // same length name move, a locale move and a
        // hover move all miss, the standing rows alone
        // hit.
        let mut model = DemoModel::demo();
        let visible = model.visible_chats();
        let key = snapshot_key(&model, Locale::En, &visible, None, None, None);
        assert!(snapshot_matches(
            &key,
            &model,
            Locale::En,
            &visible,
            None,
            None,
            None
        ));
        assert!(!snapshot_matches(
            &key,
            &model,
            Locale::Id,
            &visible,
            None,
            None,
            None
        ));
        assert!(!snapshot_matches(
            &key,
            &model,
            Locale::En,
            &visible,
            None,
            Some(visible[0].id),
            None
        ));
        let id = visible[0].id;
        let mut chars: Vec<char> = visible[0].name.chars().collect();
        chars[0] = if chars[0] == 'Z' { 'Y' } else { 'Z' };
        let moved: String = chars.into_iter().collect();
        drop(visible);
        assert!(model.rename_chat(id, &moved));
        let visible = model.visible_chats();
        assert!(!snapshot_matches(
            &key,
            &model,
            Locale::En,
            &visible,
            None,
            None,
            None
        ));
    }

    #[test]
    fn snapshot_front_answers_the_per_row_reads() {
        // The one-pass front stands for the per-row
        // model walks whole: the same last message,
        // the same parent line for every visible row,
        // group and direct alike.
        let model = DemoModel::demo();
        let visible = model.visible_chats();
        let front = SnapshotFront::build(&model, &visible);
        for chat in &visible {
            assert_eq!(
                front.last(chat.id).map(|message| message.id),
                model.last_message(chat.id).map(|message| message.id),
                "last message for chat {}",
                chat.id.0
            );
            assert_eq!(
                front.parent(chat),
                parent_of(&model, chat).as_ref(),
                "parent for chat {}",
                chat.id.0
            );
        }
    }

    #[test]
    fn snapshot_cache_reuses_until_a_row_leg_moves() {
        // The standing list reuses its rows frame after
        // frame; the hover standing on a row or the
        // locale moving rebuilds once, and one entry
        // bounds the cache, so another list evicts and
        // coming back rebuilds again.
        let model = DemoModel::demo();
        let first = snapshot(&model, Locale::En, None, None, None);
        assert!(!first.is_empty());
        assert!(Rc::ptr_eq(&first, &snapshot(&model, Locale::En, None, None, None)));
        let hovered = snapshot(&model, Locale::En, None, Some(first[0].id), None);
        assert!(!Rc::ptr_eq(&first, &hovered));
        assert!(hovered[0].hovered);
        let _ = snapshot(&model, Locale::Id, None, Some(first[0].id), None);
        let empty = DemoModel::empty();
        let _ = snapshot(&empty, Locale::En, None, None, None);
        assert!(!Rc::ptr_eq(
            &hovered,
            &snapshot(&model, Locale::En, None, Some(first[0].id), None)
        ));
    }

    #[test]
    fn search_escape_clears_a_live_query_before_surrendering() {
        // The egui two-step way out: a live query
        // clears first whether or not the field holds
        // the edit, an empty field surrenders only
        // while it holds the edit, and neither standing
        // leaves the press to the layer behind.
        assert_eq!(search_escape(true, true), Some(SearchEscape::ClearQuery));
        assert_eq!(search_escape(true, false), Some(SearchEscape::ClearQuery));
        assert_eq!(search_escape(false, true), Some(SearchEscape::SurrenderEdit));
        assert_eq!(search_escape(false, false), None);
    }

    #[test]
    fn archived_header_keeps_the_filtered_back_row_measures() {
        // The egui filtered back row whole: the
        // destination title at the medium 15 filtered
        // measure over a 28 pt back disc, never the
        // brand title's 22 semibold over a 40 pt action
        // disc, in either scheme. The plain header
        // keeps the brand measures it always painted.
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(header_title(theme, true, false), (15.0, FontWeight::MEDIUM));
            assert_eq!(header_title(theme, true, true), (15.0, FontWeight::MEDIUM));
            assert_eq!(header_title(theme, false, false), (22.0, FontWeight::SEMIBOLD));
            assert_eq!(header_title(theme, false, true), (24.0, FontWeight::BOLD));
        }
        assert_eq!(BACK_DISC, 28.0);
        assert_eq!(HEADER_DISC, 40.0);
    }

    #[test]
    fn header_and_search_pill_keep_the_native_measures() {
        // The egui header construction whole: the kebab
        // is the shared 32 pt icon button at the hit
        // floor beside the green 40 pt disc, whose WDS
        // new-chat mark draws at 22, and the search
        // pill's clear cross stands at 15 on its 22 pt
        // wash disc inside the fixed 24 pt seat.
        assert_eq!(KEBAB_DISC, 32.0);
        assert_eq!(NEW_CHAT_GLYPH, 22.0);
        assert_eq!(SEARCH_CLEAR_SEAT, 24.0);
        assert_eq!(SEARCH_CLEAR_DISC, 22.0);
        assert_eq!(SEARCH_CLEAR_GLYPH, 15.0);
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(KEBAB_DISC, theme.layout.hit_target_min);
            // The green disc hovers on its own fill step
            // and rings in the on-accent ink, never green
            // on green; a plain disc keeps the search
            // rung wash and the accent ring.
            assert_eq!(
                header_disc_hover(theme, Some(theme.colors.accent)),
                theme.colors.accent.hover_step()
            );
            assert_eq!(header_disc_hover(theme, None), theme.colors.bg_search);
            assert_eq!(header_focus_ring(theme, Some(theme.colors.accent)), theme.colors.on_accent);
            assert_ne!(header_focus_ring(theme, Some(theme.colors.accent)), theme.colors.accent);
            assert_eq!(header_focus_ring(theme, None), theme.colors.accent);
            // The search glyph takes the accent with the
            // field ring while the edit stands and rests
            // faint without it.
            assert_eq!(search_glyph_ink(theme, true), theme.colors.accent);
            assert_eq!(search_glyph_ink(theme, false), theme.colors.text_faint);
        }
    }

    #[test]
    fn mobile_header_search_and_chips_keep_the_measured_anatomy() {
        // Below the native panel width the stack takes
        // the frozen Android frame's measures: a 48 pt
        // header row at the panel top, a 52 pt search
        // pill 11 pt under it on a 13 pt side margin
        // with 24 pt inside, the chip row 26 pt under
        // the pill, 33.5 pt chips on a 14 pt side seat,
        // 24 pt header glyphs, and in dark the pale
        // selected chip ink. The vertical rhythm lands
        // the pill top at the measured 59 pt and the
        // chip top at 137 pt. At the native width
        // every desktop measure stands.
        assert_eq!(MOBILE_HEADER_H, 48.0);
        assert_eq!(MOBILE_SEARCH_H, 52.0);
        assert_eq!(MOBILE_SEARCH_TOP_GAP, 11.0);
        assert_eq!(MOBILE_SEARCH_MARGIN, 13.0);
        assert_eq!(MOBILE_SEARCH_PAD_X, 24.0);
        assert_eq!(MOBILE_CHIP_TOP_GAP, 26.0);
        assert_eq!(MOBILE_HEADER_GLYPH, 24.0);
        // The camera seat alone stands at the 26 pt
        // step: the batch 105 row 0 anatomy measures
        // its ink 21 by 18 pt and 786 bright pixels
        // at 24 pt against the frame's 22 by 20 pt
        // and 931, while the kebab ink already
        // matches the frame at the shared step.
        assert_eq!(MOBILE_CAMERA_GLYPH, 26.0);
        // The camera and kebab seats stand at the
        // frame's pitch and right seat: centres 45.5 pt
        // apart over the 40 pt seats, the kebab centre
        // 24 pt from the panel edge, where the batch
        // 113 capture rested both glyphs exactly 1 pt
        // right of the frame at the same ink width,
        // height and top, the camera ink 325.5 to
        // 347 pt against 324.5 to 346 and the kebab
        // ink 379.5 to 384 pt against 378.5 to 383.
        assert_eq!(MOBILE_HEADER_SEAT_GAP, 5.5);
        assert_eq!(MOBILE_HEADER_SEAT_SHIFT, 12.0);
        assert_eq!(HEADER_DISC + MOBILE_HEADER_SEAT_GAP, 45.5);
        assert_eq!(Theme::dark().spacing.s4 - MOBILE_HEADER_SEAT_SHIFT + HEADER_DISC / 2.0, 24.0);
        // The shift and gap ride the mobile header row
        // alone; the desktop header keeps its own gap
        // and no negative margin.
        let source = include_str!(concat!("chat_list", ".rs"));
        let header = source
            .split("fn header<")
            .nth(1)
            .and_then(|rest| rest.split("fn header_title").next())
            .expect("the header painter stands in this file");
        assert_eq!(header.matches(".mr(px(-MOBILE_HEADER_SEAT_SHIFT))").count(), 1);
        assert_eq!(header.matches(".gap(px(MOBILE_HEADER_SEAT_GAP))").count(), 1);
        assert!(header.contains(".gap(px(theme.spacing.s1))"), "desktop gap stands");
        // The brand title stands bold at the headline
        // step on the mobile header, over the desktop
        // panel's semibold heading, and the camera seat
        // stands left of the kebab as its own stop.
        assert_eq!(header_title(Theme::dark(), false, true), (24.0, FontWeight::BOLD));
        assert_eq!(FOCUS_CAMERA, "chat-list-camera");
        for theme in [Theme::dark(), Theme::light()] {
            assert!(!mobile_panel(theme), "the native width is no mobile panel");
            assert_eq!(chip_measures(theme), (CHIP_H, CHIP_PAD_X));
            // The Archived entry keeps every desktop
            // measure at the native width, whole: the
            // seat and height, the mark centred in the
            // text column seat at the menu step, the
            // label hard past it in the primary ink.
            assert_eq!(
                entry_measures(theme),
                (theme.spacing.s1, ENTRY_ROW_H, TEXT_X, icons::SIZE_MENU, 0.0)
            );
            assert_eq!(entry_measures(theme), (4.0, 44.0, 68.0, 20.0, 0.0));
            assert_eq!(entry_label_ink(theme), theme.colors.text_primary);
            assert_eq!(entry_icon_ink(theme), theme.colors.text_secondary);
            assert_eq!(chip_selected_ink(theme), theme.colors.accent);
            assert_eq!(chip_unselected_ink(theme), theme.colors.text_secondary);
            assert_eq!(panel_top_pad(theme), theme.spacing.s2);
            let mut mobile = theme;
            mobile.layout.chat_list = 405.0;
            assert!(mobile_panel(mobile));
            assert_eq!(panel_top_pad(mobile), 0.0);
            assert_eq!(
                panel_top_pad(mobile) + MOBILE_HEADER_H + MOBILE_SEARCH_TOP_GAP,
                59.0
            );
            assert_eq!(
                panel_top_pad(mobile)
                    + MOBILE_HEADER_H
                    + MOBILE_SEARCH_TOP_GAP
                    + MOBILE_SEARCH_H
                    + MOBILE_CHIP_TOP_GAP,
                137.0
            );
            assert_eq!(chip_measures(mobile), (MOBILE_CHIP_H, MOBILE_CHIP_PAD_X));
            assert_eq!((MOBILE_CHIP_H, MOBILE_CHIP_PAD_X), (33.5, 14.0));
            // Below the native width the entry row seats
            // 21 pt under the chips in a 45 pt row, so
            // its centre drops a nominal 43.5 pt from the
            // chip row's foot, the frozen frame's painted
            // 43.75 pt drop the batch 96 anatomy measured
            // against the capture's 40.25 pt, where the
            // desktop seat dropped it 26 pt. Batch 115
            // seats the chip foot itself on the frame, so
            // the drop lands the centre whole.
            // The archive mark centres in a 44 pt seat
            // on a 26 pt box and the label stands 18 pt
            // past the seat, so past the panel's 16 pt
            // side pad the mark centres at 38 pt and
            // the label starts at 78 pt, the frame's
            // seats, where the desktop construction
            // centred the mark near 50 pt with its ink
            // near 16 by 15 pt and started the label
            // near 85 pt in the primary ink.
            assert_eq!(
                entry_measures(mobile),
                (
                    MOBILE_ENTRY_TOP_GAP,
                    MOBILE_ENTRY_ROW_H,
                    MOBILE_ENTRY_ICON_SEAT,
                    MOBILE_ENTRY_GLYPH,
                    MOBILE_ENTRY_LABEL_GAP
                )
            );
            assert_eq!(entry_measures(mobile), (21.0, 45.0, 44.0, 26.0, 18.0));
            assert_eq!(MOBILE_ENTRY_TOP_GAP + MOBILE_ENTRY_ROW_H / 2.0, 43.5);
            // The whole stack above the entry stands
            // seated on the frame, so the centre lands a
            // nominal 214 pt: the chip top at 137 pt,
            // the 33.5 pt chips, then the 43.5 pt drop,
            // painting at the frame's 213.75 pt centre
            // where the batch 114 stack rested it 1.5 pt
            // high. The entry foot stands where it
            // stood, so the chat rows do not move.
            assert_eq!(
                panel_top_pad(mobile)
                    + MOBILE_HEADER_H
                    + MOBILE_SEARCH_TOP_GAP
                    + MOBILE_SEARCH_H
                    + MOBILE_CHIP_TOP_GAP
                    + MOBILE_CHIP_H
                    + MOBILE_ENTRY_TOP_GAP
                    + MOBILE_ENTRY_ROW_H / 2.0,
                214.0
            );
            assert_eq!(
                MOBILE_CHIP_H + MOBILE_ENTRY_TOP_GAP + MOBILE_ENTRY_ROW_H,
                99.5
            );
            assert_eq!(mobile.spacing.s4 + MOBILE_ENTRY_ICON_SEAT / 2.0, 38.0);
            assert_eq!(
                mobile.spacing.s4 + MOBILE_ENTRY_ICON_SEAT + MOBILE_ENTRY_LABEL_GAP,
                78.0
            );
            // The glyph box paints the asset's ink at
            // the measured 20 pt square, whole: the ink
            // spans the same extent on both axes.
            let (min_x, min_y, max_x, max_y) =
                icons::ink_bounds(Icon::Archive, false).expect("the archive ink bounds stand");
            for extent in [max_x - min_x, max_y - min_y] {
                assert!(
                    (extent * MOBILE_ENTRY_GLYPH / icons::VIEW_BOX - 20.0).abs() < 0.1,
                    "the mobile archive ink stands at the measured 20 pt"
                );
            }
            // The label wears the mobile secondary
            // register, never the desktop primary ink.
            assert_eq!(entry_label_ink(mobile), preview_ink(mobile));
            assert_ne!(entry_label_ink(mobile), mobile.colors.text_primary);
        }
        // In mobile dark the label takes the measured
        // secondary grey through the preview rule; in
        // light it keeps the secondary token, and a
        // custom secondary stands in either scheme.
        let mut entry_dark = Theme::dark();
        entry_dark.layout.chat_list = 405.0;
        assert_eq!(entry_label_ink(entry_dark).hex, 0x8e_9397);
        let mut entry_light = Theme::light();
        entry_light.layout.chat_list = 405.0;
        assert_eq!(entry_label_ink(entry_light), entry_light.colors.text_secondary);
        entry_dark.colors.text_secondary = Color::opaque(0xa0_a0a0);
        assert_eq!(entry_label_ink(entry_dark).hex, 0xa0_a0a0);
        // The painter reads the one measures seam and
        // the label ink seam, never a bare desktop seat
        // or an inherited primary ink again.
        let source = include_str!(concat!("chat_list", ".rs"));
        let entry = source
            .split("fn archived_entry<")
            .nth(1)
            .and_then(|rest| rest.split("fn archived_explainer").next())
            .expect("the Archived entry painter stands in this file");
        assert!(entry.contains("entry_measures(theme)"));
        assert!(entry.contains(".w(px(entry_icon_seat))"));
        assert!(entry.contains("Icon::Archive,\n                    entry_glyph,"));
        assert!(entry.contains(".ml(px(entry_label_gap))"));
        assert!(entry.contains(".text_color(entry_label_ink(theme).gpui())"));
        assert!(entry.contains("entry_icon_ink(theme)"));
        // The chip and Archived labels wear the one
        // weight seam: regular below the native width,
        // where the frozen frame's stems measure 2 px,
        // and medium at it.
        assert!(entry.contains(".font_weight(home_label_weight(theme))"));
        let mut mobile_weight = Theme::dark();
        mobile_weight.layout.chat_list = 405.0;
        assert_eq!(home_label_weight(mobile_weight), FontWeight::NORMAL);
        assert_eq!(home_label_weight(Theme::dark()), FontWeight::MEDIUM);
        let chips = source
            .split("fn filter_chips<")
            .nth(1)
            .and_then(|rest| rest.split("fn show_archived_entry").next())
            .expect("the filter chip painter stands in this file");
        assert!(chips.contains("chip_unselected_ink(theme)"));
        // The mobile home pill words its placeholder the
        // Android way; the desktop pill keeps the web
        // wording, in both locales.
        assert_eq!(search_hint(true, Locale::En), "Ask Meta AI or search");
        assert_eq!(search_hint(true, Locale::Id), "Tanya Meta AI atau cari");
        assert_eq!(search_hint(false, Locale::En), "Search or start new chat");
        assert_eq!(search_hint(false, Locale::Id), "Cari atau mulai obrolan baru");
        let mut dark = Theme::dark();
        dark.layout.chat_list = 405.0;
        assert_eq!(chip_selected_ink(dark).hex, 0xea_ffed);
        // A custom accent keeps its own selected ink.
        dark.colors.accent = Color::opaque(0x53_bdeb);
        assert_eq!(chip_selected_ink(dark), dark.colors.accent);
        // The batch 96 anatomy paints the unselected
        // chip label and the Archived mark on the
        // shared #989CA0 rung against the frame's
        // #9BA0A4 chip ink and #949A9E mark, while
        // the search hint and the entry label paint
        // true on that rung, so each seat takes its
        // measured ink alone and the shared
        // secondary and faint tokens do not move.
        let mut chip_dark = Theme::dark();
        chip_dark.layout.chat_list = 405.0;
        assert_eq!(chip_unselected_ink(chip_dark).hex, 0x9b_a0a4);
        assert_eq!(entry_icon_ink(chip_dark).hex, 0x94_9a9e);
        let mut chip_portrait = Theme::dark().portrait_ground();
        chip_portrait.layout.chat_list = 405.0;
        assert_eq!(chip_portrait.colors.text_secondary.hex, 0x98_9ca0);
        assert_eq!(chip_portrait.colors.text_faint.hex, 0x98_9ca0);
        assert_eq!(entry_label_ink(chip_portrait).hex, 0x98_9ca0);
        assert_eq!(chip_unselected_ink(chip_portrait).hex, 0x9b_a0a4);
        assert_eq!(entry_icon_ink(chip_portrait).hex, 0x94_9a9e);
        // Light keeps its secondary token on both
        // seats, and a custom faint or secondary
        // token stands in mobile dark.
        let mut chip_light = Theme::light();
        chip_light.layout.chat_list = 405.0;
        assert_eq!(chip_unselected_ink(chip_light), chip_light.colors.text_secondary);
        assert_eq!(entry_icon_ink(chip_light), chip_light.colors.text_secondary);
        chip_dark.colors.text_faint = Color::opaque(0x70_7070);
        assert_eq!(chip_unselected_ink(chip_dark).hex, 0x70_7070);
        chip_dark.colors.text_secondary = Color::opaque(0xa0_a0a0);
        assert_eq!(entry_icon_ink(chip_dark).hex, 0xa0_a0a0);
        // The portrait ground carries the measured
        // selected chip fill in dark, idempotently,
        // and never overwrites a custom derived fill.
        let portrait = Theme::dark().portrait_ground();
        assert_eq!(portrait.colors.chip_active.hex, 0x1a_3429);
        assert_eq!(portrait.portrait_ground().colors, portrait.colors);
        let mut custom = Theme::dark();
        custom.colors.chip_active = Color::opaque(0x24_2626);
        assert_eq!(custom.portrait_ground().colors.chip_active.hex, 0x24_2626);
        assert_eq!(
            Theme::light().portrait_ground().colors.chip_active,
            Theme::light().colors.chip_active
        );
    }

    #[test]
    fn mobile_new_chat_fab_keeps_the_measured_anatomy() {
        // The frozen Android frame's floating button
        // whole: a clean green 60 pt rounded square
        // seated 17.5 pt from the right and bottom panel
        // edges, the filled chat-plus bubble on a 25 pt
        // box at the frame ink measure, never
        // the desktop header's 40 pt disc. It
        // stands on the mobile home list alone: the
        // native width keeps its header disc, Archived
        // keeps its back row, and Select chats keeps
        // its bar, none of them painting the button.
        assert_eq!(MOBILE_FAB_SIZE, 60.0);
        assert_eq!(MOBILE_FAB_RADIUS, 16.0);
        assert_eq!(MOBILE_FAB_INSET, 17.5);
        assert_eq!(MOBILE_FAB_GLYPH, 25.0);
        for theme in [Theme::dark(), Theme::light()] {
            assert!(!mobile_fab_stands(theme, false, false), "no button at the native width");
            let mut mobile = theme;
            mobile.layout.chat_list = 405.0;
            assert!(mobile_fab_stands(mobile, false, false));
            assert!(!mobile_fab_stands(mobile, true, false), "no button in Archived");
            assert!(!mobile_fab_stands(mobile, false, true), "no button while selecting");
        }
        // The dark fill is the frame's measured mobile
        // green through the unread rule, the mark and
        // ring in the near-black on-accent ink; light
        // keeps the accent token and its white ink, and
        // a custom accent stands in either scheme.
        let mut dark = Theme::dark();
        dark.layout.chat_list = 405.0;
        assert_eq!(unread_green(dark, dark.colors.accent).hex, 0x5c_bd6c);
        assert_eq!(dark.colors.on_accent.hex, 0x0a_1014);
        dark.colors.accent = Color::opaque(0x53_bdeb);
        assert_eq!(unread_green(dark, dark.colors.accent), dark.colors.accent);
        let mut light = Theme::light();
        light.layout.chat_list = 405.0;
        assert_eq!(unread_green(light, light.colors.accent), light.colors.accent);
        // The button shares the desktop disc's stop,
        // label door and action, so keyboard and
        // screen reader name the one new-chat control.
        assert_eq!(control_action(FOCUS_NEW_CHAT), Some(ChatListAction::NewChat));
    }

    #[test]
    fn mobile_tap_targets_meet_the_48pt_touch_floor() {
        // Every mobile home control answers a tap on
        // at least the Android 48 pt floor, while the
        // painted anatomy stands at the frozen
        // frame's measures: chips paint 33.5 pt in a
        // 48 pt hit box, header seats paint 40 pt
        // (28 pt back) in 48 pt, the Archived entry
        // paints 45 pt in 48 pt and the search clear
        // seat paints 24 pt in 48 pt. The floating
        // button, rows and search pill already stand
        // over the floor painted whole. Desktop hit
        // boxes stay the painted size exactly.
        assert_eq!(MOBILE_TOUCH_MIN, 48.0);
        let mut mobile_theme = Theme::dark();
        mobile_theme.layout.chat_list = 405.0;
        assert_eq!(chip_hit_h(mobile_theme), 48.5);
        assert_eq!(chip_hit_h(Theme::dark()), CHIP_H);
        assert_eq!(touch_hit(HEADER_DISC, true), 48.0);
        assert_eq!(touch_hit(BACK_DISC, true), 48.0);
        assert_eq!(touch_hit(MOBILE_ENTRY_ROW_H, true), 48.0);
        assert_eq!(touch_hit(SEARCH_CLEAR_SEAT, true), 48.0);
        assert_eq!(MOBILE_FAB_SIZE, 60.0);
        assert_eq!(MOBILE_ROW_H, 82.0);
        assert_eq!(MOBILE_SEARCH_H, 52.0);
        assert_eq!(MOBILE_HEADER_H, 48.0);
        assert_eq!(touch_hit(CHIP_H, false), CHIP_H);
        assert_eq!(touch_hit(KEBAB_DISC, false), KEBAB_DISC);
        assert_eq!(touch_hit(ENTRY_ROW_H, false), ENTRY_ROW_H);
        // The painted measures the hit boxes wrap
        // stand whole, so growing the tap target
        // moved no pixel of the anatomy.
        assert_eq!(MOBILE_CHIP_H, 33.5);
        assert_eq!(HEADER_DISC, 40.0);
        assert_eq!(MOBILE_ENTRY_ROW_H, 45.0);
        assert_eq!(SEARCH_CLEAR_SEAT, 24.0);
    }

    /// Records every action a mobile tap fires,
    /// hover reports aside: a tap crossing a row
    /// stamps hover on the way, and routing is the
    /// click's own answer.
    #[cfg(feature = "headless-shots")]
    struct MobileTapProbe {
        actions: Vec<ChatListAction>,
        model: DemoModel,
        state: ChatListState,
    }

    #[cfg(feature = "headless-shots")]
    fn record_mobile_tap(
        probe: &mut MobileTapProbe,
        action: ChatListAction,
        _cx: &mut Context<MobileTapProbe>,
    ) {
        if !matches!(action, ChatListAction::HoverRow(_)) {
            probe.actions.push(action);
        }
    }

    #[cfg(feature = "headless-shots")]
    impl gpui::Render for MobileTapProbe {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            cx: &mut Context<Self>,
        ) -> impl gpui::IntoElement {
            let mut theme = Theme::dark();
            theme.layout.chat_list = 405.0;
            div().w(px(405.0)).h(px(720.0)).child(render_localized(
                theme,
                &self.model,
                &self.state,
                Locale::En,
                None,
                None,
                None,
                cx,
                record_mobile_tap,
            ))
        }
    }

    /// Taps on the mobile home panel at the 405x720
    /// framing route to the one control under the
    /// finger, expanded hit boxes included: the
    /// camera centre, the kebab 2 pt above its
    /// painted disc inside the 48 pt box, the search
    /// pill, the Unread chip 5 pt above its painted
    /// pill, the Archived entry 1 pt above its
    /// painted row, the first chat row and the
    /// floating button. A second panel with a live
    /// query answers the search clear 8 pt left of
    /// its painted seat, and that tap clears alone
    /// without refocusing the pill under it.
    #[cfg(feature = "headless-shots")]
    #[test]
    fn mobile_taps_route_to_the_control_under_the_finger() {
        let first = snapshot(&DemoModel::demo(), Locale::En, None, None, None)[0].id;
        let mut app = gpui::TestApp::new();
        let mut window = app.open_window(|_window, _cx| MobileTapProbe {
            actions: Vec::new(),
            model: DemoModel::demo(),
            state: ChatListState::new(),
        });
        for (x, y) in [
            (335.5, 24.0),
            (381.0, 2.0),
            (100.0, 85.0),
            (110.0, 132.0),
            (100.0, 190.5),
            (100.0, 281.0),
            (357.5, 672.5),
        ] {
            window.simulate_click(gpui::point(px(x), px(y)), gpui::MouseButton::Left);
        }
        let actions = window.read(|probe, _cx| probe.actions.clone());
        assert_eq!(
            actions,
            [
                ChatListAction::OpenCamera,
                ChatListAction::OpenMenu,
                ChatListAction::FocusSearch,
                ChatListAction::SelectFilter(ChatFilter::Unread),
                ChatListAction::OpenArchived,
                ChatListAction::OpenChat(first),
                ChatListAction::NewChat,
            ]
        );
        let mut model = DemoModel::demo();
        model.set_search_query("emma");
        let mut window = app.open_window(|_window, _cx| MobileTapProbe {
            actions: Vec::new(),
            model,
            state: ChatListState::new(),
        });
        window.simulate_click(gpui::point(px(336.0), px(85.0)), gpui::MouseButton::Left);
        let actions = window.read(|probe, _cx| probe.actions.clone());
        assert_eq!(actions, [ChatListAction::ClearSearch]);
    }

    #[test]
    fn snapshot_orders_pinned_first_and_hides_archived() {
        let model = DemoModel::demo();
        let rows = snapshot(&model, Locale::En, None, None, None);
        let ids: Vec<u32> = rows.iter().map(|row| row.id.0).collect();
        // The model's visible order: pinned Emma, Weekend Hikers, then by
        // activity; archived Noah stays behind the entry row.
        assert_eq!(ids, vec![1, 2, 8, 3, 4, 5, 7]);
        assert!(rows[0].pinned && rows[0].selected);
        assert_eq!(rows[0].unread, 2);
        assert_eq!(rows[0].time, "18:40");
    }

    #[test]
    fn group_preview_names_the_sender_and_outgoing_wears_ticks() {
        let model = DemoModel::demo();
        let rows = snapshot(&model, Locale::En, None, None, None);
        let hikers = rows.iter().find(|row| row.id == ChatId(2)).unwrap();
        assert_eq!(hikers.preview, "Sofia Reyes: I found a shaded route for Saturday.");
        let liam = rows.iter().find(|row| row.id == ChatId(3)).unwrap();
        assert_eq!(liam.ticks, Some((Icon::DoneAll, true)));
        assert_eq!(liam.preview, "That sounds good, thanks.");
    }

    #[test]
    fn group_preview_names_the_cached_sender_whole() {
        // The egui `chat_preview_line` prefix is the
        // sender as stated, tilde form included, on the
        // roster path and the cached path alike: once
        // history fills, the row must not shorten
        // "~Dani Jones" to "~Dani" over the same line,
        // and a search for the family name that
        // surfaced the row marks the painted preview.
        let mut model = DemoModel::demo();
        assert!(model.receive_message(ChatId(2), "~Dani Jones", "see you at 7").is_some());
        let rows = snapshot(&model, Locale::En, None, None, None);
        let studio = rows.iter().find(|row| row.id == ChatId(2)).unwrap();
        assert_eq!(studio.preview, "~Dani Jones: see you at 7");
        assert_eq!(highlight_ranges(&studio.preview, "jones"), vec![6..11]);
    }

    #[test]
    fn roster_preview_paints_until_a_message_is_cached() {
        // A chat the roster named before history filled
        // the cache paints the stated preview instead
        // of a blank line, a group prefixing its stated
        // sender whole, the egui `chat_preview_line`;
        // no ticks stand beside a roster preview whose
        // rung was never filed.
        let model = DemoModel::demo();
        let mut group = model.chat(ChatId(2)).unwrap().clone();
        group.id = ChatId(90);
        group.preview = "Lab session moved".to_owned();
        group.preview_sender = Some("~Dani Jones".to_owned());
        let row = RowData::from_chat(&model, &group, Locale::En, None, None, None);
        assert_eq!(row.preview, "~Dani Jones: Lab session moved");
        assert_eq!(row.ticks, None);
        let mut direct = model.chat(ChatId(3)).unwrap().clone();
        direct.id = ChatId(91);
        direct.preview = "Sure, I will send the notes".to_owned();
        direct.preview_sender = Some("Sarah Miller".to_owned());
        let row = RowData::from_chat(&model, &direct, Locale::En, None, None, None);
        assert_eq!(row.preview, "Sure, I will send the notes", "direct rows name no sender");
    }


    #[test]
    fn roster_row_state_paints_badge_pin_mute_draft_and_ticks() {
        // One roster-only row carrying every row state
        // at once: the filed preview rung paints the
        // read ticks with no cached message behind the
        // chat, and the badge, mention, pin, mute and
        // draft legs stand beside it whole.
        let mut model = DemoModel::demo();
        let mut chat = model.chat(ChatId(3)).unwrap().clone();
        chat.id = ChatId(92);
        chat.preview = "on my way".to_owned();
        chat.preview_sender = None;
        chat.preview_delivery = Some(MessageStatus::Read);
        chat.unread_count = 4;
        chat.mention_count = 1;
        chat.pinned = true;
        chat.muted = true;
        model.set_draft(ChatId(92), "half typed");
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(row.preview, "on my way");
        assert_eq!(row.ticks, Some((Icon::DoneAll, true)), "the filed rung paints");
        assert_eq!(row.unread, 4);
        assert!(row.mentioned, "the mention circle leg stands");
        assert!(row.pinned && row.muted, "pin and mute legs stand");
        assert_eq!(row.draft.as_deref(), Some("half typed"));
        // A sending rung paints the clock, a failed one
        // the cancel mark, each from the filed rung
        // alone.
        chat.preview_delivery = Some(MessageStatus::Sent);
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(row.ticks, Some((Icon::Done, false)), "one faint tick once sent");
        chat.preview_delivery = Some(MessageStatus::Delivered);
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(
            row.ticks,
            Some((Icon::DoneAll, false)),
            "two faint ticks once delivered"
        );
        chat.preview_delivery = Some(MessageStatus::Sending);
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(row.ticks, Some((Icon::Schedule, false)));
        chat.preview_delivery = Some(MessageStatus::Failed);
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(row.ticks, Some((Icon::Cancel, false)));
    }

    #[test]
    fn reaction_on_the_last_message_paints_no_row_form() {
        // The reaction row state has no painted form
        // in either shell: the egui chat list paints
        // ticks plus preview alone, the core chat
        // record carries no reaction preview field,
        // and no frozen native row shows an emoji or
        // count chip on the snippet line. A reacted
        // last message therefore keeps its preview,
        // ticks and spoken description whole, with
        // the tally standing on the bubble pill in
        // the conversation alone.
        let mut model = DemoModel::demo();
        let id = model
            .send_message_to(ChatId(3), "See you at seven")
            .expect("the demo chat takes the send");
        let message = model.message_mut(id).expect("the sent message stands");
        message.reactions = vec![
            ("\u{2764}\u{fe0f}".to_owned(), 2),
            ("\u{1f44d}".to_owned(), 1),
        ];
        message.my_reaction = Some("\u{2764}\u{fe0f}".to_owned());
        let rows = snapshot(&model, Locale::En, None, None, None);
        let liam = rows.iter().find(|row| row.id == ChatId(3)).unwrap();
        assert_eq!(liam.preview, "See you at seven", "the preview stands whole");
        assert!(liam.ticks.is_some(), "the own rung still paints");
        assert_eq!(
            row_description(liam, Locale::En),
            "See you at seven",
            "no emoji or count joins the spoken row"
        );
        assert!(
            !liam.preview.contains('\u{2764}') && !liam.preview.contains('\u{1f44d}'),
            "no reaction glyph rides the snippet"
        );
    }

    #[test]
    fn multiline_preview_flattens_to_one_snippet_line() {
        // The egui `flatten_preview` rule: a multi-line
        // last message paints and speaks as one snippet
        // line, whitespace runs collapsed, on the group
        // cached path, the direct cached path and the
        // roster path alike, while the stored body keeps
        // its breaks whole.
        let mut model = DemoModel::demo();
        let group_body = "First line\n\nSecond   line\twith tabs";
        assert!(model.receive_message(ChatId(2), "~Dani Jones", group_body).is_some());
        assert!(model.receive_message(ChatId(3), "Liam Carter", "see you\nat  seven").is_some());
        let rows = snapshot(&model, Locale::En, None, None, None);
        let studio = rows.iter().find(|row| row.id == ChatId(2)).unwrap();
        assert_eq!(studio.preview, "~Dani Jones: First line Second line with tabs");
        // The studio chat stands on the demo Work list,
        // yet the row speaks its preview alone: list
        // membership paints no row pill and names no
        // label in the snippet description, the native
        // chat list anatomy.
        assert_eq!(row_description(studio, Locale::En), studio.preview);
        let second = studio.preview.find("Second").unwrap();
        assert_eq!(highlight_ranges(&studio.preview, "second"), vec![second..second + 6]);
        let liam = rows.iter().find(|row| row.id == ChatId(3)).unwrap();
        assert_eq!(liam.preview, "see you at seven");
        assert_eq!(
            model.last_message(ChatId(2)).unwrap().body,
            "First line\n\nSecond   line\twith tabs",
            "only the snippet flattens, never the stored body"
        );
        let mut roster = model.chat(ChatId(2)).unwrap().clone();
        roster.id = ChatId(90);
        roster.preview = "  Lab\nsession   moved  ".to_owned();
        roster.preview_sender = Some("~Dani Jones".to_owned());
        let row = RowData::from_chat(&model, &roster, Locale::En, None, None, None);
        assert_eq!(row.preview, "~Dani Jones: Lab session moved");
    }

    #[test]
    fn self_chat_row_wears_the_you_title_and_own_avatar() {
        // The egui row: the self chat paints the own
        // name with the localized suffix and the neutral
        // own avatar form; every other row keeps its
        // stored title whole. The base is the known
        // profile name over a number title, the stored
        // title under the placeholder default, never
        // "You (You)".
        let mut model = DemoModel::demo();
        let mut chat = model.chat(ChatId(3)).unwrap().clone();
        chat.own = true;
        chat.name = "10000000000".to_owned();
        model.settings.profile_name = "Alex T".to_owned();
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(row.name, "Alex T (You)");
        assert!(row.own);
        let row_id = RowData::from_chat(&model, &chat, Locale::Id, None, None, None);
        assert_eq!(row_id.name, "Alex T (Anda)");
        model.settings.profile_name = "You".to_owned();
        chat.name = "Alex T".to_owned();
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(row.name, "Alex T (You)", "placeholder never doubles");
        model.settings.profile_name = String::new();
        chat.name = "10000000000".to_owned();
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(row.name, "10000000000 (You)", "no known name, the number stands");
        chat.own = false;
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert_eq!(row.name, "10000000000");
        assert!(!row.own);
        // No demo row invents the standing.
        let rows = snapshot(&DemoModel::demo(), Locale::En, None, None, None);
        assert!(rows.iter().all(|row| !row.own));
    }

    #[test]
    fn draft_replaces_the_preview() {
        let mut model = DemoModel::demo();
        let plain = snapshot(&model, Locale::En, None, None, None);
        let preview = plain.iter().find(|row| row.id == ChatId(3)).unwrap().preview.clone();
        assert!(!preview.is_empty());
        // A whitespace-only composer is no draft row, the
        // egui `row_state_for` trim gate: the preview
        // keeps the snippet instead of a blank line
        // standing under the draft prefix.
        model.set_draft(ChatId(3), "  \n ");
        let rows = snapshot(&model, Locale::En, None, None, None);
        let liam = rows.iter().find(|row| row.id == ChatId(3)).unwrap();
        assert_eq!(liam.draft, None);
        assert_eq!(liam.preview, preview);
        model.set_draft(ChatId(3), "  half typed  ");
        let rows = snapshot(&model, Locale::En, None, None, None);
        let liam = rows.iter().find(|row| row.id == ChatId(3)).unwrap();
        assert_eq!(liam.draft.as_deref(), Some("half typed"));
        // The spoken description carries the painted
        // draft prefix over the trimmed text, the egui
        // snippet label, in both locales, never the
        // bare draft read as a received preview.
        assert_eq!(row_description(liam, Locale::En), "Draft: half typed");
        assert_eq!(row_description(liam, Locale::Id), "Draf: half typed");
        // Typing still stands ahead of the draft in
        // speech as it does in paint, and a row with
        // neither speaks its preview whole.
        let mut typing = liam.clone();
        typing.typing = true;
        assert_eq!(row_description(&typing, Locale::En), "typing...");
        let mut plain = liam.clone();
        plain.draft = None;
        assert_eq!(row_description(&plain, Locale::En), preview);
        // A multi-line draft flattens to the one snippet
        // line, breaks and whitespace runs collapsed, in
        // paint and speech alike; the parked draft keeps
        // its breaks whole for the composer restore.
        model.set_draft(ChatId(3), "first line\n\nsecond   line");
        let rows = snapshot(&model, Locale::En, None, None, None);
        let liam = rows.iter().find(|row| row.id == ChatId(3)).unwrap();
        assert_eq!(liam.draft.as_deref(), Some("first line second line"));
        assert_eq!(row_description(liam, Locale::En), "Draft: first line second line");
        assert_eq!(model.draft(ChatId(3)), "first line\n\nsecond   line");
    }

    #[test]
    fn typing_stands_ahead_of_the_draft_and_preview() {
        // The egui row state precedence: typing replaces
        // the snippet outright, a standing draft waits
        // under it, and the flag is the chat's own fact.
        let mut model = DemoModel::demo();
        model.set_draft(ChatId(3), "half typed");
        let mut chat = model.chat(ChatId(3)).unwrap().clone();
        chat.typing = true;
        let row = RowData::from_chat(&model, &chat, Locale::Id, None, None, None);
        assert!(row.typing);
        assert_eq!(row.draft.as_deref(), Some("half typed"));
        assert_eq!(i18n::t("chats.typing", Locale::Id), "sedang mengetik...");
        let idle = RowData::from_chat(
            &model,
            model.chat(ChatId(3)).unwrap(),
            Locale::En,
            None,
            None,
            None,
        );
        assert!(!idle.typing);
    }

    #[test]
    fn mention_circle_rides_the_unread_tail() {
        // The demo group carries one unread mention:
        // its row paints the circle beside the count.
        // A read settles both together, and an adopted
        // smaller unread tail caps the mention share
        // instead of leaving the circle over messages
        // no longer unread.
        let mut model = DemoModel::demo();
        let rows = snapshot(&model, Locale::En, None, None, None);
        let studio = rows.iter().find(|row| row.id == ChatId(2)).unwrap();
        assert!(studio.mentioned && studio.unread == 5);
        let plain = rows.iter().find(|row| row.id == ChatId(1)).unwrap();
        assert!(!plain.mentioned, "unread alone paints no circle");
        let mut chat = model.chat(ChatId(2)).unwrap().clone();
        chat.set_unread_count(0);
        assert_eq!(chat.mention_count, 0, "a read clears the circle");
        chat.mention_count = 3;
        chat.set_unread_count(2);
        assert_eq!(chat.mention_count, 2, "the tail caps the share");
        assert!(model.mark_read(ChatId(2)));
        assert_eq!(model.chat(ChatId(2)).unwrap().mention_count, 0);
    }

    #[test]
    fn archived_entry_only_on_the_plain_list() {
        let mut model = DemoModel::demo();
        assert!(show_archived_entry(&model, false));
        assert!(!show_archived_entry(&model, true), "no nav row over Select chats");
        model.set_search_query("emma");
        assert!(!show_archived_entry(&model, false));
        model.clear_search();
        model.set_filter(ChatFilter::Unread);
        assert!(!show_archived_entry(&model, false));
        // The demo archived chat joins the locked folder:
        // it leaves the Archived destination, so the entry
        // row leaves with it instead of standing over an
        // empty destination with a count of one.
        model.set_filter(ChatFilter::All);
        assert!(model.set_locked(ChatId(6), true));
        assert_eq!(model.archived_count(), 0);
        assert!(!show_archived_entry(&model, false));
        model.set_filter(ChatFilter::Archived);
        assert!(model.visible_chats().is_empty());
    }

    #[test]
    fn archived_channel_row_keeps_its_menu_door_and_no_pick() {
        // The archived channel is the one channel the
        // chat list paints, in its state folder. Select
        // chats cannot pick it, so the snapshot must
        // carry the flag that keeps the check disc and
        // the checkbox node off the row, even hovered
        // with a stale pick standing in the selection.
        // Its row menu door stands: off the followed
        // list, the menu's unarchive row is the only
        // way back out of the folder.
        let model = DemoModel::demo();
        let mut channel = model.chats()[0].clone();
        channel.kind = crate::model::ChatKind::Channel;
        channel.archived = true;
        let mut selection = ChatSelection::new();
        selection.toggle(channel.id);
        let row = RowData::from_chat(
            &model,
            &channel,
            Locale::En,
            Some(&selection),
            Some(channel.id),
            None,
        );
        assert!(row.channel && row.archived && row.selecting);
        assert!(!row.pickable(), "no check disc, no checkbox node");
        assert!(!row.picked, "a stale pick never washes the row");
        assert!(!row.shows_chevron(), "no chevron while Select chats stands");
        // Off Select chats the chevron and the
        // right-click door stand for the archived
        // channel, the unarchive way out, while an
        // ordinary hovered row keeps its own.
        let idle = RowData::from_chat(&model, &channel, Locale::En, None, Some(channel.id), None);
        assert!(idle.shows_chevron() && idle.menu_door());
        // A channel standing in no state folder keeps
        // both doors shut, the plain-list rule.
        let mut standing = channel.clone();
        standing.archived = false;
        let shut = RowData::from_chat(&model, &standing, Locale::En, None, Some(channel.id), None);
        assert!(!shut.shows_chevron() && !shut.menu_door());
        let plain = RowData::from_chat(
            &model,
            &model.chats()[0],
            Locale::En,
            None,
            Some(model.chats()[0].id),
            None,
        );
        assert!(!plain.channel && plain.shows_chevron());
        let picking =
            RowData::from_chat(&model, &model.chats()[0], Locale::En, Some(&selection), None, None);
        assert!(picking.pickable());
    }

    #[test]
    fn select_chats_row_keeps_its_snippet_description() {
        // The selection overlay only adds the check disc
        // and the picked wash over the painted row: the
        // row still speaks its snippet while Select
        // chats stands. Emma stands on the demo Work
        // list, yet no label names itself in the row
        // description, because a list surfaces in the
        // filter chip strip alone, never as a row pill.
        let model = DemoModel::demo();
        assert!(
            model.labels().iter().any(|label| label.chat_ids.contains(&ChatId(1))),
            "the demo row under test really carries a label"
        );
        let mut selection = ChatSelection::new();
        selection.toggle(ChatId(1));
        let row = RowData::from_chat(
            &model,
            model.chat(ChatId(1)).unwrap(),
            Locale::En,
            Some(&selection),
            None,
            None,
        );
        assert!(row.pickable() && row.picked);
        let node = row_node(&row, Locale::En, 0, 7);
        assert_eq!(node.toggled, Some(a11y::TriState::On));
        assert_eq!(node.description.as_deref(), Some(row.preview.as_str()));
        // Off the mode the same row speaks the same
        // snippet; only the node shape changes.
        let mut plain = row.clone();
        plain.selecting = false;
        plain.picked = false;
        assert_eq!(row_node(&plain, Locale::En, 0, 7).description, node.description);
        // A transient state still replaces the whole
        // snippet, picked or not.
        let mut draft = row.clone();
        draft.draft = Some("half typed".to_owned());
        assert_eq!(
            row_node(&draft, Locale::En, 0, 7).description.as_deref(),
            Some("Draft: half typed")
        );
        // An empty snippet stands as no description on
        // the checkbox node, the plain row's rule.
        let mut bare = row;
        bare.preview = "  ".to_owned();
        assert_eq!(row_node(&bare, Locale::En, 0, 7).description, None);
    }

    #[test]
    fn chevron_overlays_without_raising_the_snippet_line() {
        // Centred on the 20 pt snippet line, ending 4 pt
        // short of the row edge: the text column pads 6,
        // so the square stands 2 past the line's edge.
        assert_eq!(chevron_offsets(20.0), (-2.0, -4.0));
        assert_eq!(chevron_offsets(f32::NAN), (-2.0, 0.0));
        assert_eq!(chevron_offsets(-8.0), (-2.0, 0.0));
        // The reserve the preview truncates against: the
        // square's left edge 32 pt short of the row edge,
        // the preview 6 pt short of that, the egui right
        // limit. The spacer is the reserve less the 6 pt
        // flex gap and the 6 pt column pad.
        assert_eq!(CHEVRON_RESERVE, CHEVRON_SIZE + 4.0 + 6.0);
        assert_eq!(CHEVRON_RESERVE - 12.0, CHEVRON_SIZE - 2.0);
    }

    #[test]
    fn control_stops_activate_their_pointer_picks() {
        // The header, chips, lists chevron and Archived
        // entry answer Enter and Space with the same picks
        // their pointer clicks make, so filtering, a new
        // chat and the Archived door run keyboard-only.
        assert_eq!(control_action(FOCUS_BACK), Some(ChatListAction::SelectFilter(ChatFilter::All)));
        assert_eq!(control_action(FOCUS_KEBAB), Some(ChatListAction::OpenMenu));
        assert_eq!(control_action(FOCUS_NEW_CHAT), Some(ChatListAction::NewChat));
        assert_eq!(control_action(FOCUS_CAMERA), Some(ChatListAction::OpenCamera));
        for filter in
            [ChatFilter::All, ChatFilter::Unread, ChatFilter::Favorites, ChatFilter::Groups]
        {
            let stop = chip_focus_stop(filter).expect("a chip stands a stop");
            assert_eq!(control_action(stop), Some(ChatListAction::SelectFilter(filter)));
        }
        assert_eq!(chip_focus_stop(ChatFilter::Archived), None, "Archived is no chip");
        assert_eq!(control_action(FOCUS_LABEL_CHIP), Some(ChatListAction::ClearLabelFilter));
        assert_eq!(control_action(FOCUS_FILTER_CHEVRON), Some(ChatListAction::OpenLabelFilter));
        assert_eq!(control_action(FOCUS_ARCHIVED_ENTRY), Some(ChatListAction::OpenArchived));
        assert_eq!(control_action(FOCUS_SEARCH), Some(ChatListAction::FocusSearch));
        assert_eq!(control_action(FOCUS_SEARCH_CLEAR), Some(ChatListAction::ClearSearch));
        // The empty link's pick follows its cause, so the
        // static map leaves it to `empty_link`.
        assert_eq!(control_action(FOCUS_EMPTY_LINK), None);
        assert_eq!(control_action(FOCUS_SELECTION_CLOSE), Some(ChatListAction::SelectionClose));
        for action in
            [BulkAction::Archive, BulkAction::Mute, BulkAction::MarkRead, BulkAction::Delete]
        {
            assert_eq!(
                control_action(bulk_focus_stop(action)),
                Some(ChatListAction::SelectionBulk(action))
            );
        }
        // The row list and foreign stops activate nothing
        // here; the list walk owns its Enter.
        assert_eq!(control_action(FOCUS_LIST), None);
        assert_eq!(control_action("nav-chats"), None);
    }

    #[test]
    fn focused_row_reveals_once_per_landing() {
        // Tab lands on the one list stop, not on a row
        // stop: the landing queues the focused row's
        // reveal however far a hand scroll left it
        // outside the viewport, staying on the list over
        // unchanged rows never queues it again, so the
        // hand scroll stands, and leaving the list resets
        // the landing, so tabbing back reveals it again.
        let mut state = ChatListState::new();
        let rows = [ChatId(1), ChatId(2), ChatId(3), ChatId(4)];
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &rows), None, "no focused row");
        state.focused = Some(ChatId(3));
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &rows), Some(2));
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &rows), None, "same landing");
        // A reorder moving the focused row under the
        // standing landing queues the reveal again, at
        // its new index.
        let reordered = [ChatId(3), ChatId(1), ChatId(2), ChatId(4)];
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &reordered), Some(0));
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &reordered), None);
        // The arrow walk moving the focused row queues
        // its own landing the same way.
        state.focused = Some(ChatId(4));
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &reordered), Some(3));
        // Leaving the list resets the landing, so
        // tabbing back to the same row reveals it again.
        assert_eq!(state.reveal_focused_row(Some(FOCUS_SEARCH), &reordered), None);
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &reordered), Some(3));
        // A focused row the standing rows no longer
        // carry reveals nothing and clears the landing,
        // so its return under the same focus reveals
        // again; the empty frame clears it the same way.
        let filtered = [ChatId(3), ChatId(1)];
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &filtered), None);
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &reordered), Some(3));
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &[]), None);
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &reordered), Some(3));
        assert_eq!(state.reveal_focused_row(None, &reordered), None);
        assert_eq!(state.reveal_focused_row(Some(FOCUS_LIST), &reordered), Some(3));
    }

    #[test]
    fn focused_chip_reveals_once_per_landing() {
        // Landing on a chip the sideways strip clips away
        // scrolls it into view the native way, the least
        // move that shows the whole chip and its ring;
        // staying on the chip over an unchanged strip
        // never queues the reveal again, so a hand scroll
        // of the strip stands.
        let state = ChatListState::new();
        let labels: Vec<SharedString> =
            ["All", "Unread 2", "Favorites", "Groups"].map(|label| SharedString::from(label)).into();
        let groups = chip_focus_stop(ChatFilter::Groups);
        assert_eq!(state.reveal_focused_chip(groups, 337.0, &labels), Some(3));
        assert_eq!(state.reveal_focused_chip(groups, 337.0, &labels), None, "same landing");
        // Chip to chip reveals each landing, back to the
        // strip start included.
        assert_eq!(
            state.reveal_focused_chip(chip_focus_stop(ChatFilter::All), 337.0, &labels),
            Some(0)
        );
        // Leaving the strip resets the landing, so tabbing
        // back to the same chip reveals it again.
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_FILTER_CHEVRON), 337.0, &labels), None);
        assert_eq!(state.reveal_focused_chip(groups, 337.0, &labels), Some(3));
        // The standing label chip rides last in the strip
        // and reveals at its own index while it stands; a
        // stale label stop with no chip painted reveals
        // nothing.
        let mut labelled = labels.clone();
        labelled.push("Work".into());
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 337.0, &labelled), Some(4));
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 337.0, &labels), None);
        assert_eq!(state.reveal_focused_chip(None, 337.0, &labels), None);
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LIST), 337.0, &labels), None);
    }

    #[test]
    fn focused_chip_reveals_again_when_strip_or_labels_change() {
        // Focus stands still on one chip while the strip
        // narrows, a count widens an earlier chip or the
        // label chip is renamed: each change re-queues
        // the reveal once, so the ring is shown again
        // instead of resting clipped, and the unchanged
        // frame after it queues nothing, so a hand scroll
        // is still never fought.
        fn labels(unread: &str) -> Vec<SharedString> {
            ["All", unread, "Favorites", "Groups"].map(|label| SharedString::from(label)).into()
        }
        let state = ChatListState::new();
        let groups = chip_focus_stop(ChatFilter::Groups);
        assert_eq!(state.reveal_focused_chip(groups, 337.0, &labels("Unread 9")), Some(3));
        assert_eq!(state.reveal_focused_chip(groups, 337.0, &labels("Unread 9")), None);
        // The strip narrows under the standing landing.
        assert_eq!(state.reveal_focused_chip(groups, 300.0, &labels("Unread 9")), Some(3));
        assert_eq!(state.reveal_focused_chip(groups, 300.0, &labels("Unread 9")), None);
        // The count widens an earlier chip, pushing the
        // focused chip toward the clipped edge.
        assert_eq!(state.reveal_focused_chip(groups, 300.0, &labels("Unread 10")), Some(3));
        assert_eq!(state.reveal_focused_chip(groups, 300.0, &labels("Unread 10")), None);
        // The label chip stands, then is renamed wider
        // under its own standing landing.
        let mut work = labels("Unread 10");
        work.push("Work".into());
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 300.0, &work), Some(4));
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 300.0, &work), None);
        let mut renamed = labels("Unread 10");
        renamed.push("Work projects".into());
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 300.0, &renamed), Some(4));
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 300.0, &renamed), None);
        // A resize under the label landing re-queues it
        // the same way, once per changed measure.
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 280.0, &renamed), Some(4));
        assert_eq!(state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 280.0, &renamed), None);
    }

    #[test]
    fn focused_chip_ignores_label_changes_after_it() {
        // Only the labels up to the focused chip can
        // move its ring: earlier chips set its left
        // edge and its own label sets its right edge.
        // A count widening after it, or the label chip
        // standing, renaming or leaving behind it,
        // queues no reveal, so the strip is never
        // pulled back from a hand scroll; a count
        // widening before it or on it still re-queues.
        fn labels(unread: &str, groups: &str) -> Vec<SharedString> {
            ["All", unread, "Favorites", groups].map(|label| SharedString::from(label)).into()
        }
        let state = ChatListState::new();
        let unread = chip_focus_stop(ChatFilter::Unread);
        assert_eq!(
            state.reveal_focused_chip(unread, 337.0, &labels("Unread 9", "Groups 2")),
            Some(1)
        );
        // The Groups count widens after the focused
        // chip, then the label chip stands behind it:
        // neither moves the Unread ring.
        assert_eq!(
            state.reveal_focused_chip(unread, 337.0, &labels("Unread 9", "Groups 10")),
            None,
            "count after the focused chip"
        );
        let mut labelled = labels("Unread 9", "Groups 10");
        labelled.push("Work".into());
        assert_eq!(state.reveal_focused_chip(unread, 337.0, &labelled), None);
        // The focused chip's own count widens its
        // right edge, so the reveal queues again.
        let mut own = labels("Unread 10", "Groups 10");
        own.push("Work".into());
        assert_eq!(state.reveal_focused_chip(unread, 337.0, &own), Some(1));
        assert_eq!(state.reveal_focused_chip(unread, 337.0, &own), None);
        // On Groups, the label chip renaming and then
        // leaving behind it queue nothing either.
        let groups = chip_focus_stop(ChatFilter::Groups);
        assert_eq!(state.reveal_focused_chip(groups, 337.0, &own), Some(3));
        let mut renamed = labels("Unread 10", "Groups 10");
        renamed.push("Work projects".into());
        assert_eq!(state.reveal_focused_chip(groups, 337.0, &renamed), None);
        assert_eq!(
            state.reveal_focused_chip(groups, 337.0, &labels("Unread 10", "Groups 10")),
            None,
            "label chip leaving after the focused chip"
        );
        // A count widening before Groups pushes its
        // left edge, and its own count widens its
        // right edge: each re-queues the reveal once.
        assert_eq!(
            state.reveal_focused_chip(groups, 337.0, &labels("Unread 11", "Groups 10")),
            Some(3),
            "count before the focused chip"
        );
        assert_eq!(
            state.reveal_focused_chip(groups, 337.0, &labels("Unread 11", "Groups 11")),
            Some(3),
            "count on the focused chip"
        );
        assert_eq!(
            state.reveal_focused_chip(groups, 337.0, &labels("Unread 11", "Groups 11")),
            None
        );
    }

    #[test]
    fn chip_and_archived_focus_labels_match_the_paint() {
        // The registry labels are the painted labels: All
        // plain, the counted chips carrying their live
        // count, and the Archived entry naming its count
        // exactly while the entry stands.
        let mut model = DemoModel::demo();
        let labels = chip_labels(&model, Locale::En, false);
        assert_eq!(labels[0], "All");
        assert!(labels[1].starts_with("Unread "), "counted: {}", labels[1]);
        // The borrowed words join to the painted
        // labels whole, chip and archived entry alike.
        for ((name, count), label) in
            chip_word_list(&model, Locale::En, false).into_iter().zip(&labels)
        {
            let joined = match count {
                Some(count) => format!("{name} {}", count_label(count as u64)),
                None => name.to_owned(),
            };
            assert_eq!(&joined, label, "the chip words stand the painted label");
        }
        assert_eq!(
            archived_entry_words(&model, false, Locale::En),
            Some(("Archived", 1)),
            "the archived words stand borrowed"
        );
        assert_eq!(
            archived_entry_focus_label(&model, false, Locale::En).as_deref(),
            Some("Archived, 1")
        );
        assert_eq!(archived_entry_focus_label(&model, true, Locale::En), None);
        // The standing counts stand the per-chip
        // scans whole, on the demo roster and after a
        // lock and an archive move chats out of every
        // chip's gate.
        for _ in 0..2 {
            let counts = chip_counts(&model);
            for (index, (filter, _)) in CHIPS.iter().enumerate() {
                assert_eq!(
                    counts[index],
                    model.chats().iter().filter(|chat| filter.matches(chat)).count(),
                    "the standing counts stand the {filter:?} scan"
                );
            }
            assert!(model.set_locked(ChatId(1), true));
            assert!(model.set_archived(ChatId(2), true));
        }
        model.set_filter(ChatFilter::Unread);
        assert_eq!(archived_entry_focus_label(&model, false, Locale::En), None);
        model.set_filter(ChatFilter::All);
        model.set_search_query("emma");
        assert_eq!(archived_entry_focus_label(&model, false, Locale::En), None);
    }

    #[test]
    fn mobile_list_chips_stand_behind_groups() {
        // The frozen Android strip paints every custom
        // list as its own chip behind Groups, in list
        // order, the standing list marked; the keyboard
        // stop names the list and picks it whole.
        let mut model = DemoModel::demo();
        assert_eq!(
            mobile_list_chips(&model),
            [
                ("demo-label-family".to_owned(), "Family".to_owned(), false),
                ("demo-label-work".to_owned(), "Work".to_owned(), false),
            ]
        );
        model.set_label_filter(Some("demo-label-work".to_owned()));
        assert_eq!(
            mobile_list_chips(&model)[1],
            ("demo-label-work".to_owned(), "Work".to_owned(), true)
        );
        assert_eq!(
            control_action(&list_chip_stop("demo-label-work")),
            Some(ChatListAction::SelectLabel("demo-label-work".into()))
        );
        // The painter reads the mobile set and the
        // desktop strip keeps the standing chip alone.
        let source = include_str!(concat!("chat_list", ".rs"));
        let chips = source
            .split("fn filter_chips<")
            .nth(1)
            .and_then(|rest| rest.split("fn show_archived_entry").next())
            .expect("the filter chip painter stands in this file");
        assert!(chips.contains("mobile_list_chips(model)"));
        assert!(chips.contains("label.is_some() && mobile_lists.is_empty()"));
    }

    #[test]
    fn mobile_chip_counts_leave_favorites_plain() {
        // The frozen Android row counts Unread and
        // Groups and paints All and Favorites plain,
        // however many favorites stand; the desktop
        // web row counts Favorites beside them. A
        // count standing at zero paints plain on
        // both constructions.
        let model = DemoModel::demo();
        let counts = chip_counts(&model);
        assert!(
            counts[1] > 0 && counts[2] > 0 && counts[3] > 0,
            "the demo counted chips stand: {counts:?}"
        );
        assert_eq!(
            chip_labels(&model, Locale::En, true),
            [
                "All".to_owned(),
                format!("Unread {}", count_label(counts[1] as u64)),
                "Favorites".to_owned(),
                format!("Groups {}", count_label(counts[3] as u64)),
            ],
            "the mobile row counts Unread and Groups alone"
        );
        assert_eq!(
            chip_labels(&model, Locale::En, false)[2],
            format!("Favorites {}", count_label(counts[2] as u64)),
            "the desktop row counts Favorites whole"
        );
        for mobile in [false, true] {
            assert_eq!(
                chip_words_counted(ChatFilter::All, 9, Locale::En, mobile),
                ("All", None)
            );
            assert_eq!(
                chip_words_counted(ChatFilter::Unread, 0, Locale::En, mobile),
                ("Unread", None)
            );
            assert_eq!(
                chip_words_counted(ChatFilter::Groups, 0, Locale::En, mobile),
                ("Groups", None)
            );
        }
        assert_eq!(
            chip_words_counted(ChatFilter::Favorites, 9, Locale::En, true),
            ("Favorites", None)
        );
        assert_eq!(
            chip_words_counted(ChatFilter::Favorites, 9, Locale::En, false),
            ("Favorites", Some(9))
        );
        // One standing seat per construction: the
        // mobile paint and registry share their
        // plain Favorites label whole, the desktop
        // paint beside it counts, and the mobile
        // seat stands whole behind the desktop one
        // instead of rebuilding or answering counted.
        let state = ChatListState::new();
        crate::r#virtual::next_paint_generation();
        let painted = state.paint_chip_words(&model, Locale::En, None, true);
        assert_eq!(&*painted.chips[2], "Favorites");
        assert_eq!(painted.chip_words[2], ("Favorites", None));
        let registered = state.registry_chip_words(&model, Locale::En, None, true);
        assert!(Rc::ptr_eq(&painted.labels, &registered.labels));
        crate::r#virtual::next_paint_generation();
        let desktop = state.paint_chip_words(&model, Locale::En, None, false);
        assert_eq!(
            &*desktop.chips[2],
            format!("Favorites {}", count_label(counts[2] as u64)).as_str()
        );
        crate::r#virtual::next_paint_generation();
        let mobile_again = state.registry_chip_words(&model, Locale::En, None, true);
        assert!(
            Rc::ptr_eq(&painted.labels, &mobile_again.labels),
            "the mobile seat stands whole behind the desktop seat"
        );
    }

    #[test]
    fn standing_chip_words_share_across_the_paint_and_registry() {
        // The paint reads the counts in the one pass
        // and stamps them for the registry behind it:
        // the registry words clone the standing
        // labels whole, counted chip, label chip and
        // archived entry alike, and the archived count
        // stands the destination scan whole.
        let mut model = DemoModel::demo();
        model.set_label_filter(Some("demo-label-work".to_owned()));
        let state = ChatListState::new();
        let painted = state.paint_chip_words(&model, Locale::En, None, false);
        assert_eq!(painted.counts(), chip_counts(&model));
        assert_eq!(painted.archived_count(), model.archived_count());
        assert_eq!(painted.label_chip.as_ref().map(|name| &**name), Some("Work"));
        let registered = state.registry_chip_words(&model, Locale::En, None, false);
        assert_eq!(registered.counts(), painted.counts());
        assert!(std::ptr::eq(painted.chips[1].as_ptr(), registered.chips[1].as_ptr()));
        assert!(std::ptr::eq(
            painted.label_chip.as_ref().expect("label stands").as_ptr(),
            registered.label_chip.as_ref().expect("label stands").as_ptr()
        ));
        assert!(std::ptr::eq(
            painted.archived_label.as_ptr(),
            registered.archived_label.as_ptr()
        ));
        // A leg move behind the stamp reads fresh
        // counts in the registry and rebuilds the
        // moved labels, never the counts the paint
        // left standing under the old legs.
        model.set_label_filter(None);
        assert!(model.set_archived(ChatId(2), true));
        let moved = state.registry_chip_words(&model, Locale::En, None, false);
        assert_eq!(moved.counts(), chip_counts(&model));
        assert_eq!(moved.archived_count(), model.archived_count());
        assert_eq!(
            archived_entry_words_counted(&model, false, Locale::En, moved.archived_count()),
            Some(("Archived", moved.archived_count()))
        );
        assert!(!std::ptr::eq(painted.archived_label.as_ptr(), moved.archived_label.as_ptr()));
    }

    #[test]
    fn standing_chip_labels_stand_per_locale_behind_a_locale_move() {
        // One seat stands per locale: the other
        // locale standing first builds the words
        // it names and clones the parts it does
        // not, the label chip name and the
        // Archived count word, off the standing
        // seat, and each locale standing again
        // takes its own labels whole by refcount
        // instead of rebuilding behind the move
        // away. A count moving while the other
        // locale stood rebuilds part by part off
        // this seat on the move back, the chip
        // whose count stood keeping its label
        // and the Archived count word cloning
        // off the seat that already names it.
        let mut model = DemoModel::demo();
        model.set_label_filter(Some("demo-label-work".to_owned()));
        let state = ChatListState::new();
        crate::r#virtual::next_paint_generation();
        let english = state.paint_chip_words(&model, Locale::En, None, false);
        assert_eq!(&*english.chips[0], "All");
        crate::r#virtual::next_paint_generation();
        let indonesian = state.paint_chip_words(&model, Locale::Id, None, false);
        assert_eq!(indonesian.counts(), english.counts());
        assert_eq!(indonesian.archived_count(), english.archived_count());
        assert_eq!(&*indonesian.chips[0], "Semua");
        assert_eq!(
            indonesian.chips.each_ref().map(|chip| (**chip).to_owned()),
            chip_labels(&model, Locale::Id, false),
            "the moved locale paints its own labels whole"
        );
        // SharedString is a SmolStr: short words stand
        // inline, so a clone copies the buffer and no
        // pointer names the sharing across seats. The
        // words themselves stand equal across the
        // seats, and the Archived label names its
        // locale in its own words.
        assert_eq!(
            english.label_chip.as_ref().map(|name| &**name),
            indonesian.label_chip.as_ref().map(|name| &**name),
            "the label chip name stands across the seats"
        );
        assert_eq!(
            &*english.archived_count_word, &*indonesian.archived_count_word,
            "the Archived count word stands across the seats"
        );
        assert_ne!(
            &*english.archived_label, &*indonesian.archived_label,
            "the Archived label names its locale"
        );
        crate::r#virtual::next_paint_generation();
        let english_again = state.registry_chip_words(&model, Locale::En, None, false);
        assert!(
            Rc::ptr_eq(&english.labels, &english_again.labels),
            "the locale standing again takes its seat whole"
        );
        crate::r#virtual::next_paint_generation();
        let indonesian_again = state.registry_chip_words(&model, Locale::Id, None, false);
        assert!(
            Rc::ptr_eq(&indonesian.labels, &indonesian_again.labels),
            "the other seat stands whole behind it"
        );
        assert!(model.set_archived(ChatId(4), true));
        crate::r#virtual::next_paint_generation();
        let indonesian_moved = state.paint_chip_words(&model, Locale::Id, None, false);
        assert_eq!(indonesian_moved.counts(), chip_counts(&model));
        assert_eq!(indonesian_moved.archived_count(), model.archived_count());
        crate::r#virtual::next_paint_generation();
        let english_moved = state.paint_chip_words(&model, Locale::En, None, false);
        assert_eq!(english_moved.counts(), chip_counts(&model));
        assert_eq!(english_moved.archived_count(), model.archived_count());
        assert_eq!(
            english_moved.chips.each_ref().map(|chip| (**chip).to_owned()),
            chip_labels(&model, Locale::En, false),
            "the move back paints its own labels whole"
        );
        assert_eq!(
            &*english.chips[2], &*english_moved.chips[2],
            "the Favorites count stood, its label stands whole"
        );
        assert_eq!(
            &*english.chips[0], &*english_moved.chips[0],
            "the All chip stands plain behind its count move"
        );
        assert_eq!(
            &*indonesian_moved.archived_count_word, &*english_moved.archived_count_word,
            "the moved Archived count word stands across the seats"
        );
        assert_ne!(
            &*english.archived_label, &*english_moved.archived_label,
            "the Archived label names its moved count"
        );
    }

    #[test]
    fn standing_counts_answer_across_generations_behind_the_roster_stamp() {
        // The first phase of a later generation
        // answers the counts off the roster stamp
        // while the roster stands, the labels
        // standing by one refcount whole, a clone
        // of the model answering the same stamp,
        // and a roster move minting a fresh stamp
        // resolving fresh counts behind it, a pick
        // move behind the stamp settling the tally
        // direct with the counts standing whole.
        let mut model = DemoModel::demo();
        assert!(model.set_archived(ChatId(2), true));
        let mut selection = ChatSelection::new();
        selection.toggle(ChatId(2));
        let state = ChatListState::new();
        crate::r#virtual::next_paint_generation();
        let first = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert!(first.all_archived);
        crate::r#virtual::next_paint_generation();
        let clone = model.clone();
        let second = state.registry_chip_words(&clone, Locale::En, Some(&selection), false);
        assert_eq!(second.counts(), first.counts());
        assert!(Rc::ptr_eq(&first.labels, &second.labels), "the labels stand by refcount");
        selection.toggle(ChatId(1));
        crate::r#virtual::next_paint_generation();
        let picked = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert!(!picked.all_archived, "the tally settles direct behind the stamp");
        assert_eq!(picked.counts(), first.counts());
        assert!(
            Rc::ptr_eq(&first.labels, &picked.labels),
            "a tally move alone rebuilds no label"
        );
        assert!(model.set_archived(ChatId(3), true));
        crate::r#virtual::next_paint_generation();
        let moved = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert_eq!(moved.counts(), chip_counts(&model), "a roster move resolves fresh");
        assert_eq!(moved.archived_count(), model.archived_count());
        // Short chip words stand inline in their
        // SmolStr, so content, not a pointer, names
        // the label standing behind the move.
        assert_eq!(
            &*picked.chips[3], &*moved.chips[3],
            "the Groups count stood, its label stands whole"
        );
        assert_eq!(
            &*picked.chips[0], &*moved.chips[0],
            "the All chip stands plain behind its count move"
        );
        // An edit moving no count mints no
        // stamp and rebuilds no label behind it.
        assert!(model.rename_chat(ChatId(1), "Emma renamed"));
        crate::r#virtual::next_paint_generation();
        let renamed = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert_eq!(renamed.counts(), moved.counts());
        assert!(Rc::ptr_eq(&moved.labels, &renamed.labels));
        crate::r#virtual::next_paint_generation();
        let stale_clone = state.registry_chip_words(&clone, Locale::En, Some(&selection), false);
        assert_eq!(
            stale_clone.counts(),
            chip_counts(&clone),
            "a clone left behind the move answers its own roster"
        );
    }

    #[test]
    fn standing_tally_shares_behind_a_fresh_snapshot_with_equal_seats() {
        // A snapshot assembled fresh mints a
        // fresh roster stamp over the roster
        // standing: the tally seats standing
        // equal row for row share the standing
        // tally and labels whole behind it, a
        // pick move settling by its one toggle
        // the same way, while an archived leg
        // swapped between two rows the counts
        // name the same moves a seat under equal
        // counts and the tally resolves fresh
        // instead of answering off counts alone.
        // No selection standing tallies nothing
        // and leaves the seat naming its tally
        // for the pick standing again.
        let model = DemoModel::demo();
        let mut selection = ChatSelection::new();
        selection.toggle(ChatId(6));
        let state = ChatListState::new();
        crate::r#virtual::next_paint_generation();
        let first = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert!(first.all_archived, "the one picked chat stands archived");
        let fresh = DemoModel::from_parts(
            model.chats().to_vec(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            model.settings.clone(),
            BTreeMap::new(),
            model.now_minutes(),
        );
        assert_ne!(
            fresh.roster_stamp(),
            model.roster_stamp(),
            "the fresh assembly mints its own stamp"
        );
        crate::r#virtual::next_paint_generation();
        let shared = state.registry_chip_words(&fresh, Locale::En, Some(&selection), false);
        assert!(shared.all_archived, "the equal seats share the standing tally");
        assert_eq!(shared.counts(), first.counts());
        assert_eq!(shared.archived_count(), first.archived_count());
        assert!(Rc::ptr_eq(&first.labels, &shared.labels), "the labels stand whole");
        selection.toggle(ChatId(1));
        crate::r#virtual::next_paint_generation();
        let picked = state.registry_chip_words(&fresh, Locale::En, Some(&selection), false);
        assert!(!picked.all_archived, "the pick move settles behind the shared seats");
        selection.toggle(ChatId(1));
        crate::r#virtual::next_paint_generation();
        let unselected = state.registry_chip_words(&fresh, Locale::En, None, false);
        assert!(!unselected.all_archived, "no selection, no tally");
        crate::r#virtual::next_paint_generation();
        let reselected = state.registry_chip_words(&fresh, Locale::En, Some(&selection), false);
        assert!(reselected.all_archived, "the seat kept its tally behind no selection");
        // The archived leg swaps from the picked
        // row to a row the counts name the same,
        // a direct row with no unread and no
        // favorite either side: every count
        // stands, the seat moves, and the tally
        // answers the roster standing.
        let mut swapped = fresh.clone();
        assert!(swapped.set_archived(ChatId(6), false));
        assert!(swapped.set_archived(ChatId(8), true));
        assert_eq!(chip_counts(&swapped), chip_counts(&fresh), "the counts stand equal");
        assert_eq!(swapped.archived_count(), fresh.archived_count());
        crate::r#virtual::next_paint_generation();
        let moved = state.registry_chip_words(&swapped, Locale::En, Some(&selection), false);
        assert!(!moved.all_archived, "the moved seat resolves the tally fresh");
        assert_eq!(moved.counts(), chip_counts(&swapped));
        assert_eq!(moved.archived_count(), swapped.archived_count());
    }

    #[test]
    fn standing_tally_shares_behind_a_fresh_snapshot_in_another_order() {
        // A snapshot assembled fresh over the
        // same roster standing in another order
        // mints its fresh roster stamp and
        // misses row for row, but the sorted
        // seats name the same seats whole, so
        // the tally and labels share behind the
        // reorder and a pick move settles by
        // its one toggle the same way. The
        // roster standing again in the first
        // order shares the same way, while an
        // archived leg swapped under equal
        // counts behind a reorder moves a seat
        // in either order and the tally
        // resolves fresh.
        let model = DemoModel::demo();
        let mut selection = ChatSelection::new();
        selection.toggle(ChatId(6));
        let state = ChatListState::new();
        crate::r#virtual::next_paint_generation();
        let first = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert!(first.all_archived, "the one picked chat stands archived");
        let mut reversed_chats = model.chats().to_vec();
        reversed_chats.reverse();
        let reversed = DemoModel::from_parts(
            reversed_chats,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            model.settings.clone(),
            BTreeMap::new(),
            model.now_minutes(),
        );
        assert_ne!(
            reversed.roster_stamp(),
            model.roster_stamp(),
            "the fresh assembly mints its own stamp"
        );
        crate::r#virtual::next_paint_generation();
        let shared = state.registry_chip_words(&reversed, Locale::En, Some(&selection), false);
        assert!(shared.all_archived, "the reordered seats share the standing tally");
        assert_eq!(shared.counts(), first.counts());
        assert_eq!(shared.archived_count(), first.archived_count());
        assert!(Rc::ptr_eq(&first.labels, &shared.labels), "the labels stand whole");
        selection.toggle(ChatId(1));
        crate::r#virtual::next_paint_generation();
        let picked = state.registry_chip_words(&reversed, Locale::En, Some(&selection), false);
        assert!(!picked.all_archived, "the pick move settles behind the reorder");
        selection.toggle(ChatId(1));
        crate::r#virtual::next_paint_generation();
        let back = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert!(back.all_archived, "the first order standing again shares the tally");
        assert!(Rc::ptr_eq(&first.labels, &back.labels), "the labels stand whole");
        // The archived leg swaps from the picked
        // row to a row the counts name the same
        // behind the reorder: every count
        // stands, a seat moves in either order,
        // and the tally answers the roster
        // standing.
        let mut swapped = reversed.clone();
        assert!(swapped.set_archived(ChatId(6), false));
        assert!(swapped.set_archived(ChatId(8), true));
        assert_eq!(chip_counts(&swapped), chip_counts(&reversed), "the counts stand equal");
        assert_eq!(swapped.archived_count(), reversed.archived_count());
        crate::r#virtual::next_paint_generation();
        let moved = state.registry_chip_words(&swapped, Locale::En, Some(&selection), false);
        assert!(!moved.all_archived, "the moved seat resolves the tally fresh");
        assert_eq!(moved.counts(), chip_counts(&swapped));
        assert_eq!(moved.archived_count(), swapped.archived_count());
    }

    #[test]
    fn reordered_seats_name_duplicate_rows_one_for_one() {
        // Duplicate rows name duplicate seats
        // one for one behind the sorted seats:
        // the same two seats in either order
        // stand whole, while a roster naming
        // one of them twice behind one standing
        // seat misses, so a tally standing
        // under the seats never answers for a
        // roster whose duplicate legs moved.
        let model = DemoModel::demo();
        let archived = model
            .chats()
            .iter()
            .find(|chat| chat.id == ChatId(6))
            .expect("the picked demo chat stands")
            .clone();
        assert!(archived.archived, "the demo chat stands archived");
        let mut unarchived = archived.clone();
        unarchived.archived = false;
        let sorted_seats = vec![
            (ChatId(6), true, false),
            (ChatId(6), true, true),
        ];
        let assemble = |chats: Vec<Chat>| {
            DemoModel::from_parts(
                chats,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                model.settings.clone(),
                BTreeMap::new(),
                model.now_minutes(),
            )
        };
        let standing = assemble(vec![archived.clone(), unarchived.clone()]);
        assert!(
            tally_seats_stand_reordered(&sorted_seats, None, &standing),
            "the duplicate seats stand in another order"
        );
        let doubled_archived = assemble(vec![archived.clone(), archived]);
        assert!(
            !tally_seats_stand_reordered(&sorted_seats, None, &doubled_archived),
            "one archived seat standing twice misses"
        );
        let doubled_unarchived = assemble(vec![unarchived.clone(), unarchived]);
        assert!(
            !tally_seats_stand_reordered(&sorted_seats, None, &doubled_unarchived),
            "one unarchived seat standing twice misses"
        );
    }

    #[test]
    fn reordered_seats_name_a_wide_duplicate_run_one_for_one() {
        // A duplicate run wider than one taken
        // word names its seats one for one
        // standing in a row, the next seat
        // resuming past the last mark across
        // the word line, and interleaved with
        // another wide run the same way, while
        // one row past the run's end still
        // misses behind the resumed seat and
        // behind a fresh scan alike.
        let model = DemoModel::demo();
        let archived = model
            .chats()
            .iter()
            .find(|chat| chat.id == ChatId(6))
            .expect("the picked demo chat stands")
            .clone();
        assert!(archived.archived, "the demo chat stands archived");
        let mut unarchived = archived.clone();
        unarchived.archived = false;
        let assemble = |chats: Vec<Chat>| {
            DemoModel::from_parts(
                chats,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                model.settings.clone(),
                BTreeMap::new(),
                model.now_minutes(),
            )
        };
        let mut sorted_seats = vec![(ChatId(6), true, false); 70];
        sorted_seats.extend(vec![(ChatId(6), true, true); 70]);
        let mut in_a_row = vec![archived.clone(); 70];
        in_a_row.extend(vec![unarchived.clone(); 70]);
        assert!(
            tally_seats_stand_reordered(&sorted_seats, None, &assemble(in_a_row)),
            "the wide runs standing in a row name their seats"
        );
        let interleaved: Vec<Chat> = (0..70)
            .flat_map(|_| [archived.clone(), unarchived.clone()])
            .collect();
        assert!(
            tally_seats_stand_reordered(&sorted_seats, None, &assemble(interleaved)),
            "the wide runs interleaved name their seats"
        );
        let mut past_the_run = vec![archived.clone(); 71];
        past_the_run.extend(vec![unarchived.clone(); 69]);
        assert!(
            !tally_seats_stand_reordered(&sorted_seats, None, &assemble(past_the_run)),
            "one archived row past its run misses"
        );
        let mut past_interleaved: Vec<Chat> = (0..68)
            .flat_map(|_| [archived.clone(), unarchived.clone()])
            .collect();
        past_interleaved.extend([
            archived.clone(),
            archived.clone(),
            unarchived,
            archived,
        ]);
        assert!(
            !tally_seats_stand_reordered(&sorted_seats, None, &assemble(past_interleaved)),
            "one archived row past its run misses interleaved"
        );
    }

    #[test]
    fn reordered_seats_resume_four_duplicate_runs_interleaved() {
        // Four wide duplicate runs interleaved
        // row for row name their seats one for
        // one, each run resuming past its last
        // mark behind the other three, and one
        // row past a run's end still misses
        // interleaved. A fifth wide run
        // interleaved the same way still
        // stands beside the walk with the
        // other four and names every seat
        // direct, missing the same past its
        // end, and single
        // seats standing between duplicate rows
        // leave the standing run naming its
        // seats behind them.
        let model = DemoModel::demo();
        let archived = model
            .chats()
            .iter()
            .find(|chat| chat.id == ChatId(6))
            .expect("the picked demo chat stands")
            .clone();
        assert!(archived.archived, "the demo chat stands archived");
        let assemble = |chats: Vec<Chat>| {
            DemoModel::from_parts(
                chats,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                model.settings.clone(),
                BTreeMap::new(),
                model.now_minutes(),
            )
        };
        let make = |id: u32, standing_archived: bool| {
            let mut chat = archived.clone();
            chat.id = ChatId(id);
            chat.archived = standing_archived;
            chat
        };
        // Each leg names an id, its archived
        // seat and how many rows name it, the
        // roster standing them round for round.
        let roster = |legs: &[(u32, bool, usize)]| {
            let mut chats = Vec::new();
            let widest = legs.iter().map(|leg| leg.2).max().unwrap_or(0);
            for round in 0..widest {
                for leg in legs {
                    if round < leg.2 {
                        chats.push(make(leg.0, leg.1));
                    }
                }
            }
            chats
        };
        let sorted = |legs: &[(u32, bool, usize)]| {
            let mut seats = Vec::new();
            for leg in legs {
                seats.extend(vec![(ChatId(leg.0), true, leg.1); leg.2]);
            }
            seats.sort();
            seats
        };
        let four = [(6, true, 70), (6, false, 70), (7, true, 70), (7, false, 70)];
        assert!(
            tally_seats_stand_reordered(&sorted(&four), None, &assemble(roster(&four))),
            "the four wide runs interleaved name their seats"
        );
        let four_past = [(6, true, 71), (6, false, 70), (7, true, 70), (7, false, 69)];
        assert!(
            !tally_seats_stand_reordered(&sorted(&four), None, &assemble(roster(&four_past))),
            "one row past its run misses behind the other three"
        );
        let five = [
            (6, true, 70),
            (6, false, 70),
            (7, true, 70),
            (7, false, 70),
            (8, true, 70),
        ];
        assert!(
            tally_seats_stand_reordered(&sorted(&five), None, &assemble(roster(&five))),
            "the five wide runs interleaved name their seats"
        );
        let five_past = [
            (6, true, 71),
            (6, false, 70),
            (7, true, 70),
            (7, false, 70),
            (8, true, 69),
        ];
        assert!(
            !tally_seats_stand_reordered(&sorted(&five), None, &assemble(roster(&five_past))),
            "one row past its run misses behind the other four"
        );
        let mut legs = vec![(6, true, 70)];
        for id in 100..170 {
            legs.push((id, false, 1));
        }
        let mut behind_singles = Vec::new();
        for id in 100..170 {
            behind_singles.push(make(6, true));
            behind_singles.push(make(id, false));
        }
        assert!(
            tally_seats_stand_reordered(&sorted(&legs), None, &assemble(behind_singles)),
            "the wide run names its seats behind single seats"
        );
        let mut past_behind_singles = Vec::new();
        for id in 100..169 {
            past_behind_singles.push(make(6, true));
            past_behind_singles.push(make(id, false));
        }
        past_behind_singles.push(make(6, true));
        past_behind_singles.push(make(6, true));
        assert!(
            !tally_seats_stand_reordered(&sorted(&legs), None, &assemble(past_behind_singles)),
            "one row past its run misses behind single seats"
        );
    }

    #[test]
    fn reordered_seats_search_taken_words_past_evicted_runs() {
        // Six duplicate runs wider than one
        // taken word interleaved row for row
        // leave every run named behind five
        // other duplicate runs, within the
        // thirty-two standing beside the
        // walk, so while the six stand
        // interleaved each row behind the
        // first round marks its next seat
        // direct from the cache. The runs
        // stand behind single seats at word
        // offsets whole and short of whole,
        // their widths crossing taken words
        // whole and short of whole, and
        // single seats standing past them mark
        // the neighbouring seats in their last
        // words. One row past the shortest
        // run's end, named while the other
        // five still stand interleaved, still
        // misses behind them at its run's end,
        // and a seat standing once named again
        // still misses by its one taken bit.
        let model = DemoModel::demo();
        let archived = model
            .chats()
            .iter()
            .find(|chat| chat.id == ChatId(6))
            .expect("the picked demo chat stands")
            .clone();
        assert!(archived.archived, "the demo chat stands archived");
        let assemble = |chats: Vec<Chat>| {
            DemoModel::from_parts(
                chats,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                model.settings.clone(),
                BTreeMap::new(),
                model.now_minutes(),
            )
        };
        let make = |id: u32, standing_archived: bool| {
            let mut chat = archived.clone();
            chat.id = ChatId(id);
            chat.archived = standing_archived;
            chat
        };
        let roster = |legs: &[(u32, bool, usize)]| {
            let mut chats = Vec::new();
            let widest = legs.iter().map(|leg| leg.2).max().unwrap_or(0);
            for round in 0..widest {
                for leg in legs {
                    if round < leg.2 {
                        chats.push(make(leg.0, leg.1));
                    }
                }
            }
            chats
        };
        let sorted = |legs: &[(u32, bool, usize)]| {
            let mut seats = Vec::new();
            for leg in legs {
                seats.extend(vec![(ChatId(leg.0), true, leg.1); leg.2]);
            }
            seats.sort();
            seats
        };
        for offset in [0u32, 1, 37, 63, 64, 65] {
            let mut legs: Vec<(u32, bool, usize)> =
                (1..=offset).map(|id| (id, false, 1)).collect();
            legs.extend([
                (100, true, 193),
                (100, false, 200),
                (101, true, 65),
                (101, false, 128),
                (102, true, 129),
                (102, false, 64),
            ]);
            legs.extend((200..237).map(|id| (id, true, 1)));
            assert!(
                tally_seats_stand_reordered(&sorted(&legs), None, &assemble(roster(&legs))),
                "the six wide runs name their seats behind the cache"
            );
            let mut past = legs.clone();
            past[offset as usize + 5].2 += 1;
            past[offset as usize + 1].2 -= 1;
            assert!(
                !tally_seats_stand_reordered(&sorted(&legs), None, &assemble(roster(&past))),
                "one row past its run misses behind the other five"
            );
        }
        let mut legs: Vec<(u32, bool, usize)> =
            (1..=37).map(|id| (id, false, 1)).collect();
        legs.extend([(100, true, 130), (100, false, 130)]);
        let mut named_again = roster(&legs);
        let last = named_again.len() - 1;
        named_again[last] = make(1, false);
        assert!(
            !tally_seats_stand_reordered(&sorted(&legs), None, &assemble(named_again)),
            "a seat standing once named again misses"
        );
    }

    #[test]
    fn reordered_seats_resume_thirty_two_runs_and_search_past_a_thirty_third() {
        // Thirty-two duplicate runs
        // interleaved row for row name
        // their seats one for one, each run
        // resuming past its last mark
        // behind the other thirty-one, the
        // sixteen and seventeen run cases
        // standing within the thirty-two
        // the same way, and a thirty-third
        // run interleaved the same way
        // leaves the run named least
        // recently to name its lowest free
        // seat by the word search over its
        // run and still names every seat.
        // One row past the shortest run's
        // end, named while the other
        // thirty-two still stand
        // interleaved and its run stands
        // evicted behind them, misses by
        // the word search over its taken
        // whole run. Runs standing two
        // to sixty five wide name their ends
        // by the gallop over the run whole,
        // at the sorted seats' head and tail
        // alike, and the walk writes the
        // roster order seats in place whole
        // behind a walk standing whole and
        // part written behind a miss.
        let model = DemoModel::demo();
        let archived = model
            .chats()
            .iter()
            .find(|chat| chat.id == ChatId(6))
            .expect("the picked demo chat stands")
            .clone();
        assert!(archived.archived, "the demo chat stands archived");
        let assemble = |chats: Vec<Chat>| {
            DemoModel::from_parts(
                chats,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                model.settings.clone(),
                BTreeMap::new(),
                model.now_minutes(),
            )
        };
        let make = |id: u32, standing_archived: bool| {
            let mut chat = archived.clone();
            chat.id = ChatId(id);
            chat.archived = standing_archived;
            chat
        };
        let roster = |legs: &[(u32, bool, usize)]| {
            let mut chats = Vec::new();
            let widest = legs.iter().map(|leg| leg.2).max().unwrap_or(0);
            for round in 0..widest {
                for leg in legs {
                    if round < leg.2 {
                        chats.push(make(leg.0, leg.1));
                    }
                }
            }
            chats
        };
        let sorted = |legs: &[(u32, bool, usize)]| {
            let mut seats = Vec::new();
            for leg in legs {
                seats.extend(vec![(ChatId(leg.0), true, leg.1); leg.2]);
            }
            seats.sort();
            seats
        };
        let eight: Vec<(u32, bool, usize)> = (0..8)
            .map(|run| (100 + run, run % 2 == 0, 65 + run as usize * 10))
            .collect();
        assert!(
            tally_seats_stand_reordered(&sorted(&eight), None, &assemble(roster(&eight))),
            "the eight wide runs interleaved name their seats"
        );
        let mut nine = eight.clone();
        nine.push((108, true, 145));
        let chats = roster(&nine);
        let expected: Vec<(ChatId, bool, bool)> =
            chats.iter().map(tally_seat).collect();
        let mut seats = vec![(ChatId(999), false, false); chats.len()];
        assert!(
            tally_seats_stand_reordered(
                &sorted(&nine),
                Some(&mut seats),
                &assemble(chats)
            ),
            "the nine wide runs interleaved name their seats"
        );
        assert_eq!(
            seats, expected,
            "the walk writes the roster order seats in place whole"
        );
        let mut past = nine.clone();
        past[0].2 += 1;
        past[8].2 -= 1;
        assert!(
            !tally_seats_stand_reordered(&sorted(&nine), None, &assemble(roster(&past))),
            "one row past its run misses behind the other eight"
        );
        let sixteen: Vec<(u32, bool, usize)> = (0..16)
            .map(|run| (100 + run, run % 2 == 0, 65 + run as usize * 10))
            .collect();
        assert!(
            tally_seats_stand_reordered(
                &sorted(&sixteen),
                None,
                &assemble(roster(&sixteen))
            ),
            "the sixteen wide runs interleaved name their seats behind the other fifteen"
        );
        let mut seventeen = sixteen.clone();
        seventeen.push((116, true, 225));
        assert!(
            tally_seats_stand_reordered(
                &sorted(&seventeen),
                None,
                &assemble(roster(&seventeen))
            ),
            "the seventeen wide runs interleaved name their seats within the thirty-two"
        );
        let mut past_seventeen = seventeen.clone();
        past_seventeen[0].2 += 1;
        past_seventeen[16].2 -= 1;
        assert!(
            !tally_seats_stand_reordered(
                &sorted(&seventeen),
                None,
                &assemble(roster(&past_seventeen))
            ),
            "one row past its run misses behind the other sixteen"
        );
        let thirty_two: Vec<(u32, bool, usize)> = (0..32)
            .map(|run| (100 + run, run % 2 == 0, 65 + run as usize * 10))
            .collect();
        assert!(
            tally_seats_stand_reordered(
                &sorted(&thirty_two),
                None,
                &assemble(roster(&thirty_two))
            ),
            "the thirty-two wide runs interleaved name their seats behind the other thirty-one"
        );
        let mut thirty_three = thirty_two.clone();
        thirty_three.push((132, true, 385));
        assert!(
            tally_seats_stand_reordered(
                &sorted(&thirty_three),
                None,
                &assemble(roster(&thirty_three))
            ),
            "the thirty-three wide runs interleaved name their seats past the evicted runs"
        );
        let mut past_thirty_three = thirty_three.clone();
        past_thirty_three[0].2 += 1;
        past_thirty_three[32].2 -= 1;
        assert!(
            !tally_seats_stand_reordered(
                &sorted(&thirty_three),
                None,
                &assemble(roster(&past_thirty_three))
            ),
            "one row past its run misses behind the other thirty-two"
        );
        let widths: Vec<(u32, bool, usize)> = [2usize, 3, 4, 5, 8, 9, 16, 17, 64, 65]
            .iter()
            .enumerate()
            .map(|(run, width)| (200 + run as u32, run % 2 == 0, *width))
            .collect();
        assert!(
            tally_seats_stand_reordered(&sorted(&widths), None, &assemble(roster(&widths))),
            "the gallop names each run's end whole"
        );
        let mut past_widths = widths.clone();
        past_widths[0].2 += 1;
        past_widths[9].2 -= 1;
        assert!(
            !tally_seats_stand_reordered(
                &sorted(&widths),
                None,
                &assemble(roster(&past_widths))
            ),
            "one row past the narrow run misses behind the gallop"
        );
        let standing = vec![
            (ChatId(6), true, true),
            (ChatId(7), true, false),
            (ChatId(8), true, false),
        ];
        let mut seats = vec![(ChatId(999), false, false); 3];
        assert!(
            !tally_seats_stand_reordered(
                &standing,
                Some(&mut seats),
                &assemble(vec![make(7, false), make(6, false), make(8, false)])
            ),
            "a seat no standing seat names misses"
        );
        assert_eq!(
            seats,
            vec![
                (ChatId(7), true, false),
                (ChatId(6), true, false),
                (ChatId(999), false, false)
            ],
            "the miss leaves the roster order seats part written"
        );
    }

    #[test]
    fn reordered_seats_evict_the_least_recently_named_run_by_tick() {
        // Thirty-two duplicate runs named
        // first in reverse seat order
        // insert at their sorted places
        // behind the runs standing, and
        // the run named first named again
        // late stands its tick at that
        // row, so a thirty-third run
        // sorting ahead of them all
        // evicts the run named least
        // recently behind it instead.
        // That run gallops back in behind
        // the next least recently named
        // leaving, that one gallops back
        // the same way, and the runs
        // named again late still hit
        // standing through the inserts,
        // single seats between duplicate
        // rows leaving the standing runs
        // naming their seats behind them,
        // every seat standing named one
        // for one behind the fill. A run
        // standing taken whole named
        // behind every other standing run
        // leaves behind the next insert
        // and misses the same way by the
        // gallop and the word search over
        // its taken whole run.
        let model = DemoModel::demo();
        let archived = model
            .chats()
            .iter()
            .find(|chat| chat.id == ChatId(6))
            .expect("the picked demo chat stands")
            .clone();
        assert!(archived.archived, "the demo chat stands archived");
        let assemble = |chats: Vec<Chat>| {
            DemoModel::from_parts(
                chats,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                model.settings.clone(),
                BTreeMap::new(),
                model.now_minutes(),
            )
        };
        let make = |id: u32| {
            let mut chat = archived.clone();
            chat.id = ChatId(id);
            chat.archived = false;
            chat
        };
        let sorted = |legs: &[(u32, bool, usize)]| {
            let mut seats = Vec::new();
            for leg in legs {
                seats.extend(vec![(ChatId(leg.0), true, leg.1); leg.2]);
            }
            seats.sort();
            seats
        };
        let chats = |ids: &[u32]| ids.iter().map(|id| make(*id)).collect::<Vec<Chat>>();
        let mut ids: Vec<u32> = (100..=131).rev().collect();
        ids.extend([131, 99, 130, 129, 131, 99, 130]);
        ids.extend(200..=209);
        let mut counts = [0usize; 33];
        for id in &ids {
            if (99..=131).contains(id) {
                counts[(id - 99) as usize] += 1;
            }
        }
        for _ in 0..5 {
            for id in 99..=131 {
                if counts[(id - 99) as usize] < 5 {
                    ids.push(id);
                    counts[(id - 99) as usize] += 1;
                }
            }
        }
        let mut legs: Vec<(u32, bool, usize)> =
            (99..=131).map(|id| (id, false, 5)).collect();
        legs.extend((200..=209).map(|id| (id, false, 1)));
        assert!(
            tally_seats_stand_reordered(&sorted(&legs), None, &assemble(chats(&ids))),
            "the run named again late stands through the thirty-third insert"
        );
        let mut past: Vec<u32> = (100..=131).rev().collect();
        past.extend([131, 99, 130]);
        past.extend((99..=131).filter(|id| *id != 129 && *id != 130));
        past.extend([129, 130]);
        let mut legs: Vec<(u32, bool, usize)> = (99..=131)
            .map(|id| {
                let named = past.iter().filter(|standing| **standing == id).count();
                (id, false, named)
            })
            .collect();
        legs[0].2 += 1;
        legs[31].2 -= 1;
        assert!(
            !tally_seats_stand_reordered(&sorted(&legs), None, &assemble(chats(&past))),
            "the evicted taken whole run misses behind the gallop"
        );
    }

    #[test]
    fn reordered_seats_insert_fresh_runs_at_the_index_head_middle_and_tail() {
        // Thirty-two duplicate runs named
        // first from the middle out insert
        // their slot names at the head and
        // the tail of the sorted index
        // behind the runs standing, the run
        // named at the head named again
        // late standing its tick at that
        // row, and fresh runs then insert
        // at the head, the middle and the
        // tail of the index behind a full
        // thirty-two, each evicting the run
        // named least recently and reusing
        // its slot, that run galloping back
        // in on its next naming with its
        // taken prefix standing whole, every
        // seat standing named one for one
        // behind the fill and one row past
        // the tail run still missing.
        let model = DemoModel::demo();
        let archived = model
            .chats()
            .iter()
            .find(|chat| chat.id == ChatId(6))
            .expect("the picked demo chat stands")
            .clone();
        assert!(archived.archived, "the demo chat stands archived");
        let assemble = |chats: Vec<Chat>| {
            DemoModel::from_parts(
                chats,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                model.settings.clone(),
                BTreeMap::new(),
                model.now_minutes(),
            )
        };
        let make = |id: u32| {
            let mut chat = archived.clone();
            chat.id = ChatId(id);
            chat.archived = false;
            chat
        };
        let sorted = |legs: &[(u32, bool, usize)]| {
            let mut seats = Vec::new();
            for leg in legs {
                seats.extend(vec![(ChatId(leg.0), true, leg.1); leg.2]);
            }
            seats.sort();
            seats
        };
        let chats = |ids: &[u32]| ids.iter().map(|id| make(*id)).collect::<Vec<Chat>>();
        let standing: Vec<u32> = (0..32).map(|run| 200 + run * 2).collect();
        let mut ids = vec![232];
        ids.extend((0..16).rev().map(|run| 200 + run * 2));
        ids.extend((17..32).map(|run| 200 + run * 2));
        ids.extend([200, 199, 232, 231, 263, 200, 199, 231, 263]);
        let mut all = standing.clone();
        all.extend([199, 231, 263]);
        for _ in 0..6 {
            for id in &all {
                if ids.iter().filter(|named| *named == id).count() < 6 {
                    ids.push(*id);
                }
            }
        }
        let legs: Vec<(u32, bool, usize)> =
            all.iter().map(|id| (*id, false, 6)).collect();
        assert!(
            tally_seats_stand_reordered(&sorted(&legs), None, &assemble(chats(&ids))),
            "the fresh runs at the head, middle and tail name their seats"
        );
        let mut past = legs.clone();
        past[32].2 += 1;
        past[34].2 -= 1;
        assert!(
            !tally_seats_stand_reordered(&sorted(&past), None, &assemble(chats(&ids))),
            "one row past the tail run misses behind the index inserts"
        );
    }

    #[test]
    fn standing_tally_never_answers_off_part_written_seats() {
        // The reordered walk writes the roster
        // order seats in place as it names each
        // row, so a walk missing behind no
        // selection leaves them part written
        // naming a roster no standing seat
        // names. The seats standing leg cleared
        // ahead of that walk keeps the row for
        // row read answering nothing off them:
        // the roster they name whole resolves
        // its tally fresh instead of sharing
        // the standing tally, while the sorted
        // seats standing whole behind the miss
        // still share for the roster standing
        // again in another order.
        let model = DemoModel::demo();
        let archived = model
            .chats()
            .iter()
            .find(|chat| chat.id == ChatId(6))
            .expect("the picked demo chat stands")
            .clone();
        assert!(archived.archived, "the demo chat stands archived");
        let assemble = |chats: Vec<Chat>| {
            DemoModel::from_parts(
                chats,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                model.settings.clone(),
                BTreeMap::new(),
                model.now_minutes(),
            )
        };
        let make = |id: u32, standing_archived: bool| {
            let mut chat = archived.clone();
            chat.id = ChatId(id);
            chat.archived = standing_archived;
            chat
        };
        let standing = || vec![make(6, true), make(7, false), make(8, false)];
        let part_written = || vec![make(7, false), make(6, false), make(8, false)];
        let mut selection = ChatSelection::new();
        selection.toggle(ChatId(6));
        let state = ChatListState::new();
        crate::r#virtual::next_paint_generation();
        let first = state.registry_chip_words(
            &assemble(standing()),
            Locale::En,
            Some(&selection),
            false,
        );
        assert!(first.all_archived, "the one picked chat stands archived");
        crate::r#virtual::next_paint_generation();
        let missed = state.registry_chip_words(&assemble(part_written()), Locale::En, None, false);
        assert!(!missed.all_archived, "no selection, no tally");
        crate::r#virtual::next_paint_generation();
        let back = state.registry_chip_words(
            &assemble(standing()),
            Locale::En,
            Some(&selection),
            false,
        );
        assert!(back.all_archived, "the sorted seats share behind the miss");
        crate::r#virtual::next_paint_generation();
        let missed = state.registry_chip_words(&assemble(part_written()), Locale::En, None, false);
        assert!(!missed.all_archived, "no selection, no tally again");
        crate::r#virtual::next_paint_generation();
        let trapped = state.registry_chip_words(
            &assemble(part_written()),
            Locale::En,
            Some(&selection),
            false,
        );
        assert!(
            !trapped.all_archived,
            "the part written seats answer no tally whole"
        );
        crate::r#virtual::next_paint_generation();
        let back = state.registry_chip_words(
            &assemble(standing()),
            Locale::En,
            Some(&selection),
            false,
        );
        assert!(back.all_archived, "the standing roster resolves whole again");
    }

    #[test]
    fn frame_legs_resolve_once_across_the_phases() {
        // Behind no paint the first registry read
        // resolves the counts, the all-archived
        // tally and the label name in the one pass
        // and stamps them for the generation: a
        // later rebuild of the same generation takes
        // them whole, a roster move minting a fresh
        // stamp resolves fresh counts behind it in
        // the same generation, and a pick move
        // settles the tally by its one toggled pick
        // while the counts stand whole.
        let mut model = DemoModel::demo();
        model.set_label_filter(Some("demo-label-work".to_owned()));
        assert!(model.set_archived(ChatId(2), true));
        let mut selection = ChatSelection::new();
        selection.toggle(ChatId(2));
        let state = ChatListState::new();
        crate::r#virtual::next_paint_generation();
        let registered = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert!(registered.all_archived, "the one picked chat stands archived");
        assert_eq!(registered.label_chip.as_ref().map(|name| &**name), Some("Work"));
        assert!(model.set_archived(ChatId(3), true));
        let cached = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert_eq!(cached.counts(), chip_counts(&model), "the fresh stamp resolves fresh");
        assert_eq!(cached.archived_count(), model.archived_count());
        selection.toggle(ChatId(1));
        let picked = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert!(!picked.all_archived, "an unarchived pick settles the tally");
        // The pick move settled the tally by its
        // one toggled pick behind the stamp: the
        // counts standing beside the chats answer
        // whole, never a counts pass again for a
        // tally alone.
        assert_eq!(picked.counts(), cached.counts(), "the standing counts stand");
        assert_eq!(picked.archived_count(), cached.archived_count());
        let unpicked = state.registry_chip_words(&model, Locale::En, None, false);
        assert!(!unpicked.all_archived, "no selection, no tally");
        assert_eq!(unpicked.counts(), cached.counts());
        let repicked = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert!(!repicked.all_archived, "the tally settles direct again");
        assert_eq!(repicked.counts(), cached.counts());
        crate::r#virtual::next_paint_generation();
        let fresh = state.registry_chip_words(&model, Locale::En, Some(&selection), false);
        assert_eq!(fresh.counts(), chip_counts(&model));
        assert_eq!(fresh.archived_count(), model.archived_count());
        // The empty link resolves once across the
        // phases: the painted answer registers
        // whole behind it whatever loading leg the
        // registry names, and behind no paint the
        // first registry read stamps it for the
        // rebuilds of its generation.
        assert!(model.set_chat_label("demo-label-work", ChatId(1), false));
        assert!(model.set_chat_label("demo-label-work", ChatId(2), false));
        crate::r#virtual::next_paint_generation();
        let (kind, link) = state.paint_empty(&model, Locale::En, false, true);
        assert_eq!(kind, EmptyKind::Label("Work".to_owned()));
        assert_eq!(link.clone().map(|(_, action)| action), Some(ChatListAction::ClearLabelFilter));
        assert_eq!(
            state.registry_empty_link(&model, Locale::En, true),
            link,
            "the painted link registers whole"
        );
        let direct = ChatListState::new();
        crate::r#virtual::next_paint_generation();
        assert_eq!(direct.registry_empty_link(&model, Locale::En, false), link);
        model.set_label_filter(None);
        assert_eq!(
            direct.registry_empty_link(&model, Locale::En, false),
            None,
            "a leg move resolves fresh"
        );
    }

    #[test]
    fn empty_link_names_its_cause_and_stands_only_while_empty() {
        // The painted link, its registry label and its
        // keyboard pick are one rule: a dead search clears,
        // a named filter and a label return to All their
        // own way, and no link stands while rows paint or
        // in the Archived destination.
        let mut model = DemoModel::demo();
        assert_eq!(empty_link(&model, Locale::En, false), None, "rows stand");
        model.set_search_query("no such text");
        assert_eq!(
            empty_link(&model, Locale::En, false),
            Some(("Clear search".to_owned(), ChatListAction::ClearSearch))
        );
        assert_eq!(
            empty_link_label(&model, Locale::En, false),
            Some("Clear search"),
            "the borrowed empty label stands the painted link"
        );
        model.clear_search();
        // The demo favorites stand down, so the named
        // filter is the empty cause.
        assert!(model.toggle_favorite(ChatId(1)));
        assert!(model.toggle_favorite(ChatId(3)));
        model.set_filter(ChatFilter::Favorites);
        assert_eq!(
            empty_link(&model, Locale::En, false).map(|(_, action)| action),
            Some(ChatListAction::SelectFilter(ChatFilter::All))
        );
        model.set_filter(ChatFilter::All);
        // The Work label keeps no chat, so its filter is
        // the empty cause.
        assert!(model.set_chat_label("demo-label-work", ChatId(1), false));
        assert!(model.set_chat_label("demo-label-work", ChatId(2), false));
        model.set_label_filter(Some("demo-label-work".to_owned()));
        assert_eq!(
            empty_link(&model, Locale::En, false).map(|(_, action)| action),
            Some(ChatListAction::ClearLabelFilter)
        );
        model.set_label_filter(None);
        model.set_filter(ChatFilter::Archived);
        assert_eq!(empty_link(&model, Locale::En, false), None, "Archived paints no link");
        // While the roster loads the spinner paints no
        // link, so none registers or answers, whatever
        // the empty cause underneath it.
        model.set_filter(ChatFilter::All);
        model.set_search_query("no such text");
        assert_eq!(empty_link(&model, Locale::En, true), None, "loading paints no link");
    }

    #[test]
    fn empty_kind_names_its_cause() {
        let mut model = DemoModel::demo();
        model.set_search_query("no such text");
        assert_eq!(empty_kind(&model), EmptyKind::Search("no such text".to_owned()));
        model.clear_search();
        model.set_filter(ChatFilter::Archived);
        assert_eq!(empty_kind(&model), EmptyKind::Archived);
        // A narrowing over Archived names itself, not the
        // destination: the demo archived chat still stands
        // behind the query, so "No archived chats" would
        // lie and no pill or chip in the destination
        // header could clear the query. The empty link is
        // the way out.
        model.set_search_query("no such text");
        assert!(model.visible_chats().is_empty());
        assert_eq!(empty_kind(&model), EmptyKind::Search("no such text".to_owned()));
        assert_eq!(
            empty_link(&model, Locale::En, false),
            Some(("Clear search".to_owned(), ChatListAction::ClearSearch))
        );
        model.clear_search();
        // A label narrowing Archived names itself the
        // same way, with the label link as its way out.
        model.set_label_filter(Some("demo-label-work".to_owned()));
        assert!(model.visible_chats().is_empty());
        assert_eq!(empty_kind(&model), EmptyKind::Label("Work".to_owned()));
        assert_eq!(
            empty_link(&model, Locale::En, false).map(|(_, action)| action),
            Some(ChatListAction::ClearLabelFilter)
        );
        model.set_label_filter(None);
        model.set_filter(ChatFilter::Favorites);
        assert_eq!(empty_kind(&model), EmptyKind::Filter(ChatFilter::Favorites));
    }

    #[test]
    fn empty_illustration_names_its_cause() {
        // The egui pictogram rule: each cause paints its
        // own existing raster artwork at the egui display
        // size, a label filter the label artwork, and no
        // two causes share an asset by accident.
        let cases = [
            (EmptyKind::Roster, (168.0, 150.0)),
            (EmptyKind::Search("x".to_owned()), (168.0, 164.0)),
            (EmptyKind::Filter(ChatFilter::All), (168.0, 150.0)),
            (EmptyKind::Filter(ChatFilter::Unread), (168.0, 150.0)),
            (EmptyKind::Filter(ChatFilter::Favorites), (168.0, 163.0)),
            (EmptyKind::Filter(ChatFilter::Groups), (168.0, 141.0)),
            (EmptyKind::Label("Work".to_owned()), (168.0, 155.0)),
            (EmptyKind::Archived, (168.0, 155.0)),
        ];
        for (kind, size) in &cases {
            let (bytes, width, height) = empty_illustration(kind);
            assert_eq!((width, height), *size, "{kind:?}");
            assert_eq!(&bytes[..4], b"\x89PNG", "{kind:?} paints the raster asset");
        }
        // Distinct causes, distinct artwork: the label
        // seat is not the archive seat at the same size.
        assert_ne!(
            empty_illustration(&EmptyKind::Label("Work".to_owned())).0,
            empty_illustration(&EmptyKind::Archived).0
        );
        assert_ne!(
            empty_illustration(&EmptyKind::Roster).0,
            empty_illustration(&EmptyKind::Search("x".to_owned())).0
        );
        // The fit rule: whole at the native panel width,
        // scaled by aspect inside a narrow one, never
        // wider than the panel less its reserve.
        assert_eq!(empty_illustration_size(&EmptyKind::Roster, 440.0), (168.0, 150.0));
        let (width, height) = empty_illustration_size(&EmptyKind::Roster, 200.0);
        assert_eq!(width, 168.0);
        assert_eq!(height, 150.0);
        let (width, height) = empty_illustration_size(&EmptyKind::Roster, 132.0);
        assert_eq!(width, 100.0);
        assert!((height - 150.0 * 100.0 / 168.0).abs() < 0.001);
    }

    #[test]
    fn empty_copy_names_its_cause_in_english() {
        // The catalog copy per cause: a dead search
        // names the query with no filter caption, the
        // plain list keeps its caption, and a named
        // filter, a label and Archived name themselves.
        assert_eq!(
            empty_copy(&EmptyKind::Roster, Locale::En),
            ("No chats yet. Start a new one.".to_owned(), None)
        );
        assert_eq!(
            empty_copy(&EmptyKind::Search("emma".to_owned()), Locale::En),
            ("No results \u{201c}emma\u{201d}".to_owned(), None)
        );
        assert_eq!(
            empty_copy(&EmptyKind::Filter(ChatFilter::All), Locale::En),
            (
                "No chats match this filter.".to_owned(),
                Some("Try a different search or filter.")
            )
        );
        assert_eq!(
            empty_copy(&EmptyKind::Filter(ChatFilter::Unread), Locale::En),
            ("No chats in Unread".to_owned(), None)
        );
        assert_eq!(
            empty_copy(&EmptyKind::Filter(ChatFilter::Favorites), Locale::En),
            ("No chats in Favorites".to_owned(), None)
        );
        assert_eq!(
            empty_copy(&EmptyKind::Label("Work".to_owned()), Locale::En),
            ("No chats in Work".to_owned(), None)
        );
        assert_eq!(
            empty_copy(&EmptyKind::Archived, Locale::En),
            ("No archived chats".to_owned(), None)
        );
    }

    #[test]
    fn loading_stands_only_over_an_unlanded_roster() {
        // The egui syncing gate: a sync in flight over
        // no landed chat is loading, never the empty
        // state; a landed roster under the same sync is
        // its rows or its empty cause, and a settled
        // empty roster is empty, never a spinner.
        let loading = Some(ChatListLoading { now_ms: 0, animated: true });
        let mut model = DemoModel::demo();
        assert!(!loading_stands(loading, &model), "rows landed");
        assert!(!loading_stands(None, &model), "settled");
        // Empty the roster through the model's own
        // delete door, then the gate turns on the sync
        // alone, search or no search.
        let ids: Vec<ChatId> = model.chats().iter().map(|chat| chat.id).collect();
        for id in ids {
            model.delete_chat(id);
        }
        assert!(model.chats().is_empty());
        assert!(loading_stands(loading, &model), "syncing, nothing landed");
        assert!(!loading_stands(None, &model), "settled empty is empty");
        model.set_search_query("emma");
        assert!(loading_stands(loading, &model), "a search waits for the roster too");
    }

    #[test]
    fn row_meta_glyphs_and_badge_wear_the_native_tokens() {
        // The egui row measures whole: the unread pill at
        // the badge family's 20 pt height and minimum
        // width, the muted bell and the delivery ticks at
        // the icon grid's 16 pt row step, the pin at its
        // 12 pt badge step.
        assert_eq!(BADGE_H, 20.0);
        assert_eq!(MUTE_BELL_SIZE, icons::SIZE_ROW);
        assert_eq!(TICK_GLYPH_SIZE, icons::SIZE_ROW);
        assert_eq!(PIN_GLYPH_SIZE, icons::SIZE_BADGE);
        let dark = Theme::dark();
        // Standing badge: the measured accent fill and its
        // on-accent ink; muted, the ui-kit grey derivation.
        assert_eq!(dark.colors.accent.hex, 0x21_c063);
        assert_eq!(dark.colors.bg_panel.hex, 0x16_1717);
        assert_eq!(dark.colors.bg_app.hex, 0x1d_1f1f);
        assert_eq!(dark.colors.bubble_out.hex, 0x14_4d37);
        assert_eq!(dark.colors.chip_active.hex, 0x10_3529);
        assert_eq!(
            unread_badge_colors(dark, false),
            (Color::opaque(0x21_c063), Color::opaque(0x0a_1014))
        );
        assert_eq!(
            unread_badge_colors(dark, true),
            (Color::opaque(0x61_a47d), Color::opaque(0x00_0000))
        );
        assert_eq!(
            unread_badge_colors(Theme::light(), true),
            (Color::opaque(0x4b_9e76), Color::opaque(0x00_0000))
        );
        // Ticks: read blue once read, faint before that, in
        // both schemes.
        assert_eq!(tick_ink(dark, true).hex, 0x53_bdeb);
        assert_eq!(tick_ink(dark, false), dark.colors.text_faint);
        assert_eq!(tick_ink(Theme::light(), true).hex, 0x00_7bfc);
        assert_eq!(tick_ink(Theme::light(), false), Theme::light().colors.text_faint);
        // The failed cancel mark wears danger in both
        // schemes, never the faint rung ink; the clock and
        // the settled ticks keep their rung inks whole.
        for theme in [dark, Theme::light()] {
            assert_eq!(row_tick_ink(theme, Icon::Cancel, false), theme.colors.danger);
            assert_eq!(row_tick_ink(theme, Icon::Schedule, false), theme.colors.text_faint);
            assert_eq!(row_tick_ink(theme, Icon::Done, false), theme.colors.text_faint);
            assert_eq!(row_tick_ink(theme, Icon::DoneAll, false), theme.colors.text_faint);
            assert_eq!(row_tick_ink(theme, Icon::DoneAll, true), theme.colors.tick_read);
        }
    }

    #[test]
    fn badge_and_time_labels() {
        // The egui count rule whole: exact below a
        // thousand, floored thousands and millions
        // above, on the badge, the chips and the
        // Archived entry alike.
        assert_eq!(count_label(1), "1");
        assert_eq!(count_label(99), "99");
        assert_eq!(count_label(100), "100");
        assert_eq!(count_label(999), "999");
        assert_eq!(count_label(1_000), "1K+");
        assert_eq!(count_label(2_075), "2K+");
        assert_eq!(count_label(2_400_000), "2M+");
        assert_eq!(archived_entry_label(2_075, Locale::En), "Archived, 2K+");
        let model = DemoModel::demo();
        assert_eq!(time_label(model.now_minutes(), model.now_minutes(), Locale::En), "18:42");
        assert_eq!(
            time_label(model.now_minutes() - 24 * 60, model.now_minutes(), Locale::En),
            "Yesterday"
        );
        // Two days back inside the week the weekday
        // stands, never the epoch day count the model's
        // day label painted: the demo roster's day-one
        // chat reads Friday under the day-three clock,
        // in both locales.
        assert_eq!(
            time_label(model.now_minutes() - 2 * 24 * 60, model.now_minutes(), Locale::En),
            "Friday"
        );
        assert_eq!(
            time_label(model.now_minutes() - 2 * 24 * 60, model.now_minutes(), Locale::Id),
            "Jumat"
        );
        // On a live-scale grid (2026-12-13 18:42 wall
        // minutes) the week's last weekday and the
        // calendar date beyond it: six days back is
        // Monday, seven is the date, and a stamp ahead
        // of the clock takes the date too.
        let now = 29_953_122;
        assert_eq!(time_label(now - 6 * 24 * 60, now, Locale::En), "Monday");
        assert_eq!(time_label(now - 7 * 24 * 60, now, Locale::En), "06/12/2026");
        assert_eq!(time_label(now + 24 * 60, now, Locale::En), "14/12/2026");
        assert!(time_label(i64::MAX, i64::MIN, Locale::En).contains('/'));
    }

    #[test]
    fn picked_wash_overlays_the_selected_fill() {
        for theme in [Theme::dark(), Theme::light()] {
            let colors = theme.colors;
            let (_, selected_fill) = row_washes(theme);
            assert_eq!(picked_wash(theme, false), colors.accent.mix(colors.bg_panel, 0.89));
            assert_eq!(picked_wash(theme, true), colors.accent.mix(selected_fill, 0.89));
            assert_ne!(
                picked_wash(theme, true),
                picked_wash(theme, false),
                "a picked open chat stays distinct from other picked rows"
            );
        }
    }

    #[test]
    fn snapshot_carries_the_avatar_kind_fact() {
        let model = DemoModel::demo();
        let rows = snapshot(&model, Locale::En, None, None, None);
        // Weekend Hikers and Family are the demo groups;
        // every other visible row is a direct chat, so the
        // facade paints the group glyph only where native
        // does.
        let groups: Vec<u32> = rows.iter().filter(|row| row.group).map(|row| row.id.0).collect();
        assert_eq!(groups, vec![2, 5]);
        // Only the labelled demo Meta AI fixture carries
        // the flag, so only its row wears the flower.
        let bots: Vec<u32> = rows.iter().filter(|row| row.meta_ai).map(|row| row.id.0).collect();
        assert_eq!(bots, vec![8]);
        // The bot row alone wears the verified badge in
        // the demo roster, the egui convert rule; no
        // direct or group row invents one.
        let badged: Vec<u32> = rows.iter().filter(|row| row.verified).map(|row| row.id.0).collect();
        assert_eq!(badged, vec![8]);
    }

    #[test]
    fn snapshot_carries_the_community_parent_line() {
        let model = DemoModel::demo();
        let rows = snapshot(&model, Locale::En, None, None, None);
        // Weekend Hikers stands in the Outdoor Club
        // community's joined subgroups, so its row alone
        // carries the parent line and the taller height;
        // Family is a group outside any community and
        // every direct row carries none.
        let parents: Vec<(u32, &str)> = rows
            .iter()
            .filter_map(|row| row.parent.as_ref().map(|parent| (row.id.0, parent.name.as_str())))
            .collect();
        assert_eq!(parents, vec![(2, "Outdoor Club")]);
        for row in rows.iter() {
            let want = if row.id.0 == 2 { PARENT_ROW_H } else { ROW_H };
            assert_eq!(row.height(false), want, "row {} height", row.id.0);
            // Below the native width the frozen phone
            // frame rests every row at the plain 82 pt
            // pitch with no community line over the
            // name, so the subgroup row stands plain
            // there too and only the desktop row keeps
            // the egui three-line height.
            assert_eq!(
                row.height(true),
                MOBILE_ROW_H,
                "row {} mobile height",
                row.id.0
            );
            assert!(
                !row.parent_line_paints(true),
                "row {} mobile parent line",
                row.id.0
            );
            assert_eq!(
                row.parent_line_paints(false),
                row.id.0 == 2,
                "row {} desktop parent line",
                row.id.0
            );
        }
        assert_eq!(PARENT_ROW_H, ROW_H + 17.0);
    }

    #[test]
    fn search_query_marks_title_and_preview_matches() {
        // The egui row highlight: case-folded, every
        // query word marked in text order on the title
        // and on the preview, nothing marked at rest.
        assert_eq!(highlight_ranges("Weekend Hikers", "hikers weekend"), vec![0..7, 8..14]);
        assert_eq!(highlight_ranges("Sofia Reyes: I found a shaded route.", "SHADED"), vec![23..29]);
        assert!(highlight_ranges("Weekend Hikers", "").is_empty());
        assert!(highlight_ranges("Weekend Hikers", "  ").is_empty());
        assert!(highlight_ranges("Weekend Hikers", "zzz").is_empty());
        // A query that surfaces a demo row by its
        // preview marks that preview, the row the
        // search pill narrowed to.
        let mut model = DemoModel::demo();
        model.set_search_query("shaded");
        let rows = snapshot(&model, Locale::En, None, None, None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, ChatId(2));
        assert_eq!(highlight_ranges(&rows[0].preview, model.search_query()), vec![23..29]);
        assert!(highlight_ranges(&rows[0].name, model.search_query()).is_empty());
    }

    #[test]
    fn washes_separate_in_both_schemes() {
        for theme in [Theme::dark(), Theme::light()] {
            let (hover, selected) = row_washes(theme);
            assert_ne!(hover, theme.colors.bg_panel, "hover leaves the panel");
            assert_ne!(hover, selected, "hover and selected differ");
        }
    }

    #[test]
    fn selected_wash_follows_the_ground_it_rests_on() {
        // Desktop dark keeps the measured rungs exactly:
        // the ground step reproduces the old panel-to-search
        // derivation, so the desktop list does not move.
        let dark = Theme::dark();
        let (hover, selected) = row_washes(dark);
        assert_eq!(hover.hex, 0x23_2424);
        assert_eq!(selected.hex, 0x2e_2f2f);
        assert_eq!(selected.hex, dark.colors.bg_search.hex);
        // The portrait shape moves the panel rung to the
        // mobile ground (the shell's panel theme), and the
        // washes step from that ground instead of naming
        // the desktop search rung: the selected row wears
        // the phone ground's own tinted step, not the
        // neutral desktop grey slab over it.
        let mut portrait = dark;
        portrait.colors.bg_panel = portrait.colors.bg_mobile_ground;
        let (hover, selected) = row_washes(portrait);
        assert_eq!(hover.hex, 0x19_1d21);
        assert_eq!(selected.hex, 0x24_282c);
        assert_ne!(selected, dark.colors.bg_search, "no desktop grey in portrait");
        // Light keeps the old derivation exactly in both
        // shapes, the white ground being the same either
        // way: hover halfway from the panel to the search
        // rung, selected on the measured search rung
        // itself, so the desktop list does not move.
        let light = Theme::light();
        let (hover, selected) = row_washes(light);
        assert_eq!(hover.hex, 0xf7_f8fa);
        assert_eq!(selected.hex, 0xf0_f2f5);
        assert_eq!(selected.hex, light.colors.bg_search.hex);
        let mut portrait = light;
        portrait.colors.bg_panel = portrait.colors.bg_mobile_ground;
        let (hover, selected) = row_washes(portrait);
        assert_eq!(hover.hex, 0xf7_f8fa);
        assert_eq!(selected.hex, 0xf0_f2f5);
    }

    #[test]
    fn avatar_photo_state_carries_loading_whole() {
        use crate::avatar::AvatarPhotoBytes;
        // The three states whole, and delivered bytes
        // winning over a stale loading flag: loading
        // never stands in for a landed picture, and a
        // fetch in flight never paints the default form.
        let bytes: crate::model::PhotoBytes = std::sync::Arc::from(&[0xff, 0xd8, 0xff][..]);
        assert!(matches!(avatar_photo_state(Some(&bytes), false), AvatarPhotoBytes::Photo(_)));
        assert!(matches!(avatar_photo_state(Some(&bytes), true), AvatarPhotoBytes::Photo(_)));
        assert!(matches!(avatar_photo_state(None, true), AvatarPhotoBytes::Loading));
        assert!(matches!(avatar_photo_state(None, false), AvatarPhotoBytes::Absent));
        // The snapshot carries the flag off the chat: a
        // demo chat with its fetch in flight and no
        // bytes yet snapshots as loading, and the plain
        // demo roster snapshots known-absent throughout.
        let model = DemoModel::demo();
        let mut chat = model.chat(ChatId(1)).expect("demo chat").clone();
        chat.photo = None;
        chat.photo_loading = true;
        let row = RowData::from_chat(&model, &chat, Locale::En, None, None, None);
        assert!(row.photo_loading);
        assert!(matches!(
            avatar_photo_state(row.photo.as_ref(), row.photo_loading),
            AvatarPhotoBytes::Loading
        ));
        let rows = snapshot(&model, Locale::En, None, None, None);
        assert!(rows.iter().all(|row| !row.photo_loading));
    }

    #[test]
    fn snapshot_parent_line_carries_loading_for_both_elements() {
        use crate::avatar::AvatarPhotoBytes;
        // The demo subgroup with its own fetch in flight:
        // the row snapshots loading for the group circle,
        // and the demo community carries no announcement
        // chat, so no community fetch is invented for the
        // square.
        let model = DemoModel::demo();
        let mut subgroup = model.chat(ChatId(2)).expect("demo subgroup").clone();
        subgroup.photo = None;
        subgroup.photo_loading = true;
        let row = RowData::from_chat(&model, &subgroup, Locale::En, None, None, None);
        let parent = row.parent.clone().expect("parent line stands");
        assert!(row.photo_loading);
        assert!(!parent.photo_loading);
        let (community, group) = parent_line_photo_states(&row, &parent);
        assert!(matches!(community, AvatarPhotoBytes::Absent));
        assert!(matches!(group, AvatarPhotoBytes::Loading));

        // A community whose announcement chat the roster
        // carries: its loading flag snapshots onto the
        // parent line, so both composite elements load in
        // their own shapes while both fetches stand.
        let mut model = DemoModel::demo();
        let community_id =
            model.create_community("Design Community", None).expect("community created");
        let subgroup_id = model
            .create_community_subgroup(community_id, "Studio Notes")
            .expect("subgroup created");
        let announcement_id =
            model.communities()[0].announcement_chat.expect("announcement chat stands");
        let mut announcement = model.chat(announcement_id).expect("announcement").clone();
        announcement.photo = None;
        announcement.photo_loading = true;
        let parent = parent_data("Design Community", Some(&announcement));
        assert!(parent.photo_loading);
        let rows = snapshot(&model, Locale::En, None, None, None);
        let mut row = rows
            .iter()
            .find(|row| row.id == subgroup_id)
            .expect("subgroup row stands")
            .clone();
        assert_eq!(
            row.parent.as_ref().map(|parent| parent.name.as_str()),
            Some("Design Community")
        );
        row.photo = None;
        row.photo_loading = true;
        let (community, group) = parent_line_photo_states(&row, &parent);
        assert!(matches!(community, AvatarPhotoBytes::Loading));
        assert!(matches!(group, AvatarPhotoBytes::Loading));

        // Delivered bytes win over a stale loading flag
        // on either element: a landed picture never
        // repaints as its loading shape.
        announcement.photo = Some(std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG));
        let parent = parent_data("Design Community", Some(&announcement));
        row.photo = Some(std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG));
        let (community, group) = parent_line_photo_states(&row, &parent);
        assert!(matches!(community, AvatarPhotoBytes::Photo(_)));
        assert!(matches!(group, AvatarPhotoBytes::Photo(_)));
    }

    #[test]
    fn filter_chip_strip_scrolls_with_the_chevron_desktop_only() {
        // One row scrolling sideways when the counted
        // chips outgrow the panel, never a clipped strip
        // stranding the Groups chip: at the native width
        // the chevron stands outside the strip at the
        // row's fixed right end, and below it no chevron
        // disc stands at all, the mobile construction,
        // so the next chip rests cut at the right edge
        // under the fade instead of a disc closing the
        // row behind the Groups chip.
        let source = include_str!(concat!("chat_list", ".rs"));
        let strip = source
            .split("fn filter_chips<")
            .nth(1)
            .and_then(|rest| rest.split("fn show_archived_entry").next())
            .expect("the filter chip row stands in this file");
        assert!(strip.contains(".id(\"chat-list-filter-chips\")"), "scroll seat named");
        assert!(strip.contains(".overflow_x_scroll()"), "the strip scrolls sideways");
        assert!(!strip.contains(".overflow_hidden()"), "no clipped strip");
        assert!(
            strip.contains("let mobile = theme.layout.chat_list < NATIVE_PANEL_W"),
            "the construction follows the panel width"
        );
        assert!(
            strip.contains("let fixed_chevron = (!mobile).then(|| {"),
            "the chevron disc stands on desktop alone"
        );
        assert!(
            !strip.contains("chips.push(fixed_chevron"),
            "no chevron disc rides the mobile strip"
        );
        let scroll_at = strip.find(".overflow_x_scroll()").expect("scroll stands");
        let chevron_at =
            strip.rfind(".children(fixed_chevron)").expect("the fixed chevron seat stands");
        assert!(scroll_at < chevron_at, "at the native width the chevron rides outside");
        // The strip closes with a trailing pad, so the
        // last chip scrolls whole clear of the right
        // edge, and below the native width a right edge
        // fade in the panel ground softens the chip
        // resting at that edge
        // instead of leaving it hard cut. The fade
        // stands only in the mobile construction: at
        // the native width the fixed chevron seat
        // paints no fade over the strip.
        assert!(
            strip.contains(".id(\"chat-list-filter-chips-end\")"),
            "the strip trailing pad stands"
        );
        assert!(
            strip.contains(".w(px(CHIP_STRIP_END_PAD))"),
            "the trailing pad stands at its pinned width"
        );
        assert_eq!(CHIP_STRIP_END_PAD, 24.0, "the strip trailing pad width");
        assert!(
            CHIP_STRIP_END_PAD >= CHIP_STRIP_FADE_W,
            "the pad clears the whole fade"
        );
        assert!(
            strip.contains(".children(mobile.then_some(fade))"),
            "the edge fade stands only below the native width"
        );
        assert_eq!(CHIP_STRIP_FADE_W, 24.0, "the mobile edge fade width");
        assert_eq!(
            CHIP_STRIP_FADE_ALPHAS,
            [32, 64, 96, 128, 160, 192, 224, 255],
            "the fade steps in and lands opaque at the edge"
        );
        // The chip measures its label plus twice the
        // native side padding with the ring inside that
        // seat: padding beside the ring is the seat less
        // the ring, on the counted chips and the label
        // chip alike, or every chip stands 2 pt wide and
        // the row outgrows the portrait strip.
        assert_eq!(CHIP_PAD_X, 12.0, "the native chip side seat");
        // Every chip form paints through the one
        // filter_chip seam, so the ring-inside-seat
        // padding stands once there and no form can
        // drift 2 pt wide on its own.
        assert_eq!(
            strip.matches("filter_chip(").count(),
            3,
            "counted, label and list chips share the seam"
        );
        // The chevron never rides the strip, fixed
        // beside it on desktop and absent on mobile, so
        // its landing queues no strip scroll; the label
        // chip behind the four reveals at its own seat.
        let state = ChatListState::new();
        let labels: Vec<SharedString> =
            ["All", "Unread 9", "Favorites", "Groups 2"].map(|label| SharedString::from(label)).into();
        assert_eq!(
            state.reveal_focused_chip(Some(FOCUS_FILTER_CHEVRON), 372.0, &labels),
            None,
            "the chevron queues no strip scroll"
        );
        let mut labelled = labels.clone();
        labelled.push("Work".into());
        assert_eq!(
            state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 372.0, &labelled),
            Some(4),
            "the label chip reveals behind the four"
        );
        assert_eq!(
            state.reveal_focused_chip(Some(FOCUS_LABEL_CHIP), 372.0, &labelled),
            None,
            "same landing"
        );
    }

    #[test]
    fn list_foot_rests_tight_above_the_in_flow_bottom_bar() {
        // The portrait bottom bar stands in flow under
        // the page, so the chip row keeps its height
        // and the row list shrinks into its seat above
        // the bar: the last chat row rests tight over
        // the bar at the scroll end instead of under
        // it, and no foot spacer counts the bar's
        // height a second time behind that row.
        let source = include_str!(concat!("chat_list", ".rs"));
        let chips = source
            .split("fn filter_chips<")
            .nth(1)
            .and_then(|rest| rest.split("fn show_archived_entry").next())
            .expect("the filter chip row stands in this file");
        // The outer row's own chain, not any inner chip's
        // flex_none: the row seat pairs flex_none with its
        // top pad and the strip child, in that order.
        let row_seat = ".flex_none()\n        // The mobile chip row seats 26 pt under the\n        // search pill, the frozen frame's measured\n        // gap, over the desktop row's tight seat.\n        // The 48 pt hit box stands taller than the\n        // painted pill, so the seat gives half the\n        // growth back above and the foot margin the\n        // other half below: the pill top and foot\n        // and everything under the row paint whole.\n        .pt(px(if mobile {\n            MOBILE_CHIP_TOP_GAP - chip_growth / 2.0\n        } else {\n            theme.spacing.s1_5\n        }))\n        .mb(px(-chip_growth / 2.0))";
        let seat_at = chips.find(row_seat).expect("the chip row never compresses");
        let strip_at =
            chips.find(".id(\"chat-list-filter-chips\")").expect("the chip strip stands");
        assert!(seat_at < strip_at, "the uncompressed seat wraps the strip");
        let rows = source
            .split("fn row_list<")
            .nth(1)
            .and_then(|rest| rest.split("fn row_description").next())
            .expect("the row list stands in this file");
        // The viewport chain whole: shrink floor, full
        // width, top pad and the bottom pad in one seat,
        // ahead of the scrolling list child it seats.
        let viewport = ".pb(px(if mobile { 0.0 } else { theme.spacing.s2 }))";
        let viewport_at = rows
            .find(viewport)
            .expect("the list viewport shrinks to its seat with its bottom pad");
        let list_at = rows.find("list(state.scroll.state()").expect("the row list stands");
        assert!(viewport_at < list_at, "the padded seat wraps the scrolling list");
        // The list syncs the rows alone: no spacer item
        // behind the last row and no inset in the
        // revision, or the in-flow bar's height counts
        // twice and blank room stands under that row.
        assert!(
            rows.contains("state.scroll.sync_keyed(count, \"chat-list-rows\", revision);"),
            "the rows alone sync, no spacer item"
        );
        assert!(!rows.contains("foot_inset"), "no foot spacer stands");
        assert!(!rows.contains("bottom_inset"), "no bottom inset parameter stands");
    }

    #[test]
    fn mobile_chat_row_keeps_the_measured_anatomy() {
        // Below the native panel width the row takes the
        // frozen Android frame's measures as the batch
        // 103 anatomy read them off the 0cf08f11
        // capture at pt = px / 2: the 82 pt pitch and
        // 51.5 pt avatar already land on the frame's
        // 82 pt and 52 pt, the text ink rested 3 pt
        // right of the frame's seat and the
        // title-to-preview ink gap 4 pt tight, over
        // the standing 16 pt right seat. The nominal
        // measures land each inside half a point of
        // the anatomy. At the native width every
        // desktop measure stands, in both schemes.
        assert_eq!(row_h(false), ROW_H);
        assert_eq!(row_h(true), 82.0);
        assert!((row_h(true) - 82.0).abs() < 0.5);
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(
                row_measures(theme),
                (ROW_H, theme.layout.avatar_list, TEXT_X, theme.spacing.s1_5)
            );
            assert_eq!(row_list_margins(theme), (0.0, 0.0));
            assert_eq!(
                avatar_left(theme),
                (TEXT_X - theme.layout.avatar_list) / 2.0,
                "the desktop avatar stands centred in its seat"
            );
            assert_eq!(snippet_top_margin(theme), 0.0);
            assert_eq!(preview_ink(theme), theme.colors.text_secondary);
            assert_eq!(unread_badge_colors(theme, false).0, theme.colors.badge_bg);
            let mut mobile = theme;
            mobile.layout.chat_list = 405.0;
            assert_eq!(row_measures(mobile), (82.0, 51.5, 76.5, 16.0));
            // The avatar holds its 12 pt left seat and
            // the text column stands at 76.5 pt: the
            // batch 103 anatomy rests the capture ink
            // at 80.5 pt against the frame's 77.5 pt
            // with the avatar closing at 64.5 pt
            // against 65 pt, so the gap past the
            // avatar stands 13 pt against the measured
            // 12.5 pt, and the preview pull lands the
            // ink gap near 9.5 pt against the frame's
            // 9.5 pt, up from the capture's 5.5 pt.
            let (_, avatar, text_x, pad_right) = row_measures(mobile);
            assert!((avatar - 52.0).abs() <= 0.5);
            assert_eq!(avatar_left(mobile), 12.0);
            assert_eq!(text_x - (avatar_left(mobile) + avatar), 13.0);
            assert!((text_x - (avatar_left(mobile) + avatar) - 12.5).abs() <= 0.5);
            assert_eq!(snippet_top_margin(mobile), -3.5);
            assert!((13.0 + snippet_top_margin(mobile) - 9.5).abs() < 0.5);
            // The list pulls out of the panel side pad
            // whole, left by the pad and right by the
            // pad and the panel border, so the seats
            // read from the panel edges: the batch 99
            // anatomy rested the avatar 29 pt in
            // against the frame's 12.75 pt, the time
            // 34.5 pt short of the right edge against
            // 18 pt and the badge 34 pt against 17 pt,
            // the pad counted twice. Past the pull
            // the avatar stands 13 pt in and the title
            // at 73 pt, the row's own border inside
            // the measured seats, the title now at
            // 80 pt past the wider avatar and gap, and
            // the time and badge close 17 pt short of
            // the edge, the right seat and that border.
            assert_eq!(row_list_margins(mobile), (-16.0, -17.0));
            let (row_ml, row_mr) = row_list_margins(mobile);
            assert_eq!(mobile.spacing.s4 + row_ml, 0.0);
            assert_eq!(mobile.spacing.s4 + 1.0 + row_mr, 0.0);
            assert_eq!(
                mobile.spacing.s4 + row_ml + 1.0 + avatar_left(mobile),
                13.0
            );
            assert_eq!(mobile.spacing.s4 + row_ml + 1.0 + text_x, 77.5);
            assert_eq!(pad_right + 1.0, 17.0);
        }
        // In mobile dark the preview wears the measured
        // grey and the unread badge the measured green;
        // light keeps its tokens and a custom secondary
        // or badge fill stands.
        let mut dark = Theme::dark();
        dark.layout.chat_list = 405.0;
        assert_eq!(preview_ink(dark).hex, 0x8e_9397);
        assert_eq!(unread_badge_colors(dark, false).0.hex, 0x5c_bd6c);
        assert_eq!(unread_green(dark, dark.colors.accent).hex, 0x5c_bd6c);
        let mut light = Theme::light();
        light.layout.chat_list = 405.0;
        assert_eq!(preview_ink(light), light.colors.text_secondary);
        assert_eq!(unread_badge_colors(light, false).0, light.colors.badge_bg);
        dark.colors.text_secondary = Color::opaque(0xa0_a0a0);
        dark.colors.badge_bg = Color::opaque(0x53_bdeb);
        assert_eq!(preview_ink(dark).hex, 0xa0_a0a0);
        assert_eq!(unread_badge_colors(dark, false).0.hex, 0x53_bdeb);
        // No divider paints between rows in either
        // construction, the frozen frame's plain ground:
        // the row painter carries no bottom border.
        let source = include_str!(concat!("chat_list", ".rs"));
        let row = source
            .split("fn chat_row<")
            .nth(1)
            .and_then(|rest| rest.split("fn avatar_photo_state").next())
            .expect("the row painter stands in this file");
        assert!(!row.contains("border_b"), "no row divider paints");
        assert!(row.contains("row.height(mobile_panel(theme))"));
        // The selected wash paints at the native width
        // alone: below it the open chat rests on the
        // plain ground the frozen frame paints, the
        // picked wash rides that ground, and the hover
        // wash collapses onto the row surface.
        assert!(row.contains("let selected_paint = row.selected && !mobile;"));
        assert!(row.contains(".when(selected_paint, |row| row.bg(selected_fill.gpui()))"));
        assert!(row.contains("picked_wash(theme, selected_paint)"));
        assert!(row.contains("let hover = if mobile { surface } else { hover };"));
        // The avatar seat and the preview pull ride
        // their seams alone: the seat pads to the
        // avatar's left measure instead of centring
        // it in the wider text column, the check disc
        // follows the avatar centre off that seat,
        // and the snippet line carries the pull as
        // its top margin, zero at the native width.
        let avatar_painter = source
            .split("fn avatar(theme: Theme")
            .nth(1)
            .and_then(|rest| rest.split("fn time_cluster").next())
            .expect("the avatar painter stands in this file");
        assert!(avatar_painter.contains(".pl(px(avatar_left(theme)))"));
        assert!(!avatar_painter.contains("justify_center().child(mark)"));
        assert!(avatar_painter
            .contains(".left(px(avatar_left(theme) + avatar_size / 2.0 + 4.0))"));
        let snippet = source
            .split("fn snippet_line<")
            .nth(1)
            .and_then(|rest| rest.split("fn preview_text").next())
            .expect("the snippet painter stands in this file");
        assert!(snippet.contains(".mt(px(snippet_top_margin(theme)))"));
        // The pull rides the row list alone: the
        // painter reads the margins seam and stands
        // at the panel measure below the native
        // width, while the panel keeps its side pad
        // whole for the header, search pill, chips
        // and Archived entry seats above, whose
        // measured absolute seats do not move.
        let list = source
            .split("fn row_list<")
            .nth(1)
            .and_then(|rest| rest.split("fn row_description").next())
            .expect("the row list painter stands in this file");
        assert!(list.contains("let (row_ml, row_mr) = row_list_margins(theme);"));
        assert!(list.contains(".ml(px(row_ml))"));
        assert!(list.contains(".mr(px(row_mr))"));
        assert!(list.contains(".when(mobile, |list| list.w(px(theme.layout.chat_list)))"));
        // The one panel pad in the painters above
        // the tests: this pin's own literal is the
        // second match in the file.
        assert_eq!(
            source.matches(".px(px(theme.spacing.s4))").count(),
            2,
            "the panel side pad stands whole"
        );
    }

    #[test]
    fn row_title_ellipsizes_on_one_line() {
        // A long group or chat title never wraps to a
        // second line in the row: the title seat carries
        // the one-line ellipsis pattern whole, and the
        // verified badge still stands past the title ink.
        let source = include_str!(concat!("chat_list", ".rs"));
        let line = source
            .split("fn title_line(")
            .nth(1)
            .and_then(|rest| rest.split("fn snippet_line").next())
            .expect("the row title line stands in this file");
        let nowrap_at = line.find(".whitespace_nowrap()").expect("the title never wraps");
        let title_at = line
            .find(".child(highlighted_text(theme, &row.name, query))")
            .expect("the title text stands");
        assert!(nowrap_at < title_at, "nowrap stands on the title seat");
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            compact.contains(".min_w(px(0.0)).overflow_hidden().truncate().whitespace_nowrap()"),
            "the title seat carries the one-line ellipsis pattern whole"
        );
    }
}
