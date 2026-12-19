//! Stateless GPUI slicing of the WhatsApp native conversation pane.
//!
//! The caller entity owns everything long-lived: the model, the
//! [`ListState`], typing presence, and whether the scroll-to-bottom
//! pill shows. This module only turns that state into a fresh element
//! tree per frame and reports intent back through one generic
//! callback, the same contract as `primitives`.
//!
//! Rows are an owned snapshot ([`build_rows`]) because GPUI's `list`
//! callback is `'static`: it cannot borrow the model. The caller
//! rebuilds the snapshot when messages change and keeps `ListState`
//! in sync with the row count, per the GPUI lists guide
//! (`docs.rs/gpui-ce`, `lists_and_scrolling`): `reset` for a whole
//! new conversation, `splice` for inserted/removed rows,
//! `remeasure_items` when an existing row changes height (a reaction
//! landing, media resolving). [`new_list_state`] anchors the list to
//! the bottom with `FollowMode::Tail`, the chat-log configuration:
//! newest stays in view until the user scrolls up, and following
//! resumes when they scroll back to the end.
//!
//! Metrics port the settled egui stream, not new inventions: header
//! 64 with a 40 avatar, bubble radius 12 capped at 0.72 of the
//! stream and 620 wide at most (a channel post takes its column
//! up to 760), 8 pt bubble padding, the egui side margin (10 pt
//! under a 480 pt pane, else 5.5 percent clamped into 14..=72),
//! run spacing after each bubble (12 closing a sender run or
//! under a reaction pill, 2 inside one), the reaction pill
//! itself 18 pt straddling the bubble's bottom edge half
//! and half, system chips at 8 pt corners, scroll pill a
//! 46 pt circle. Consecutive photos and videos from one
//! sender collapse into the album grid card, a carried link
//! preview paints its embed card above the body, and official
//! notices paint their own rows, all the egui stream's shapes.
//! Colors come only from [`Theme`], so light and dark are the same
//! tree painted with the other table, except the group sender-name
//! palette, which ports the egui identity colors whole.
//!
//! Body and caption text paints through `rich_text`: the
//! WhatsApp markers, mentions and links of the egui bubble,
//! with a link tap reported as [`ConversationAction::OpenLink`]
//! for the owner to allowlist and open. A text body in a
//! Meta AI chat carrying formulas paints through `latex`
//! instead, the egui gate whole.
//!
//! Icons paint through the `icons` facade, core strings resolve
//! through `i18n` for the pane's locale, and interactive nodes
//! carry `a11y` roles and labels. Known approximations, stated
//! plainly: a photo
//! bubble paints the bytes the message itself carries
//! ([`Message::media_bytes`]: the wire thumbnail, upgraded
//! to full pixels when the fetch lands) cover-cropped into
//! the tile, and stands as a labelled tile until then,
//! never a fake photo; a location bubble paints its map
//! snapshot the same way; a document body is the egui
//! card whole, its embedded preview banner over the
//! file row with the honest size and page sub-line and
//! the received file's download chip; the link embed card
//! stands on the fixed 360 pt measure the other rich cards use
//! instead of the egui natural text width. All of it is
//! UNVERIFIED against a native screenshot pair.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    canvas, div, img, list, point, prelude::*, px, AnyElement, Bounds, Context, Div, FollowMode,
    FontWeight, HighlightStyle, ImageSource, ListAlignment, ListState, MouseButton, ObjectFit,
    PathBuilder, Pixels, Role, Stateful, StyledImage, StyledText,
};

use crate::a11y;
use crate::business::label_tag_pill;
use crate::i18n::{self, Locale};
use crate::icons::{self, Icon};
use crate::latex;
use crate::model::{
    civil_from_wall_minutes, format_clock, format_day_label, voice_duration_label, Chat, ChatKind,
    EventMessage, EventRsvp, Message, MessageId, MessageKind, MessageStatus, NoticeKind,
    ButtonAction, InteractiveMessage, PhotoBytes, PollMessage, Sender,
};
use crate::msginfo::MessageSelection;
use crate::rich_text;
use crate::theme::Theme;
use crate::voice::VoiceSpeed;

/// Stream side margin at desktop widths: the egui stream clamps
/// 5.5 percent of the pane into 14..=72, which lands near here on a
/// full conversation pane. The shell feeds the real pane width
/// through [`Conversation::with_pane_size`]; this constant is
/// only the unknown-width fallback.
const STREAM_MARGIN: f32 = 63.0;

/// Phone-width pane threshold and its fixed side margin,
/// the egui `side_margin` whole: under 480 pt the
/// percentage would leave the stream (and the composer
/// pill under it) too little width, so the margin stands
/// at 10 pt instead of the percentage clamp.
const STREAM_MARGIN_PHONE_BELOW: f32 = 480.0;
const STREAM_MARGIN_PHONE: f32 = 10.0;

/// The stream side margin for a pane of `pane_width` points,
/// the egui `side_margin` whole: a phone-width pane under
/// 480 pt keeps the fixed 10 pt inset, wider panes take
/// 5.5 percent clamped into 14..=72. The tail reaches
/// 7 pt past the bubble edge, so even the phone margin
/// keeps the whole tail inside the pane.
#[must_use]
pub fn stream_margin_for_width(pane_width: f32) -> f32 {
    if !pane_width.is_finite() || pane_width <= 0.0 {
        return STREAM_MARGIN;
    }
    if pane_width < STREAM_MARGIN_PHONE_BELOW {
        STREAM_MARGIN_PHONE
    } else {
        (pane_width * 0.055).clamp(14.0, 72.0)
    }
}
/// Widest a bubble may grow, however wide the stream gets.
const MAX_BUBBLE_W: f32 = 620.0;
/// The bubble's share of the message-stream width, the
/// egui `BUBBLE_SHARE`: the cap is this share of the
/// stream beside the row furniture, never past
/// [`MAX_BUBBLE_W`].
const BUBBLE_SHARE: f32 = 0.72;
/// A channel post is not a chat bubble: it takes its
/// column's full width up to this cap, the egui
/// `CHANNEL_POST_MAX_W`.
const CHANNEL_POST_MAX_W: f32 = 760.0;
/// Album grid geometry, the egui album card whole:
/// 166 by 124 tiles, a 2 pt gap, at most four tiles
/// shown with the rest under a `+N` overlay, the
/// caption and meta inset 8 pt from the card edges.
const ALBUM_TILE_W: f32 = 166.0;
const ALBUM_TILE_H: f32 = 124.0;
const ALBUM_GAP: f32 = 2.0;
const ALBUM_MAX_TILES: usize = 4;
const ALBUM_CAPTION_INSET: f32 = 8.0;
/// The link embed card's fixed measure, capped at the
/// stream room like the poll and event cards.
const EMBED_W: f32 = 360.0;
/// Width of the embed's big-left thumbnail square
/// column; its height follows the text block beside
/// it, the egui thumb form.
const EMBED_THUMB_W: f32 = 76.0;
/// Tail triangle geometry, the egui `tail_points`
/// whole: the base point sits on the top edge this
/// far inside the sender corner, the tip reaches this
/// far past the side edge and sits this far below the
/// top, and the third point stands this far down the
/// side edge.
const TAIL_BASE_INSET: f32 = 10.0;
const TAIL_REACH: f32 = 7.0;
const TAIL_TIP_DROP: f32 = 1.0;
const TAIL_SIDE_DROP: f32 = 9.0;
/// Bubble inner padding, horizontal and vertical.
const BUBBLE_PAD_X: f32 = 8.0;
const BUBBLE_PAD_Y: f32 = 6.0;
/// Gap after a bubble, the egui stream rhythm whole:
/// 12 pt after the last bubble of a sender run (and
/// after a reacted bubble, whose hanging pill takes
/// that same clearance), 2 pt inside a run. The space
/// rides after the bubble, never before it, so the
/// first bubble under a date chip or notice stands at
/// that row's own after-space and the last bubble
/// keeps its breathing room above the composer.
const RUN_GAP: f32 = 12.0;
const RUN_TIGHT: f32 = 2.0;
/// How far the reaction pill hangs below its bubble's
/// bottom edge: half the pill, so the chip straddles
/// the edge the WhatsApp way, the egui reaction strip
/// whole (an 18 pt pill whose first row stands at
/// `rect.bottom() - 9`). The reacted after-space above
/// is the run gap, so the hanging half keeps 3 pt of
/// clearance before the next bubble and the pill
/// paints whole inside its own row, never reaching
/// past the row into the bubble below or back over
/// the stream's top edge by its own height.
pub const REACTION_PILL_OVERHANG: f32 = 9.0;
/// After-space under a date chip, the encryption
/// notice and the unread divider: the egui stream's
/// `SP_2` step after each of those rows.
const SEPARATOR_GAP: f32 = 8.0;

/// The space after one bubble: the run gap when it
/// closes a sender run or carries reactions, the
/// tight step inside a run, the egui
/// `RUN_GAP_SPACE` / `RUN_TIGHT_SPACE` /
/// `REACTED_SPACE` dispatch whole.
#[must_use]
pub fn bubble_bottom_gap(last_in_run: bool, reacted: bool) -> f32 {
    if last_in_run || reacted {
        RUN_GAP
    } else {
        RUN_TIGHT
    }
}
/// The failed-send disc beside an outgoing bubble.
const FAILED_DISC: f32 = 20.0;
/// The bubble meta row's status glyph size (ticks and the
/// pending clock): the icon grid's 16 pt row step, the
/// egui `META_GLYPH_SIZE` whole, so the ticks read beside
/// the caption-size meta text instead of sitting at the
/// 12 pt badge step.
const META_GLYPH: f32 = icons::SIZE_ROW;
/// Scroll-to-bottom pill diameter.
const SCROLL_PILL: f32 = 46.0;
/// Header presence size: the caption step of the type
/// ladder, one step under the name.
const PRESENCE_SIZE: f32 = 12.0;
/// Header title size: the egui header's medium 16 pt,
/// fixed chrome that never follows the chat font size
/// step, which scales message bodies alone.
const HEADER_TITLE_SIZE: f32 = 16.0;
/// The hairline rule seat between the header call
/// actions and the search and overflow actions, the
/// egui header's 9 by 24 pt rule allocation.
const HEADER_RULE_W: f32 = 9.0;
const HEADER_RULE_H: f32 = 24.0;
/// Media tile geometry inside a bubble: the settled egui
/// photo tile caps at 300 wide and, while the aspect is still
/// unknown, stands 300 by 200. The model carries no photo
/// dimensions yet, so resolved pixels cover-crop into that
/// honest fallback proportion instead of a larger invented
/// card, and the tile never shifts when they land.
const MEDIA_W: f32 = 300.0;
const MEDIA_H: f32 = 200.0;
const LOCATION_H: f32 = 180.0;
const VOICE_W: f32 = 280.0;
/// Poll and event card widths: the egui measure floors
/// (250 and 280) grown to the fixed card measure the
/// other rich bodies stand on (voice 280, media 300);
/// egui grows further with long labels to the bubble
/// cap, this surface wraps inside the card instead.
/// The fixed measure never outruns the pane: in a
/// narrow single-pane window the card caps at what
/// the stream leaves it, the egui bubble cap rule.
const POLL_W: f32 = 320.0;
/// Contact card width and action row height, the
/// egui card measure floor grown to the voice card
/// measure and its `CONTACT_ACTION_H` whole.
const CONTACT_W: f32 = 280.0;
const CONTACT_ACTION_H: f32 = 36.0;
const EVENT_W: f32 = 340.0;
/// Carousel geometry, the egui carousel whole: cards
/// stand two per row at the native 150 pt card width
/// with an 8 pt gap, so a full row measures 308 pt,
/// and a card stands at least the egui 118 pt floor
/// with its button block anchored to its bottom. At
/// most ten cards paint and at most ten buttons per
/// card, the egui caps that keep a hostile or
/// malformed payload from growing a bubble without
/// bound.
const CAROUSEL_CARDS_PER_ROW: usize = 2;
const CAROUSEL_MAX_CARDS: usize = 10;
const CAROUSEL_MAX_BUTTONS_PER_CARD: usize = 10;
const CAROUSEL_CARD_W: f32 = 150.0;
const CAROUSEL_GAP: f32 = 8.0;
const CAROUSEL_ROW_W: f32 =
    CAROUSEL_CARDS_PER_ROW as f32 * CAROUSEL_CARD_W + CAROUSEL_GAP;
const CAROUSEL_CARD_MIN_H: f32 = 118.0;

/// One carousel card's width inside a bubble inner
/// width, the egui `carousel_card_w` whole: the
/// native 150 pt card while two of them plus their
/// gap fit, yielding together when a narrower pane
/// leaves less room, so the second card never
/// paints past the bubble's edge. A stray
/// non-finite measure rests at no width instead of
/// handing layout a NaN.
#[must_use]
pub fn carousel_card_width(inner_w: f32) -> f32 {
    if !inner_w.is_finite() {
        return 0.0;
    }
    ((inner_w - CAROUSEL_GAP) / CAROUSEL_CARDS_PER_ROW as f32).clamp(0.0, CAROUSEL_CARD_W)
}

/// The rows `card_count` carousel cards paint in:
/// two per row up to the painted cap, a lone last
/// card keeping its own row at the card width
/// instead of stretching across the bubble.
#[must_use]
pub fn carousel_rows(card_count: usize) -> usize {
    card_count.min(CAROUSEL_MAX_CARDS).div_ceil(CAROUSEL_CARDS_PER_ROW)
}

/// The flat choice index a tap on button
/// `button_index` of carousel card `card_index`
/// dispatches, card by card over every button the
/// payload carries. The painted caps never shift
/// it: a card carrying more buttons than paint
/// still counts whole, so the index names the same
/// label the backend resolves it against.
#[must_use]
pub fn carousel_choice_index(
    button_counts: &[usize],
    card_index: usize,
    button_index: usize,
) -> usize {
    button_counts
        .iter()
        .take(card_index)
        .fold(button_index, |index, count| index.saturating_add(*count))
}

/// The image label a carousel card paints its tile
/// for, trimmed: a present non-blank label names the
/// tile, and a blank one names nothing instead of
/// painting an empty description.
#[must_use]
pub fn carousel_image_label(image: Option<&str>) -> Option<&str> {
    image.map(str::trim).filter(|label| !label.is_empty())
}

/// One carousel card image tile's size inside a card
/// of width `card_w`: the card's inner width (the
/// 8 pt card padding both sides) at the media
/// tile's fallback proportion, 300 by 200, so the
/// tile yields with a narrow pane the way the card
/// does and never paints past the card's edge. A
/// stray non-finite measure rests at no size.
#[must_use]
pub fn carousel_image_tile_size(card_w: f32) -> (f32, f32) {
    if !card_w.is_finite() {
        return (0.0, 0.0);
    }
    let w = (card_w - 16.0).clamp(0.0, CAROUSEL_CARD_W - 16.0);
    (w, w * MEDIA_H / MEDIA_W)
}

/// The labelled placeholder a carousel card tile
/// stands on when no picture paints: the image mark
/// over the trimmed label on the tile rung, the
/// location tile's form, never a fake photo. The
/// label truncates to the tile, so a long URL label
/// never widens the card.
fn carousel_tile_placeholder(theme: Theme, label: &str, tile_w: f32) -> Div {
    let colors = theme.colors;
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s1))
        .px(px(theme.spacing.s2))
        .child(icons::element_resting(Icon::Image, icons::SIZE_LARGE, colors.text_faint))
        .child(
            div()
                .max_w(px((tile_w - 16.0).max(0.0)))
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.caption))
                .line_height(px(theme.type_scale.leading_caption))
                .text_color(colors.text_secondary.gpui())
                .child(label.to_owned()),
        )
}

/// One carousel card's image tile at the card's
/// head, or `None` when the card carries neither a
/// picture nor a label to name one. Thumbnail bytes
/// the header carried paint as the picture itself,
/// cover-cropped into the tile the way a quoted
/// photo's thumbnail paints, over the tile ground
/// while they decode; bytes no known format claims,
/// bytes past the decode bound, and a decode that
/// fails all fall back to the labelled placeholder,
/// and a card with bytes but no words still paints
/// its picture. The tile takes the card's inner
/// width at the media fallback proportion, so it
/// yields with a narrow pane the way the card does.
fn carousel_image_tile(
    theme: Theme,
    image: Option<&str>,
    thumbnail: Option<&[u8]>,
    card_w: f32,
) -> Option<Div> {
    let label = carousel_image_label(image);
    let source = thumbnail.and_then(crate::avatar::media_source);
    if source.is_none() && label.is_none() {
        return None;
    }
    let (tile_w, tile_h) = carousel_image_tile_size(card_w);
    let ground = theme.colors.bg_tile;
    let mut tile = div()
        .relative()
        .w(px(tile_w))
        .h(px(tile_h))
        .flex_none()
        .rounded(px(theme.radius.micro))
        .overflow_hidden()
        .bg(ground.gpui());
    tile = match source {
        Some(source) => {
            let fallback_label = label.map(str::to_owned);
            tile.child(
                img(source)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .with_loading(move || div().size_full().bg(ground.gpui()).into_any_element())
                    .with_fallback(move || match &fallback_label {
                        Some(label) => {
                            carousel_tile_placeholder(theme, label, tile_w).into_any_element()
                        }
                        None => div().size_full().bg(ground.gpui()).into_any_element(),
                    }),
            )
        }
        None => tile.child(carousel_tile_placeholder(
            theme,
            label.expect("a tile without a picture stands on its label"),
            tile_w,
        )),
    };
    Some(tile)
}

/// The stream room one row paints in: the side
/// margin, the pane width behind it, the width row
/// furniture beside the bubble (avatar seat, failed
/// disc) takes from a capped card, and the standing
/// Select messages picks the bubble checkbox reads.
#[derive(Debug, Clone, Copy)]
struct StreamRoom<'a> {
    margin: f32,
    pane_width: f32,
    extra: f32,
    selected: Option<&'a HashSet<MessageId>>,
    /// The bubble whose Select messages pick holds the
    /// keyboard ring, when the shell's focus stop names
    /// one.
    focused_pick: Option<MessageId>,
    /// The locate highlight standing on one message:
    /// its id and the wash alpha this frame paints,
    /// the egui jump landing (search, starred,
    /// gallery and pinned reveals).
    locate: Option<(MessageId, u8)>,
    /// The standing in-chat search term for this chat,
    /// trimmed; empty while no strip stands, so no
    /// bubble paints a mark, the egui published term.
    search_term: &'a str,
    /// The floating date pill stands for this row's day
    /// chip, so the chip leaves only its empty seat in
    /// flow and the day paints once.
    date_chip_suppressed: bool,
    /// This row's index in the stream snapshot: the
    /// stable seat a date chip's accessibility node
    /// keys on, in flow or floating.
    index: usize,
    /// The history loading spinner's clock and motion
    /// standing, the chat list loading paint's pair:
    /// the shell's elapsed milliseconds and its
    /// animations choice, so the arc turns only while
    /// animation stands.
    spinner_now_ms: u64,
    spinner_animated: bool,
}

/// The card measure for a pane of `pane_width` points:
/// the fixed measure, capped at the stream room the
/// pane leaves beside its margins and the bubble
/// padding, less `extra` for the avatar seat or the
/// failed disc standing beside the bubble. An unknown
/// pane keeps the fixed measure.
#[must_use]
pub fn card_width_for_pane(fixed: f32, pane_width: f32, extra: f32) -> f32 {
    // A stray non-finite measure rests at the
    // fixed card or no extra furniture instead
    // of handing layout a NaN width.
    let fixed = if fixed.is_finite() { fixed.clamp(0.0, 16_384.0) } else { 0.0 };
    if !pane_width.is_finite() || pane_width <= 0.0 {
        return fixed;
    }
    let extra = if extra.is_finite() { extra.clamp(0.0, 16_384.0) } else { 0.0 };
    let room = pane_width - 2.0 * stream_margin_for_width(pane_width) - 2.0 * BUBBLE_PAD_X - extra;
    fixed.min(room.max(0.0))
}

/// The widest a bubble may grow in a pane of
/// `pane_width` points beside `extra` points of row
/// furniture (the avatar seat or the failed disc):
/// 0.72 of the stream the pane leaves beside its
/// margins and the furniture, capped at 620, the
/// egui bubble cap. A channel post takes the whole
/// stream up to 760 instead. An unknown pane keeps
/// the ceiling alone.
#[must_use]
pub fn bubble_max_width(pane_width: f32, extra: f32, channel_post: bool) -> f32 {
    if !pane_width.is_finite() || pane_width <= 0.0 {
        return if channel_post { CHANNEL_POST_MAX_W } else { MAX_BUBBLE_W };
    }
    let extra = if extra.is_finite() { extra.clamp(0.0, 16_384.0) } else { 0.0 };
    let stream = (pane_width - 2.0 * stream_margin_for_width(pane_width) - extra).max(0.0);
    if channel_post {
        stream.clamp(0.0, CHANNEL_POST_MAX_W)
    } else {
        (stream * BUBBLE_SHARE).clamp(0.0, MAX_BUBBLE_W)
    }
}

/// The safety card text floor for a card width: a
/// stray non-finite read rests at the measured floor.
fn safety_card_min_width(card_width: f32) -> f32 {
    if card_width.is_finite() {
        (card_width - 32.0).clamp(48.0, 240.0)
    } else {
        48.0
    }
}

/// The album grid's geometry in a stream of `avail_w`
/// points under a width `cap`: the tile size and the
/// grid's total width, the egui `album_grid_capped`
/// whole. At desktop widths the grid keeps its full
/// 334 pt; as the stream narrows the tiles scale
/// down keeping their aspect, so the album shrinks
/// with the window like a text bubble.
#[must_use]
pub fn album_grid(avail_w: f32, cap: f32) -> (f32, f32, f32) {
    if avail_w.is_nan() || cap.is_nan() || avail_w <= 0.0 || cap <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    if avail_w == f32::INFINITY && cap == f32::INFINITY {
        return (ALBUM_TILE_W, ALBUM_TILE_H, ALBUM_TILE_W * 2.0 + ALBUM_GAP);
    }
    let full_w = ALBUM_TILE_W * 2.0 + ALBUM_GAP;
    // A huge finite cap or stream rests at the paint
    // ceiling instead of an unbounded album grid.
    let grid_w = if cap > MAX_BUBBLE_W { cap.min(avail_w) } else { full_w.min(cap) }
        .clamp(0.0, 16_384.0);
    let tile_w = ((grid_w - ALBUM_GAP) / 2.0).max(0.0);
    let tile_h = tile_w * ALBUM_TILE_H / ALBUM_TILE_W;
    (tile_w, tile_h, grid_w)
}

/// The three points of the bubble tail in its own
/// 17 by 9 box, ordered base (on the top edge), tip
/// (past the side edge), side (on the side edge below
/// the top), the egui `tail_points` whole. The box
/// hangs past the sender corner by [`TAIL_REACH`], so
/// the side point stands on the bubble's edge and
/// nothing rises above the top edge.
#[must_use]
pub fn tail_points(outgoing: bool) -> [(f32, f32); 3] {
    if outgoing {
        [
            (0.0, 0.0),
            (TAIL_BASE_INSET + TAIL_REACH, TAIL_TIP_DROP),
            (TAIL_BASE_INSET, TAIL_SIDE_DROP),
        ]
    } else {
        [(TAIL_BASE_INSET + TAIL_REACH, 0.0), (0.0, TAIL_TIP_DROP), (TAIL_REACH, TAIL_SIDE_DROP)]
    }
}

/// The site name shown on a link embed: the URL's
/// host with any "www." prefix dropped, the egui
/// `preview_site` whole. Falls back to the raw
/// string when it has no host shape.
#[must_use]
pub fn preview_site(url: &str) -> String {
    let after_scheme = url.split("://").nth(1).unwrap_or(url);
    let host = after_scheme.split('/').next().unwrap_or(after_scheme);
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// The label on a list message's opener row: the
/// sender's button text, or the localized fallback
/// when the wire message carried none. `buttonText`
/// is optional on the wire; without the fallback
/// the bubble would paint no opener, leaving the
/// list's sections unreachable, the egui
/// `list_opener_label` whole.
#[must_use]
pub fn list_opener_label(button_label: &str, locale: Locale) -> String {
    if button_label.is_empty() {
        i18n::t("conversation.list_open", locale).to_owned()
    } else {
        button_label.to_owned()
    }
}

/// The learn-more span a notice body ends with, as a
/// byte range, when it carries one: the trailing
/// phrase the native card paints bold and makes the
/// card's tap target, the egui `notice_job` set. The
/// last occurrence wins, so a body quoting the phrase
/// earlier still ends on its own span.
#[must_use]
pub fn notice_learn_more_span(body: &str) -> Option<std::ops::Range<usize>> {
    [
        "Click to learn",
        "Tap to learn",
        "Click for more info",
        "Pelajari selengkapnya",
        "mempelajari selengkapnya",
    ]
    .iter()
    .filter_map(|needle| body.rfind(needle).map(|at| at..body.len()))
    .max_by_key(|range| range.start)
}

/// What the pane asks its owner to do. One enum, one callback: the
/// owner maps these onto menus, calls, the info drawer and scroll
/// requests, and this module never learns how.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConversationAction {
    /// Header back chevron tapped: return to the panel
    /// page the conversation was opened from. Painted
    /// only in the single-pane modes, where the list is
    /// not beside the conversation (the egui header rule).
    Back,
    /// Avatar or name tapped: open contact/group info.
    OpenInfo,
    /// Header video-call button.
    VideoCall,
    /// Header voice-call button.
    VoiceCall,
    /// Header search-in-chat button.
    Search,
    /// Header overflow button.
    More,
    /// A bubble tapped: its context menu. A bare
    /// sticker tap raises [`Self::OpenStickerPack`]
    /// instead, and the secondary click raises this
    /// for every bubble, the egui doors whole.
    Message(MessageId),
    /// A bare sticker tapped: open its sticker pack
    /// panel, the native tap on a sticker, never the
    /// message menu. A deleted sticker's tombstone, a
    /// spent view-once receipt and a channel sticker
    /// post keep the menu tap; Select messages keeps
    /// the pick toggle.
    OpenStickerPack(MessageId),
    /// A failed bubble's error disc tapped: the
    /// two-row resend/delete menu, the egui disc menu,
    /// never the context menu.
    FailedMessage(MessageId),
    /// A bubble pressed at this window point: the menu
    /// anchor the tap that follows opens from.
    MessageAnchor(MessageId, f32, f32),
    /// A voice bubble's play disc tapped: play, pause,
    /// or restart the note.
    VoicePlay(MessageId),
    /// A video bubble's tile tapped: open the viewer
    /// stage on it, the egui tile click. View-once
    /// video never raises this: its sealed row has no
    /// open action.
    OpenVideo(MessageId),
    /// A voice bubble's speed pill tapped: cycle the
    /// per-message playback rate.
    VoiceSpeed(MessageId),
    /// A voice bubble's waveform pressed or dragged:
    /// seek to this fraction of the note, the egui
    /// waveform scrubber. The owner moves the real
    /// playhead; a note with no session begins at the
    /// sought position.
    VoiceSeek(MessageId, f32),
    /// A received document or voice note's download
    /// chip tapped: save the file to the downloads
    /// folder through the owner's one deduped funnel,
    /// the egui chip click.
    DownloadMedia(MessageId),
    /// A poll option row tapped: cast, move or retract
    /// my vote, the egui option click.
    PollVote(MessageId, usize),
    /// An interactive choice row tapped: a button or
    /// a carousel label at its flat index, the egui
    /// choice click. The owner performs an action
    /// button itself and answers the rest through
    /// the port. A list message never raises this:
    /// its opener raises [`Self::OpenListSheet`].
    InteractiveChoice(MessageId, usize),
    /// A list message's opener row tapped: open its
    /// selection sheet, the egui `OpenListSheet`.
    /// The sheet names the message's sections and
    /// rows, and only a pick inside it answers.
    OpenListSheet(MessageId),
    /// The poll's View votes row tapped: expand or
    /// collapse the voter rows.
    TogglePollVotes(MessageId),
    /// A contact card's head or Message row tapped:
    /// open a chat with the card's number, the egui
    /// `ContactMessage`.
    ContactMessage(MessageId),
    /// A contact card's Add to contacts row tapped:
    /// open the prefilled new-contact form, the egui
    /// `ContactAdd`.
    ContactAdd(MessageId),
    /// An event RSVP action tapped.
    EventRsvp(MessageId, EventRsvp),
    /// The event guest stepper tapped, delta -1 or +1:
    /// re-sends my Going answer with the new count.
    EventGuests(MessageId, i32),
    /// The event join link row tapped: open it in the
    /// system handler, on this click only.
    OpenJoinLink(MessageId),
    /// An order card tapped: open its details, the egui
    /// order bubble click.
    OpenOrder(MessageId),
    /// A link run inside a body or caption tapped: the
    /// message and the link's index in body order. The
    /// owner resolves the URL from the raw body and hands
    /// it to the external allowlist, on this click only.
    OpenLink(MessageId, usize),
    /// A link preview card tapped: open the preview's
    /// own URL through the external allowlist, on
    /// this click only, the egui embed click.
    OpenPreviewLink(MessageId),
    /// A notice card carrying a learn-more span
    /// tapped: open the service help page for that
    /// notice kind, on this click only.
    OpenNotice(MessageId),
    /// The synthetic encryption notice at the head
    /// of the stream tapped: open the encryption help
    /// page, on this click only, the egui card.
    OpenEncryptionNotice,
    /// Scroll pill tapped: jump to the newest message.
    ScrollToBottom,
    /// A quote card tapped: travel to the quoted
    /// original, the egui quote jump. The quoting
    /// message rides along so a self-named target
    /// refuses outright, the egui resolver rule.
    QuoteJump(MessageId, MessageId),
    /// Selection bar close tapped: leave Select
    /// messages and drop the picks.
    SelectClose,
    /// Selection bar Copy tapped.
    SelectCopy,
    /// Selection bar Star tapped.
    SelectStar,
    /// Selection bar Delete tapped: arms on the first
    /// tap, deletes for me on the second.
    SelectDelete,
    /// Blocked strip Unblock tapped: unblock the open
    /// direct chat, the egui strip's direct toggle.
    UnblockChat,
    /// Safety card Block tapped: block the open
    /// unknown-business chat, the egui card's direct
    /// toggle with no confirm.
    SafetyBlock,
    /// Safety card Continue tapped: latch the card's
    /// dismissal for this chat for the session, the
    /// egui keep action.
    SafetyKeep,
}

/// Callback into the caller entity, a plain function pointer so the
/// render stays stateless and ownership stays in one place.
pub type ConversationHandler<T> = fn(&mut T, ConversationAction, &mut Context<T>);

/// Focus stop ids for the Select messages bar, the same
/// strings the elements stamp, so the shell registry,
/// the painted ring and the keyboard activation cannot
/// disagree about identity, the chat-list selection
/// pattern.
pub const FOCUS_SELECTION_CLOSE: &str = "message-selection-close";
/// The selection bar's Copy stop.
pub const FOCUS_SELECTION_COPY: &str = "message-selection-copy";
/// The selection bar's Star stop.
pub const FOCUS_SELECTION_STAR: &str = "message-selection-star";
/// The selection bar's Delete stop.
pub const FOCUS_SELECTION_DELETE: &str = "message-selection-delete";

/// The focus stop one bubble's Select messages pick
/// stands on, in conversation order in the registry.
#[must_use]
pub fn selection_pick_focus_stop(id: MessageId) -> String {
    let mut spelling = [0u8; 48];
    selection_pick_spelling(id, &mut spelling).to_owned()
}

/// The pick stop id spelled on the caller's stack,
/// the [`selection_pick_focus_stop`] words without
/// the formatted string, so a caller comparing the
/// standing registry against the pick, or interning
/// the id it falls back to, builds no string first.
#[must_use]
pub fn selection_pick_spelling<'a>(id: MessageId, spelling: &'a mut [u8; 48]) -> &'a str {
    const PREFIX: &[u8] = b"message-selection-pick-";
    spelling[..PREFIX.len()].copy_from_slice(PREFIX);
    let mut digits = [0u8; 20];
    let mut at = digits.len();
    let mut rest = id.0;
    loop {
        at -= 1;
        digits[at] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    let digits = &digits[at..];
    spelling[PREFIX.len()..PREFIX.len() + digits.len()].copy_from_slice(digits);
    std::str::from_utf8(&spelling[..PREFIX.len() + digits.len()])
        .expect("pick spelling stands utf8")
}

/// The message a pick focus stop names, `None` for the
/// bar stops and every other stop.
#[must_use]
pub fn selection_pick_id(stop: &str) -> Option<MessageId> {
    stop.strip_prefix("message-selection-pick-")?.parse::<u64>().ok().map(MessageId)
}

/// The stream row a pick focus stop stands on, the row
/// Tab must reveal when the walk lands on the pick: the
/// registry registers every bubble, but the bottom
/// aligned virtual list paints only the tail, so the
/// oldest pick sits outside the viewport until the
/// owner scrolls it into view, the egui focused bubble
/// rule. `None` for the bar stops, every other stop,
/// and a pick whose message left the rows.
#[must_use]
pub fn selection_pick_row(rows: &[ConversationRow], stop: &str) -> Option<usize> {
    let id = selection_pick_id(stop)?;
    rows.iter().position(|row| row.contains_message(id))
}

/// The action one selection-bar focus stop activates on
/// Enter or Space, the keyboard door to the same picks
/// the pointer makes. `None` for the bubble picks,
/// whose Enter toggles through [`selection_pick_id`],
/// and for every other stop.
#[must_use]
pub fn selection_control_action(stop: &str) -> Option<ConversationAction> {
    match stop {
        FOCUS_SELECTION_CLOSE => Some(ConversationAction::SelectClose),
        FOCUS_SELECTION_COPY => Some(ConversationAction::SelectCopy),
        FOCUS_SELECTION_STAR => Some(ConversationAction::SelectStar),
        FOCUS_SELECTION_DELETE => Some(ConversationAction::SelectDelete),
        _ => None,
    }
}

/// Focus stop ids for the blocked strip and safety card
/// pills, the same strings the elements stamp, so the
/// shell registry, the painted ring and the keyboard
/// activation cannot disagree about identity, the
/// selection-bar pattern.
pub const FOCUS_BLOCKED_UNBLOCK: &str = "blocked-strip-unblock";
/// The safety card's Block pill stop.
pub const FOCUS_SAFETY_BLOCK: &str = "safety-card-block";
/// The safety card's Continue pill stop.
pub const FOCUS_SAFETY_KEEP: &str = "safety-card-keep";

/// The action one blocked-strip or safety-card pill
/// focus stop activates on Enter or Space, the
/// keyboard door to the same picks the pointer makes.
/// The shell dispatch guards each action to the chat
/// the strip or card still stands over, so a stale
/// ring answers nothing. `None` for every other stop.
#[must_use]
pub fn pill_control_action(stop: &str) -> Option<ConversationAction> {
    match stop {
        FOCUS_BLOCKED_UNBLOCK => Some(ConversationAction::UnblockChat),
        FOCUS_SAFETY_BLOCK => Some(ConversationAction::SafetyBlock),
        FOCUS_SAFETY_KEEP => Some(ConversationAction::SafetyKeep),
        _ => None,
    }
}

/// How far the picked bubble's wash and keyboard ring
/// reach past the bubble rect, the egui overlay's
/// `expand(3.0)`.
pub const SELECTION_OVERLAY_EXPAND: f32 = 3.0;
/// The wash's accent alpha, the egui overlay's
/// unmultiplied 36 over whatever stands behind the
/// bubble, never a mix into the bubble fill.
pub const SELECTION_WASH_ALPHA: u8 = 36;

/// The picked bubble's wash color: the accent at the
/// egui alpha, painted over the expanded bubble rect.
#[must_use]
pub fn selection_wash(accent: crate::theme::Color) -> crate::theme::Color {
    crate::theme::Color::with_alpha(accent.hex, SELECTION_WASH_ALPHA)
}

/// How far the locate wash reaches past the bubble
/// rect, the egui overlay's `expand(3.0)`.
pub const LOCATE_OVERLAY_EXPAND: f32 = 3.0;
/// The locate highlight span in seconds, the ui-kit
/// motion law both shells share: long enough to
/// survive the scroll travel to the target.
pub const LOCATE_HIGHLIGHT_SECS: f64 = 1.8;

/// The wash alpha for a locate highlight `elapsed`
/// seconds in, or `None` once the span is over, the
/// ui-kit `locate_highlight_alpha` whole: animated
/// it fades from 70, with animation off it rests
/// steady at 40 for the same span instead of
/// fading, and the caller wakes once for its end.
#[must_use]
pub fn locate_highlight_alpha(elapsed: f64, animated: bool) -> Option<u8> {
    if !(0.0..LOCATE_HIGHLIGHT_SECS).contains(&elapsed) {
        return None;
    }
    if animated {
        Some(((1.0 - elapsed / LOCATE_HIGHLIGHT_SECS) * 70.0) as u8)
    } else {
        Some(40)
    }
}

/// The locate wash color: the accent at the frame's
/// alpha, painted over the expanded bubble rect,
/// never a mix into the bubble fill.
#[must_use]
pub fn locate_wash(accent: crate::theme::Color, alpha: u8) -> crate::theme::Color {
    crate::theme::Color::with_alpha(accent.hex, alpha)
}

/// The locate wash overlay over its parent rect:
/// expanded past it on every side at the bubble
/// radius grown by the same step, the egui
/// `paint_locate_wash` rect.
fn locate_overlay(theme: Theme, alpha: u8) -> Div {
    div()
        .absolute()
        .left(px(-LOCATE_OVERLAY_EXPAND))
        .top(px(-LOCATE_OVERLAY_EXPAND))
        .right(px(-LOCATE_OVERLAY_EXPAND))
        .bottom(px(-LOCATE_OVERLAY_EXPAND))
        .rounded(px(theme.radius.bubble + 2.0))
        .bg(locate_wash(theme.colors.accent, alpha).gpui())
}

/// The quoted message as a bubble head renders it, resolved at
/// snapshot time so the row never looks anything up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    /// Quoted message, for jump-to-original on the owner side.
    pub id: MessageId,
    /// Quoted sender display name ("You" for outgoing).
    pub sender: String,
    /// The quoted text as it paints, rich markers and
    /// mention display names included; a sealed or deleted
    /// original states its placeholder here instead.
    pub preview: String,
    /// The quoted message's resolved mention spans, so
    /// only tagged mentions paint in the card.
    pub mention_spans: Vec<crate::model::MentionSpan>,
    /// The quoted photo or video, when the loaded
    /// original is one and stands unsealed: the card
    /// paints its thumbnail square at the right edge,
    /// the egui quote block. A text quote, a deleted or
    /// view-once original and an original outside the
    /// loaded window carry none, so no sealed or stale
    /// pixels ever ride the card.
    pub media: Option<QuoteMedia>,
    /// The quoted member's sender-name color slot in a
    /// group, so the card's bar and name wear the
    /// author's color, the egui quote block. `None`
    /// paints the accent: my own quoted message and
    /// every direct-chat quote, the native standing.
    pub color_slot: Option<usize>,
}

/// A quoted photo or video as the quote card paints
/// it: the bytes the original itself carries (the
/// wire thumbnail, or full pixels once the fetch
/// upgraded them), shared behind the model's `Arc`.
/// `None` bytes keep the square footprint standing on
/// the tile ground until pixels land, so the card's
/// geometry never depends on the fetch, the egui
/// rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuoteMedia {
    /// A quoted photo.
    Photo(Option<PhotoBytes>),
    /// A quoted video, its poster under the play disc.
    Video(Option<PhotoBytes>),
}

impl QuoteMedia {
    /// The thumbnail bytes, when the original carries
    /// any yet.
    #[must_use]
    pub fn bytes(&self) -> Option<&PhotoBytes> {
        match self {
            Self::Photo(bytes) | Self::Video(bytes) => bytes.as_ref(),
        }
    }

    /// Whether the thumbnail wears the play disc.
    #[must_use]
    pub fn is_video(&self) -> bool {
        matches!(self, Self::Video(_))
    }
}

/// One message bubble's snapshot: the message plus the stream
/// context (run position, group sender line, resolved quote) that
/// only neighbouring rows can decide.
#[derive(Debug, Clone, PartialEq)]
pub struct MessageRow {
    /// The message itself.
    pub message: Message,
    /// First bubble of a sender run: carries the tail.
    pub first_in_run: bool,
    /// Last bubble of a sender run: carries the wider
    /// gap after it (see [`bubble_bottom_gap`]).
    pub last_in_run: bool,
    /// Group sender name line, shown on the first incoming bubble
    /// of a run in a group chat.
    pub sender_name: Option<String>,
    /// The sender's name color slot in the group
    /// palette, assigned per conversation without
    /// replacement in first-appearance order, the egui
    /// stream rule. Stands only beside `sender_name`.
    pub sender_color_slot: Option<usize>,
    /// Group chat, incoming message: reserve the sender-avatar
    /// column at the bubble's left, so every bubble of a run
    /// aligns on the same edge (the egui stream's
    /// `avatar_column`).
    pub avatar_column: bool,
    /// Paint the sender's avatar in the reserved column: the
    /// last message of an incoming group run, bottom-aligned
    /// with its bubble (the egui stream's `show_avatar`).
    pub show_avatar: bool,
    /// The group sender's profile picture state whole,
    /// stamped by the shell from the sender record's fetch
    /// facts ([`attach_sender_photos`]): landed bytes paint
    /// the photo, a fetch still in flight paints the plain
    /// loading disc, and only a sender known to have no
    /// picture (or no record the fetch stands behind)
    /// paints the native default form, the egui
    /// `paint_person_avatar_state` dispatch. Stands on
    /// every avatar-column row, not only the disc row, so
    /// an album card cloning its first item for the seat
    /// carries the same state. [`build_rows`] alone knows
    /// no sender record, so it stamps `Absent`.
    pub sender_photo: crate::avatar::AvatarPhotoBytes,
    /// Resolved reply quote, when the message replies to one.
    pub quote: Option<Quote>,
    /// Encoded media bytes for an image or location
    /// message, taken from the message itself
    /// ([`Message::paintable_media_bytes`]) when the row
    /// snapshot is built; [`attach_photo_bytes`] may
    /// still override them with caller-resolved full
    /// pixels. Shared behind the model's `Arc`, so the
    /// row snapshot clone is a refcount, never a copy of
    /// the picture. `None` paints the undownloaded
    /// placeholder tile, and view-once rows always stand
    /// there.
    pub photo: Option<PhotoBytes>,
    /// The per-message playback rate the speed pill
    /// states, stamped by the shell from its rate map.
    pub voice_speed: VoiceSpeed,
    /// A playback session stands on this note: the
    /// disc shows pause while playing, the pill shows,
    /// and the waveform fill follows the playhead.
    pub voice_session: bool,
    /// The session is audibly playing right now.
    pub voice_playing: bool,
    /// Playhead progress 0.0-1.0 from the output's own
    /// consumption, never a timed estimate.
    pub voice_progress: f32,
    /// The note's bytes are being fetched; the disc
    /// stands dim until playback actually starts.
    pub voice_fetching: bool,
    /// A save of this message's media stands in
    /// flight; its download chip stands dim and a
    /// second tap dispatches nothing, the egui
    /// downloads set stamped by the shell.
    pub media_downloading: bool,
    /// The poll's View votes expansion stands open,
    /// stamped by the shell from its open set.
    pub poll_votes_open: bool,
    /// The open chat is the Meta AI bot (the model's
    /// `meta_ai` flag, stamped at snapshot time): a text
    /// body carrying formulas typesets through `latex`,
    /// the egui `frame.meta_ai` gate. Ordinary chats never
    /// typeset, whatever their bodies carry.
    pub meta_ai: bool,
    /// The open chat is a channel: the bubble takes
    /// the post column's cap instead of the chat
    /// bubble share, the egui channel-post rule.
    pub channel_post: bool,
    /// The message's label tags as (name, palette index)
    /// in label-name order, stamped by the shell from
    /// the port's associations; empty paints no strip,
    /// the egui `message_tags` rule.
    pub label_tags: Vec<(String, i32)>,
}

/// Where the conversation's unread divider sits: a snapshot
/// taken when a chat is opened. `count` is the unread count at
/// open time and `first_unread_id` the earliest message of the
/// trailing unread run. Snapshotting keeps the divider fixed in
/// place while opening clears the live badge underneath it, the
/// egui `UnreadDivider` whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnreadDivider {
    /// Unread count at the moment the chat was opened.
    pub count: u32,
    /// The message the divider is painted above.
    pub first_unread_id: MessageId,
}

/// Computes the unread divider for a conversation being opened:
/// walking from the newest message backwards over incoming
/// messages, the divider belongs above the earliest of the last
/// `unread` of them. `None` when nothing is unread, or when the
/// loaded history holds no incoming message to anchor to, the
/// egui `unread_divider_for` whole (official notices never
/// consume the count).
#[must_use]
pub fn unread_divider_for(unread: u32, messages: &[&Message]) -> Option<UnreadDivider> {
    if unread == 0 {
        return None;
    }
    let mut remaining = unread;
    let mut first = None;
    for message in messages.iter().rev() {
        if remaining == 0 {
            break;
        }
        if !message.is_outgoing()
            && !matches!(message.kind, MessageKind::Notice | MessageKind::System)
        {
            first = Some(message.id);
            remaining = remaining.saturating_sub(1);
        }
    }
    first.map(|first_unread_id| UnreadDivider { count: unread, first_unread_id })
}

/// One row of the conversation stream. Date chips, the unread
/// divider and the encryption notice are rows, not stored
/// messages, exactly like the native stream renders them.
#[derive(Debug, Clone, PartialEq)]
pub enum ConversationRow {
    /// Centered day separator ("Today", "Yesterday", ...).
    DateChip(String),
    /// The unread divider above the first unread message,
    /// carrying the unread count as it stood when the chat
    /// was opened.
    UnreadDivider(u32),
    /// The end-to-end encryption notice card.
    EncryptionNotice,
    /// A participant bubble.
    Message(Box<MessageRow>),
    /// Consecutive photos and videos from one sender
    /// as one album grid card, in stream order; the
    /// first item's run context and the last item's
    /// meta govern the card, the egui album run.
    Album(Vec<MessageRow>),
    /// Typing indicator bubble for the named participant.
    Typing(String),
    /// The history-boundary pill at the stream top: the
    /// phone still holds messages older than the loaded
    /// window, and the label names the oldest loaded
    /// day, the egui pill whole. Painted only while the
    /// adapter's boundary latch stands.
    HistoryBoundary(String),
    /// The older-history loading row at the stream top,
    /// painted only while a page request stands
    /// outstanding with the phone: a fetch with no row
    /// would be a silent wait, a row with no fetch
    /// behind it a fake.
    HistoryLoading,
}

impl ConversationRow {
    /// The message rows this stream row carries: one
    /// for a bubble, the whole run for an album, none
    /// for the system rows. Shell bookkeeping that
    /// walks messages (selection presence, starred
    /// jumps, picks) reads through here so an album
    /// item is never invisible to it.
    #[must_use]
    pub fn message_rows(&self) -> Vec<&MessageRow> {
        match self {
            Self::Message(row) => vec![row],
            Self::Album(items) => items.iter().collect(),
            Self::DateChip(_)
            | Self::UnreadDivider(_)
            | Self::EncryptionNotice
            | Self::Typing(_)
            | Self::HistoryBoundary(_)
            | Self::HistoryLoading => Vec::new(),
        }
    }

    /// How many loaded messages this stream row
    /// carries: one for a bubble, the whole run for
    /// an album, none for the system rows. The state
    /// dump's loaded count sums this, the egui count
    /// over its loaded messages, never the row count
    /// a date chip, divider, notice or typing bubble
    /// would inflate and an album would shrink.
    #[must_use]
    pub const fn message_count(&self) -> usize {
        match self {
            Self::Message(_) => 1,
            Self::Album(items) => items.len(),
            Self::DateChip(_)
            | Self::UnreadDivider(_)
            | Self::EncryptionNotice
            | Self::Typing(_)
            | Self::HistoryBoundary(_)
            | Self::HistoryLoading => 0,
        }
    }

    /// Whether this row carries the named message,
    /// as its bubble or inside its album grid.
    #[must_use]
    pub fn contains_message(&self, id: MessageId) -> bool {
        self.message_rows().iter().any(|row| row.message.id == id)
    }
}

/// The group sender-name palette, the egui
/// `sender_palette` whole: identity colors tuned for
/// contrast on the bubble, one register per scheme, so
/// a member keeps their slot across light and dark.
const SENDER_NAME_COLORS_LIGHT: [u32; 6] =
    [0xd9_2b2b, 0x00_8069, 0x7b_3fb5, 0xc7_5103, 0x1d_6fb8, 0xa8_1c6b];
const SENDER_NAME_COLORS_DARK: [u32; 6] =
    [0xff_8a80, 0x82_b1ff, 0xea_80fc, 0xff_d180, 0xa7_ffeb, 0xcc_ff90];

/// The ink one sender-name slot paints in this scheme;
/// no slot paints the accent, the standing for my own
/// name and for direct chats, where WhatsApp colors no
/// member name.
fn sender_name_color(theme: Theme, slot: Option<usize>) -> crate::theme::Color {
    let palette =
        if theme.scheme.is_dark() { SENDER_NAME_COLORS_DARK } else { SENDER_NAME_COLORS_LIGHT };
    slot.map_or(theme.colors.accent, |slot| {
        crate::theme::Color::opaque(palette[slot % palette.len()])
    })
}

/// The identity key of one message's sender, the egui
/// `sender_key` whole: the author's wire address when
/// the message carries one, so two members sharing a
/// display name never merge and a rename never splits
/// a run or recolors its author, and the display name
/// only when no address was stated (the demo fixtures,
/// an archive row filed before the address was kept),
/// the egui demo and missing-JID fallback. My own
/// messages key to nothing. An addressed and an
/// unaddressed message under one name therefore key
/// apart, exactly as the egui fallback keys them: the
/// name alone never proves the address.
fn sender_identity_key(message: &Message) -> Option<&str> {
    match &message.sender {
        Sender::Other(name) => Some(
            message.sender_jid.as_deref().filter(|address| !address.is_empty()).unwrap_or(name),
        ),
        Sender::Me => None,
    }
}

/// Whether two messages share one sender identity for
/// run grouping, the egui `group_key` standing:
/// mine-ness plus the identity key above, so my run
/// never packs with a member's and same-name members
/// keep separate runs, album grids and avatar seats.
fn same_sender_identity(a: &Message, b: &Message) -> bool {
    match (&a.sender, &b.sender) {
        (Sender::Me, Sender::Me) => true,
        (Sender::Other(_), Sender::Other(_)) => sender_identity_key(a) == sender_identity_key(b),
        _ => false,
    }
}

/// Display name to identity key over this conversation,
/// the egui `key_by_name` table: a quote whose original
/// stands outside the loaded window carries only a
/// name, and this resolves it into the same key space
/// the author's own messages took. A later sender
/// under one name replaces an earlier, the egui map
/// collect standing, since a bare name cannot tell
/// same-name members apart.
fn key_by_name<'a>(messages: &[&'a Message]) -> Vec<(&'a str, &'a str)> {
    messages
        .iter()
        .filter_map(|message| match &message.sender {
            Sender::Other(name) => Some((name.as_str(), sender_identity_key(message)?)),
            Sender::Me => None,
        })
        .collect()
}

/// The identity a quote's color keys on: the loaded
/// original's author identity when another member
/// wrote it, the wire excerpt's sender resolved
/// through [`key_by_name`] when the original stands
/// outside the loaded window, and nothing for my own
/// quoted message, whose bar and name keep the accent.
/// Outside the window my own message arrives under the
/// you label the reply path stamps, in either locale,
/// so that label keys no slot either and shifts no
/// member's color.
fn quoted_color_key(
    messages: &[&Message],
    message: &Message,
    key_by_name: &[(&str, &str)],
) -> Option<String> {
    let id = message.reply_to?;
    match messages.iter().find(|candidate| candidate.id == id) {
        Some(quoted) => sender_identity_key(quoted).map(str::to_owned),
        None => message
            .quoted_sender
            .clone()
            .filter(|name| !name.is_empty() && name != "You" && name != "Anda")
            .map(|name| {
                key_by_name
                    .iter()
                    .rev()
                    .find(|(held, _)| *held == name)
                    .map_or(name, |(_, key)| (*key).to_owned())
            }),
    }
}

/// Sender-name color slots for one conversation, the
/// egui `assign_sender_colors` rule: distinct members
/// take the palette in first-appearance order without
/// replacement, a quoted member counts at the quote
/// that first names them, and a member past the
/// palette falls back to the egui identity-hash slot,
/// so two members whose keys hash alike still differ
/// while the palette lasts. Identity is the sender
/// address where one was stated, the display name
/// only as the unaddressed fallback, so a rename
/// keeps the slot and same-name members never share
/// one.
fn assign_sender_color_slots(messages: &[&Message]) -> Vec<(String, usize)> {
    let key_by_name = key_by_name(messages);
    let mut slots: Vec<(String, usize)> = Vec::new();
    let mut assign = |key: &str| {
        if !slots.iter().any(|(held, _)| held == key) {
            let slot = if slots.len() < SENDER_NAME_COLORS_LIGHT.len() {
                slots.len()
            } else {
                key.bytes().map(usize::from).sum::<usize>() % SENDER_NAME_COLORS_LIGHT.len()
            };
            slots.push((key.to_owned(), slot));
        }
    };
    for message in messages {
        if let Some(key) = sender_identity_key(message) {
            assign(key);
        }
        if let Some(key) = quoted_color_key(messages, message, &key_by_name) {
            assign(&key);
        }
    }
    slots
}

/// Builds the row snapshot for one chat: a date chip whenever the
/// day changes, the encryption notice under the first chip, bubbles
/// with run context, and the typing bubble last. Pure, so the
/// stream shape is testable without a window.
#[must_use]
pub fn build_rows(
    chat: &Chat,
    messages: &[&Message],
    now_minutes: i64,
    typing: Option<&str>,
) -> Vec<ConversationRow> {
    build_rows_localized(chat, messages, now_minutes, typing, Locale::default(), None)
}

/// [`build_rows`] in the caller's locale: day chips and the
/// quoted-sender name resolve through `i18n` for `locale`. Pass
/// the same locale to [`Conversation::with_locale`] so the
/// snapshot and the pane agree. `divider` is the unread
/// snapshot the shell took when the chat opened
/// ([`unread_divider_for`]); the row lands above its anchor
/// message and breaks the sender run there, the egui stream
/// rule, so a badge clearing or a message landing mid-view
/// never moves it.
#[must_use]
pub fn build_rows_localized(
    chat: &Chat,
    messages: &[&Message],
    now_minutes: i64,
    typing: Option<&str>,
    locale: Locale,
    divider: Option<UnreadDivider>,
) -> Vec<ConversationRow> {
    let mut rows = Vec::with_capacity(messages.len() + 2);
    let mut last_day: Option<i64> = None;
    let mut notice_placed = false;
    // When the loaded window itself carries the wire's
    // encryption notice, the stored card is the one
    // that renders and the synthetic one stands down,
    // so the notice never appears twice, the egui
    // stream rule.
    let stored_e2e_notice =
        messages.iter().any(|message| message.notice == Some(NoticeKind::Encryption));
    // Member name colors for the whole snapshot,
    // assigned once in stream order so a member keeps
    // one color on every run and quote, the egui
    // prepass rule.
    let color_slots = assign_sender_color_slots(messages);
    let slot_of =
        |key: &str| color_slots.iter().find(|(held, _)| held == key).map(|(_, slot)| *slot);
    let key_by_name = key_by_name(messages);

    // One message's row snapshot with its run context:
    // a notice is not a participant message, so it
    // breaks a sender group instead of joining it and
    // carries no sender line or avatar seat, the egui
    // `group_key` rule.
    let make_row = |index: usize, message: &Message| -> MessageRow {
        let day = message.sent_at.div_euclid(24 * 60);
        let participant = !matches!(
            message.kind,
            MessageKind::Notice | MessageKind::Unsupported | MessageKind::System
        );
        let first_in_run = !participant
            || index == 0
            || divider.is_some_and(|divider| divider.first_unread_id == message.id)
            || {
                let prev = messages[index - 1];
                matches!(
                    prev.kind,
                    MessageKind::Notice | MessageKind::Unsupported | MessageKind::System
                ) || !same_sender_identity(prev, message)
                    || prev.sent_at.div_euclid(24 * 60) != day
            };
        let sender_name = match (&message.sender, chat.is_group(), first_in_run, participant) {
            (Sender::Other(name), true, true, true) => Some(name.clone()),
            _ => None,
        };
        // The sender avatar column stands for every
        // incoming group bubble and the disc paints on
        // the run's last one: the next message is
        // another sender, another day, a notice, or
        // there is no next message.
        let avatar_column =
            participant && chat.is_group() && matches!(message.sender, Sender::Other(_));
        let last_in_run = messages.get(index + 1).is_none_or(|next| {
            matches!(
                next.kind,
                MessageKind::Notice | MessageKind::Unsupported | MessageKind::System
            ) || !same_sender_identity(next, message)
                || next.sent_at.div_euclid(24 * 60) != day
                || divider.is_some_and(|divider| divider.first_unread_id == next.id)
        });
        let sender_color_slot =
            sender_name.as_ref().and_then(|_| sender_identity_key(message)).and_then(slot_of);
        let mut quote = message.reply_to.map(|id| resolve_quote(messages, message, id, locale));
        if chat.is_group() {
            if let Some(quote) = &mut quote {
                quote.color_slot =
                    quoted_color_key(messages, message, &key_by_name).as_deref().and_then(slot_of);
            }
        }
        MessageRow {
            message: message.clone(),
            first_in_run,
            last_in_run,
            sender_name,
            sender_color_slot,
            avatar_column,
            show_avatar: avatar_column && last_in_run,
            sender_photo: crate::avatar::AvatarPhotoBytes::Absent,
            quote,
            // The tile bytes come from the model, not a
            // caller lookup: the thumbnail the wire
            // carried, or the full pixels once the fetch
            // upgraded them. Only the tile kinds take
            // them; view-once never does.
            photo: match message.kind {
                MessageKind::Image
                | MessageKind::Video
                | MessageKind::Sticker
                | MessageKind::Location => {
                    message.paintable_media_bytes().cloned()
                }
                _ => None,
            },
            voice_speed: VoiceSpeed::default(),
            voice_session: false,
            voice_playing: false,
            voice_progress: 0.0,
            voice_fetching: false,
            media_downloading: false,
            poll_votes_open: false,
            meta_ai: chat.meta_ai,
            channel_post: chat.kind == ChatKind::Channel,
            label_tags: Vec::new(),
        }
    };

    let mut index = 0;
    while index < messages.len() {
        let message = messages[index];
        let day = message.sent_at.div_euclid(24 * 60);
        if last_day != Some(day) {
            rows.push(ConversationRow::DateChip(day_label(message.sent_at, now_minutes, locale)));
            last_day = Some(day);
            if !notice_placed && !stored_e2e_notice {
                rows.push(ConversationRow::EncryptionNotice);
                notice_placed = true;
            }
        }
        // Album: two or more consecutive photos or
        // videos from the same sender collapse into one
        // grid card; the run is consumed in one step,
        // the egui stream rule.
        let run = album_run_len(messages, index);
        // The unread divider stands above its anchor
        // message, under any day chip or notice the same
        // message opened with, the egui stream order. An
        // anchor inside an album run stands above the
        // whole grid card, which is where the run's first
        // unread photo paints.
        if let Some(divider) = divider.filter(|divider| {
            messages[index..index + run].iter().any(|message| message.id == divider.first_unread_id)
        }) {
            rows.push(ConversationRow::UnreadDivider(divider.count));
        }
        if run >= 2 {
            let items = (index..index + run).map(|i| make_row(i, messages[i])).collect();
            rows.push(ConversationRow::Album(items));
            index = index.saturating_add(run);
            continue;
        }
        rows.push(ConversationRow::Message(Box::new(make_row(index, message))));
        index = index.saturating_add(1);
    }

    if !notice_placed && !stored_e2e_notice {
        // An empty conversation still opens on the
        // notice, under today's chip, like the native
        // pane.
        if rows.is_empty() {
            rows.push(ConversationRow::DateChip(day_label(now_minutes, now_minutes, locale)));
        }
        rows.push(ConversationRow::EncryptionNotice);
    }
    if let Some(name) = typing {
        rows.push(ConversationRow::Typing(name.to_owned()));
    }
    rows
}

/// Whether a message can sit inside an album grid: a
/// plain photo or video, not the view-once kind
/// (those carry their own open-once flow), not a
/// tombstone, and not a reply (a quote makes the
/// bubble stand alone), the egui `is_album_item`. A
/// round video note never joins the grid: it is its
/// own round bubble, and filing it as an album tile
/// cover-crops the note into a rectangular cell with
/// a play disc, the identity the note kind exists to
/// keep.
fn is_album_item(message: &Message) -> bool {
    matches!(message.kind, MessageKind::Image | MessageKind::Video)
        && !message.video_note
        && !message.view_once
        && !message.deleted
        && message.reply_to.is_none()
        && message.quoted_body.is_none()
}

/// The length of the album run starting at `start`:
/// consecutive photos or videos from the same sender
/// on the same day with no quote of their own, the
/// egui `album_run_len`. Runs shorter than two never
/// reach the grid; the caller draws a normal bubble.
fn album_run_len(messages: &[&Message], start: usize) -> usize {
    let first = messages[start];
    if !is_album_item(first) {
        return 1;
    }
    let day = first.sent_at.div_euclid(24 * 60);
    let mut n = 1;
    while start + n < messages.len() {
        let next = messages[start + n];
        if !is_album_item(next)
            || !same_sender_identity(next, first)
            || next.sent_at.div_euclid(24 * 60) != day
        {
            break;
        }
        n = n.saturating_add(1);
    }
    n
}

/// The album caption: the first non-empty caption
/// among the items, photo or video alike. An album
/// whose only caption rides a video still shows it
/// under the grid, the egui `album_caption`.
fn album_caption(items: &[MessageRow]) -> Option<&MessageRow> {
    items.iter().find(|row| !row.message.body.is_empty())
}

/// Override the image rows' bytes with caller-resolved
/// full pixels, keyed by message id, for a caller whose
/// media store stands outside the port model. The rows
/// already carry the model's own thumbnail bytes from
/// [`build_rows`], so a lookup miss keeps those standing
/// instead of clearing back to the placeholder; only a
/// resolved answer replaces them. View-once rows never
/// take bytes here either, and bytes no known format
/// claims paint the placeholder (the sniffer decides at
/// paint, never a broken image).
pub fn attach_photo_bytes(
    rows: &mut [ConversationRow],
    lookup: impl Fn(MessageId) -> Option<PhotoBytes>,
) {
    for row in rows {
        let items: &mut [MessageRow] = match row {
            ConversationRow::Message(row) => std::slice::from_mut(row.as_mut()),
            ConversationRow::Album(items) => items,
            _ => continue,
        };
        for row in items {
            if matches!(row.message.kind, MessageKind::Image | MessageKind::Sticker)
                && !row.message.view_once
            {
                if let Some(bytes) = lookup(row.message.id) {
                    row.photo = Some(bytes);
                }
            }
        }
    }
}

/// Stamp each group sender seat with the sender's
/// picture state whole, resolved by the caller from
/// the fetch facts behind the row's author identity:
/// the wire address on the message when it stands
/// (the egui sender key, which two same-named members
/// cannot collide), the display name only as the
/// fallback for a message that stated no address.
/// Landed bytes, a fetch still in flight, or
/// known-absent, exactly as the lookup resolved it.
/// Every avatar-column row takes the stamp, album
/// items included, because the album seat clones the
/// first item; rows with no seat (direct chats, own
/// messages, notices) keep `Absent` and the lookup
/// never runs for them, so no fetch fact is invented
/// where no disc paints.
pub fn attach_sender_photos(
    rows: &mut [ConversationRow],
    lookup: impl Fn(&MessageRow) -> crate::avatar::AvatarPhotoBytes,
) {
    for row in rows {
        let items: &mut [MessageRow] = match row {
            ConversationRow::Message(row) => std::slice::from_mut(row.as_mut()),
            ConversationRow::Album(items) => items,
            _ => continue,
        };
        for row in items {
            if row.avatar_column && matches!(row.message.sender, Sender::Other(_)) {
                row.sender_photo = lookup(row);
            }
        }
    }
}

/// Stamp each open View votes expansion's voter seats
/// with the voter's picture state whole, resolved by
/// the caller from the wire address the ballot stated
/// through the sender-avatar funnel, the group sender
/// seat's rule: landed bytes paint the photo, a fetch
/// in flight the plain loading disc, known-absent the
/// identity-tinted default form. A closed expansion
/// stamps nothing and the lookup never runs for it, so
/// no fetch leaves for a seat nobody paints; a voter
/// with no address (the demo fixture) keeps the
/// name-seeded default form whole.
pub fn attach_poll_voter_photos(
    rows: &mut [ConversationRow],
    lookup: impl Fn(&str) -> crate::avatar::AvatarPhotoBytes,
) {
    for row in rows {
        let ConversationRow::Message(row) = row else { continue };
        if !row.poll_votes_open {
            continue;
        }
        let Some(poll) = &mut row.message.poll else { continue };
        for voter in &mut poll.voters {
            let Some(address) = voter.address.as_deref() else { continue };
            match lookup(address) {
                crate::avatar::AvatarPhotoBytes::Photo(bytes) => {
                    voter.photo = Some(bytes);
                    voter.photo_loading = false;
                }
                crate::avatar::AvatarPhotoBytes::Loading => {
                    voter.photo = None;
                    voter.photo_loading = true;
                }
                crate::avatar::AvatarPhotoBytes::Absent => {
                    voter.photo = None;
                    voter.photo_loading = false;
                }
            }
        }
    }
}

/// The photo and sticker message ids a shown-row fetch
/// should ask about, in stream order: every image or
/// sticker row that is not view-once, one shown set the
/// photo and sticker fetches each filter by kind in the
/// adapter. The adapter's fetch marks deduplicate
/// in-flight, landed, and failed fetches, so the caller
/// asks for every shown row on every rebuild, the same
/// contract as the contact-details fetch; view-once rows
/// are excluded here and refused again in the adapter.
#[must_use]
pub fn shown_photo_ids(rows: &[ConversationRow]) -> Vec<MessageId> {
    rows.iter()
        .flat_map(|row| row.message_rows())
        .filter(|row| {
            matches!(row.message.kind, MessageKind::Image | MessageKind::Sticker)
                && !row.message.view_once
        })
        .map(|row| row.message.id)
        .collect()
}

/// The video message ids a shown-row poster fetch
/// should ask about, in stream order: every video row
/// that is not view-once and stands on no poster yet.
/// The adapter's fetch marks deduplicate, so the
/// caller asks for every shown row on every rebuild,
/// the photo contract; view-once rows are excluded
/// here and refused again in the adapter.
#[must_use]
pub fn shown_video_ids(rows: &[ConversationRow]) -> Vec<MessageId> {
    rows.iter()
        .flat_map(|row| row.message_rows())
        .filter(|row| {
            row.message.kind == MessageKind::Video && !row.message.view_once && row.photo.is_none()
        })
        .map(|row| row.message.id)
        .collect()
}

/// The carousel message ids a shown-row card picture
/// fetch should ask about, in stream order: every
/// carousel row standing a fetchable card with no
/// picture yet, inside the painted card cap. The
/// adapter's per-card marks deduplicate, so the
/// caller asks for every shown row on every rebuild,
/// the photo contract; a card with bytes or with no
/// fetchable reference names no ask.
#[must_use]
pub fn shown_carousel_ids(rows: &[ConversationRow]) -> Vec<MessageId> {
    rows.iter()
        .flat_map(|row| row.message_rows())
        .filter(|row| {
            row.message.kind == MessageKind::Carousel
                && !row.message.view_once
                && matches!(
                    &row.message.interactive,
                    Some(InteractiveMessage::Carousel { cards })
                        if cards
                            .iter()
                            .take(10)
                            .any(|card| card.thumbnail.is_none() && card.image_fetchable)
                )
        })
        .map(|row| row.message.id)
        .collect()
}

/// How many voice notes auto-download prefetches at
/// once: the shell byte cache's own bound, so a long
/// history never queues downloads the cache would
/// evict before a tap.
pub const VOICE_PREFETCH_LIMIT: usize = 8;

/// The voice message ids an auto-download prefetch
/// should ask about: the most recent shown voice rows
/// whose bytes the shell does not hold yet, capped at
/// [`VOICE_PREFETCH_LIMIT`]. View-once notes never
/// prefetch, and the adapter's per-message mark keeps
/// each ask once-only.
#[must_use]
pub fn shown_voice_ids(
    rows: &[ConversationRow],
    held: impl Fn(MessageId) -> bool,
) -> Vec<MessageId> {
    let mut ids: Vec<MessageId> = rows
        .iter()
        .rev()
        .flat_map(|row| row.message_rows())
        .filter(|row| {
            matches!(row.message.kind, MessageKind::Voice | MessageKind::Audio)
                && !row.message.view_once
                && !held(row.message.id)
        })
        .map(|row| row.message.id)
        .take(VOICE_PREFETCH_LIMIT)
        .collect();
    ids.reverse();
    ids
}

/// The GIF tile that owns the one looping player:
/// the first visible GIF in stream order, the egui
/// stream rule where the shared player animates one
/// GIF at a time and the rest keep their posters.
/// `visible` answers for a row index from the list's
/// own viewport query, so a GIF above or below the
/// viewport, or one the list has not measured yet,
/// never owns the player and never asks for its
/// bytes. Inside an album only a shown tile can own
/// it: a GIF past the grid (under or behind the `+N`
/// overlay) paints no frame, so naming it would waste
/// the player and starve a later visible GIF. A
/// view-once GIF is sealed whole: it is
/// never the candidate, so nothing fetches, decodes
/// or loops it, and its row stands sealed as ever.
#[must_use]
pub fn gif_tile_candidate(
    rows: &[ConversationRow],
    visible: impl Fn(usize) -> bool,
) -> Option<(usize, MessageId)> {
    rows.iter().enumerate().find_map(|(index, row)| {
        if !visible(index) {
            return None;
        }
        let shown: &[MessageRow] = match row {
            ConversationRow::Album(items) => &items[..items.len().min(ALBUM_MAX_TILES)],
            ConversationRow::Message(row) => std::slice::from_ref(row.as_ref()),
            _ => &[],
        };
        shown
            .iter()
            .find(|row| {
                row.message.kind == MessageKind::Video
                    && row.message.gif_playback
                    && !row.message.view_once
            })
            .map(|row| (index, row.message.id))
    })
}

/// The model's day label with its two named days localized;
/// older days keep the model's date text.
fn day_label(minutes: i64, now: i64, locale: Locale) -> String {
    match format_day_label(minutes, now).as_str() {
        "Today" => i18n::t("time.today", locale).to_owned(),
        "Yesterday" => i18n::t("time.yesterday", locale).to_owned(),
        label => label.to_owned(),
    }
}

fn resolve_quote(messages: &[&Message], message: &Message, id: MessageId, locale: Locale) -> Quote {
    match messages.iter().find(|candidate| candidate.id == id) {
        // The loaded original as it stands now: an edited
        // target quotes its edited text, a deleted one
        // its placeholder, a view-once one its kind label
        // alone (`preview_in` is sealed-safe). Media with a
        // caption keeps its kind label, and a document its
        // file name, ahead of the rich caption; the mention
        // ranges shift by the label prefix.
        Some(quoted) => {
            // A quoted typed summary states its
            // localized label alone through the summary
            // door, never a kind prefix repeating the
            // backend English.
            let (preview, mention_spans) = if quoted.deleted
                || quoted.view_once
                || quoted.display_text().is_empty()
                || quoted.typed_summary_label(locale).is_some()
            {
                (quoted.preview_in(locale), Vec::new())
            } else {
                let label = match quoted.kind {
                    MessageKind::Image => Some(i18n::t("message.photo", locale).to_owned()),
                    MessageKind::Sticker => {
                        Some(i18n::t("stickers.sticker", locale).to_owned())
                    }
                    MessageKind::Video if quoted.video_note => {
                        Some(i18n::t("message.video_note", locale).to_owned())
                    }
                    MessageKind::Video if quoted.gif_playback => {
                        Some(i18n::t("message.gif", locale).to_owned())
                    }
                    MessageKind::Video => Some(i18n::t("message.video", locale).to_owned()),
                    MessageKind::Voice => Some(i18n::t("voice.record_label", locale).to_owned()),
                    MessageKind::Audio => Some(match &quoted.document_name {
                        Some(name) if !name.is_empty() => {
                            format!("{}: {name}", i18n::t("message.audio_file", locale))
                        }
                        _ => i18n::t("message.audio_file", locale).to_owned(),
                    }),
                    MessageKind::Location => Some(i18n::t("attach.location", locale).to_owned()),
                    MessageKind::Document => Some(match &quoted.document_name {
                        Some(name) if !name.is_empty() => {
                            format!("{}: {name}", i18n::t("message.document", locale))
                        }
                        _ => i18n::t("message.document", locale).to_owned(),
                    }),
                    // A quoted poll or event names its
                    // kind beside the question or name,
                    // the preview label whole, so the
                    // quote never reads as plain text.
                    MessageKind::Poll => {
                        Some(i18n::t("starred.kind_poll", locale).to_owned())
                    }
                    MessageKind::Event => {
                        Some(i18n::t("starred.kind_event", locale).to_owned())
                    }
                    MessageKind::Product => {
                        Some(i18n::t("business.product", locale).to_owned())
                    }
                    MessageKind::Text
                    | MessageKind::Contact
                    | MessageKind::Unsupported
                    | MessageKind::Order
                    | MessageKind::Buttons
                    | MessageKind::ListMsg
                    | MessageKind::Carousel
                    | MessageKind::Unavailable
                    | MessageKind::Notice
                    | MessageKind::System => None,
                };
                match label {
                    Some(label) => {
                        let prefix = format!("{label}: ");
                        let spans = quoted
                            .mention_spans
                            .iter()
                            .map(|span| span.shifted(prefix.len()))
                            .collect();
                        (format!("{prefix}{}", quoted.display_text()), spans)
                    }
                    None => (quoted.display_text().to_owned(), quoted.mention_spans.clone()),
                }
            };
            Quote {
                id,
                sender: match &quoted.sender {
                    Sender::Me => i18n::t("profile.you", locale).to_owned(),
                    Sender::Other(name) => name.clone(),
                },
                preview,
                mention_spans,
                // The thumbnail square stands for a
                // loaded photo or video original alone;
                // a tombstone and a sealed view-once
                // original state their placeholder in
                // text and paint no pixels.
                media: if quoted.deleted || quoted.view_once {
                    None
                } else {
                    match quoted.kind {
                        MessageKind::Image | MessageKind::Sticker => {
                            Some(QuoteMedia::Photo(quoted.paintable_media_bytes().cloned()))
                        }
                        MessageKind::Product => Some(QuoteMedia::Photo(
                            quoted.product.as_ref().and_then(|p| p.thumbnail.clone()),
                        )),
                        MessageKind::Video => {
                            Some(QuoteMedia::Video(quoted.paintable_media_bytes().cloned()))
                        }
                        _ => None,
                    }
                },
                // Stamped by the row snapshot, which
                // owns the conversation's slot assignment.
                color_slot: None,
            }
        }
        // The original is outside the loaded window: the
        // excerpt the wire itself carried paints, and
        // only a quote with no stated excerpt says so
        // instead of inventing a body.
        None => Quote {
            id,
            sender: message.quoted_sender.clone().unwrap_or_default(),
            preview: message
                .quoted_body
                .clone()
                .unwrap_or_else(|| i18n::t("message.original_unavailable", locale).to_owned()),
            // The wire excerpt carries no mention metadata
            // for the quoted message, so its @ text is plain.
            mention_spans: Vec::new(),
            // No loaded original, no thumbnail: the
            // excerpt alone paints until the archive
            // row lands in the window.
            media: None,
            color_slot: None,
        },
    }
}

/// The chat-log list configuration: bottom-anchored, following the
/// tail, with overdraw so bubbles scrolling in are already measured.
/// Store the result on the caller entity and pass a clone to
/// [`Conversation::render`] each frame; clones share the state.
#[must_use]
pub fn new_list_state(row_count: usize) -> ListState {
    let state = ListState::new(row_count, ListAlignment::Bottom, px(400.0));
    state.set_follow_mode(FollowMode::Tail);
    state
}

/// Whether the scroll-to-bottom pill should show: only once the
/// list is known to be away from its end. Before the first paint
/// the answer is unknown and the pill stays hidden.
#[must_use]
pub fn should_show_scroll_pill(state: &ListState) -> bool {
    state.is_scrolled_to_end() == Some(false)
}

/// What the stream's scroll standing asks of the
/// older-history trigger, the egui section 22 latch
/// read in the units the virtualized list reports: a
/// top row index plus an offset inside that row, never
/// a pixel distance from the stream top. The trigger
/// zone is a threshold band near the top, not the
/// first row alone, so the page is asked while a few
/// rows still stand above the reading position and
/// can land before the scroll hits the hard top; the
/// arm zone stands well below it, and the rows
/// between hold the latch, so jitter around either
/// edge neither re-arms nor re-asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OlderHistoryScroll {
    /// The stream stands well away from its top: arm
    /// the trigger, so the next arrival in the trigger
    /// zone asks once.
    Arm,
    /// The stream top stands inside the threshold
    /// zone: ask, if armed.
    Trigger,
    /// Between the zones: hold the latch as it stands.
    Hold,
}

/// The last row index inside the trigger zone: the
/// stream top standing on one of the first three rows
/// asks, a few bubbles of headroom for the page to
/// land in.
pub const OLDER_HISTORY_TRIGGER_ROW: usize = 2;

/// The deepest offset inside the top row that still
/// stands in the trigger zone, in points: the egui
/// 240 pt travel measure. A top row taller than the
/// zone, a media bubble or a long text, holds until
/// the scroll stands within this much of its top, so
/// one tall row never widens the zone without bound.
pub const OLDER_HISTORY_TRIGGER_OFFSET: f32 = 240.0;

/// Rows from the top the stream must scroll past
/// before the trigger re-arms: several bubbles of
/// travel below the trigger zone, the hysteresis band
/// the rows between the zones hold.
pub const OLDER_HISTORY_ARM_ROW: usize = 6;

/// The trigger standing for a scroll top at row
/// `top_item_ix`, offset `offset_in_item` points into
/// it. Inside the first
/// [`OLDER_HISTORY_TRIGGER_ROW`] rows and within
/// [`OLDER_HISTORY_TRIGGER_OFFSET`] points of the top
/// row's own top the standing triggers; at or past
/// [`OLDER_HISTORY_ARM_ROW`] it arms; between the
/// zones it holds. A stray offset, non-finite or
/// negative, holds and never moves the latch.
#[must_use]
pub fn older_history_scroll(top_item_ix: usize, offset_in_item: f32) -> OlderHistoryScroll {
    if !offset_in_item.is_finite() || offset_in_item < 0.0 {
        return OlderHistoryScroll::Hold;
    }
    if top_item_ix >= OLDER_HISTORY_ARM_ROW {
        OlderHistoryScroll::Arm
    } else if top_item_ix <= OLDER_HISTORY_TRIGGER_ROW
        && offset_in_item <= OLDER_HISTORY_TRIGGER_OFFSET
    {
        OlderHistoryScroll::Trigger
    } else {
        OlderHistoryScroll::Hold
    }
}

/// The rows an older page filed above the standing
/// first message, when the row rebuild is a pure
/// prepend: the first message's row moved down by
/// exactly the net rows the stream gained, and
/// nothing left it. The shell splices that many rows
/// at the top instead of resetting the list, so the
/// scroll standing keeps its row and the reading
/// position does not jump; any other shape, a chat
/// switch, an append, a deletion, a divider moving,
/// answers `None` and resets whole. The net reckoning
/// already absorbs the stream-top standings: a
/// loading row retiring as the page lands moves the
/// first message and the row count by the same one.
#[must_use]
pub fn prepended_row_delta(
    old_len: usize,
    new_len: usize,
    old_first_at: usize,
    new_first_at: usize,
) -> Option<usize> {
    if new_len <= old_len {
        return None;
    }
    new_first_at
        .checked_sub(old_first_at)
        .filter(|delta| *delta > 0 && *delta == new_len - old_len)
}

/// The history-boundary pill's label for a loaded
/// window reaching back to `oldest_minutes`: the
/// catalog line naming that oldest loaded day, the
/// boundary the window actually reaches, the egui
/// label whole.
#[must_use]
pub fn history_boundary_label(oldest_minutes: i64, now_minutes: i64, locale: Locale) -> String {
    i18n::tf(
        "conversation.history_boundary",
        locale,
        &[("date", &day_label(oldest_minutes, now_minutes, locale))],
    )
}

/// Jumps to the newest row and resumes tail-following. The owner
/// calls this for [`ConversationAction::ScrollToBottom`], then
/// notifies.
pub fn scroll_to_bottom(state: &ListState) {
    state.scroll_to_end();
    state.set_follow_mode(FollowMode::Tail);
}

/// Everything one frame of the pane reads. Build it fresh in the
/// owner's render; nothing here outlives the frame except the row
/// snapshot and list state the owner already holds.
pub struct Conversation<'a> {
    /// Token table for the active scheme.
    pub theme: Theme,
    /// The open chat, or `None` for the empty right pane.
    pub chat: Option<&'a Chat>,
    /// Row snapshot from [`build_rows`].
    pub rows: Rc<Vec<ConversationRow>>,
    /// Owner-held list state, cloned in.
    pub list_state: ListState,
    /// Typing participant, overriding the header presence line.
    /// The matching typing row comes through `rows`.
    pub typing: Option<&'a str>,
    /// Show the floating scroll-to-bottom pill.
    pub show_scroll_pill: bool,
    /// Unread count badged on the pill.
    pub unread_below: u32,
    /// Locale core strings and accessibility labels resolve in.
    pub locale: Locale,
    /// Stream side margin for the pane width the shell paints.
    pub stream_margin: f32,
    /// The pane width the shell paints, zero while
    /// unknown; the poll and event cards cap their
    /// fixed measure against it.
    pub pane_width: f32,
    /// The picked chat wallpaper photo, painted cover-fit
    /// behind the message stream. `None` paints the theme
    /// chat ground (which the shell already tinted to the
    /// standing wallpaper choice).
    pub wallpaper_photo: Option<ImageSource>,
    /// The looping GIF tile's presented frame, keyed
    /// by its message: the shell's one tile player
    /// paints over that tile's poster, badge standing,
    /// the egui in-place animation. `None` leaves
    /// every GIF tile on its poster.
    pub gif_frame: Option<(MessageId, ImageSource)>,
    /// Paint the WhatsApp doodle tile behind the
    /// stream (Settings > Chats, on by default).
    pub chat_doodle: bool,
    /// The pane height the doodle grid covers beside
    /// `pane_width`, the actual painted size the
    /// caller measured; zero or non-finite covers
    /// nothing.
    pub pane_height: f32,
    /// Chat font size step in points (14, 16 or 18);
    /// message body text scales from the 16 default.
    pub font_size_points: u32,
    /// The standing Select messages mode for this chat,
    /// when it stands: the selection bar paints under
    /// the header and every bubble carries its checkbox.
    /// The caller passes it only for the chat it was
    /// made in; a bubble tap then toggles the pick
    /// through the same `Message` action the owner
    /// already answers, and the owner suppresses every
    /// other bubble action while it stands.
    pub selection: Option<&'a MessageSelection>,
    /// The shell's standing keyboard focus stop, so the
    /// selection bar and the picked bubble under the
    /// ring paint it, the chat-list pattern.
    pub focused_stop: Option<&'a str>,
    /// The locate highlight standing on one message
    /// of this chat: its id and the wash alpha this
    /// frame paints. The caller arms it on a jump
    /// landing and clears it at the span's end, the
    /// egui highlight state whole.
    pub locate_highlight: Option<(MessageId, u8)>,
    /// The standing in-chat search term for the open
    /// chat, trimmed; empty while no strip stands. The
    /// caller hands it only for the chat the strip
    /// searches, so the mark never paints under a
    /// query another chat left standing.
    pub search_term: &'a str,
    /// The account's own profile name, for the self
    /// chat's header title (the own name plus the
    /// localized "(You)" suffix, the egui
    /// `display_chat_title`); empty or the placeholder
    /// default falls back to the stored title inside
    /// the shared rule.
    pub own_profile_name: &'a str,
    /// Paint the header back chevron before the avatar:
    /// the single-pane modes only, where the panel page
    /// is not beside the conversation. Two-pane never
    /// paints it, the list itself is the way back.
    pub show_back: bool,
    /// The pinned message banner the shell built for
    /// the open chat, painted directly under the
    /// conversation header and above the stream, the
    /// WhatsApp seat. The shell owns its content and
    /// reveal click; the pane only gives it the seat
    /// under its own header, never above it. `None`
    /// while no message stands pinned.
    pub pinned_banner: Option<Stateful<Div>>,
    /// The history loading spinner's clock, the shell's
    /// elapsed milliseconds; zero at rest, where no
    /// loading row stands to paint it.
    pub spinner_now_ms: u64,
    /// Whether animation stands, the spinner's motion
    /// gate beside its clock.
    pub spinner_animated: bool,
}

impl<'a> Conversation<'a> {
    /// A pane at rest: no typing, pill hidden, no unread badge.
    #[must_use]
    pub fn new(
        theme: Theme,
        chat: Option<&'a Chat>,
        rows: Rc<Vec<ConversationRow>>,
        list_state: ListState,
    ) -> Self {
        Self {
            theme,
            chat,
            rows,
            list_state,
            typing: None,
            show_scroll_pill: false,
            unread_below: 0,
            locale: Locale::default(),
            stream_margin: STREAM_MARGIN,
            pane_width: 0.0,
            wallpaper_photo: None,
            gif_frame: None,
            chat_doodle: true,
            pane_height: 0.0,
            font_size_points: 16,
            selection: None,
            focused_stop: None,
            locate_highlight: None,
            search_term: "",
            own_profile_name: "",
            show_back: false,
            pinned_banner: None,
            spinner_now_ms: 0,
            spinner_animated: false,
        }
    }

    /// The same pane in `locale`; pair with
    /// [`build_rows_localized`] in the same locale.
    #[must_use]
    pub fn with_locale(mut self, locale: Locale) -> Self {
        self.locale = locale;
        self
    }

    /// The same pane at a known size, so the stream
    /// margin follows the egui clamp instead of the
    /// desktop fallback and the doodle grid covers
    /// the bounds the caller measured (the shell
    /// passes the pane width and the window height;
    /// the layer clips the surplus).
    #[must_use]
    pub fn with_pane_size(mut self, pane_width: f32, pane_height: f32) -> Self {
        self.stream_margin = stream_margin_for_width(pane_width);
        self.pane_width = pane_width;
        self.pane_height = pane_height;
        self
    }

    /// Builds the pane: header, the pinned banner
    /// under it, virtualized stream, scroll pill.
    /// With no chat open this is the native empty right side.
    pub fn render<T: 'static>(self, cx: &mut Context<T>, on_action: ConversationHandler<T>) -> Div {
        let theme = scaled_theme(self.theme, self.font_size_points);
        let locale = self.locale;
        let Some(chat) = self.chat else {
            return empty_pane(theme, locale);
        };

        let weak = cx.entity().downgrade();
        let rows = self.rows.clone();
        let margin = self.stream_margin;
        let pane_width = self.pane_width;
        let gif_frame = self.gif_frame.clone();
        // The picked set rides into the list closure by
        // value: the callback is 'static and cannot
        // borrow the selection.
        let selected: Option<Rc<HashSet<MessageId>>> =
            self.selection.map(|selection| Rc::new(selection.selected().clone()));
        let focused_pick = self.focused_stop.and_then(selection_pick_id);
        let locate = self.locate_highlight;
        // The list closure is 'static: the term rides
        // in owned, the picked set's own pattern.
        let search_term = self.search_term.to_owned();
        let spinner_now_ms = self.spinner_now_ms;
        let spinner_animated = self.spinner_animated;
        let focused_stop = self.focused_stop;
        // Once the in-flow day chip scrolls past the
        // stream's top edge, the native floating pill
        // stands whole below the header in its place.
        // The chip it stands for stops painting in flow
        // at the same moment, so the two never show the
        // same day twice while the chip row is still
        // partly under the stream's top edge.
        let scroll_top = self.list_state.logical_scroll_top();
        let floating_chip = floating_date_chip(
            &self.rows,
            scroll_top.item_ix,
            f32::from(scroll_top.offset_in_item),
            date_chip_top_pad(scroll_top.item_ix),
        );
        let suppressed_date_chip = floating_chip.map(|(chip_ix, _label)| chip_ix);
        let floating_date = floating_chip.map(|(chip_ix, label)| (chip_ix, label.to_owned()));
        let stream = list(self.list_state.clone(), move |index, _window, _app| {
            let row = &rows[index];
            let room = StreamRoom {
                margin,
                pane_width,
                extra: 0.0,
                selected: selected.as_deref(),
                focused_pick,
                locate,
                search_term: &search_term,
                date_chip_suppressed: suppressed_date_chip == Some(index),
                index,
                spinner_now_ms,
                spinner_animated,
            };
            row_element(theme, row, locale, room, &weak, on_action, gif_frame.as_ref())
                .into_any_element()
        })
        .flex_1()
        .w_full();

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.colors.bg_chat.gpui())
            .child(header(
                theme,
                chat,
                self.own_profile_name,
                self.typing,
                locale,
                self.show_back,
                focused_stop,
                cx,
                on_action,
            ))
            .when_some(self.pinned_banner, |pane, banner| pane.child(banner))
            .when_some(self.selection, |pane, selection| {
                pane.child(selection_bar(theme, selection, locale, focused_stop, cx, on_action))
            })
            .when(blocked_strip_stands(chat), |pane| {
                pane.child(blocked_strip(theme, locale, focused_stop, cx, on_action))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .when(self.chat_doodle && self.wallpaper_photo.is_none(), |pane| {
                        pane.child(doodle_layer(theme, self.pane_width, self.pane_height))
                    })
                    .when_some(self.wallpaper_photo.clone(), |pane, source| {
                        crate::asset_cache::touch(&source, crate::asset_cache::ImageClass::Media);
                        pane.child(
                            img(source)
                                .absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .child(stream)
                    .when_some(floating_date, |pane, (chip_ix, label)| {
                        pane.child(floating_date_pill(theme, &label, chip_ix))
                    })
                    .when(self.show_scroll_pill, |pane| {
                        pane.child(scroll_pill(
                            theme,
                            self.unread_below,
                            locale,
                            margin,
                            cx,
                            on_action,
                        ))
                    }),
            )
    }
}

/// The theme at one chat font size step: message body
/// text and its leading scale from the 16 pt default,
/// every other rung standing. Pure, so the step seam
/// tests without a window.
#[must_use]
pub fn scaled_theme(mut theme: Theme, font_size_points: u32) -> Theme {
    let scale = font_size_points as f32 / 16.0;
    theme.type_scale.body *= scale;
    theme.type_scale.leading_body *= scale;
    theme
}

/// The vendored WhatsApp doodle tiles, held by the
/// shared ui-kit crate both shells paint from
/// (sourcing record in its doodle module): dark
/// 540x981 white ink, light 550x999 black ink,
/// attenuated to the WDS chat foreground wallpaper
/// token exactly as egui does. The bytes ride a path
/// include because depending on ui-kit would pull
/// egui into this build.
const DOODLE_DARK_PNG: &[u8] = include_bytes!("../../ui-kit/assets/doodle-dark.png");
const DOODLE_LIGHT_PNG: &[u8] = include_bytes!("../../ui-kit/assets/doodle-light.png");

fn doodle_source(dark: bool) -> Option<ImageSource> {
    thread_local! {
        static CACHE: RefCell<Option<(Option<ImageSource>, Option<ImageSource>)>> =
            const { RefCell::new(None) };
    }
    CACHE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let build = |png: &[u8], ink: [u8; 3], peak_alpha: f32| {
                let rgba = image::load_from_memory(png).ok()?.to_rgba8();
                let peak = rgba.pixels().map(|p| p[3]).max().unwrap_or(0) as f32 / 255.0;
                if peak <= 0.0 {
                    return None;
                }
                let scale = peak_alpha / peak;
                let mut out = image::RgbaImage::new(rgba.width(), rgba.height());
                for (dst, src) in out.pixels_mut().zip(rgba.pixels()) {
                    let a = (src[3] as f32 * scale).round().clamp(0.0, 255.0) as u8;
                    *dst = image::Rgba([ink[0], ink[1], ink[2], a]);
                }
                Some(ImageSource::Render(std::sync::Arc::new(gpui::RenderImage::new(vec![
                    image::Frame::new(out),
                ]))))
            };
            *slot = Some((
                build(DOODLE_DARK_PNG, [255, 255, 255], 0.10),
                build(DOODLE_LIGHT_PNG, [0xEA, 0xE0, 0xD3], 1.0),
            ));
        }
        let (dark_tile, light_tile) = slot.as_ref()?;
        if dark {
            dark_tile.clone()
        } else {
            light_tile.clone()
        }
    })
}

/// The tile origins covering a `width` by `height`
/// pane at natural tile size, anchored top-left and
/// stepping until the bottom-right is covered, the
/// egui `tile_origins` rule. Degenerate or
/// non-finite sizes cover nothing, and a grid past
/// the ui-kit tile cap covers nothing rather than
/// stalling the frame.
#[must_use]
pub fn doodle_origins(width: f32, height: f32, tile_w: f32, tile_h: f32) -> Vec<(f32, f32)> {
    if !width.is_finite()
        || !height.is_finite()
        || !tile_w.is_finite()
        || !tile_h.is_finite()
        || width <= 0.0
        || height <= 0.0
        || tile_w <= 0.0
        || tile_h <= 0.0
    {
        return Vec::new();
    }
    let columns = (width / tile_w).ceil();
    let rows = (height / tile_h).ceil();
    if !columns.is_finite() || !rows.is_finite() || columns * rows > 10_000.0 {
        return Vec::new();
    }
    let (columns, rows) = (columns as usize, rows as usize);
    let mut origins = Vec::with_capacity(columns * rows);
    for row in 0..rows {
        for col in 0..columns {
            origins.push((col as f32 * tile_w, row as f32 * tile_h));
        }
    }
    origins
}

/// The doodle tiled at natural size behind the
/// stream, columns and rows derived from the pane
/// bounds the caller measured, clipped by the layer
/// itself, the egui rect rule.
pub(crate) fn doodle_layer(theme: Theme, width: f32, height: f32) -> Div {
    doodle_layer_at(theme, width, height, 0.0)
}

/// The doodle layer with its tile grid shifted up by
/// `y_offset`, so a band painted below a header
/// continues the header's own doodle phase instead of
/// restarting the tile at the seam.
pub(crate) fn doodle_layer_at(theme: Theme, width: f32, height: f32, y_offset: f32) -> Div {
    let dark = theme.scheme == crate::theme::Scheme::Dark;
    let (tile_w, tile_h) = if dark { (540.0, 981.0) } else { (550.0, 999.0) };
    let mut layer = div().absolute().inset_0().overflow_hidden();
    if let Some(source) = doodle_source(dark) {
        for (x, y) in doodle_origins(width, height + y_offset, tile_w, tile_h) {
            layer = layer.child(
                img(source.clone())
                    .absolute()
                    .left(px(x))
                    .top(px(y - y_offset))
                    .w(px(tile_w))
                    .h(px(tile_h)),
            );
        }
    }
    layer
}

/// Whether the blocked strip stands under the header:
/// a blocked direct chat only, the egui
/// `draw_blocked_strip` gate. A blocked group or
/// channel never paints it; their block state speaks
/// on their own surfaces.
#[must_use]
pub fn blocked_strip_stands(chat: &Chat) -> bool {
    chat.kind == ChatKind::Direct && chat.blocked
}

/// A blocked direct chat's strip under the header,
/// with the way back right there, the egui strip
/// whole: the panel-alt ground, the centred note at
/// 12 pt in the secondary ink, and the secondary
/// Unblock pill beside it (the search-rung fill, the
/// 40 pt pill, the 14 pt medium label). The
/// conversation stays readable and the history stays
/// put; the strip just stops it presenting as a
/// normal conversation.
fn blocked_strip<T: 'static>(
    theme: Theme,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let label = i18n::t("common.unblock", locale);
    div()
        .flex_none()
        .px(px(12.0))
        .py(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .bg(colors.bg_panel_alt.gpui())
        .child(
            div()
                .text_size(px(12.0))
                .text_color(colors.text_secondary.gpui())
                .child(i18n::t("conversation.blocked_note", locale)),
        )
        .child(
            a11y::button(label)
                .apply(
                    div()
                        .id(FOCUS_BLOCKED_UNBLOCK)
                        .h(px(40.0))
                        .flex_none()
                        .px(px(16.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(colors.bg_search.gpui())
                        .when(focused_stop == Some(FOCUS_BLOCKED_UNBLOCK), |pill| {
                            pill.border_2().border_color(colors.focus_ring.gpui())
                        })
                        .text_size(px(14.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.text_primary.gpui())
                        .cursor_pointer()
                        .child(label),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, ConversationAction::UnblockChat, cx);
                })),
        )
}

/// Whether the unknown-business safety card is a
/// candidate over the composer, every egui
/// `unknown_business_safety_card` condition but the
/// fetched business profile: a direct chat whose peer
/// is not in the saved contacts, is not blocked, was
/// not dismissed with the keep action, and carries no
/// outgoing message in the loaded window, so the user
/// has not replied. The candidate arms the profile
/// fetch; only its Loaded answer lets the card stand,
/// an unproven business never shows it.
#[must_use]
pub fn safety_card_candidate(chat: &Chat, dismissed: bool, has_outgoing: bool) -> bool {
    chat.kind == ChatKind::Direct && !chat.saved && !chat.blocked && !dismissed && !has_outgoing
}

/// Whether the safety card stands: a candidate whose
/// business profile fetched Loaded, the egui trigger
/// whole.
#[must_use]
pub fn safety_card_stands(
    chat: &Chat,
    business_loaded: bool,
    dismissed: bool,
    has_outgoing: bool,
) -> bool {
    business_loaded && safety_card_candidate(chat, dismissed, has_outgoing)
}

/// The unknown-business safety card over the composer,
/// the egui card whole: a full-width card on the
/// incoming-bubble ground at the panel radius with the
/// hairline border, its text at 15 pt on the left and
/// the two outline pills on the right, Block in the
/// danger tone with the block mark, Continue in the
/// accent tone with the check-circle mark, each pill
/// 36 pt at the full radius with an 18 pt mark, a 6 pt
/// gap and the 14 pt medium label. Narrow panes stack:
/// the text keeps a 240 pt floor before it starves into
/// a word-per-line column, so the pills wrap to their
/// own row under it, right-aligned, the native phone
/// arrangement. `card_width` is the width the caller
/// paints the card at, so the floor never overflows a
/// pane narrower than the floor itself.
pub fn safety_card<T: 'static>(
    theme: Theme,
    locale: Locale,
    card_width: f32,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let hover = if theme.scheme == crate::theme::Scheme::Dark {
        colors.bubble_in.mix(crate::theme::Color::opaque(0xff_ffff), 0.12)
    } else {
        colors.bubble_in.mix(crate::theme::Color::opaque(0x00_0000), 0.12)
    };
    let pill = |id: &'static str,
                icon: Icon,
                label: &'static str,
                tone: crate::theme::Color,
                action: ConversationAction| {
        a11y::button(label)
            .apply(
                div()
                    .id(id)
                    .h(px(36.0))
                    .flex_none()
                    .px(px(12.0))
                    .rounded(px(18.0))
                    .border_1()
                    .border_color(colors.border.gpui())
                    .when(focused_stop == Some(id), |pill| {
                        pill.border_2().border_color(colors.focus_ring.gpui())
                    })
                    .bg(colors.bubble_in.gpui())
                    .hover(move |style| style.bg(hover.gpui()))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tone.gpui())
                    .cursor_pointer()
                    .child(icons::element_resting(icon, 18.0, tone))
                    .child(label),
            )
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action, cx);
            }))
    };
    div()
        .w_full()
        .px(px(16.0))
        .py(px(14.0))
        .rounded(px(theme.radius.panel))
        .border_1()
        .border_color(colors.border.gpui())
        .bg(colors.bubble_in.gpui())
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(16.0))
        .gap_y(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w(px(safety_card_min_width(card_width)))
                .text_size(px(15.0))
                .text_color(colors.text_primary.gpui())
                .child(i18n::t("conversation.unknown_business_safety", locale)),
        )
        .child(
            div()
                .flex_none()
                .ml_auto()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(pill(
                    FOCUS_SAFETY_BLOCK,
                    Icon::Block,
                    i18n::t("conversation.safety_block", locale),
                    colors.danger,
                    ConversationAction::SafetyBlock,
                ))
                .child(pill(
                    FOCUS_SAFETY_KEEP,
                    Icon::CheckCircle,
                    i18n::t("conversation.safety_keep", locale),
                    colors.accent,
                    ConversationAction::SafetyKeep,
                )),
        )
}

/// The Select messages bar under the header while the
/// mode stands: close, the live count, and the bulk
/// actions right-aligned in native order (Copy, Star,
/// Delete), each disabled at an empty pick. Delete
/// arms on the first tap and its label becomes the
/// confirm, the egui bar whole.
fn selection_bar<T: 'static>(
    theme: Theme,
    selection: &MessageSelection,
    locale: Locale,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let count = selection.count();
    let enabled = count > 0;
    let action_button =
        |id: &'static str, label: String, danger: bool, action: ConversationAction| {
            let ink = if !enabled {
                colors.text_faint
            } else if danger {
                colors.danger
            } else {
                colors.text_primary
            };
            a11y::button(label.clone())
                .apply(
                    div()
                        .id(id)
                        .px(px(theme.spacing.s3))
                        .py(px(theme.spacing.s1_5))
                        .rounded(px(theme.radius.micro))
                        .bg(colors.bg_panel.gpui())
                        .border_1()
                        .border_color(colors.border.gpui())
                        .when(focused_stop == Some(id), |button| {
                            button.border_2().border_color(colors.focus_ring.gpui())
                        })
                        .text_size(px(theme.type_scale.body2))
                        .text_color(ink.gpui())
                        .when(enabled, |button| button.cursor_pointer())
                        .child(label),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    if enabled {
                        on_action(this, action, cx);
                    }
                }))
        };
    div()
        .flex_none()
        .px(px(theme.spacing.s3))
        .py(px(theme.spacing.s1_5))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .bg(colors.bg_panel_alt.gpui())
        .border_b_1()
        .border_color(colors.border.gpui())
        .child(
            a11y::button(i18n::t("common.close", locale))
                .apply(
                    div()
                        .id(FOCUS_SELECTION_CLOSE)
                        .size(px(28.0))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .when(focused_stop == Some(FOCUS_SELECTION_CLOSE), |disc| {
                            disc.border_2().border_color(colors.focus_ring.gpui())
                        })
                        .child(icons::element_resting(
                            Icon::X,
                            icons::SIZE_ROW,
                            colors.text_secondary,
                        )),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, ConversationAction::SelectClose, cx);
                })),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(theme.type_scale.body2))
                .text_color(colors.text_primary.gpui())
                .child(i18n::tf(
                    "conversation.selected_count",
                    locale,
                    &[("count", &count.to_string())],
                )),
        )
        .child(action_button(
            FOCUS_SELECTION_COPY,
            i18n::t("conversation.copy_selected", locale).to_owned(),
            false,
            ConversationAction::SelectCopy,
        ))
        .child(action_button(
            FOCUS_SELECTION_STAR,
            i18n::t("conversation.star_selected", locale).to_owned(),
            false,
            ConversationAction::SelectStar,
        ))
        .child(action_button(
            FOCUS_SELECTION_DELETE,
            i18n::t(
                if selection.delete_armed {
                    "conversation.delete_selected_confirm"
                } else {
                    "conversation.delete_selected"
                },
                locale,
            )
            .to_owned(),
            true,
            ConversationAction::SelectDelete,
        ))
}

/// The checkbox disc at a bubble's top-left while
/// Select messages stands: accent filled with the
/// check when picked, panel filled with the faint ring
/// when not, the egui overlay disc.
fn select_disc(theme: Theme, picked: bool) -> Div {
    let colors = theme.colors;
    div()
        .absolute()
        .left(px(-8.0))
        .top(px(-8.0))
        .size(px(20.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(if picked { colors.accent } else { colors.bg_panel }.gpui())
        .border_1()
        .border_color(if picked { colors.accent } else { colors.text_faint }.gpui())
        .when(picked, |disc| {
            disc.child(icons::element_resting(Icon::Check, 13.0, colors.on_accent))
        })
}

// ----------------------------------------------------------------
// Header
// ----------------------------------------------------------------

/// The header action row for one chat, in native order.
/// Channels, broadcasts and the Meta AI bot take no
/// calls, so their headers offer no call actions at all
/// (the egui header rule) instead of buttons that would
/// silently refuse; search and the overflow stay.
#[must_use]
pub fn header_actions(chat: &Chat) -> Vec<ConversationAction> {
    if chat.meta_ai || matches!(chat.kind, ChatKind::Channel | ChatKind::Broadcast) {
        vec![ConversationAction::Search, ConversationAction::More]
    } else {
        vec![
            ConversationAction::VideoCall,
            ConversationAction::VoiceCall,
            ConversationAction::Search,
            ConversationAction::More,
        ]
    }
}

/// The header action row's seats in paint order: each
/// action, with `None` for the hairline rule native
/// draws between the call actions and the search and
/// overflow actions. A header with no call actions
/// (channel, broadcast, Meta AI) carries no rule, so
/// search and the overflow stand undivided, the egui
/// header allocation whole.
#[must_use]
pub fn header_seats(chat: &Chat) -> Vec<Option<ConversationAction>> {
    let mut seats = Vec::new();
    for action in header_actions(chat) {
        if action == ConversationAction::Search
            && seats.iter().any(|seat| {
                matches!(seat, Some(ConversationAction::VideoCall | ConversationAction::VoiceCall))
            })
        {
            seats.push(None);
        }
        seats.push(Some(action));
    }
    seats
}

/// Whether the verified badge stands beside the header
/// title: the chat record's own verified standing whole,
/// the egui header read. The live adapter stamps it from
/// the envelope's asserted top tier for a business, the
/// channel record's server flag, and the bot flag for
/// Meta AI, so a certified business name alone never
/// badges and every kind that carries the standing
/// paints it in the 16 pt seat at 15 pt in the badge
/// fill, the egui geometry.
#[must_use]
pub fn header_badge_stands(chat: &Chat) -> bool {
    chat.verified
}

#[allow(clippy::too_many_arguments)]
fn header<T: 'static>(
    theme: Theme,
    chat: &Chat,
    own_profile_name: &str,
    typing: Option<&str>,
    locale: Locale,
    show_back: bool,
    focused_stop: Option<&str>,
    cx: &mut Context<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let presence = if typing.is_some() {
        i18n::t("conversation.typing", locale).to_owned()
    } else {
        chat.subtitle.clone()
    };
    let presence_color = if typing.is_some() { colors.accent } else { colors.text_secondary };

    // The single-pane way back, in the header row before
    // the avatar at the egui seat (a 32 pt icon button),
    // never a side rail eating conversation width: the
    // native phone header anatomy. Its ring is the
    // registry stop the shell registers beside it.
    let back = show_back.then(|| {
        a11y::button(i18n::t("common.back", locale))
            .with_accessibility_id("shell-back")
            .apply(
                div()
                    .id("shell-back")
                    .size(px(32.0))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |style| style.bg(colors.bg_search.gpui()))
                    .when(focused_stop == Some("shell-back"), |button| {
                        button.border_2().border_color(colors.focus_ring.gpui())
                    })
                    .child(icons::element_resting(
                        Icon::ChevronLeft,
                        icons::SIZE_MENU,
                        colors.text_secondary,
                    )),
            )
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, ConversationAction::Back, cx);
            }))
    });

    // The title never wraps: a long group or chat name
    // ellipsizes on the header's one title line, the
    // native header, with the badge past the title ink.
    let title = crate::chat_list::display_title(chat, own_profile_name, locale);
    let identity = a11y::button(title.clone())
        .with_description(presence.clone())
        .apply(
            div()
                .id("conversation-identity")
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .cursor_pointer()
                .child(avatar(theme, chat))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .min_w(px(0.0))
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .truncate()
                                        .whitespace_nowrap()
                                        .text_color(colors.text_primary.gpui())
                                        .text_size(px(HEADER_TITLE_SIZE))
                                        .font_weight(FontWeight::MEDIUM)
                                        .line_height(px(theme.type_scale.leading_body2))
                                        .child(title),
                                )
                                .when(header_badge_stands(chat), |line| {
                                    line.child(
                                        div()
                                            .size(px(16.0))
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icons::element(
                                                Icon::Verified,
                                                15.0,
                                                colors.badge_bg,
                                                true,
                                            )),
                                    )
                                }),
                        )
                        .when(!presence.is_empty(), |col| {
                            col.child(
                                // The presence line never wraps:
                                // a long participant list
                                // ellipsizes on this one line,
                                // the native header.
                                div()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .truncate()
                                    .whitespace_nowrap()
                                    .text_color(presence_color.gpui())
                                    .text_size(px(PRESENCE_SIZE))
                                    .line_height(px(theme.type_scale.leading_caption))
                                    .child(presence),
                            )
                        }),
                ),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, ConversationAction::OpenInfo, cx);
        }));

    let buttons: Vec<gpui::AnyElement> = header_seats(chat)
        .into_iter()
        .enumerate()
        .map(|(index, seat)| {
            let Some(action) = seat else {
                // The rule seat: a 1 pt hairline centred
                // in its 9 by 24 pt allocation, never a
                // focus stop or a click target.
                return div()
                    .w(px(HEADER_RULE_W))
                    .h(px(HEADER_RULE_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().w(px(1.0)).h_full().bg(colors.border.gpui()))
                    .into_any_element();
            };
            let (icon, label) = match action {
                ConversationAction::VideoCall => {
                    (Icon::Videocam, i18n::t("conversation.video_call", locale))
                }
                ConversationAction::VoiceCall => {
                    (Icon::Phone, i18n::t("conversation.voice_call", locale))
                }
                ConversationAction::Search => {
                    (Icon::Search, i18n::t("search.in_chat_hint", locale))
                }
                _ => (Icon::MoreVert, i18n::t("conversation.more_options", locale)),
            };
            a11y::button(label)
                .apply(
                    div()
                        .id(("conversation-action", index))
                        .size(px(40.0))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |style| style.bg(colors.bg_search.gpui()))
                        .child(icons::element_resting(
                            icon,
                            icons::SIZE_MENU,
                            colors.text_secondary,
                        )),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, action, cx);
                }))
                .into_any_element()
        })
        .collect();

    div()
        .h(px(theme.layout.header))
        .flex_none()
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .justify_between()
        .bg(colors.bg_panel.gpui())
        .border_b_1()
        .border_color(colors.border.gpui())
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s1))
                .children(back)
                .child(identity),
        )
        .child(div().flex_none().flex().items_center().gap(px(theme.spacing.s1)).children(buttons))
}

/// Header avatar through the shared facade: a delivered
/// profile photo as itself, the plain loading disc while
/// its fetch is still in flight, otherwise the
/// silhouette in the identity tint pair for a person,
/// named or a bare number alike, the group silhouette
/// on its circle for a group, and the official avatar
/// form, the WDS flower in its measured gradient
/// filling the white disc, for the Meta AI bot (the
/// model's `meta_ai` flag, never the display name). No presence dot: WhatsApp shows
/// online state as the subtitle text only, never as a
/// badge on the avatar.
fn avatar(theme: Theme, chat: &Chat) -> gpui::AnyElement {
    crate::avatar::seeded_bytes_state(
        theme,
        &chat.name,
        crate::avatar::AvatarKind::for_chat(chat),
        &header_photo_state(chat),
        theme.layout.avatar_header,
        chat.avatar_seed,
    )
}

/// The header picture state off the chat row whole:
/// delivered bytes win, a fetch still in flight reads
/// `Loading`, and anything else is known-absent.
fn header_photo_state(chat: &Chat) -> crate::avatar::AvatarPhotoBytes {
    crate::avatar::avatar_photo_state(chat.photo.as_ref(), chat.photo_loading)
}

/// Width of the group sender-avatar column reserved at the
/// left of incoming group bubbles: a 26 pt disc plus the gap
/// to the bubble (the egui stream's `AVATAR_SLOT`).
const SENDER_AVATAR_SLOT: f32 = 36.0;
/// The sender avatar disc diameter (the egui painter's
/// 13 pt radius).
const SENDER_AVATAR: f32 = 26.0;

/// The reserved sender-avatar column: the disc paints only
/// on the run's last bubble, bottom-aligned with it,
/// through the shared facade with the sender record's
/// picture state whole: the photo when it landed, the
/// plain tile disc while its fetch is still in flight,
/// and the sender's silhouette in their own
/// tint pair only when no picture stands behind the seat,
/// the egui `paint_sender_avatar` dispatch. The other
/// bubbles of the run keep the empty seat so their edges
/// align.
/// The tint seed behind one group sender seat: the
/// author's wire identity when the message stated one,
/// so the disc wears the chat list tint for that member
/// and a rename never recolors it, and the display name
/// only for a message that stated no address (the demo
/// fixtures, an archive row filed before the address was
/// kept), the same identity key the run grouping and
/// the seat photo lookup already stand on.
fn sender_avatar_seed(row: &MessageRow) -> u8 {
    match (&row.message.sender, row.message.sender_jid.as_deref()) {
        (Sender::Other(_), Some(address)) if !address.is_empty() => {
            crate::avatar::seed_for_identity(address)
        }
        (Sender::Other(name), _) => crate::avatar::seed_for(name),
        (Sender::Me, _) => 0,
    }
}

fn sender_avatar_seat(theme: Theme, row: &MessageRow) -> Div {
    let seat = div().w(px(SENDER_AVATAR_SLOT)).flex_none().flex();
    match (&row.message.sender, row.show_avatar) {
        (Sender::Other(name), true) => {
            seat.child(div().ml(px(1.0)).mb(px(1.0)).child(crate::avatar::seeded_bytes_state(
                theme,
                name,
                crate::avatar::AvatarKind::Person,
                &row.sender_photo,
                SENDER_AVATAR,
                sender_avatar_seed(row),
            )))
        }
        _ => seat,
    }
}

// ----------------------------------------------------------------
// Stream rows
// ----------------------------------------------------------------

fn row_element<T: 'static>(
    theme: Theme,
    row: &ConversationRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    gif_frame: Option<&(MessageId, ImageSource)>,
) -> Div {
    match row {
        ConversationRow::DateChip(label) => {
            let top = date_chip_top_pad(room.index);
            if room.date_chip_suppressed {
                system_row(room.margin, top, SEPARATOR_GAP, date_chip_spacer(theme))
            } else {
                system_row(
                    room.margin,
                    top,
                    SEPARATOR_GAP,
                    date_separator(theme, label, room.index),
                )
            }
        }
        ConversationRow::UnreadDivider(count) => {
            unread_divider_row(theme, room.margin, *count, locale)
        }
        ConversationRow::EncryptionNotice => {
            let body = i18n::t("conversation.encryption_notice", locale);
            let mut card = encryption_card(theme, locale, room);
            if notice_learn_more_span(body).is_some() {
                let weak = weak.clone();
                card = a11y::link(body.to_owned()).apply(card.cursor_pointer()).on_click(
                    move |_event, _window, app| {
                        let _ = weak.update(app, |this, cx| {
                            on_action(this, ConversationAction::OpenEncryptionNotice, cx);
                        });
                    },
                );
            }
            system_row(room.margin, 0.0, SEPARATOR_GAP, card)
        }
        ConversationRow::Message(row) => {
            message_row(theme, row, locale, room, weak, on_action, gif_frame)
        }
        ConversationRow::Album(items) => {
            album_row(theme, items, locale, room, weak, on_action, gif_frame)
        }
        ConversationRow::Typing(_name) => typing_row(theme, room.margin),
        ConversationRow::HistoryBoundary(label) => system_row(
            room.margin,
            SEPARATOR_GAP,
            SEPARATOR_GAP,
            history_boundary_pill(theme, label),
        ),
        ConversationRow::HistoryLoading => div().w_full().child(history_loading_row(theme, locale, room)),
    }
}

/// The space above a date chip row: the stream's top
/// step for the first row, nothing later, where the
/// previous bubble's after-space already stands
/// between the run and the chip, the egui stream
/// rhythm whole.
fn date_chip_top_pad(index: usize) -> f32 {
    if index == 0 {
        SEPARATOR_GAP
    } else {
        0.0
    }
}

/// Centered system row: the caller names the space
/// above and after it, because the egui stream puts
/// each row's breathing room after the row before
/// it, never as a fixed pad on every system row.
fn system_row(margin: f32, top: f32, bottom: f32, chip: impl IntoElement) -> Div {
    // Stray row measures rest finite instead of
    // padding the chip without bound.
    let margin = if margin.is_finite() { margin.clamp(0.0, 16_384.0) } else { 0.0 };
    let top = if top.is_finite() { top.clamp(0.0, 16_384.0) } else { 0.0 };
    let bottom = if bottom.is_finite() { bottom.clamp(0.0, 16_384.0) } else { 0.0 };
    div().w_full().flex().justify_center().px(px(margin)).pt(px(top)).pb(px(bottom)).child(chip)
}

/// Day separator: the small solid pill of the system family.
fn date_chip(theme: Theme, label: &str) -> Div {
    system_chip(theme, label, theme.colors.text_secondary)
}

/// The one accessibility node a day separator carries:
/// a static label naming the day, never focusable.
/// Whichever seat paints the day text carries this
/// node under the chip row's own element id, the
/// in-flow chip while it stands whole and the
/// floating pill while it stands for that chip, so
/// assistive technology meets the day once, as the
/// same node moving seats, never as the floating
/// pill's plain text beside the in-flow chip's. The
/// pinned gpui-ce has no `aria_hidden` to hide one
/// painted seat behind the other, and hiding the
/// floating pill would drop the day from the tree
/// altogether once its chip row scrolls off, so the
/// node rides the painted pill instead.
fn date_separator_a11y(label: &str) -> a11y::A11y {
    a11y::A11y::new(Role::Label, label.to_owned())
}

/// A day separator in its painted seat: the date
/// chip's own surface, carrying the separator's one
/// accessibility node under the chip row's index.
fn date_separator(theme: Theme, label: &str, chip_ix: usize) -> Stateful<Div> {
    date_separator_a11y(label)
        .apply(date_chip(theme, label).id(("conversation-date-chip", chip_ix)))
}

/// The empty seat a date chip leaves while the floating
/// pill stands for it: no paint, no text, and no
/// accessibility node, at the chip's own height inside
/// the same system row, so the row keeps its height
/// and the stream does not jump. The floating pill
/// carries the day's one node while this seat stands.
fn date_chip_spacer(theme: Theme) -> Div {
    div().flex_none().h(px(system_chip_height(theme)))
}

/// The painted height of a system chip: its vertical
/// padding and hairline borders around one caption line.
/// The caption leading is pinned on the chip itself, so
/// this number is the layout height, not an estimate.
#[must_use]
pub fn system_chip_height(theme: Theme) -> f32 {
    2.0 * theme.spacing.s1_5 + 2.0 + theme.type_scale.leading_caption
}

/// The day label the floating date pill carries, or
/// `None` while the in-flow chip stands whole.
#[must_use]
pub fn floating_date_label(
    rows: &[ConversationRow],
    top_item_ix: usize,
    offset_in_item: f32,
    clip_offset: f32,
) -> Option<&str> {
    floating_date_chip(rows, top_item_ix, offset_in_item, clip_offset)
        .map(|(_chip_ix, label)| label)
}

/// The chip row the floating date pill stands for, with
/// the day label it carries, or `None` while the in-flow
/// chip stands whole. Header and stream are column
/// siblings, so the chip clips at the stream's top edge
/// once its row scrolls past it, the clipped pill in
/// the batch fifty-four shot. Native WhatsApp pins the
/// same pill below the header carrying the topmost
/// visible day; it stands down while that day's chip is
/// whole in flow, the chip row on top with the offset
/// still inside its top pad (`clip_offset`). Past that
/// pad the floating pill stands and the named chip row
/// stops painting in flow: the chip would otherwise
/// stay partly visible under the stream's top edge
/// until the offset passes the pad plus the chip
/// height, showing the same day twice for that stretch
/// of scroll. The row keeps its height through
/// `date_chip_spacer`, so only the paint changes.
fn floating_date_chip(
    rows: &[ConversationRow],
    top_item_ix: usize,
    offset_in_item: f32,
    clip_offset: f32,
) -> Option<(usize, &str)> {
    if rows.is_empty() || !offset_in_item.is_finite() {
        return None;
    }
    let top = top_item_ix.min(rows.len() - 1);
    let (chip_ix, label) =
        rows[..=top].iter().enumerate().rev().find_map(|(ix, row)| match row {
            ConversationRow::DateChip(label) => Some((ix, label.as_str())),
            _ => None,
        })?;
    if chip_ix == top && offset_in_item <= clip_offset {
        return None;
    }
    Some((chip_ix, label))
}

/// The floating date pill pinned below the header: the
/// in-flow chip's own surface, centred over the stream
/// 12 pt under the stream's top edge, so its top
/// stands clear of the header's bottom edge and the
/// pill paints whole. It carries
/// the chip row's accessibility node under that row's
/// own id while it stands for the chip, the day's one
/// representation in the tree.
fn floating_date_pill(theme: Theme, label: &str, chip_ix: usize) -> Div {
    div()
        .absolute()
        .top(px(theme.spacing.s3))
        .left(px(theme.spacing.s4))
        .right(px(theme.spacing.s4))
        .flex()
        .justify_center()
        .child(date_separator(theme, label, chip_ix))
}

/// The system family's small solid pill in one ink: the date
/// chip in the secondary tone, the unread divider's pill in
/// the accent, the egui `paint_system_pill` date surface.
fn system_chip(theme: Theme, label: &str, ink: crate::theme::Color) -> Div {
    let colors = theme.colors;
    div()
        .flex_none()
        .max_w_full()
        .min_w(px(0.0))
        .overflow_hidden()
        .truncate()
        .whitespace_nowrap()
        .px(px(theme.spacing.s3))
        .py(px(theme.spacing.s1_5))
        .rounded(px(theme.radius.micro))
        .border_1()
        .border_color(colors.border.gpui())
        .bg(colors.bg_panel_alt.gpui())
        .shadow_sm()
        .text_color(ink.gpui())
        .text_size(px(theme.type_scale.caption))
        .line_height(px(theme.type_scale.leading_caption))
        .child(label.to_owned())
}

/// The share of the stream width a system notice chip may
/// take before its label wraps, the egui
/// `system_pill_layout` event measure whole: the wrap
/// width is 85 percent of the available stream width,
/// the chip padding inside that share.
const SYSTEM_CHIP_WRAP_SHARE: f32 = 0.85;

/// The widest a system notice chip may paint in a pane of
/// `pane_width` points beside the stream `margin`: the
/// native 85 percent share of the stream width between
/// the margins, so a long pin, album or channel comment
/// label wraps onto further centered lines instead of
/// truncating on one. An unknown pane width keeps the
/// notice card's 560 pt fallback measure, and the row
/// margins still bound the chip on a narrower pane.
#[must_use]
pub fn system_chip_wrap_width(pane_width: f32, margin: f32) -> f32 {
    if !pane_width.is_finite() || pane_width <= 0.0 {
        return 560.0;
    }
    let margin = if margin.is_finite() { margin.clamp(0.0, 16_384.0) } else { 0.0 };
    let stream = (pane_width - 2.0 * margin).max(0.0);
    (stream * SYSTEM_CHIP_WRAP_SHARE).clamp(0.0, 16_384.0)
}

/// One system notice chip: the date chip's surface and
/// seat, but the label wraps over as many centered lines
/// as it needs at the native share of the stream width,
/// the egui `system_chip` event pill whole. The short
/// date and unread labels keep the one-line chip above,
/// whose fixed height the floating date pill seats on;
/// a typed summary label has no such seat, so it grows
/// by one caption line per wrapped line inside the same
/// 12 pt side and 6 pt vertical padding.
fn system_notice_chip(theme: Theme, label: &str, room: StreamRoom) -> Div {
    let colors = theme.colors;
    div()
        .max_w(px(system_chip_wrap_width(room.pane_width, room.margin)))
        .min_w(px(0.0))
        .px(px(theme.spacing.s3))
        .py(px(theme.spacing.s1_5))
        .rounded(px(theme.radius.micro))
        .border_1()
        .border_color(colors.border.gpui())
        .bg(colors.bg_panel_alt.gpui())
        .shadow_sm()
        .text_color(colors.text_secondary.gpui())
        .text_size(px(theme.type_scale.caption))
        .line_height(px(theme.type_scale.leading_caption))
        .text_center()
        .child(label.to_owned())
}

/// The unread divider: a hairline across the stream with the
/// system pill in the middle carrying the unread count as it
/// was when the chat was opened, its label the catalog pair
/// the badge already speaks. Only the accent text and the
/// hairline are the divider's own, the egui
/// `unread_divider_row` whole: a 28 pt row, the line through
/// its centre behind the pill.
fn unread_divider_row(theme: Theme, margin: f32, count: u32, locale: Locale) -> Div {
    // A stray margin rests finite beside the guarded
    // system row instead of padding without bound.
    let margin = if margin.is_finite() { margin.clamp(0.0, 16_384.0) } else { 0.0 };
    let colors = theme.colors;
    let label = a11y::unread_badge_label(count, locale).unwrap_or_default();
    let hairline = || div().flex_1().h(px(1.0)).bg(colors.border.gpui());
    div().w_full().flex().items_center().px(px(margin)).pb(px(SEPARATOR_GAP)).child(
        div()
            .flex_1()
            .h(px(28.0))
            .flex()
            .items_center()
            .child(hairline())
            .child(system_chip(theme, &label, colors.accent))
            .child(hairline()),
    )
}

/// The synthetic encryption notice at the head of
/// the stream: the standing card in WhatsApp's full
/// wording, its learn-more span the card's tap
/// target like a stored notice. A stored wire
/// notice paints through the same card with its
/// own body.
fn encryption_card(theme: Theme, locale: Locale, room: StreamRoom) -> Stateful<Div> {
    notice_card(
        theme,
        NoticeKind::Encryption,
        i18n::t("conversation.encryption_notice", locale),
        room,
    )
}

/// One official notice card: a centered tinted card
/// in the notice family's own tones (the theme's
/// notice tokens), its text centered with the
/// trailing learn-more span in the bold face, the
/// egui `notice_card` whole. The card is never a
/// participant bubble: no selection, no reply, no
/// context menu; its one action is the learn-more
/// span's, wired by the caller when a stored notice
/// carries the span.
fn notice_card(theme: Theme, kind: NoticeKind, body: &str, room: StreamRoom) -> Stateful<Div> {
    let colors = theme.colors;
    let (fill, ink, icon) = match kind {
        NoticeKind::Encryption => (colors.system_chip, colors.system_text, Some(Icon::Lock)),
        NoticeKind::Business => (colors.notice_business, colors.notice_business_text, None),
        NoticeKind::MetaAi => {
            (colors.notice_system, colors.notice_system_text, Some(Icon::Sparkles))
        }
        // The passcode notice never reaches this card
        // (its row routes to its bubble); this arm only
        // keeps the match total, the egui rule.
        NoticeKind::OneTimeCode => {
            (colors.notice_system, colors.notice_system_text, Some(Icon::Key))
        }
    };
    let max_w = if room.pane_width.is_finite() && room.pane_width > 0.0 {
        ((room.pane_width - 2.0 * room.margin) * 0.92).clamp(0.0, 16_384.0)
    } else {
        560.0
    };
    let span = notice_learn_more_span(body);
    let mut highlights = Vec::new();
    if let Some(range) = span {
        let highlight =
            HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() };
        highlights.push((range, highlight));
    }
    let text = div()
        .flex_1()
        .min_w(px(0.0))
        .text_center()
        .child(StyledText::new(body.to_owned()).with_highlights(highlights));
    let mut card = div()
        .id("conversation-notice-card")
        .max_w(px(max_w))
        .min_w(px(0.0))
        .px(px(20.0))
        .py(px(10.5))
        .rounded(px(theme.radius.panel))
        .bg(fill.gpui())
        .shadow_sm()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s2))
        .text_color(ink.gpui())
        .text_size(px(theme.type_scale.caption))
        .line_height(px(theme.type_scale.leading_caption));
    if let Some(icon) = icon {
        card = card.child(icons::element_resting(icon, icons::SIZE_BADGE, ink));
    }
    card.child(text)
}

/// The one-time passcode notice: a business content
/// placeholder masked from linked devices, rendered
/// in the incoming-bubble silhouette with the key
/// glyph and italic text, the egui
/// `otp_notice_bubble` whole. The trailing learn-more
/// span rides bold in the accent tone and the time
/// closes the bubble at its right.
fn otp_notice_bubble(theme: Theme, row: &MessageRow, locale: Locale, room: StreamRoom) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    // The passcode sentence is a fixed typed summary:
    // it paints in the caller's locale through the
    // one summary door, never the backend English.
    let painted = message
        .typed_summary_label(locale)
        .unwrap_or_else(|| message.display_text().to_owned());
    let body = painted.as_str();
    let mut highlights = Vec::new();
    if let Some(range) = notice_learn_more_span(body) {
        let highlight = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            color: Some(gpui::rgb_to_hsla(colors.accent.gpui())),
            ..Default::default()
        };
        highlights.push((range, highlight));
    }
    div().w_full().flex().px(px(room.margin)).pb(px(RUN_GAP)).child(
        div()
            .relative()
            .max_w(px(bubble_max_width(room.pane_width, 0.0, false)))
            .px(px(BUBBLE_PAD_X))
            .py(px(BUBBLE_PAD_Y))
            .rounded(px(theme.radius.bubble))
            .bg(colors.bubble_in.gpui())
            .shadow_sm()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme.spacing.s1_5))
                    .child(icons::element_resting(Icon::Key, 15.0, colors.text_secondary))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .italic()
                            .text_color(colors.text_primary.gpui())
                            .text_size(px(15.0))
                            .line_height(px(theme.type_scale.leading_body))
                            .child(StyledText::new(body.to_owned()).with_highlights(highlights)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .text_color(colors.text_faint.gpui())
                    .text_size(px(theme.type_scale.caption))
                    .child(format_clock(message.sent_at)),
            )
            .when_some(room.locate.filter(|(id, _)| *id == message.id), |bubble, (_, alpha)| {
                bubble.child(locate_overlay(theme, alpha))
            }),
    )
}

/// Typing indicator: an incoming bubble carrying three dots.
/// The history-boundary pill: a slim centered pill in
/// the system notice tones at the very top of the
/// stream, carrying the use-your-phone line whole. The
/// label wraps instead of truncating: the date it names
/// is the point of the row, and a narrow pane must not
/// clip it away, the egui pill's measure.
fn history_boundary_pill(theme: Theme, label: &str) -> Stateful<Div> {
    let colors = theme.colors;
    a11y::A11y::new(Role::Label, label.to_owned()).apply(
        div()
            .id("conversation-history-boundary")
            .max_w_full()
            .min_w(px(0.0))
            .px(px(theme.spacing.s3))
            .py(px(theme.spacing.s1_5))
            .rounded(px(theme.radius.micro))
            .bg(colors.notice_system.gpui())
            .text_color(colors.notice_system_text.gpui())
            .text_size(px(theme.type_scale.caption))
            .line_height(px(theme.type_scale.leading_caption))
            .text_center()
            .child(label.to_owned()),
    )
}

/// The older-history loading row: one centred native
/// spinner in its 72 pt block, no blank bubbles or
/// bars, the egui `loading_history` form whole. The
/// progress node alone speaks the wait.
fn history_loading_row(theme: Theme, locale: Locale, room: StreamRoom) -> Stateful<Div> {
    let label = i18n::t("conversation.loading_history", locale);
    a11y::progress(label, None).apply(
        div()
            .id("conversation-history-loading")
            .w_full()
            .h(px(72.0))
            .flex()
            .items_center()
            .justify_center()
            .child(crate::primitives::spinner(
                theme.colors.text_primary,
                24.0,
                room.spinner_now_ms,
                room.spinner_animated,
            )),
    )
}

fn typing_row(theme: Theme, margin: f32) -> Div {
    // A stray margin rests finite beside the guarded
    // system row instead of padding without bound.
    let margin = if margin.is_finite() { margin.clamp(0.0, 16_384.0) } else { 0.0 };
    let colors = theme.colors;
    div().w_full().flex().px(px(margin)).pb(px(theme.spacing.s4)).child(
        div()
            .px(px(theme.spacing.s3))
            .py(px(theme.spacing.s2_5))
            .rounded(px(theme.radius.bubble))
            .rounded_tl(px(0.0))
            .bg(colors.bubble_in.gpui())
            .shadow_sm()
            .text_color(colors.text_secondary.gpui())
            .text_size(px(theme.type_scale.body))
            .child("\u{2022}\u{2022}\u{2022}"),
    )
}

// ----------------------------------------------------------------
// Bubbles
// ----------------------------------------------------------------

/// The album card: consecutive photos and videos
/// from one sender as a single grid bubble, the egui
/// `message_album` whole. Every shown tile opens its
/// own message (a video tile opens the viewer, the
/// single-tile rule, and toggles its pick while Select
/// messages stands, the photo tile rule); a GIF tile
/// the shared player presents paints that frame over
/// its poster, the single-tile rule, so the candidate
/// the scan names is never wasted on a poster. The
/// first caption rides under
/// the grid and the last item's time and ticks close
/// the card. Reactions stay per message under the
/// card, and a run-first album carries the tail.
fn album_row<T: 'static>(
    theme: Theme,
    items: &[MessageRow],
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    gif_frame: Option<&(MessageId, ImageSource)>,
) -> Div {
    let colors = theme.colors;
    let Some(first) = items.first() else {
        return div();
    };
    let outgoing = first.message.is_outgoing();
    let channel_post = first.channel_post;
    let fill = if outgoing { colors.bubble_out } else { colors.bubble_in };
    let shown = items.len().min(ALBUM_MAX_TILES);
    let extra = if first.avatar_column { SENDER_AVATAR_SLOT } else { 0.0 };
    let avail = if room.pane_width.is_finite() && room.pane_width > 0.0 {
        (room.pane_width - 2.0 * room.margin - extra).clamp(0.0, 16_384.0)
    } else {
        ALBUM_TILE_W * 2.0 + ALBUM_GAP
    };
    let cap = bubble_max_width(room.pane_width, extra, channel_post);
    let (tile_w, tile_h, grid_w) = album_grid(avail, cap);
    let picked = room.selected.map(|set| items.iter().any(|row| set.contains(&row.message.id)));
    let focused = room.focused_pick.is_some_and(|id| items.iter().any(|row| row.message.id == id));

    let mut grid = div().flex().flex_col().gap(px(ALBUM_GAP));
    for (row_index, chunk) in items[..shown].chunks(2).enumerate() {
        let mut line = div().flex().gap(px(ALBUM_GAP));
        for (col_index, item) in chunk.iter().enumerate() {
            let index = row_index * 2 + col_index;
            line = line.child(album_tile(
                theme,
                item,
                locale,
                tile_w,
                tile_h,
                index,
                shown,
                items.len(),
                weak,
                on_action,
                gif_frame,
                room.selected.is_some(),
            ));
        }
        grid = grid.child(line);
    }

    let mut card = div()
        .id(("conversation-album", first.message.id.0 as usize))
        .relative()
        .w(px(grid_w))
        .rounded(px(theme.radius.bubble))
        .bg(fill.gpui())
        .shadow_sm()
        .flex()
        .flex_col()
        .child(grid);
    if first.first_in_run && !channel_post {
        card = card.child(tail_triangle(outgoing, fill));
    }
    if let Some(caption) = album_caption(items) {
        card = card.child(
            div().px(px(ALBUM_CAPTION_INSET)).pt(px(theme.spacing.s1)).child(text_body(
                theme,
                caption,
                weak,
                on_action,
                None,
                room.search_term,
            )),
        );
    }
    // The run's label tags, unioned in item order: the
    // card is one bubble, so its strip names every tag
    // its messages carry once.
    let mut album_tags: Vec<(String, i32)> = Vec::new();
    for item in items {
        for tag in &item.label_tags {
            if !album_tags.contains(tag) {
                album_tags.push(tag.clone());
            }
        }
    }
    if !album_tags.is_empty() {
        card = card.child(div().px(px(ALBUM_CAPTION_INSET)).child(label_strip(theme, &album_tags)));
    }
    if let Some(last) = items.last() {
        // The meta row: the last item's time and ticks,
        // right-aligned in its strip, the newest state
        // of the run.
        card = card.child(
            div().px(px(ALBUM_CAPTION_INSET)).pb(px(theme.spacing.half)).child(meta_line(
                theme,
                &last.message,
                locale,
                false,
            )),
        );
    }
    // Reaction pills stay per message under the grid,
    // exactly as they hang under bubbles.
    let reacted: Vec<&MessageRow> =
        items.iter().filter(|row| !row.message.reactions.is_empty()).collect();
    if !reacted.is_empty() {
        let mut strip =
            div().absolute().bottom(px(-REACTION_PILL_OVERHANG)).flex().gap(px(theme.spacing.s1));
        strip = if outgoing {
            strip.right(px(theme.spacing.s2))
        } else {
            strip.left(px(theme.spacing.s2))
        };
        for row in reacted {
            strip = strip.child(reaction_pill_surface(theme, &row.message.reactions));
        }
        card = card.child(strip);
    }
    if picked == Some(true) {
        card = card.child(
            div()
                .absolute()
                .left(px(-SELECTION_OVERLAY_EXPAND))
                .top(px(-SELECTION_OVERLAY_EXPAND))
                .right(px(-SELECTION_OVERLAY_EXPAND))
                .bottom(px(-SELECTION_OVERLAY_EXPAND))
                .rounded(px(theme.radius.bubble + 2.0))
                .bg(selection_wash(colors.accent).gpui()),
        );
    }
    if let Some(picked) = picked {
        card = card.child(select_disc(theme, picked));
    }
    if picked.is_some() && focused {
        card = card.child(
            div()
                .absolute()
                .left(px(-SELECTION_OVERLAY_EXPAND))
                .top(px(-SELECTION_OVERLAY_EXPAND))
                .right(px(-SELECTION_OVERLAY_EXPAND))
                .bottom(px(-SELECTION_OVERLAY_EXPAND))
                .rounded(px(theme.radius.bubble + 2.0))
                .border_2()
                .border_color(colors.accent.gpui()),
        );
    }
    // The album is one bubble: a locate landing on
    // any tile washes the whole card, painted last
    // over the selection wash and ring, the egui
    // paint order.
    if let Some((id, alpha)) = room.locate {
        if items.iter().any(|row| row.message.id == id) {
            card = card.child(locate_overlay(theme, alpha));
        }
    }

    // The album card closes its run segment: the run
    // gap after it either way, reacted or not, the
    // egui album after-space whole.
    let bottom = RUN_GAP;
    let line = if first.avatar_column {
        // The avatar disc paints under the run's last
        // bubble; an album is the whole run segment, so
        // the seat reads the last item's standing.
        let mut seat_row = first.clone();
        seat_row.show_avatar = items.last().is_some_and(|row| row.show_avatar);
        div().flex().items_end().child(sender_avatar_seat(theme, &seat_row)).child(card)
    } else {
        div().flex().child(card)
    };
    div()
        .w_full()
        .flex()
        .px(px(room.margin))
        .pb(px(bottom))
        .when(channel_post, |row| row.justify_center())
        .when(outgoing && !channel_post, |row| row.justify_end())
        .child(line)
}

/// One album tile: the item's own pixels cover-cropped
/// into the cell, or the neutral tile rung until they
/// resolve, never a borrowed photo. Videos wear the
/// play disc; the last shown tile carries the `+N`
/// overlay when the run outgrows the grid. The tile's
/// outer corners follow the bubble radius where it
/// meets the card's top corners, inner corners the
/// micro step, the egui tile radius rule.
#[allow(clippy::too_many_arguments)]
fn album_tile<T: 'static>(
    theme: Theme,
    item: &MessageRow,
    locale: Locale,
    tile_w: f32,
    tile_h: f32,
    index: usize,
    shown: usize,
    total: usize,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    gif_frame: Option<&(MessageId, ImageSource)>,
    selecting: bool,
) -> Stateful<Div> {
    let colors = theme.colors;
    let message = &item.message;
    let outer = px(theme.radius.bubble);
    let inner = px(theme.radius.micro);
    // The presented GIF frame belongs to this tile
    // only, the single video tile rule: a frame keyed
    // to another message, or standing on a plain
    // video, never paints here.
    let live_frame = gif_frame
        .filter(|(id, _)| *id == message.id && message.gif_playback)
        .map(|(_, source)| source.clone());
    let animating = live_frame.is_some();
    let content: AnyElement = match live_frame {
        Some(source) => {
            img(source).w(px(tile_w)).h(px(tile_h)).object_fit(ObjectFit::Cover).into_any_element()
        }
        None => match item.photo.as_deref().and_then(crate::avatar::media_source) {
            Some(source) => img(source)
                .w(px(tile_w))
                .h(px(tile_h))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            // A video cell with no poster stands on the
            // plain tile rung under its play disc, the
            // native undownloaded tile: no videocam mark
            // clashing under the disc and no fake frame.
            // A photo cell keeps its image mark.
            None if message.kind == MessageKind::Video => {
                div().w(px(tile_w)).h(px(tile_h)).bg(colors.bg_tile.gpui()).into_any_element()
            }
            None => div()
                .w(px(tile_w))
                .h(px(tile_h))
                .bg(colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(Icon::Image, icons::SIZE_LARGE, colors.text_faint))
                .into_any_element(),
        },
    };
    let mut tile = div()
        .id(("conversation-album-tile", message.id.0 as usize))
        .relative()
        .w(px(tile_w))
        .h(px(tile_h))
        .flex_none()
        .overflow_hidden()
        .bg(colors.bg_tile.gpui())
        .cursor_pointer()
        .rounded_tl(if index == 0 { outer } else { inner })
        .rounded_tr(if index < 2 && (index == 1 || shown == 1) { outer } else { inner })
        .rounded_bl(inner)
        .rounded_br(inner)
        .child(content);
    if message.kind == MessageKind::Video && !animating {
        tile = tile.child(
            div()
                .absolute()
                .left(px((tile_w - 28.0) / 2.0))
                .top(px((tile_h - 28.0) / 2.0))
                .size(px(28.0))
                .rounded_full()
                .bg(colors.modal_backdrop.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_selected(
                    Icon::Play,
                    icons::SIZE_ROW,
                    crate::theme::Color::opaque(0xFF_FFFF),
                )),
        );
    }
    // The stated length on its scrim at the cell's
    // bottom left, the native album video cell; the
    // +N overlay tile stands without it.
    if message.kind == MessageKind::Video
        && !animating
        && message.video_secs > 0
        && !(index == shown - 1 && total > shown)
    {
        tile = tile.child(
            div()
                .absolute()
                .left(px(theme.spacing.s1))
                .bottom(px(theme.spacing.s1))
                .px(px(theme.spacing.s1))
                .py(px(1.0))
                .rounded(px(theme.radius.hairline))
                .bg(colors.modal_backdrop.gpui())
                .text_color(crate::theme::Color::opaque(0xFF_FFFF).gpui())
                .text_size(px(theme.type_scale.caption))
                .child(crate::model::voice_duration_label(message.video_secs)),
        );
    }
    if index == shown - 1 && total > shown {
        tile = tile.child(
            div()
                .absolute()
                .inset_0()
                .bg(colors.modal_backdrop.gpui())
                .flex()
                .items_center()
                .justify_center()
                .text_color(crate::theme::Color::opaque(0xFF_FFFF).gpui())
                .text_size(px(20.0))
                .child(format!("+{}", total - shown)),
        );
    }
    let label = i18n::t(
        if message.kind == MessageKind::Video {
            "profile.gallery_video"
        } else {
            "profile.gallery_photo"
        },
        locale,
    );
    let id = message.id;
    let weak_press = weak.clone();
    let weak_click = weak.clone();
    let is_video = message.kind == MessageKind::Video;
    a11y::button(label)
        .apply(tile)
        .on_mouse_down(MouseButton::Left, move |event, _window, app| {
            let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
            let _ = weak_press.update(app, |this, cx| {
                on_action(this, ConversationAction::MessageAnchor(id, x, y), cx);
            });
        })
        .on_click(move |_event, _window, app| {
            let _ = weak_click.update(app, |this, cx| {
                if is_video && !selecting {
                    cx.stop_propagation();
                    on_action(this, ConversationAction::OpenVideo(id), cx);
                } else {
                    // A photo tile, and any tile while
                    // Select messages stands: the shell
                    // toggles this item's pick on
                    // `Message`, so an album video is
                    // selectable by its tile exactly as
                    // an album photo is.
                    on_action(this, ConversationAction::Message(id), cx);
                }
            });
        })
}

fn message_row<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    gif_frame: Option<&(MessageId, ImageSource)>,
) -> Div {
    let message = &row.message;
    // Official notices paint their own rows, never a
    // participant bubble: the stub notices are the
    // centered cards, the passcode notice keeps its
    // incoming-bubble silhouette, the egui stream
    // interception whole.
    if matches!(message.kind, MessageKind::Unsupported | MessageKind::System) {
        // One quiet centered system chip, never a
        // participant bubble with a sender header: the
        // unsupported line carries the not-supported
        // notice (its payload kind stays in the preview
        // and search body), and a typed summary carries
        // its own label, so a pin, an album header or a
        // channel comment reads as the native system
        // row, the egui `system_chip` whole.
        // A locate can target this row: the wash
        // covers the whole notice row expanded past
        // it, the egui notice rect, never only the
        // centered chip.
        // A fixed typed summary (pin, album, channel
        // comment) paints its catalog label in the
        // caller's locale; a summary carrying its own
        // words keeps them as stated.
        let label = if message.kind == MessageKind::System {
            message
                .typed_summary_label(locale)
                .unwrap_or_else(|| message.display_text().to_owned())
        } else {
            i18n::t("conversation.unsupported", locale).to_owned()
        };
        let row = system_row(room.margin, 0.0, RUN_GAP, system_notice_chip(theme, &label, room));
        return match room.locate {
            Some((id, alpha)) if id == message.id => {
                div().relative().w_full().child(row).child(locate_overlay(theme, alpha))
            }
            _ => row,
        };
    }
    if let Some(kind) = message.notice {
        if kind == NoticeKind::OneTimeCode {
            return otp_notice_bubble(theme, row, locale, room);
        }
        // An official notice sentence is a fixed typed
        // summary: it paints in the caller's locale
        // through the one summary door; a notice
        // carrying its own words stands as stated.
        let painted = message
            .typed_summary_label(locale)
            .unwrap_or_else(|| message.display_text().to_owned());
        let mut card = notice_card(theme, kind, &painted, room);
        if notice_learn_more_span(&painted).is_some() {
            let weak = weak.clone();
            let id = message.id;
            card = a11y::link(painted.clone())
                .apply(card.cursor_pointer())
                .on_click(move |_event, _window, app| {
                    let _ = weak.update(app, |this, cx| {
                        on_action(this, ConversationAction::OpenNotice(id), cx);
                    });
                });
        }
        // A locate landing on a notice washes its
        // card expanded past it, the bubble rect
        // rule the egui stream paints notices under.
        let card = match room.locate {
            Some((id, alpha)) if id == message.id => {
                div().relative().child(card).child(locate_overlay(theme, alpha)).into_any_element()
            }
            _ => card.into_any_element(),
        };
        return system_row(room.margin, 0.0, RUN_GAP, card);
    }
    let outgoing = message.is_outgoing();
    let failed = outgoing && message.status == MessageStatus::Failed;
    let bottom = bubble_bottom_gap(row.last_in_run, !message.reactions.is_empty());

    // Room the row furniture beside the bubble takes
    // from a capped card: the avatar seat, or the
    // failed disc with its gap.
    let room = StreamRoom {
        extra: if row.avatar_column {
            SENDER_AVATAR_SLOT
        } else if failed {
            FAILED_DISC + theme.spacing.s2
        } else {
            0.0
        },
        ..room
    };
    let bubble = bubble(theme, row, locale, room, weak, on_action, gif_frame);
    let line = if row.avatar_column {
        div().flex().items_end().child(sender_avatar_seat(theme, row)).child(bubble)
    } else if failed {
        div()
            .flex()
            .items_center()
            .gap(px(theme.spacing.s2))
            .child(failed_disc(theme, message.id, locale, weak, on_action))
            .child(bubble)
    } else {
        div().flex().child(bubble)
    };

    div()
        .w_full()
        .flex()
        .px(px(room.margin))
        .pb(px(bottom))
        .when(row.channel_post, |row| row.justify_center())
        .when(outgoing && !row.channel_post, |row| row.justify_end())
        .child(line)
}

/// The bubble label strip: tag pills wrapping on their
/// own line, the egui strip geometry (20 pt pills, 6 pt
/// gaps).
fn label_strip(theme: Theme, tags: &[(String, i32)]) -> Div {
    div()
        .pt(px(theme.spacing.half))
        .flex()
        .flex_wrap()
        .gap(px(6.0))
        .children(tags.iter().map(|(name, color)| label_tag_pill(theme, name, *color)))
}

fn bubble<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    gif_frame: Option<&(MessageId, ImageSource)>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let message = &row.message;
    let outgoing = message.is_outgoing();
    // Select messages: a picked bubble stands under the
    // accent wash, the egui overlay's alpha over a rect
    // expanded past the bubble, never a mix into the
    // bubble fill.
    let picked = room.selected.map(|set| set.contains(&message.id));
    let fill = if outgoing { colors.bubble_out } else { colors.bubble_in };
    // A bare sticker: the artwork stands transparent
    // with no bubble fill, padding, shadow or tail,
    // and the timestamp rides in its own pill below
    // the artwork, the egui bare sticker whole. A
    // deleted sticker's tombstone and a spent
    // view-once sticker's receipt keep the bubble, and
    // a channel post keeps its card column.
    let bare_sticker = sticker_tap_opens_pack(message, row.channel_post);
    let radius = px(theme.radius.bubble);
    // The width cap is the egui bubble law: 0.72 of
    // the stream beside the row furniture, at most
    // 620; a channel post fills its column to 760.
    let max_w = bubble_max_width(room.pane_width, room.extra, row.channel_post);

    // Radius 12 on every corner; the first bubble of
    // a run grows the tail triangle fused to its
    // sender-side top corner, straddling the arc.
    let mut bubble = div()
        .id(("conversation-message", message.id.0 as usize))
        .relative()
        .max_w(px(max_w))
        .when(row.channel_post, |bubble| bubble.w(px(max_w)))
        .when(!bare_sticker, |bubble| {
            bubble.px(px(BUBBLE_PAD_X)).py(px(BUBBLE_PAD_Y)).bg(fill.gpui()).shadow_sm()
        })
        .rounded(radius)
        .text_color(colors.text_primary.gpui())
        .cursor_pointer();

    bubble = match picked {
        // While selecting, the bubble is the checkbox:
        // role and toggled state say so, the egui
        // widget-info rule.
        Some(picked) => a11y::checkbox(
            format!(
                "{}: {}",
                i18n::t("conversation.select_messages", locale),
                message.preview_in(locale)
            ),
            a11y::TriState::from_bool(picked),
        )
        .apply(bubble),
        None => a11y::button(if row.label_tags.is_empty() {
            message.preview_in(locale)
        } else {
            format!(
                "{}, {}: {}",
                message.preview_in(locale),
                i18n::t("labels.title", locale),
                row.label_tags.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ")
            )
        })
        .apply(bubble),
    };
    let weak_click = weak.clone();
    let id = message.id;
    let weak_press = weak.clone();
    bubble = bubble.on_mouse_down(gpui::MouseButton::Left, move |event, _window, app| {
        let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
        let _ = weak_press.update(app, |this, cx| {
            on_action(this, ConversationAction::MessageAnchor(id, x, y), cx);
        });
    });
    // The secondary click is the context menu door
    // for every bubble, the egui rule: it anchors at
    // the pointer and opens the message menu, so a
    // bare sticker keeps its menu here while its
    // primary tap opens the pack panel below. While
    // Select messages stands the menu stays shut and
    // the click toggles nothing, the chat list rule.
    let selecting = room.selected.is_some();
    let weak_context = weak.clone();
    bubble = bubble.on_mouse_down(gpui::MouseButton::Right, move |event, _window, app| {
        if selecting {
            return;
        }
        let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
        let _ = weak_context.update(app, |this, cx| {
            on_action(this, ConversationAction::MessageAnchor(id, x, y), cx);
            on_action(this, ConversationAction::Message(id), cx);
        });
    });
    // A bare sticker's primary tap opens its pack
    // panel, never the menu; while selecting, the
    // tap is the pick toggle like every bubble.
    let opens_pack = bare_sticker && !selecting;
    bubble = bubble.on_click(move |_event, _window, app| {
        let _ = weak_click.update(app, |this, cx| {
            let action = if opens_pack {
                ConversationAction::OpenStickerPack(id)
            } else {
                ConversationAction::Message(id)
            };
            on_action(this, action, cx);
        });
    });

    if row.first_in_run && !row.channel_post && !bare_sticker {
        bubble = bubble.child(tail_triangle(outgoing, fill));
    }
    if let Some((label, many)) = message.forwarded_label(locale) {
        bubble = bubble.child(forwarded_line(theme, label, many));
    }
    if let Some(name) = &row.sender_name {
        bubble = bubble.child(
            div()
                .pb(px(theme.spacing.half))
                .text_color(sender_name_color(theme, row.sender_color_slot).gpui())
                .text_size(px(theme.type_scale.caption))
                .child(name.clone()),
        );
    }
    if let Some(quote) = &row.quote {
        bubble = bubble.child(quote_card(theme, id, quote, fill, weak, on_action));
    }
    if message.deleted {
        // The tombstone: the native deleted sentence in
        // place of every kind's body, media included.
        bubble = bubble.child(
            div()
                .text_size(px(theme.type_scale.body))
                .line_height(px(theme.type_scale.leading_body))
                .text_color(theme.colors.text_secondary.gpui())
                .child(i18n::t(
                    if outgoing { "message.deleted_mine" } else { "message.deleted" },
                    locale,
                )),
        );
    } else {
        // The link embed card rides above the body
        // text, the egui paint order; only a text
        // message carries a preview on the wire.
        if message.kind == MessageKind::Text {
            if let Some(preview) = &message.link_preview {
                bubble = bubble
                    .child(link_preview_card(theme, row, preview, outgoing, room, weak, on_action));
            }
        }
        bubble = bubble.child(message_body(theme, row, locale, room, weak, on_action, gif_frame));
    }
    // The label strip: the message's tags as pills on
    // their own wrapping line under the content, above
    // the meta line, the egui strip placement.
    if !row.label_tags.is_empty() {
        bubble = bubble.child(label_strip(theme, &row.label_tags));
    }
    // A captionless photo carries its meta as an overlay on
    // the tile, the native placement; every other bubble
    // keeps the meta line under its body.
    if bare_sticker {
        // The timestamp pill below the artwork's
        // bottom right, the overlay pill's own form
        // standing static under a bare sticker.
        bubble = bubble.child(
            div().flex().justify_end().pt(px(theme.spacing.s1)).child(
                div()
                    .px(px(theme.spacing.s1_5))
                    .rounded_full()
                    .bg(theme.colors.modal_backdrop.gpui())
                    .child(meta_line(theme, message, locale, true)),
            ),
        );
    } else if !meta_overlays_media(message) {
        bubble = bubble.child(meta_line(theme, message, locale, false));
    }
    if !message.reactions.is_empty() {
        bubble = bubble.child(reaction_pill(theme, &message.reactions, outgoing));
    }
    if picked == Some(true) {
        // The wash paints over the whole bubble and
        // reaches past the bubble on every side
        // at the bubble radius grown by the same step,
        // the egui overlay rect.
        bubble = bubble.child(
            div()
                .absolute()
                .left(px(-SELECTION_OVERLAY_EXPAND))
                .top(px(-SELECTION_OVERLAY_EXPAND))
                .right(px(-SELECTION_OVERLAY_EXPAND))
                .bottom(px(-SELECTION_OVERLAY_EXPAND))
                .rounded(px(theme.radius.bubble + 2.0))
                .bg(selection_wash(colors.accent).gpui()),
        );
    }
    if let Some(picked) = picked {
        bubble = bubble.child(select_disc(theme, picked));
    }
    if picked.is_some() && room.focused_pick == Some(message.id) {
        // The keyboard ring on the expanded rect, the
        // egui overlay's focused stroke, painted last so
        // the disc and wash never cover it.
        bubble = bubble.child(
            div()
                .absolute()
                .left(px(-SELECTION_OVERLAY_EXPAND))
                .top(px(-SELECTION_OVERLAY_EXPAND))
                .right(px(-SELECTION_OVERLAY_EXPAND))
                .bottom(px(-SELECTION_OVERLAY_EXPAND))
                .rounded(px(theme.radius.bubble + 2.0))
                .border_2()
                .border_color(colors.accent.gpui()),
        );
    }
    if let Some((_, alpha)) = room.locate.filter(|(id, _)| *id == message.id) {
        // The locate wash paints over the whole
        // bubble last, over the selection wash, disc
        // and ring, the egui stream order.
        bubble = bubble.child(locate_overlay(theme, alpha));
    }
    bubble
}

/// The forwarded line at the top of the bubble head
/// stack: the forward glyph (doubled, overlapping by
/// 5 pt, for the many-times variant) in the faintest
/// tone, then the label in 12 pt oblique in the
/// secondary tone, the egui head line whole.
fn forwarded_line(theme: Theme, label: &str, many: bool) -> Div {
    let colors = theme.colors;
    let glyph_w = icons::SIZE_BADGE + if many { 5.0 } else { 0.0 };
    let mut glyphs = div().relative().flex_none().w(px(glyph_w)).h(px(icons::SIZE_BADGE)).child(
        div().absolute().left(px(0.0)).top(px(0.0)).child(icons::element_resting(
            Icon::Forward,
            icons::SIZE_BADGE,
            colors.text_faint,
        )),
    );
    if many {
        glyphs =
            glyphs.child(div().absolute().left(px(5.0)).top(px(0.0)).child(
                icons::element_resting(Icon::Forward, icons::SIZE_BADGE, colors.text_faint),
            ));
    }
    div().flex().items_center().gap(px(4.0)).pb(px(4.0)).child(glyphs).child(
        div()
            .italic()
            .text_color(colors.text_secondary.gpui())
            .text_size(px(12.0))
            .child(label.to_owned()),
    )
}

/// The bubble tail: the native triangle fused to
/// the top corner on the sender's side, painted as
/// a filled path in the bubble's own fill through a
/// canvas, the egui `paint_bubble_tail` whole. The
/// canvas box hangs past the corner by the tail's
/// reach; the points stand in [`tail_points`].
fn tail_triangle(outgoing: bool, fill: crate::theme::Color) -> AnyElement {
    let points = tail_points(outgoing);
    canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            let mut builder = PathBuilder::fill();
            for (index, (x, y)) in points.iter().enumerate() {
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
    .top(px(0.0))
    .when(outgoing, |tail| tail.right(px(-TAIL_REACH)))
    .when(!outgoing, |tail| tail.left(px(-TAIL_REACH)))
    .w(px(TAIL_BASE_INSET + TAIL_REACH))
    .h(px(TAIL_SIDE_DROP))
    .into_any_element()
}

/// The link embed card above a text body, the egui
/// `paint_embed` grammar: the stepped inner-card
/// fill at the bubble radius, a 3 pt accent bar over
/// the text block, the site line, the semibold title
/// on one line and the description under it. A
/// carried thumbnail takes the big-left form, a
/// square column as tall as the text block with the
/// text at its right and no bar; without one the
/// text card stands alone. A tap opens the preview
/// URL through the owner, never the bubble menu.
#[allow(clippy::too_many_arguments)]
fn link_preview_card<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    preview: &crate::model::LinkPreview,
    outgoing: bool,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let card_w = card_width_for_pane(EMBED_W, room.pane_width, room.extra);
    let text_block = div()
        .flex_1()
        .min_w(px(0.0))
        .px(px(10.0))
        .py(px(theme.spacing.s1))
        .flex()
        .flex_col()
        .child(
            div()
                .text_color(colors.text_faint.gpui())
                .text_size(px(theme.type_scale.caption))
                .line_height(px(13.0))
                .truncate()
                .child(preview_site(&preview.url)),
        )
        .child(
            div()
                .text_color(colors.text_primary.gpui())
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(preview.title.clone()),
        )
        .when(!preview.description.is_empty(), |block| {
            block.child(
                div()
                    .text_color(colors.text_secondary.gpui())
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    // Two lines at most, the egui
                    // `ellipsize_lines(.., 2)` budget: a
                    // long Open Graph description never
                    // stretches the card past it.
                    .max_h(px(32.0))
                    .overflow_hidden()
                    .child(preview.description.clone()),
            )
        });
    let mut card = div()
        .id(("conversation-link-preview", row.message.id.0 as usize))
        .mb(px(theme.spacing.s1_5))
        .w(px(card_w))
        .rounded(px(theme.radius.bubble))
        .bg(inner_fill(theme, outgoing).gpui())
        .overflow_hidden()
        .flex()
        .cursor_pointer();
    match preview.thumbnail.as_deref().and_then(crate::avatar::media_source) {
        Some(source) => {
            card = card
                .child(div().relative().w(px(EMBED_THUMB_W)).flex_none().child(
                    img(source).absolute().inset_0().size_full().object_fit(ObjectFit::Cover),
                ))
                .child(text_block);
        }
        None => {
            card =
                card.child(div().w(px(3.0)).flex_none().bg(colors.accent.gpui())).child(text_block);
        }
    }
    let id = row.message.id;
    let weak = weak.clone();
    a11y::link(preview.title.clone()).apply(card).on_click(move |_event, _window, app| {
        let _ = weak.update(app, |this, cx| {
            cx.stop_propagation();
            on_action(this, ConversationAction::OpenPreviewLink(id), cx);
        });
    })
}

/// Reply quote: inner card at the bubble radius, the quoted
/// member's color bar and sender line over a one-line preview,
/// and a quoted photo
/// or video as a thumbnail square as tall as the card at
/// its right edge, the egui quote block.
fn quote_card<T: 'static>(
    theme: Theme,
    id: MessageId,
    quote: &Quote,
    fill: crate::theme::Color,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    // The square side is the card height itself: the
    // vertical padding plus one caption line for the
    // preview and one more when the sender stands.
    let lines = if quote.sender.is_empty() { 1.0 } else { 2.0 };
    let thumb_side = 2.0 * theme.spacing.s1_5 + lines * theme.type_scale.leading_caption;
    let mut card = div()
        .id(("conversation-quote", id.0 as usize))
        .mb(px(theme.spacing.s1))
        .cursor_pointer()
        .rounded(px(theme.radius.bubble))
        .bg(fill.mix(colors.bg_chat, 0.45).gpui())
        .flex()
        .overflow_hidden()
        .child(div().w(px(3.0)).flex_none().bg(sender_name_color(theme, quote.color_slot).gpui()))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .px(px(theme.spacing.s2))
                .py(px(theme.spacing.s1_5))
                .flex()
                .flex_col()
                .when(!quote.sender.is_empty(), |card| {
                    card.child(
                        div()
                            .text_color(sender_name_color(theme, quote.color_slot).gpui())
                            .text_size(px(theme.type_scale.caption))
                            .line_height(px(theme.type_scale.leading_caption))
                            .truncate()
                            .child(quote.sender.clone()),
                    )
                })
                .child(
                    div()
                        .text_color(colors.text_secondary.gpui())
                        .h(px(theme.type_scale.leading_caption))
                        .overflow_hidden()
                        .child(rich_text::element_sized(
                            theme,
                            ("conversation-quote-rich-text", id.0 as usize),
                            id.0,
                            &quote.preview,
                            &quote.mention_spans,
                            theme.type_scale.caption,
                            theme.type_scale.leading_caption,
                            // The card is the tap target: its
                            // links paint plain in one
                            // truncated line, never as a dead
                            // keyboard stop.
                            rich_text::RichOptions::QUOTE,
                            |_index, _app| {},
                        )),
                ),
        );
    if let Some(media) = &quote.media {
        card = card.child(quote_thumbnail(theme, media, thumb_side));
    }
    // The card is the jump target, the native click
    // on a quoted reply: the tap travels to the
    // original instead of opening the quoting
    // bubble's menu, so propagation stops here.
    let target = quote.id;
    let weak = weak.clone();
    let label = if quote.sender.is_empty() {
        quote.preview.clone()
    } else {
        format!("{}: {}", quote.sender, quote.preview)
    };
    a11y::button(label).apply(card).on_click(move |_event, _window, app| {
        let _ = weak.update(app, |this, cx| {
            cx.stop_propagation();
            on_action(this, ConversationAction::QuoteJump(id, target), cx);
        });
    })
}

/// The quoted media square at the quote card's right
/// edge: the original's own bytes cover-cropped into
/// the square, the tile ground standing until pixels
/// land or when no known format claims them, and the
/// play disc over a video poster, the egui thumbnail.
fn quote_thumbnail(theme: Theme, media: &QuoteMedia, side: f32) -> Div {
    // A stray side measure rests finite instead of
    // painting an unbounded thumbnail square.
    let side = if side.is_finite() { side.clamp(0.0, 16_384.0) } else { 0.0 };
    let colors = theme.colors;
    let mut thumb = div()
        .relative()
        .w(px(side))
        .h(px(side))
        .flex_none()
        .overflow_hidden()
        .bg(colors.bg_tile.gpui());
    if let Some(source) = media.bytes().and_then(|bytes| crate::avatar::media_source(bytes)) {
        let ground = colors.bg_tile;
        thumb = thumb.child(
            img(source)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_loading(move || div().size_full().bg(ground.gpui()).into_any_element())
                .with_fallback(move || div().size_full().bg(ground.gpui()).into_any_element()),
        );
    }
    if media.is_video() {
        // The egui disc: an 18 pt scrim circle with
        // the white play glyph at the square's centre.
        let disc = 18.0;
        thumb = thumb.child(
            div()
                .absolute()
                .left(px((side - disc) / 2.0))
                .top(px((side - disc) / 2.0))
                .size(px(disc))
                .rounded_full()
                .bg(colors.modal_backdrop.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_selected(
                    Icon::Play,
                    icons::SIZE_BADGE,
                    crate::theme::ON_SCRIM,
                )),
        );
    }
    thumb
}

/// Body per message kind. Non-text kinds render their native
/// anatomy with labelled tiles until real media resolves.
fn message_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    gif_frame: Option<&(MessageId, ImageSource)>,
) -> Div {
    let message = &row.message;
    match message.kind {
        MessageKind::Text => {
            text_body(theme, row, weak, on_action, math_room(row, room), room.search_term)
        }
        MessageKind::Image => media_body(theme, row, locale, weak, on_action, room.search_term),
        MessageKind::Sticker => sticker_body(theme, row, locale),
        MessageKind::Video => {
            video_body(theme, row, locale, weak, on_action, gif_frame, room.search_term)
        }
        MessageKind::Voice => voice_body(theme, row, locale, weak, on_action),
        MessageKind::Audio => audio_body(theme, row, locale, weak, on_action),
        MessageKind::Document => {
            document_body(theme, row, locale, weak, on_action, room.search_term)
        }
        MessageKind::Location => location_body(theme, row, locale),
        MessageKind::Contact => contact_body(theme, row, locale, room, weak, on_action),
        MessageKind::Poll => poll_body(theme, row, locale, room, weak, on_action),
        MessageKind::Event => event_body(theme, row, locale, room, weak, on_action),
        MessageKind::Order => order_body(theme, row, locale, room, weak, on_action),
        MessageKind::Product => product_body(theme, row, locale, room, weak, on_action),
        MessageKind::Buttons | MessageKind::ListMsg | MessageKind::Carousel => {
            interactive_body(theme, row, locale, room, weak, on_action)
        }
        // Notices paint their own rows in
        // `message_row` and never reach the bubble
        // body; the text fallback keeps the match
        // total without inventing a second anatomy.
        MessageKind::Notice | MessageKind::Unsupported | MessageKind::System => {
            text_body(theme, row, weak, on_action, None, room.search_term)
        }
        // The undecryptable placeholder: the standard
        // sentence derived from the kind in the oblique
        // face and the secondary tone, the egui bubble
        // whole, never the sender's text styling and
        // never an empty bubble over an empty body.
        MessageKind::Unavailable => div()
            .italic()
            .text_size(px(theme.type_scale.body))
            .line_height(px(theme.type_scale.leading_body))
            .text_color(theme.colors.text_secondary.gpui())
            .child(i18n::t("message.undecryptable", locale)),
    }
}

/// The bubble inner room a Meta AI math body may typeset
/// in, or None when this row paints ordinary rich text:
/// the egui gate whole, a text kind in a Meta AI chat
/// whose body carries math outside fenced code. Captions
/// and ordinary chats never reach the math path.
fn math_room(row: &MessageRow, room: StreamRoom) -> Option<f32> {
    if !row.meta_ai
        || row.message.kind != MessageKind::Text
        || row.message.deleted
        || !latex::has_math(row.message.display_text())
    {
        return None;
    }
    Some(card_width_for_pane(MAX_BUBBLE_W - 2.0 * BUBBLE_PAD_X, room.pane_width, room.extra))
}

/// The rich text body every text-bearing bubble paints
/// through: a text message, a media caption, and the poll
/// and event fallbacks share this one path, so formatting,
/// mentions and link taps cannot drift between kinds. A
/// link tap reports its index; the owner resolves and
/// allowlists the URL from the raw body. A Meta AI math
/// body paints through `latex` instead when `math` stands.
fn text_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    math: Option<f32>,
    search_term: &str,
) -> Div {
    let message = &row.message;
    let id = message.id;
    if let Some(max_width) = math {
        if let Some(element) =
            latex::element(theme, message.display_text(), &message.mention_spans, max_width)
        {
            return div().child(element);
        }
    }
    let weak_link = weak.clone();
    div().child(rich_text::element(
        theme,
        ("conversation-rich-text", id.0 as usize),
        // The message id scopes the keyboard link
        // selection, so identical text in another
        // message never shares it.
        id.0,
        message.display_text(),
        &message.mention_spans,
        search_term,
        move |index, app| {
            let _ = weak_link.update(app, |this, cx| {
                on_action(this, ConversationAction::OpenLink(id, index), cx);
            });
        },
    ))
}

/// Whether the meta cluster overlays the media tile: only a
/// photo without a caption, exactly where native paints the
/// time and ticks over the image corner. With a caption the
/// meta line returns under the caption text.
fn meta_overlays_media(message: &Message) -> bool {
    // A view-once bubble is a sealed row, never a tile, so
    // its meta keeps the line under the body.
    !message.view_once
        && !message.video_note
        && matches!(message.kind, MessageKind::Image | MessageKind::Video)
        && message.body.is_empty()
}

/// Which view-once row a message paints, the egui
/// bubble's three states: the sealed special row with
/// its phone sentence, the opened photo or video row,
/// and the collapsed opened receipt a spent voice note
/// leaves. `None` for every message that is not
/// view-once media, so no other body can reach a sealed
/// row by accident.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewOnceRow {
    Sealed(&'static str),
    OpenedMedia,
    OpenedReceipt,
}

fn view_once_row(message: &Message) -> Option<ViewOnceRow> {
    if !message.view_once {
        return None;
    }
    Some(match message.kind {
        MessageKind::Image if message.view_once_opened => ViewOnceRow::OpenedMedia,
        MessageKind::Image => ViewOnceRow::Sealed("view_once.photo"),
        MessageKind::Video if message.view_once_opened => ViewOnceRow::OpenedMedia,
        MessageKind::Video => ViewOnceRow::Sealed("view_once.video"),
        MessageKind::Voice if message.view_once_opened => ViewOnceRow::OpenedReceipt,
        MessageKind::Voice => ViewOnceRow::Sealed("view_once.voice"),
        // A spent view-once sticker collapses to its
        // opened receipt, the egui sticker row whole; an
        // unopened one stands on the bare sticker tile
        // placeholder in `sticker_body`, never a photo
        // sentence and never bytes.
        MessageKind::Sticker if message.view_once_opened => ViewOnceRow::OpenedReceipt,
        _ => return None,
    })
}

/// Paints whichever view-once row the message stands in,
/// or `None` when it is not view-once media. The sealed
/// row is the egui `paint_view_once_special_row`
/// anatomy; the opened rows are its spent counterparts,
/// the looks-one glyph and the opened label in the
/// faint text color, with the 52 pt thumbnail square
/// standing empty for a photo or video because no
/// thumbnail ever resolved on this device. No row here
/// carries an open action, a fetch, or bytes.
fn view_once_body(theme: Theme, message: &Message, locale: Locale) -> Option<Div> {
    let colors = theme.colors;
    let faint_label = |theme: Theme| {
        div()
            .text_color(theme.colors.text_faint.gpui())
            .text_size(px(theme.type_scale.body))
            .line_height(px(theme.type_scale.leading_body))
            .child(i18n::t("message.opened", locale).to_owned())
    };
    Some(match view_once_row(message)? {
        ViewOnceRow::Sealed(key) => view_once_sealed_row(theme, i18n::t(key, locale)),
        ViewOnceRow::OpenedMedia => div()
            .w(px(VOICE_W))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s2_5))
            .child(
                div()
                    .size(px(52.0))
                    .flex_none()
                    .rounded(px(theme.radius.micro))
                    .bg(colors.bg_tile.gpui()),
            )
            .child(icons::element_resting(Icon::LooksOne, icons::SIZE_CONTROL, colors.text_faint))
            .child(faint_label(theme)),
        ViewOnceRow::OpenedReceipt => div()
            .w(px(VOICE_W))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s2_5))
            .py(px(theme.spacing.s1))
            .child(icons::element_resting(Icon::LooksOne, icons::SIZE_CONTROL, colors.text_faint))
            .child(faint_label(theme)),
    })
}

/// Photo body: the thumbnail tile, the caption under it when
/// one stands, and the meta overlay on the tile corner when
/// no caption does. Resolved model bytes paint cover-cropped
/// into the tile at its fixed measure (loading and failed
/// decode stand on the tile rung, so layout never shifts);
/// until they resolve, or when no known format claims them,
/// the tile is the native undownloaded placeholder at the
/// fallback proportion, never a fake photo and never a
/// kind label: the vector image mark alone on the tile
/// rung, the way the reference client stands a photo it
/// holds no thumbnail for.
fn media_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    search_term: &str,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    // View-once photo is the sealed row only, and its
    // opened receipt once the phone reports the view
    // spent: never a tile, never a thumbnail.
    if let Some(body) = view_once_body(theme, message, locale) {
        return body;
    }
    let content: AnyElement = match row.photo.as_deref().and_then(crate::avatar::media_source) {
        Some(source) => {
            let loading = theme;
            let fallback = theme;
            img(source)
                .w(px(MEDIA_W))
                .h(px(MEDIA_H))
                .object_fit(ObjectFit::Cover)
                .with_loading(move || {
                    div()
                        .w(px(MEDIA_W))
                        .h(px(MEDIA_H))
                        .bg(loading.colors.bg_tile.gpui())
                        .into_any_element()
                })
                .with_fallback(move || photo_placeholder(fallback).into_any_element())
                .into_any_element()
        }
        None => photo_placeholder(theme).into_any_element(),
    };
    let mut tile = div()
        .relative()
        .w(px(MEDIA_W))
        .h(px(MEDIA_H))
        .rounded(px(theme.radius.micro))
        .overflow_hidden()
        .bg(colors.bg_tile.gpui())
        .child(content);
    if meta_overlays_media(message) {
        tile = tile.child(meta_overlay(theme, message, locale));
    }
    let body = div().flex().flex_col().gap(px(theme.spacing.s1)).child(tile);
    if message.body.is_empty() {
        body
    } else {
        body.child(div().w(px(MEDIA_W)).px(px(theme.spacing.half)).child(text_body(
            theme,
            row,
            weak,
            on_action,
            None,
            search_term,
        )))
    }
}

/// The placeholder a photo tile stands on until pixels
/// resolve: the vector image mark alone, centred on the
/// theme tile rung at the tile measure and the media
/// tile radius. No kind label stands under the mark:
/// the reference client never captions an undownloaded
/// photo tile with its kind, and the video placeholder
/// beside it carries no label either, so the two
/// undownloaded tiles read as one anatomy.
fn photo_placeholder(theme: Theme) -> Div {
    let colors = theme.colors;
    div()
        .w(px(MEDIA_W))
        .h(px(MEDIA_H))
        .rounded(px(theme.radius.micro))
        .bg(colors.bg_tile.gpui())
        .flex()
        .items_center()
        .justify_center()
        .child(icons::element_resting(Icon::Image, icons::SIZE_LARGE, colors.text_faint))
}

/// A sticker's paint size, the egui `sticker_dims`
/// whole: its longest side capped at 160 with its own
/// aspect kept, a square 140 until the bytes state an
/// aspect. A stray aspect rests on the square instead
/// of painting unbounded.
fn sticker_dims(aspect: Option<f32>) -> (f32, f32) {
    match aspect {
        Some(a) if a.is_finite() && a > 0.05 && a < 20.0 => {
            if a >= 1.0 {
                (160.0, 160.0 / a)
            } else {
                (160.0 * a, 160.0)
            }
        }
        _ => (140.0, 140.0),
    }
}

/// The aspect the sticker bytes themselves state, from
/// their header alone; bytes no format claims state
/// none and the square stands.
fn sticker_aspect(bytes: &[u8]) -> Option<f32> {
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    (width > 0 && height > 0).then(|| width as f32 / height as f32)
}

/// Whether a primary tap on this bubble opens the
/// sticker pack panel instead of the message menu:
/// the bare sticker alone, the egui sticker click
/// whole. A deleted sticker is its tombstone, a
/// spent view-once sticker its opened receipt, and
/// a channel sticker post its card column; none of
/// those is artwork a pack stands behind, so their
/// tap keeps the menu. An unopened view-once
/// sticker still opens the panel, as in egui.
#[must_use]
pub fn sticker_tap_opens_pack(message: &Message, channel_post: bool) -> bool {
    message.kind == MessageKind::Sticker
        && !message.deleted
        && !(message.view_once && message.view_once_opened)
        && !channel_post
}

/// Sticker body: bare artwork at sticker size, no
/// frame, no caption, no kind label, the egui sticker
/// paint whole. Until pixels resolve, and for an
/// unopened view-once sticker whose bytes never stand
/// on this model, the rounded tile with the sticker
/// mark stands at the square measure; a spent
/// view-once sticker is its opened receipt alone.
fn sticker_body(theme: Theme, row: &MessageRow, locale: Locale) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    if message.view_once && message.view_once_opened {
        if let Some(body) = view_once_body(theme, message, locale) {
            return body;
        }
    }
    let bytes = if message.view_once { None } else { row.photo.as_deref() };
    let (w, h) = sticker_dims(bytes.and_then(sticker_aspect));
    match bytes.and_then(crate::avatar::media_source) {
        Some(source) => {
            let loading = theme;
            let fallback = theme;
            div().w(px(w)).h(px(h)).child(
                img(source)
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Contain)
                    .with_loading(move || {
                        div()
                            .w(px(w))
                            .h(px(h))
                            .rounded(px(16.0))
                            .bg(loading.colors.bg_tile.gpui())
                            .into_any_element()
                    })
                    .with_fallback(move || {
                        div()
                            .w(px(w))
                            .h(px(h))
                            .rounded(px(16.0))
                            .bg(fallback.colors.bg_tile.gpui())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::element_resting(
                                Icon::Sticker,
                                icons::SIZE_LARGE,
                                fallback.colors.text_faint,
                            ))
                            .into_any_element()
                    }),
            )
        }
        None => div()
            .w(px(w))
            .h(px(h))
            .rounded(px(16.0))
            .bg(colors.bg_tile.gpui())
            .flex()
            .items_center()
            .justify_center()
            .child(icons::element_resting(Icon::Sticker, icons::SIZE_LARGE, colors.text_faint)),
    }
}

/// The meta cluster over a captionless photo: time and ticks
/// on a translucent dark pill at the tile's bottom right,
/// readable over any pixels once they land.
fn meta_overlay(theme: Theme, message: &Message, locale: Locale) -> Div {
    div()
        .absolute()
        .right(px(theme.spacing.s2))
        .bottom(px(theme.spacing.s2))
        .px(px(theme.spacing.s1_5))
        .rounded_full()
        .bg(theme.colors.modal_backdrop.gpui())
        .child(meta_line(theme, message, locale, true))
}

/// The sealed view-once row, the egui
/// `paint_view_once_special_row` anatomy: the
/// looks-one glyph in the accent, the standard
/// sentence beside it, no thumbnail, no open action.
/// A linked device is never served view-once content,
/// so this row is the whole presentation.
fn view_once_sealed_row(theme: Theme, sentence: &str) -> Div {
    let colors = theme.colors;
    div()
        .w(px(VOICE_W))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2_5))
        .py(px(theme.spacing.s1))
        .child(icons::element_resting(Icon::LooksOne, icons::SIZE_CONTROL, colors.accent))
        .child(
            div()
                .flex_1()
                .text_color(colors.text_primary.gpui())
                .text_size(px(theme.type_scale.body))
                .line_height(px(theme.type_scale.leading_body))
                .child(sentence.to_owned()),
        )
}

/// Video body: the poster tile with the centre play
/// disc and the duration chip, the egui tile anatomy,
/// the caption under it when one stands, and the meta
/// overlay on the tile corner when no caption does.
/// The poster is the wire thumbnail or the fetched
/// hosted frame; until either resolves the tile is
/// the plain placeholder rung under the same controls,
/// never a fake frame. A GIF whose tile player
/// presents a frame paints that frame over the
/// poster instead, and the disc and duration stand
/// down under it exactly as the egui frame covers
/// them; the GIF badge rides on. A tap opens the
/// viewer stage either way. View-once video is the
/// sealed row only, GIF or not.
fn video_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    gif_frame: Option<&(MessageId, ImageSource)>,
    search_term: &str,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    if let Some(body) = view_once_body(theme, message, locale) {
        return body;
    }
    // The presented frame belongs to this tile only:
    // a frame keyed to another message, or standing
    // on a plain video, never paints here.
    // A round video note stands in the square round
    // tile, never the wide video rectangle: the wire
    // slot it arrived in is the whole distinction, and
    // the bubble is where it shows.
    let (tile_w, tile_h) = if message.video_note { (MEDIA_H, MEDIA_H) } else { (MEDIA_W, MEDIA_H) };
    let live_frame = gif_frame
        .filter(|(id, _)| *id == message.id && message.gif_playback)
        .map(|(_, source)| source.clone());
    let content: AnyElement = match live_frame {
        Some(source) => {
            img(source).w(px(tile_w)).h(px(tile_h)).object_fit(ObjectFit::Cover).into_any_element()
        }
        None => match row.photo.as_deref().and_then(crate::avatar::media_source) {
            Some(source) => {
                let loading = theme;
                let fallback = theme;
                img(source)
                    .w(px(tile_w))
                    .h(px(tile_h))
                    .object_fit(ObjectFit::Cover)
                    .with_loading(move || {
                        video_placeholder(loading, tile_w, tile_h).into_any_element()
                    })
                    .with_fallback(move || {
                        video_placeholder(fallback, tile_w, tile_h).into_any_element()
                    })
                    .into_any_element()
            }
            None => video_placeholder(theme, tile_w, tile_h).into_any_element(),
        },
    };
    let animating = matches!(gif_frame, Some((id, _)) if *id == message.id) && message.gif_playback;
    let id = message.id;
    let weak_open = weak.clone();
    let mut tile = div()
        .id(("video-tile", id.0 as usize))
        .relative()
        .w(px(tile_w))
        .h(px(tile_h))
        .rounded(if message.video_note { px(tile_w / 2.0) } else { px(theme.radius.micro) })
        .overflow_hidden()
        .bg(colors.bg_tile.gpui())
        .cursor_pointer()
        .child(content);
    // The centre disc: a dark translucent circle with
    // the solid white play glyph, the native tile. No
    // WDS play file stands in packaging/wds, so the
    // filled play outline is the solid triangle native
    // paints; the resting outline would hollow it. A GIF
    // presenting its live frame offers no disc, the
    // frame covering it in the egui paint; the tap
    // still opens the viewer.
    if !animating {
        tile = tile.child(
            div()
                .absolute()
                .left(px((tile_w - 48.0) / 2.0))
                .top(px((tile_h - 48.0) / 2.0))
                .size(px(48.0))
                .rounded_full()
                .bg(colors.modal_backdrop.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_selected(
                    Icon::Play,
                    icons::SIZE_LARGE,
                    crate::theme::Color::opaque(0xFF_FFFF),
                )),
        );
    }
    // The facts chip on its dark scrim at the tile's
    // bottom left, the native placement: the stated
    // length and size, each only when the wire stated
    // it, never an invented 0:00 or size.
    if let Some(facts) = video_tile_facts(message).filter(|_| !animating) {
        tile = tile.child(
            div()
                .absolute()
                .left(px(if message.video_note { tile_w / 2.0 - 20.0 } else { theme.spacing.s2 }))
                .bottom(px(theme.spacing.s2))
                .px(px(theme.spacing.s1_5))
                .py(px(2.0))
                .rounded(px(theme.radius.hairline))
                .bg(colors.modal_backdrop.gpui())
                .text_color(crate::theme::Color::opaque(0xFF_FFFF).gpui())
                .text_size(px(theme.type_scale.caption))
                .child(facts),
        );
    }
    if message.gif_playback {
        tile = tile.child(
            div()
                .absolute()
                .left(px(theme.spacing.s2))
                .top(px(theme.spacing.s2))
                .px(px(theme.spacing.s1_5))
                .py(px(2.0))
                .rounded(px(theme.radius.hairline))
                .bg(colors.modal_backdrop.gpui())
                .text_color(crate::theme::Color::opaque(0xFF_FFFF).gpui())
                .text_size(px(theme.type_scale.caption))
                .child("GIF"),
        );
    }
    if meta_overlays_media(message) {
        tile = tile.child(meta_overlay(theme, message, locale));
    }
    let tile = a11y::button(
        i18n::t(if message.video_note { "message.video_note" } else { "message.video" }, locale)
            .to_owned(),
    )
    .apply(tile)
    .on_click(move |_event, _window, app| {
        let _ = weak_open.update(app, |this, cx| {
            cx.stop_propagation();
            on_action(this, ConversationAction::OpenVideo(id), cx);
        });
    });
    let body = div().flex().flex_col().gap(px(theme.spacing.s1)).child(tile);
    // A video note wears no caption line, the native
    // round bubble whole; a caption the wire stated on
    // the note slot stays in the body for search and
    // previews, never painted under the circle.
    if message.body.is_empty() || message.video_note {
        body
    } else {
        body.child(div().w(px(MEDIA_W)).px(px(theme.spacing.half)).child(text_body(
            theme,
            row,
            weak,
            on_action,
            None,
            search_term,
        )))
    }
}

/// The placeholder a video tile stands on until its
/// poster resolves: the plain tile rung alone at the
/// tile measure, the native undownloaded tile. The
/// play disc and facts chip the tile paints over it
/// are the whole presentation; no videocam mark, no
/// kind label and no fake frame stand under them.
fn video_placeholder(theme: Theme, tile_w: f32, tile_h: f32) -> Div {
    // Stray tile measures rest finite instead of
    // painting the placeholder without bound.
    let tile_w = if tile_w.is_finite() { tile_w.clamp(0.0, 16_384.0) } else { 0.0 };
    let tile_h = if tile_h.is_finite() { tile_h.clamp(0.0, 16_384.0) } else { 0.0 };
    div()
        .w(px(tile_w))
        .h(px(tile_h))
        .rounded(px(theme.radius.micro))
        .bg(theme.colors.bg_tile.gpui())
}

/// The facts a video tile's chip states: the length
/// when the wire stated one and, on the wide tile,
/// the announced size when it stated one, joined the
/// native way. A round video note states its length
/// alone, its centred chip. `None` when the wire
/// stated neither, so no chip is invented.
fn video_tile_facts(message: &Message) -> Option<String> {
    let mut parts = Vec::new();
    if message.video_secs > 0 {
        parts.push(crate::model::voice_duration_label(message.video_secs));
    }
    if !message.video_note && message.video_size_bytes > 0 {
        parts.push(human_size(message.video_size_bytes));
    }
    (!parts.is_empty()).then(|| parts.join(" \u{00b7} "))
}

/// The painted voice bars for one wire waveform: the
/// whole waveform resampled into `crate::voice::WAVEFORM_BARS`
/// peak buckets, the `resample_bars` rule, without
/// first collecting one `f32` per wire byte. The wire
/// states no waveform length bound, so a large note
/// must not allocate four bytes per byte on every
/// bubble paint only to keep 28 bars. The bars stand
/// in one fixed array, so the paint allocates no
/// level buffer beside them either. The level map is
/// monotonic, so a bucket's peak byte maps to the
/// bucket's peak level exactly; a short waveform pads
/// with empty bars and a missing one stands flat, as
/// before.
fn voice_bars(waveform: Option<&[u8]>) -> [f32; crate::voice::WAVEFORM_BARS] {
    let bars = crate::voice::WAVEFORM_BARS;
    let level = |byte: u8| 0.12 + f32::from(byte) / 255.0 * 0.88;
    match waveform {
        Some(waveform) if !waveform.is_empty() && waveform.len() <= bars => {
            let mut levels = [0.0; crate::voice::WAVEFORM_BARS];
            for (slot, byte) in levels.iter_mut().zip(waveform.iter().copied()) {
                *slot = level(byte);
            }
            levels
        }
        Some(waveform) if !waveform.is_empty() => std::array::from_fn(|bar| {
            let start = bar * waveform.len() / bars;
            let end = ((bar + 1) * waveform.len() / bars).max(start + 1);
            level(waveform[start..end].iter().copied().max().unwrap_or(0))
        }),
        _ => [0.3; crate::voice::WAVEFORM_BARS],
    }
}

fn voice_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    let outgoing = message.is_outgoing();
    // A view-once voice note is never served to a linked
    // device, the native rule the backend enforces: the
    // bubble is the sealed special row, not a player, so
    // there is no play disc, waveform or seek to offer
    // and nothing here can ask for its bytes. Once the
    // opened receipt lands it collapses to the faint
    // opened receipt, the egui `paint_opened_receipt`.
    if let Some(body) = view_once_body(theme, message, locale) {
        return body;
    }
    // The wire waveform when the note carried one, flat
    // bars when it did not: a waveform is never invented
    // for a note that stated none. Bars the playhead
    // has consumed fill in the accent, and an unplayed
    // incoming note stands faint until heard, the egui
    // played fill.
    let played = message.voice_played || row.voice_session;
    // The whole wire waveform resamples into the
    // painted bars, never its first bars alone: the
    // wire carries more levels than the bubble
    // paints, and truncating them would state the
    // note's opening as its whole shape. Levels read
    // on the wire's 0..=255 scale with the egui
    // floor, so a loud passage and a quiet one keep
    // their relation instead of both clamping tall.
    let levels = voice_bars(message.voice_waveform.as_deref());
    // The bar elements stream into the strip below
    // instead of collecting into a fresh vector on
    // every bubble paint.
    let bars = (0..crate::voice::WAVEFORM_BARS).map(|index| {
        let level = levels.get(index).copied().unwrap_or(0.3);
        let height = 4.0 + level.clamp(0.04, 1.0) * 18.0;
        let consumed = row.voice_session
            && (index as f32 + 0.5) / crate::voice::WAVEFORM_BARS as f32 <= row.voice_progress;
        let color = if consumed || (played && !row.voice_session) {
            colors.accent
        } else {
            colors.text_faint
        };
        div().w(px(3.0)).h(px(height)).rounded_full().bg(color.gpui())
    });
    // Elapsed while a session stands, the total length
    // otherwise, both m:ss; a note whose wire stated no
    // length keeps its body label.
    let duration = if row.voice_session && message.voice_secs > 0 {
        let elapsed = (row.voice_progress * message.voice_secs as f32).floor() as u32;
        voice_duration_label(elapsed.min(message.voice_secs))
    } else if message.voice_secs > 0 {
        voice_duration_label(message.voice_secs)
    } else if message.body.is_empty() {
        i18n::t("voice.record_label", locale).to_owned()
    } else {
        message
            .typed_summary_label(locale)
            .unwrap_or_else(|| message.body.clone())
    };
    let id = message.id;
    let weak_play = weak.clone();
    let play_disc =
        a11y::button(if row.voice_playing {
            i18n::t("voice.pause_message", locale)
        } else {
            i18n::t("voice.play_message", locale)
        })
            .apply(
                div()
                    .id(("voice-play", id.0 as usize))
                    .size(px(40.0))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .bg(colors.bg_search.gpui())
                    .child(icons::element_resting(
                        if row.voice_playing { Icon::Pause } else { Icon::Play },
                        icons::SIZE_MENU,
                        if row.voice_fetching { colors.text_faint } else { colors.text_primary },
                    )),
            )
            .on_click(move |_event, _window, app| {
                let _ = weak_play.update(app, |this, cx| {
                    // The disc is the gesture, not the
                    // bubble under it: the message menu
                    // must not open over the playback.
                    cx.stop_propagation();
                    on_action(this, ConversationAction::VoicePlay(id), cx);
                });
            });
    // The speed pill parks at the waveform's right end
    // while a session stands, the native placement; a
    // tap cycles 1x, 1.5x, 2x for this message only.
    // With no session a received note parks its
    // download chip in the same slot, the egui voice
    // card; the two never stand together.
    let weak_speed = weak.clone();
    let speed_pill = div()
        .flex()
        .items_center()
        .when(!row.voice_session && !outgoing, |row_el| {
            row_el.child(download_chip(theme, row, locale, weak, on_action))
        })
        .when(row.voice_session, |row_el| {
            row_el.child(
                a11y::button(format!(
                    "{}: {}",
                    i18n::t("voice.speed_label", locale),
                    row.voice_speed.label()
                ))
                    .apply(
                        div()
                            .id(("voice-speed", id.0 as usize))
                            .w(px(42.0))
                            .h(px(22.0))
                            .flex_none()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(colors.bg_search.gpui())
                            .text_color(colors.text_primary.gpui())
                            .text_size(px(theme.type_scale.caption))
                            .child(row.voice_speed.label()),
                    )
                    .on_click(move |_event, _window, app| {
                        let _ = weak_speed.update(app, |this, cx| {
                            cx.stop_propagation();
                            on_action(this, ConversationAction::VoiceSpeed(id), cx);
                        });
                    }),
            )
        });
    // The waveform is the scrubber, the egui strip: a
    // press seeks to the pointer's fraction of the bars
    // and a drag keeps seeking until release, so the
    // playhead lands exactly on the bars the user sees.
    // The strip's painted bounds ride a canvas overlay
    // (the composer field's bounds capture), replaced
    // with the element tree each render; the drag state
    // is the move event's own pressed button, which
    // survives the re-render each seek dispatch causes.
    let strip_bounds: Rc<RefCell<Option<Bounds<Pixels>>>> = Rc::new(RefCell::new(None));
    let seek_at = {
        let strip_bounds = Rc::clone(&strip_bounds);
        let weak = weak.clone();
        move |pointer_x: f32, app: &mut gpui::App| {
            let Some(bounds) = *strip_bounds.borrow() else { return };
            let fraction = crate::voice::seek_fraction_for(
                pointer_x,
                f32::from(bounds.origin.x),
                f32::from(bounds.size.width),
            );
            let _ = weak.update(app, |this, cx| {
                on_action(this, ConversationAction::VoiceSeek(id, fraction), cx);
            });
        }
    };
    let waveform = {
        let painted_bounds = Rc::clone(&strip_bounds);
        let press_bounds = Rc::clone(&strip_bounds);
        let press_seek = seek_at.clone();
        let drag_seek = seek_at.clone();
        let weak_click = weak.clone();
        a11y::slider(
            i18n::t("voice.seek_message", locale),
            a11y::NumericValue {
                value: f64::from(row.voice_progress),
                min: 0.0,
                max: 1.0,
                step: None,
            },
            a11y::Axis::Horizontal,
        )
        .apply(
            div()
                .id(("voice-wave", id.0 as usize))
                .relative()
                .flex()
                .items_center()
                .gap(px(2.0))
                .h(px(24.0))
                .cursor_pointer()
                .children(bars)
                .child(
                    canvas(
                        |_bounds, _window, _cx| {},
                        move |bounds, _state, _window, _cx| {
                            *painted_bounds.borrow_mut() = Some(bounds);
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
        )
        .on_mouse_down(MouseButton::Left, move |event, _window, app| {
            // A press that lands before the strip has
            // painted has no fraction to seek to; it
            // still owns the gesture, never the bubble.
            if press_bounds.borrow().is_none() {
                return;
            }
            press_seek(f32::from(event.position.x), app);
        })
        .on_mouse_move(move |event, _window, app| {
            if event.pressed_button == Some(MouseButton::Left) {
                drag_seek(f32::from(event.position.x), app);
            }
        })
        .on_click(move |_event, _window, app| {
            // The seek already dispatched on the press;
            // the click that follows must not open the
            // bubble's message menu over it.
            let _ = weak_click.update(app, |_this, cx| cx.stop_propagation());
        })
    };
    let unplayed_dot = !outgoing && !played;
    div()
        .w(px(VOICE_W))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2_5))
        .py(px(theme.spacing.s1))
        .child(play_disc)
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.s1))
                .child(div().flex().items_center().gap(px(2.0)).child(waveform).child(speed_pill))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.s1_5))
                        .text_color(colors.text_secondary.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .child(duration)
                        .when(unplayed_dot, |line| {
                            line.child(div().size(px(8.0)).rounded_full().bg(colors.accent.gpui()))
                        }),
                ),
        )
}

/// An audio file's sub-line, the egui
/// `audio_sub_line`: the duration and the honest size,
/// each stated only when the wire stated it.
fn audio_sub_line(message: &Message, locale: Locale) -> String {
    let mut parts: Vec<String> = Vec::new();
    if message.voice_secs > 0 {
        parts.push(voice_duration_label(message.voice_secs));
    }
    if message.document_size_bytes > 0 {
        parts.push(human_size(message.document_size_bytes));
    }
    if parts.is_empty() {
        i18n::t("message.audio_file", locale).to_owned()
    } else {
        parts.join(" \u{00b7} ")
    }
}

/// The audio file card, the egui audio card whole: the
/// document card's grammar with a speaker disc and the
/// duration and size under the file name or format
/// label, inside the same one inner card, never the
/// voice-note waveform bubble. The disc is the play
/// gesture the voice bubble already served this file
/// through, so hearing it never regresses behind the
/// card; a received file keeps its download chip.
fn audio_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    let name = message
        .document_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| message.typed_summary_label(locale))
        .or_else(|| (!message.body.trim().is_empty()).then(|| message.body.clone()))
        .unwrap_or_else(|| i18n::t("message.audio_file", locale).to_owned());
    let id = message.id;
    let weak_play = weak.clone();
    let disc = a11y::button(if row.voice_playing {
        i18n::t("voice.pause_message", locale)
    } else {
        i18n::t("voice.play_message", locale)
    })
    .apply(
        div()
            .id(("audio-play", id.0 as usize))
            .size(px(38.0))
            .flex_none()
            .rounded(px(theme.radius.small))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(colors.bg_search.gpui())
            .child(icons::element_resting(
                if row.voice_playing {
                    Icon::Pause
                } else if row.voice_session {
                    Icon::VolumeUp
                } else {
                    Icon::Play
                },
                icons::SIZE_MENU,
                if row.voice_fetching { colors.text_faint } else { colors.accent },
            )),
    )
    .on_click(move |_event, _window, app| {
        let _ = weak_play.update(app, |this, cx| {
            cx.stop_propagation();
            on_action(this, ConversationAction::VoicePlay(id), cx);
        });
    });
    let tile = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(8.0))
        .py(px(6.0))
        .child(disc)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(theme.type_scale.body2))
                        .line_height(px(theme.type_scale.leading_body2))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(
                    div()
                        .text_color(colors.text_secondary.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .child(audio_sub_line(message, locale)),
                ),
        )
        .when(!message.is_outgoing() && !message.view_once, |tile| {
            tile.child(download_chip(theme, row, locale, weak, on_action))
        });
    div()
        .w(px(MEDIA_W))
        .rounded(px(theme.radius.small))
        .overflow_hidden()
        .bg(inner_fill(theme, message.is_outgoing()).gpui())
        .child(tile)
}

fn document_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
    search_term: &str,
) -> Div {
    let message = &row.message;
    let name = message
        .document_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| i18n::t("message.document", locale).to_owned());
    // The egui document card whole: one inner card in
    // the bubble, the document's own embedded preview
    // banner at its top when the payload carried one,
    // then the file row. A view-once document carries
    // no paintable bytes, so it stands on the row
    // alone and offers no download chip.
    let banner: Option<AnyElement> = message
        .paintable_media_bytes()
        .and_then(|bytes| crate::avatar::media_source(bytes))
        .map(|source| {
            let loading = theme;
            let fallback = theme;
            img(source)
                .w(px(MEDIA_W))
                .h(px(DOC_THUMB_H))
                .object_fit(ObjectFit::Cover)
                .with_loading(move || {
                    div()
                        .w(px(MEDIA_W))
                        .h(px(DOC_THUMB_H))
                        .bg(loading.colors.bg_tile.gpui())
                        .into_any_element()
                })
                .with_fallback(move || {
                    div()
                        .w(px(MEDIA_W))
                        .h(px(DOC_THUMB_H))
                        .bg(fallback.colors.bg_tile.gpui())
                        .into_any_element()
                })
                .into_any_element()
        });
    let card = div()
        .w(px(MEDIA_W))
        .flex()
        .flex_col()
        .rounded(px(theme.radius.small))
        .overflow_hidden()
        .bg(inner_fill(theme, message.is_outgoing()).gpui())
        .children(banner)
        .child(document_tile(theme, row, name, locale, weak, on_action));
    div().flex().flex_col().gap(px(theme.spacing.s1)).child(card).when(
        document_caption(message).is_some(),
        |body| {
            body.child(div().w(px(MEDIA_W)).child(text_body(
                theme,
                row,
                weak,
                on_action,
                None,
                search_term,
            )))
        },
    )
}

/// Height of a document card's preview banner, the
/// egui `DOC_THUMB_H`: the embedded preview
/// cover-crops into the fixed shape, never stretches.
const DOC_THUMB_H: f32 = 96.0;

/// The caption under a document card, the egui measure
/// and paint rule whole: an uncaptioned document's
/// body repeats its file name (search names the file
/// through it), so that body is not painted a second
/// time under the card that already states the name.
/// A real caption paints even when it happens to read
/// as the localized kind label, because the comparison
/// is against the file's own name, never the fallback
/// label an unnamed file stands on.
fn document_caption(message: &Message) -> Option<&str> {
    if message.body.is_empty() || message.document_name.as_deref() == Some(message.body.as_str()) {
        None
    } else {
        Some(&message.body)
    }
}

/// A byte count the way file cards state it, the egui
/// `human_size`: bytes under 1 KiB, whole KiB below
/// 1 MiB, then MiB and GiB with one decimal.
fn human_size(size_bytes: u64) -> String {
    if size_bytes < 1024 {
        format!("{size_bytes} B")
    } else if size_bytes < 1024 * 1024 {
        format!("{} KB", size_bytes / 1024)
    } else if size_bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", size_bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", size_bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// A document card's sub-line, the egui `doc_sub_line`:
/// the honest size, the page count when the sender's
/// client stated one, and the view-once state for a
/// sealed document.
fn document_sub_line(message: &Message, locale: Locale) -> String {
    let mut line = if message.document_size_bytes > 0 {
        human_size(message.document_size_bytes)
    } else {
        i18n::t("attach.document", locale).to_owned()
    };
    if let Some(pages) = message.document_page_count.filter(|pages| *pages > 0) {
        if pages == 1 {
            line.push_str(&format!(" \u{00b7} {}", i18n::t("message.page_one", locale)));
        } else {
            line.push_str(&format!(
                " \u{00b7} {}",
                i18n::tf("message.pages", locale, &[("count", &pages.to_string())])
            ));
        }
    }
    if message.view_once {
        line.push_str(&format!(
            " \u{00b7} {}",
            i18n::t(
                if message.view_once_opened { "message.opened" } else { "view_once.label" },
                locale,
            )
        ));
    }
    line
}

/// The received file's download chip, the egui chip on
/// document and voice cards: a download disc at the
/// card's right edge, dim while its save stands in
/// flight. The tap reports through the owner's one
/// deduped save funnel and never opens the bubble's
/// menu over it.
fn download_chip<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> AnyElement {
    let colors = theme.colors;
    let id = row.message.id;
    let downloading = row.media_downloading;
    let weak_chip = weak.clone();
    a11y::button(
        i18n::t(if downloading { "menu.downloading" } else { "menu.save_to_device" }, locale)
            .to_owned(),
    )
    .apply(
        div()
            .id(("media-download", id.0 as usize))
            .size(px(34.0))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(colors.bg_search.gpui())
            .child(icons::element_resting(
                Icon::Download,
                icons::SIZE_MENU,
                if downloading { colors.text_faint } else { colors.accent },
            )),
    )
    .on_click(move |_event, _window, app| {
        let _ = weak_chip.update(app, |this, cx| {
            cx.stop_propagation();
            on_action(this, ConversationAction::DownloadMedia(id), cx);
        });
    })
    .into_any_element()
}

/// The document card's file row: icon disc, file name
/// over the size and page sub-line, and the download
/// chip on a received file. The caption paints rich
/// below the card in `document_body`.
fn document_tile<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    name: String,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(8.0))
        .py(px(6.0))
        .child(
            div()
                .size(px(38.0))
                .flex_none()
                .rounded(px(theme.radius.small))
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.bg_search.gpui())
                .child(icons::element_resting(Icon::Document, icons::SIZE_MENU, colors.accent)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(theme.type_scale.body2))
                        .line_height(px(theme.type_scale.leading_body2))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(
                    div()
                        .text_color(colors.text_secondary.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .child(document_sub_line(message, locale)),
                ),
        )
        .when(!message.is_outgoing() && !message.view_once, |tile| {
            tile.child(download_chip(theme, row, locale, weak, on_action))
        })
}

/// Location body: the map snapshot tile over the place
/// label. The snapshot bytes the message carries paint
/// cover-cropped into the tile at its fixed measure;
/// until they resolve, or when no known format claims
/// them, the tile stands on the labelled pin
/// placeholder, never an invented map.
fn location_body(theme: Theme, row: &MessageRow, locale: Locale) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    let label = message
        .typed_summary_label(locale)
        .unwrap_or_else(|| message.body.clone());
    let content: AnyElement = match row.photo.as_deref().and_then(crate::avatar::media_source) {
        Some(source) => {
            let loading = theme;
            let fallback = theme;
            img(source)
                .w(px(MEDIA_W))
                .h(px(LOCATION_H))
                .object_fit(ObjectFit::Cover)
                .with_loading(move || {
                    div()
                        .w(px(MEDIA_W))
                        .h(px(LOCATION_H))
                        .bg(loading.colors.bg_tile.gpui())
                        .into_any_element()
                })
                .with_fallback(move || location_placeholder(fallback, locale).into_any_element())
                .into_any_element()
        }
        None => location_placeholder(theme, locale).into_any_element(),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s1))
        .child(
            div()
                .w(px(MEDIA_W))
                .h(px(LOCATION_H))
                .rounded(px(theme.radius.micro))
                .overflow_hidden()
                .bg(colors.bg_tile.gpui())
                .child(content),
        )
        .child(
            div()
                .w(px(MEDIA_W))
                .px(px(theme.spacing.half))
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .child(label),
        )
}

/// The labelled placeholder a location tile stands on
/// until its map snapshot resolves: the pin mark over
/// the plain location label, centred on the theme tile
/// rung at the tile measure and the media tile radius,
/// the egui banner fallback. The pin rests in the faint
/// placeholder ink, never the danger ink a failed
/// state wears, and no streets are invented under it.
fn location_placeholder(theme: Theme, locale: Locale) -> Div {
    let colors = theme.colors;
    div()
        .w(px(MEDIA_W))
        .h(px(LOCATION_H))
        .rounded(px(theme.radius.micro))
        .bg(colors.bg_tile.gpui())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s2))
        .child(icons::element_resting(Icon::LocationOn, icons::SIZE_LARGE, colors.text_faint))
        .child(
            div()
                .text_color(colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.caption))
                .line_height(px(theme.type_scale.leading_caption))
                .child(i18n::t("attach.location", locale).to_owned()),
        )
}

/// The inner-card fill inside a bubble: the bubble's
/// own fill stepped toward the chat ground, the quote
/// card's rung, where egui steps the bubble token.
fn inner_fill(theme: Theme, outgoing: bool) -> crate::theme::Color {
    let colors = theme.colors;
    let fill = if outgoing { colors.bubble_out } else { colors.bubble_in };
    fill.mix(colors.bg_chat, 0.45)
}

/// Contact card body, the egui card anatomy whole:
/// avatar, name and number at the head, then the
/// native action rows (Message, Add to contacts) as
/// flat accent text rows divided by hairlines. The
/// head and the Message row both start the chat; the
/// Add row opens the prefilled form. A contact kind
/// with no standing paints its name alone, never an
/// invented number.
fn contact_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    let Some(contact) = &message.contact else {
        return text_body(theme, row, weak, on_action, None, room.search_term);
    };
    let card_w = card_width_for_pane(CONTACT_W, room.pane_width, room.extra);
    let id = message.id;
    let weak_head = weak.clone();
    // A nameless card and a fixed detail line (the
    // neutral card label, a multi-contact count)
    // paint in the caller's locale through the
    // summary door; a stated name and number stand.
    let name = if contact.name.trim().is_empty() {
        message
            .typed_summary_label(locale)
            .unwrap_or_else(|| contact.name.clone())
    } else {
        contact.name.clone()
    };
    let phone = message
        .contact_detail_label(locale)
        .unwrap_or_else(|| contact.phone.clone());
    let head = a11y::button(format!("{name}, {phone}"))
        .apply(
            div()
                .id(("contact-head", id.0 as usize))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .cursor_pointer()
                .child(crate::avatar::element(
                    theme,
                    &name,
                    crate::avatar::AvatarKind::Person,
                    None,
                    26.0,
                ))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(theme.type_scale.body))
                                .line_height(px(theme.type_scale.leading_body))
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(theme.type_scale.caption))
                                .text_color(colors.text_secondary.gpui())
                                .child(phone.clone()),
                        ),
                ),
        )
        .on_click(move |_event, _window, app| {
            let _ = weak_head.update(app, |this, cx| {
                cx.stop_propagation();
                on_action(this, ConversationAction::ContactMessage(id), cx);
            });
        });
    let mut body = div().w(px(card_w)).flex().flex_col().child(head);
    for (index, (icon, label, action)) in [
        (Icon::Chat, "contact.message", ConversationAction::ContactMessage(id)),
        (Icon::PersonAdd, "contact.add", ConversationAction::ContactAdd(id)),
    ]
    .into_iter()
    .enumerate()
    {
        let weak_row = weak.clone();
        body = body.child(
            a11y::button(i18n::t(label, locale))
                .apply(
                    div()
                        .id(("contact-action", (id.0 as usize).saturating_mul(4).saturating_add(index)))
                        .mt(px(theme.spacing.s1))
                        .h(px(CONTACT_ACTION_H))
                        .border_t_1()
                        .border_color(colors.border.gpui())
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.s2))
                        .cursor_pointer()
                        .child(icons::element_resting(icon, icons::SIZE_ROW, colors.accent))
                        .child(
                            div()
                                .text_size(px(theme.type_scale.body2))
                                .text_color(colors.accent.gpui())
                                .child(i18n::t(label, locale)),
                        ),
                )
                .on_click(move |_event, _window, app| {
                    let _ = weak_row.update(app, |this, cx| {
                        cx.stop_propagation();
                        on_action(this, action, cx);
                    });
                }),
        );
    }
    body
}

/// Order card body, the egui card anatomy whole: a disc
/// with the receipt glyph, the title, and the summary
/// line under it. The whole card is the click target
/// and opens the order details.
fn order_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    let Some(order) = &message.order else {
        return text_body(theme, row, weak, on_action, None, room.search_term);
    };
    let id = message.id;
    let summary = crate::business::order_summary_line(
        order.item_count,
        order.total_amount_1000,
        &order.currency,
        &order.status,
        locale,
    );
    let weak_click = weak.clone();
    div().child(
        a11y::button(format!("{}, {}", i18n::t("business.order", locale), summary))
            .apply(
                div()
                    .id(("order-card", id.0 as usize))
                    .w(px(card_width_for_pane(CONTACT_W, room.pane_width, room.extra)))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s2))
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(26.0))
                            .flex_none()
                            .rounded_full()
                            .bg(inner_fill(theme, message.is_outgoing()).gpui())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::element_resting(
                                Icon::Receipt,
                                icons::SIZE_ROW,
                                colors.text_primary,
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(theme.type_scale.body))
                                    .line_height(px(theme.type_scale.leading_body))
                                    .child(i18n::t("business.order", locale)),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(theme.type_scale.caption))
                                    .text_color(colors.text_secondary.gpui())
                                    .child(summary),
                            ),
                    ),
            )
            .on_click(move |_event, _window, app| {
                let _ = weak_click.update(app, |this, cx| {
                    cx.stop_propagation();
                    on_action(this, ConversationAction::OpenOrder(id), cx);
                });
            }),
    )
}


/// Product card body: the snapshot's picture tile
/// (its embedded thumbnail, else the labelled tile),
/// the title, the price line when the snapshot states
/// one, the description, and the catalog or footer
/// line under it. A kind with no standing paints its
/// body alone, never an invented product.
fn product_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    let Some(product) = &message.product else {
        return text_body(theme, row, weak, on_action, None, room.search_term);
    };
    let card_w = card_width_for_pane(CONTACT_W, room.pane_width, room.extra);
    let title = if product.title.trim().is_empty() {
        i18n::t("business.product", locale).to_owned()
    } else {
        product.title.clone()
    };
    let mut body = div().w(px(card_w)).flex().flex_col();
    if let Some(tile) = carousel_image_tile(
        theme,
        Some(title.as_str()),
        product.thumbnail.as_deref(),
        card_w + 16.0,
    ) {
        body = body.child(tile.mb(px(theme.spacing.s1_5)));
    }
    body = body.child(
        div()
            .text_size(px(theme.type_scale.body))
            .line_height(px(theme.type_scale.leading_body))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    );
    if let Some(price) = product.price_amount_1000 {
        body = body.child(
            div()
                .pt(px(2.0))
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(colors.text_secondary.gpui())
                .child(crate::business::format_money(price, &product.currency)),
        );
    }
    if !product.description.trim().is_empty() {
        body = body.child(
            div()
                .pt(px(2.0))
                .text_size(px(theme.type_scale.caption))
                .line_height(px(theme.type_scale.leading_caption))
                .text_color(colors.text_secondary.gpui())
                .child(product.description.clone()),
        );
    }
    let foot = if !product.catalog_title.trim().is_empty() {
        product.catalog_title.clone()
    } else {
        product.footer.clone()
    };
    if !foot.trim().is_empty() {
        body = body.child(
            div()
                .pt(px(4.0))
                .text_size(px(theme.type_scale.caption))
                .line_height(px(theme.type_scale.leading_caption))
                .text_color(colors.text_faint.gpui())
                .child(foot),
        );
    }
    body
}

/// Interactive body, the egui anatomy whole: the
/// body text, the footer or description under it,
/// then one hairline action row per button with
/// its icon and label centred in the accent. A
/// list paints the single opener row instead: its
/// sections live behind the opener, in the
/// selection sheet, the way the official client
/// keeps them; they never stack inside the
/// bubble. Carousel cards stand two per row with
/// their labels as rows inside each card, the
/// egui grid. On a received message the rows are
/// the answer control; on my own they are static
/// labels, because there is nothing to answer. A
/// kind with no standing paints its body alone,
/// never invented choices.
fn interactive_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    let Some(interactive) = &message.interactive else {
        return text_body(theme, row, weak, on_action, None, room.search_term);
    };
    // A carousel stands on its full row measure, two
    // native cards plus their gap, so the row fills
    // the bubble instead of leaving slack beside the
    // second card; the other kinds keep the poll
    // measure. Both cap at the pane room whole.
    let fixed_w = if matches!(interactive, InteractiveMessage::Carousel { .. }) {
        CAROUSEL_ROW_W
    } else {
        POLL_W
    };
    let card_w = card_width_for_pane(fixed_w, room.pane_width, room.extra);
    // A buttons, list or carousel message with no
    // words of its own heads with its localized kind
    // label through the summary door, never the
    // backend English or a blank line.
    let head: Div = match message.typed_summary_label(locale) {
        Some(label) => div()
            .text_size(px(theme.type_scale.body))
            .line_height(px(theme.type_scale.leading_body))
            .child(label),
        None => text_body(theme, row, weak, on_action, None, room.search_term),
    };
    let mut body = div().w(px(card_w)).flex().flex_col().child(head);
    let faint_line = |text: &str| {
        div()
            .pt(px(4.0))
            .text_size(px(theme.type_scale.caption))
            .line_height(px(theme.type_scale.leading_caption))
            .text_color(colors.text_faint.gpui())
            .child(text.to_owned())
    };
    match interactive {
        InteractiveMessage::Buttons { footer, buttons, .. } => {
            if !footer.is_empty() {
                body = body.child(faint_line(footer));
            }
            for (index, button) in buttons.iter().enumerate() {
                let icon = match &button.action {
                    None => Icon::Reply,
                    Some(ButtonAction::Url(_)) => Icon::OpenInNew,
                    Some(ButtonAction::Call(_)) => Icon::Phone,
                    Some(ButtonAction::CopyCode(_)) => Icon::Copy,
                };
                body = body.child(interactive_choice_row(
                    theme,
                    row,
                    index,
                    icon,
                    &button.text,
                    "",
                    ConversationAction::InteractiveChoice(message.id, index),
                    weak,
                    on_action,
                ));
            }
        }
        InteractiveMessage::List { description, button_label, footer, .. } => {
            if !description.is_empty() {
                body = body.child(
                    div()
                        .pt(px(4.0))
                        .text_size(px(theme.type_scale.caption))
                        .line_height(px(theme.type_scale.leading_caption))
                        .text_color(colors.text_secondary.gpui())
                        .child(description.clone()),
                );
            }
            if !footer.is_empty() {
                body = body.child(faint_line(footer));
            }
            // The single opener row: a hairline over a
            // full-width row with the list icon and the
            // label centred in the accent, the egui
            // opener whole. A tap opens the selection
            // sheet; it answers nothing by itself. On
            // my own message the row is a static label.
            let label = list_opener_label(button_label, locale);
            body = body.child(interactive_choice_row(
                theme,
                row,
                0,
                Icon::ListBulleted,
                &label,
                "",
                ConversationAction::OpenListSheet(message.id),
                weak,
                on_action,
            ));
        }
        InteractiveMessage::Carousel { cards } => {
            // Two cards per row, the egui grid whole:
            // the native 150 pt card yielding with the
            // pane, an 8 pt gap both ways, the first
            // row 6 pt under the body. A lone last
            // card keeps the card width. Cards in a
            // row stretch to one height and the button
            // block anchors to the card's bottom, so
            // labels line up across the row the way
            // the egui uniform card height lines them
            // up. At most ten cards and ten buttons
            // per card paint, the egui caps; the flat
            // choice index still counts every button
            // the payload carries, so a tap names the
            // label the backend resolves it against.
            let shown = cards.len().min(CAROUSEL_MAX_CARDS);
            let one_card_w = carousel_card_width(card_w);
            let button_counts: Vec<usize> =
                cards.iter().map(|card| card.buttons.len()).collect();
            for (row_index, pair) in cards[..shown].chunks(CAROUSEL_CARDS_PER_ROW).enumerate() {
                let mut row_el = div()
                    .mt(px(if row_index == 0 { 6.0 } else { CAROUSEL_GAP }))
                    .flex()
                    .gap(px(CAROUSEL_GAP));
                for (column, card) in pair.iter().enumerate() {
                    let card_index = row_index * CAROUSEL_CARDS_PER_ROW + column;
                    let mut card_el = div()
                        .w(px(one_card_w))
                        .flex_none()
                        .min_h(px(CAROUSEL_CARD_MIN_H))
                        .rounded(px(theme.radius.micro))
                        .bg(inner_fill(theme, message.is_outgoing()).gpui())
                        .px(px(theme.spacing.s2))
                        .py(px(theme.spacing.s1_5))
                        .flex()
                        .flex_col();
                    if let Some(mut tile) = carousel_image_tile(
                        theme,
                        card.image.as_deref(),
                        card.thumbnail.as_deref(),
                        one_card_w,
                    ) {
                        if !card.title.is_empty()
                            || !card.body.is_empty()
                            || !card.buttons.is_empty()
                        {
                            tile = tile.mb(px(theme.spacing.s1_5));
                        }
                        card_el = card_el.child(tile);
                    }
                    if !card.title.is_empty() {
                        card_el = card_el.child(
                            div()
                                .text_size(px(theme.type_scale.body2))
                                .line_height(px(theme.type_scale.leading_body2))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(card.title.clone()),
                        );
                    }
                    if !card.body.is_empty() {
                        card_el = card_el.child(
                            div()
                                .text_size(px(theme.type_scale.caption))
                                .line_height(px(theme.type_scale.leading_caption))
                                .text_color(colors.text_secondary.gpui())
                                .child(card.body.clone()),
                        );
                    }
                    if !card.buttons.is_empty() {
                        card_el = card_el.child(div().flex_1());
                    }
                    for (button_index, label) in
                        card.buttons.iter().take(CAROUSEL_MAX_BUTTONS_PER_CARD).enumerate()
                    {
                        let index =
                            carousel_choice_index(&button_counts, card_index, button_index);
                        card_el = card_el.child(interactive_choice_row(
                            theme,
                            row,
                            index,
                            Icon::Reply,
                            label,
                            "",
                            ConversationAction::InteractiveChoice(message.id, index),
                            weak,
                            on_action,
                        ));
                    }
                    row_el = row_el.child(card_el);
                }
                body = body.child(row_el);
            }
        }
    }
    body
}

/// One interactive action row: a hairline over a
/// full-width row, icon and label centred in the
/// accent on a received message, static secondary
/// ink on my own, the egui action row. The row
/// raises `action` whole: a button or carousel
/// label answers at its flat index, a list opener
/// opens the selection sheet and answers nothing.
/// The click never opens the bubble menu over the
/// answer, the poll row rule.
#[allow(clippy::too_many_arguments)]
fn interactive_choice_row<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    index: usize,
    icon: Icon,
    label: &str,
    description: &str,
    action: ConversationAction,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> AnyElement {
    let colors = theme.colors;
    let message = &row.message;
    let live = !message.is_outgoing() && !message.deleted;
    let ink = if live { colors.accent } else { colors.text_secondary };
    let inner = div()
        .min_h(px(38.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s1_5))
        .child(icons::element_resting(icon, icons::SIZE_ROW, ink))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .text_size(px(theme.type_scale.body2))
                        .line_height(px(theme.type_scale.leading_body2))
                        .text_color(ink.gpui())
                        .child(label.to_owned()),
                )
                .when(!description.is_empty(), |col| {
                    col.child(
                        div()
                            .text_size(px(theme.type_scale.caption))
                            .text_color(colors.text_secondary.gpui())
                            .child(description.to_owned()),
                    )
                }),
        );
    let inner: AnyElement = if live {
        let id = message.id;
        let weak_click = weak.clone();
        a11y::button(label.to_owned())
            .apply(
                inner
                    .id((
                        "interactive-choice",
                        // The stride clears a full
                        // carousel's hundred painted
                        // labels, so one message's last
                        // card never shares an element id
                        // with the next message's first.
                        (id.0 as usize).saturating_mul(128).saturating_add(index),
                    ))
                    .cursor_pointer(),
            )
            .on_click(move |_event, _window, app| {
                let _ = weak_click.update(app, |this, cx| {
                    cx.stop_propagation();
                    on_action(this, action, cx);
                });
            })
            .into_any_element()
    } else {
        inner.into_any_element()
    };
    div()
        .mt(px(6.0))
        .flex()
        .flex_col()
        .child(div().h(px(1.0)).bg(colors.border.gpui()))
        .child(inner)
        .into_any_element()
}

/// Poll body, the egui card anatomy whole: semibold
/// question, the select hint under it, one row per
/// option (13 pt check box, label, vote count at the
/// right, the 4 pt share bar under the label), then
/// the View votes row with its hairline and chevron
/// while any vote stands, expanding to one row per
/// exposed voter (avatar, name, their picks at the
/// right). My own voter row builds from `my_votes`,
/// the egui split; a poll with no exposed ballots
/// expands to nothing invented.
fn poll_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let message = &row.message;
    let outgoing = message.is_outgoing();
    let Some(poll) = &message.poll else {
        // A poll kind with no standing paints its
        // question alone, never an invented option set.
        return text_body(theme, row, weak, on_action, None, room.search_term);
    };
    let total = poll.total_votes().max(1);
    let reveal = poll.quiz_revealed(outgoing);
    let card_w = card_width_for_pane(POLL_W, room.pane_width, room.extra);
    let mut body = div()
        .w(px(card_w))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(theme.type_scale.body))
                .line_height(px(theme.type_scale.leading_body))
                .font_weight(FontWeight::SEMIBOLD)
                .child(if poll.question.trim().is_empty() {
                    message
                        .typed_summary_label(locale)
                        .unwrap_or_else(|| poll.question.clone())
                } else {
                    poll.question.clone()
                }),
        )
        .child(
            div()
                .pt(px(2.0))
                .pb(px(theme.spacing.s2))
                .text_size(px(theme.type_scale.caption))
                .text_color(theme.colors.text_secondary.gpui())
                .child(i18n::t(
                    if poll.multiple { "poll.select_multiple" } else { "poll.select_one" },
                    locale,
                )),
        );
    for (index, (label, votes)) in poll.options.iter().enumerate() {
        body = body.child(poll_option_row(
            theme, row, poll, card_w, index, label, *votes, total, reveal, weak, on_action,
        ));
    }
    if poll.total_votes() > 0 {
        body = body.child(poll_votes_block(theme, row, poll, locale, weak, on_action));
    }
    body
}

/// One poll option row: the whole row is the vote
/// target, and its click never opens the bubble menu
/// over the vote, the voice disc rule.
#[allow(clippy::too_many_arguments)]
fn poll_option_row<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    poll: &PollMessage,
    card_w: f32,
    index: usize,
    label: &str,
    votes: u32,
    total: u64,
    reveal: bool,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let message = &row.message;
    let mine = poll.my_votes.contains(&index);
    // The mark in the box, the egui quiz rule: my pick
    // checks, a revealed correct option checks, a
    // revealed wrong pick crosses in danger.
    let mark = if reveal && poll.correct != Some(index) && mine {
        Some((Icon::X, colors.danger))
    } else if mine || (reveal && poll.correct == Some(index)) {
        Some((Icon::Check, colors.accent))
    } else {
        None
    };
    // A poll nobody voted in yet has no share to
    // paint: zero over zero would hand the bar a
    // NaN width instead of an empty track.
    let share = if total == 0 { 0.0 } else { (votes as f32 / total as f32).clamp(0.0, 1.0) };
    let id = message.id;
    let weak_click = weak.clone();
    let node = if poll.multiple {
        a11y::checkbox(format!("{label}, {votes}"), a11y::TriState::from_bool(mine))
    } else {
        a11y::radio(format!("{label}, {votes}"), mine, index + 1, poll.options.len())
    };
    node.apply(
        div()
            .id(("poll-option", (id.0 as usize).saturating_mul(16).saturating_add(index)))
            .min_h(px(36.0))
            .flex()
            .cursor_pointer()
            .child(
                div().w(px(21.0)).flex_none().pt(px(2.0)).child(
                    div()
                        .size(px(13.0))
                        .rounded(px(theme.radius.tiny))
                        .border_1()
                        .border_color(colors.text_secondary.gpui())
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(mark, |box_el, (icon, color)| {
                            box_el.child(icons::element_resting(icon, 11.0, color))
                        }),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(theme.type_scale.body2))
                                    .line_height(px(theme.type_scale.leading_body2))
                                    .child(label.to_owned()),
                            )
                            .child(
                                div()
                                    .pl(px(theme.spacing.s2))
                                    .text_size(px(theme.type_scale.caption))
                                    .text_color(colors.text_secondary.gpui())
                                    .child(votes.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(5.0))
                            .h(px(4.0))
                            .rounded_full()
                            .bg(inner_fill(theme, message.is_outgoing()).gpui())
                            .child(
                                div()
                                    .h(px(4.0))
                                    .w(px(if card_w.is_finite() {
                                        ((card_w - 21.0).max(0.0) * share).min(16_384.0)
                                    } else {
                                        0.0
                                    }))
                                    .rounded_full()
                                    .bg(colors.accent.gpui()),
                            ),
                    ),
            ),
    )
    .on_click(move |_event, _window, app| {
        let _ = weak_click.update(app, |this, cx| {
            cx.stop_propagation();
            on_action(this, ConversationAction::PollVote(id, index), cx);
        });
    })
}

/// The View votes row and, while open, the voter rows
/// under it, the egui expansion whole.
fn poll_votes_block<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    poll: &PollMessage,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let id = row.message.id;
    let open = row.poll_votes_open;
    let weak_click = weak.clone();
    let mut block = div().flex().flex_col().child(div().h(px(1.0)).bg(colors.border.gpui())).child(
        a11y::button(i18n::t("poll.view_votes", locale))
            .apply(
                div()
                    .id(("poll-view-votes", id.0 as usize))
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(theme.type_scale.body2))
                            .text_color(colors.accent.gpui())
                            .child(i18n::t("poll.view_votes", locale)),
                    )
                    .child(icons::element_resting(
                        if open { Icon::ChevronUp } else { Icon::ChevronDown },
                        icons::SIZE_ROW,
                        colors.accent,
                    )),
            )
            .on_click(move |_event, _window, app| {
                let _ = weak_click.update(app, |this, cx| {
                    cx.stop_propagation();
                    on_action(this, ConversationAction::TogglePollVotes(id), cx);
                });
            }),
    );
    if open {
        // Every exposed ballot, mine built from my_votes
        // under the catalog self name, the egui voter
        // list; no ballot, no row. The ballots paint by
        // reference: a large group's voter roster must
        // not deep-clone every name and pick list on
        // each paint of the open list.
        let mine = (!poll.my_votes.is_empty())
            .then(|| (i18n::t("profile.you", locale), poll.my_votes.as_slice()));
        // Other voters paint through the avatar facade
        // whole: the landed photo, the loading disc
        // while its fetch stands, or the default form
        // tinted by the wire identity seed the ballot
        // carried, never a name seed beside a known
        // address. My row keeps the standing form.
        let voters = poll
            .voters
            .iter()
            .map(|voter| {
                (
                    voter.label.as_str(),
                    voter.picks.as_slice(),
                    Some(crate::avatar::seeded_bytes_state(
                        theme,
                        &voter.label,
                        crate::avatar::AvatarKind::Person,
                        &crate::avatar::avatar_photo_state(
                            voter.photo.as_ref(),
                            voter.photo_loading,
                        ),
                        18.0,
                        voter.avatar_seed,
                    )),
                )
            })
            .chain(mine.map(|(label, picks)| (label, picks, None)));
        for (voter, picks, seat) in voters {
            let pick_labels: Vec<&str> = picks
                .iter()
                .filter_map(|pick| poll.options.get(*pick).map(|(label, _)| label.as_str()))
                .collect();
            block = block.child(
                div()
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s1_5))
                    .child(seat.unwrap_or_else(|| {
                        crate::avatar::element(
                            theme,
                            voter,
                            crate::avatar::AvatarKind::Person,
                            None,
                            18.0,
                        )
                    }))
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .truncate()
                            .text_size(px(theme.type_scale.caption))
                            .child(voter.to_owned()),
                    )
                    .when(!pick_labels.is_empty(), |row_el| {
                        row_el.child(
                            div()
                                .pl(px(theme.spacing.s2))
                                .text_size(px(theme.type_scale.caption))
                                .text_color(colors.text_secondary.gpui())
                                .child(pick_labels.join(", ")),
                        )
                    }),
            );
        }
    }
    block
}

/// The event card's when line for wall-minute start
/// and end: "29 November 2026 · 19:00", the end
/// appended as " – 22:00" on the same day or with its
/// own date across days, the egui `fmt_event_when` on
/// the model grid. A start the payload never stated
/// (unix 0) paints no when line rather than the
/// epoch.
fn event_when_line(event: &EventMessage, locale: Locale) -> Option<String> {
    if event.start_time <= 0 {
        return None;
    }
    let one = |wall: i64| {
        let (y, m, d) = civil_from_wall_minutes(wall);
        format!("{d} {} {y} \u{b7} {}", i18n::month_name(locale, m), format_clock(wall))
    };
    Some(if event.end_time <= 0 {
        one(event.start_wall_minutes)
    } else if event.end_wall_minutes.div_euclid(24 * 60)
        == event.start_wall_minutes.div_euclid(24 * 60)
    {
        format!(
            "{} \u{2013} {}",
            one(event.start_wall_minutes),
            format_clock(event.end_wall_minutes)
        )
    } else {
        format!("{} \u{2013} {}", one(event.start_wall_minutes), one(event.end_wall_minutes))
    })
}

/// The event tally line: the nonzero counts in Going,
/// Maybe, Not going order, or the no-responses label,
/// the egui `event_tally_line` whole.
fn event_tally_line(event: &EventMessage, locale: Locale) -> String {
    let mut parts: Vec<String> = Vec::new();
    if event.going > 0 {
        parts.push(i18n::tf("event.count_going", locale, &[("count", &event.going.to_string())]));
    }
    if event.maybe > 0 {
        parts.push(i18n::tf("event.count_maybe", locale, &[("count", &event.maybe.to_string())]));
    }
    if event.not_going > 0 {
        parts.push(i18n::tf(
            "event.count_not_going",
            locale,
            &[("count", &event.not_going.to_string())],
        ));
    }
    if parts.is_empty() {
        i18n::t("event.no_responses", locale).to_owned()
    } else {
        parts.join(" \u{b7} ")
    }
}

/// Event body, the egui card anatomy whole: the
/// calendar date tile (month over day) beside the name
/// over the when line, location and join-link rows
/// with their glyphs, the description capped at three
/// lines, the tally line (or the canceled sentence in
/// danger), then the flat RSVP row divided by
/// hairlines with my answer in accent semibold, and
/// the guest stepper while it stands. A canceled
/// event paints its state instead of the controls.
fn event_body<T: 'static>(
    theme: Theme,
    row: &MessageRow,
    locale: Locale,
    room: StreamRoom,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let message = &row.message;
    let outgoing = message.is_outgoing();
    let Some(event) = &message.event else {
        return text_body(theme, row, weak, on_action, None, room.search_term);
    };
    let id = message.id;
    let tile = div()
        .size(px(44.0))
        .flex_none()
        .rounded(px(theme.radius.micro))
        .bg(inner_fill(theme, outgoing).gpui())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .when(event.start_time > 0, |tile| {
            let (_, month, day) = civil_from_wall_minutes(event.start_wall_minutes);
            tile.child(
                div()
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.text_secondary.gpui())
                    .child(i18n::month_name(locale, month).chars().take(3).collect::<String>()),
            )
            .child(
                div().text_size(px(theme.type_scale.body)).font_weight(FontWeight::SEMIBOLD).child(day.to_string()),
            )
        });
    let mut body = div()
        .w(px(card_width_for_pane(EVENT_W, room.pane_width, room.extra)))
        .flex()
        .flex_col()
        .child(
            div().flex().gap(px(theme.spacing.s2)).child(tile).child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(theme.type_scale.body))
                            .line_height(px(theme.type_scale.leading_body))
                            .child(if event.name.trim().is_empty() {
                                message
                                    .typed_summary_label(locale)
                                    .unwrap_or_else(|| event.name.clone())
                            } else {
                                event.name.clone()
                            }),
                    )
                    .when_some(event_when_line(event, locale), |col, when| {
                        col.child(
                            div()
                                .pt(px(2.0))
                                .text_size(px(theme.type_scale.body2))
                                .line_height(px(theme.type_scale.leading_body2))
                                .text_color(colors.text_secondary.gpui())
                                .child(when),
                        )
                    }),
            ),
        );
    if !event.location.is_empty() {
        body = body.child(event_meta_row(
            theme,
            Icon::LocationOn,
            colors.text_secondary,
            &event.location,
            colors.text_secondary,
        ));
    }
    if !event.description.trim().is_empty() {
        body = body.child(
            div()
                .pt(px(theme.spacing.s1_5))
                .max_h(px(theme.type_scale.leading_body2 * 3.0))
                .overflow_hidden()
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .child(event.description.clone()),
        );
    }
    if !event.join_link.is_empty() {
        let (icon, label) = if event.scheduled_call {
            (Icon::Videocam, i18n::t("event.join_call", locale).to_owned())
        } else {
            (Icon::Link, event.join_link.clone())
        };
        let weak_click = weak.clone();
        body = body.child(
            a11y::button(label.clone())
                .apply(
                    div()
                        .id(("event-join-link", id.0 as usize))
                        .cursor_pointer()
                        .child(event_meta_row(theme, icon, colors.accent, &label, colors.accent)),
                )
                .on_click(move |_event, _window, app| {
                    let _ = weak_click.update(app, |this, cx| {
                        cx.stop_propagation();
                        on_action(this, ConversationAction::OpenJoinLink(id), cx);
                    });
                }),
        );
    }
    body = body.child(
        div()
            .pt(px(theme.spacing.s2))
            .text_size(px(theme.type_scale.body2))
            .line_height(px(theme.type_scale.leading_body2))
            .text_color(if event.canceled { colors.danger } else { colors.text_secondary }.gpui())
            .child(if event.canceled {
                i18n::t("event.canceled", locale).to_owned()
            } else {
                event_tally_line(event, locale)
            }),
    );
    if !event.canceled {
        body = body.child(event_rsvp_row(theme, event, locale, id, weak, on_action));
        if event.shows_guests() {
            body = body
                .child(event_guest_stepper(theme, event, locale, id, outgoing, weak, on_action));
        }
    }
    body
}

/// One event metadata row: glyph in a 20 pt gutter,
/// the line beside it, the egui location and link rows.
fn event_meta_row(
    theme: Theme,
    icon: Icon,
    icon_color: crate::theme::Color,
    label: &str,
    label_color: crate::theme::Color,
) -> Div {
    div()
        .pt(px(theme.spacing.s1_5))
        .flex()
        .items_start()
        .child(div().w(px(20.0)).flex_none().flex().justify_center().child(icons::element_resting(
            icon,
            icons::SIZE_BADGE,
            icon_color,
        )))
        .child(
            div()
                .flex_1()
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(label_color.gpui())
                .child(label.to_owned()),
        )
}

/// The native RSVP row: flat text actions divided by
/// hairlines, my answer in accent semibold, the
/// others in the plain text face. No fills.
fn event_rsvp_row<T: 'static>(
    theme: Theme,
    event: &EventMessage,
    locale: Locale,
    id: MessageId,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let mut row = div()
        .mt(px(theme.spacing.s2))
        .flex()
        .flex_col()
        .child(div().h(px(1.0)).bg(colors.border.gpui()));
    let mut actions = div().h(px(36.0)).flex();
    for (index, (key, value)) in [
        ("event.going", EventRsvp::Going),
        ("event.maybe", EventRsvp::Maybe),
        ("event.not_going", EventRsvp::NotGoing),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = event.my_rsvp == Some(value);
        let weak_click = weak.clone();
        actions = actions.child(
            a11y::radio(i18n::t(key, locale), selected, index + 1, 3)
                .apply(
                    div()
                        .id(("event-rsvp", (id.0 as usize).saturating_mul(4).saturating_add(index)))
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .when(index > 0, |cell| {
                            cell.border_l_1().border_color(colors.border.gpui())
                        })
                        .text_size(px(theme.type_scale.body2))
                        .when(selected, |cell| {
                            cell.font_weight(FontWeight::SEMIBOLD).text_color(colors.accent.gpui())
                        })
                        .child(i18n::t(key, locale)),
                )
                .on_click(move |_event, _window, app| {
                    let _ = weak_click.update(app, |this, cx| {
                        cx.stop_propagation();
                        on_action(this, ConversationAction::EventRsvp(id, value), cx);
                    });
                }),
        );
    }
    row = row.child(actions);
    row
}

/// The guest stepper: minus disc at the left edge,
/// plus disc at the right, label and count between
/// them, the egui row whole.
fn event_guest_stepper<T: 'static>(
    theme: Theme,
    event: &EventMessage,
    locale: Locale,
    id: MessageId,
    outgoing: bool,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Div {
    let colors = theme.colors;
    let disc = |icon: Icon, delta: i32, label: &str| {
        let weak_click = weak.clone();
        a11y::button(label)
            .apply(
                div()
                    .id(("event-guests", (id.0 as usize).saturating_mul(2).saturating_add(usize::from(delta > 0))))
                    .size(px(26.0))
                    .flex_none()
                    .rounded_full()
                    .bg(inner_fill(theme, outgoing).gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icons::element_resting(icon, icons::SIZE_ROW, colors.text_primary)),
            )
            .on_click(move |_event, _window, app| {
                let _ = weak_click.update(app, |this, cx| {
                    cx.stop_propagation();
                    on_action(this, ConversationAction::EventGuests(id, delta), cx);
                });
            })
    };
    div()
        .mt(px(theme.spacing.s1_5))
        .h(px(26.0))
        .flex()
        .items_center()
        .child(disc(Icon::Minus, -1, i18n::t("event.remove_guest", locale)))
        .child(
            div()
                .flex_1()
                .pl(px(theme.spacing.s2))
                .text_size(px(theme.type_scale.body2))
                .text_color(colors.text_secondary.gpui())
                .child(i18n::t("event.guests", locale)),
        )
        .child(
            div()
                .pr(px(theme.spacing.s2))
                .text_size(px(theme.type_scale.body))
                .child(event.my_guests.to_string()),
        )
        .child(disc(Icon::Plus, 1, i18n::t("event.add_guest", locale)))
}

/// Time, starred mark and delivery ticks, bottom-right in the
/// bubble like the native meta cluster.
fn meta_line(theme: Theme, message: &Message, locale: Locale, overlay: bool) -> Div {
    let colors = theme.colors;
    let outgoing = message.is_outgoing();
    let failed = outgoing && message.status == MessageStatus::Failed;
    // On the dark overlay pill the ink is the popup white in
    // both schemes; in the bubble it rests faint.
    let meta_color = if failed {
        colors.danger
    } else if overlay {
        crate::theme::ON_SCRIM
    } else {
        colors.text_faint
    };
    let mut line = div()
        .flex()
        .justify_end()
        .items_center()
        .gap(px(theme.spacing.s1))
        .when(!overlay, |line| line.pt(px(theme.spacing.half)))
        .text_color(meta_color.gpui())
        .text_size(px(theme.type_scale.caption));
    if message.pinned {
        line = line.child(icons::element_resting(Icon::Pin, icons::SIZE_BADGE, meta_color));
    }
    if message.starred {
        line = line.child(icons::element_selected(Icon::Star, icons::SIZE_BADGE, meta_color));
    }
    if message.kept {
        // The kept bookmark beside the time, the
        // native mark on a disappearing message kept
        // in the chat.
        line = line.child(icons::element_selected(Icon::Bookmark, icons::SIZE_BADGE, meta_color));
    }
    if failed {
        line = line.child(div().child(i18n::t("message.not_sent", locale)));
    }
    if message.edited {
        // The native edited mark beside the time.
        line = line.child(div().child(i18n::t("message.edited", locale)));
    }
    line = line.child(div().child(format_clock(message.sent_at)));
    if outgoing && !failed {
        let (ticks, color) = tick_icon(message.status, theme);
        let color = if overlay && message.status != MessageStatus::Read {
            crate::theme::ON_SCRIM
        } else {
            color
        };
        if let Some(ticks) = ticks {
            line = line.child(icons::element_resting(ticks, META_GLYPH, color));
        }
    }
    line
}

/// Tick icon and ink per delivery state: single sent, double
/// delivered, double in the read blue once read. A failed send
/// has no ticks; the failed disc beside the bubble carries it.
fn tick_icon(status: MessageStatus, theme: Theme) -> (Option<Icon>, crate::theme::Color) {
    match status {
        // The native clock while the send is pending.
        MessageStatus::Sending => (Some(Icon::Schedule), theme.colors.text_faint),
        MessageStatus::Sent => (Some(Icon::Done), theme.colors.text_faint),
        MessageStatus::Delivered => (Some(Icon::DoneAll), theme.colors.text_faint),
        MessageStatus::Read => (Some(Icon::DoneAll), theme.colors.tick_read),
        MessageStatus::Failed => (None, theme.colors.danger),
    }
}

/// The tally label inside the reaction pill: each emoji
/// with its count when more than one actor stands on it,
/// the native pill (`\u{2764}\u{fe0f} 2 \u{1f44d}`). The
/// fold ignores the variation selector, the status
/// viewers sheet rule: the bare heart some clients send
/// (U+2764) and the emoji-presentation heart the quick
/// strip sends (U+2764 U+FE0F) are one tally, painted in
/// the variation-selector form, because the bare form
/// asks the text face for a glyph it may not carry and
/// paints tofu in the pill. An empty glyph is a removal
/// on the wire and a zero count stands for nobody:
/// neither paints.
#[must_use]
pub fn reaction_tally_label(reactions: &[(String, u32)]) -> String {
    reaction_tally_text(reactions).0
}

/// The tally label with the byte range of each emoji in
/// it, built in one pass so the ranges can never drift
/// from the label. The pill shapes each emoji range
/// against the color emoji family itself
/// ([`crate::emoji_font::emoji_family`]), the rich text
/// mono override pattern, and leaves the counts on the
/// text face: WhatsApp paints the chip as a small emoji
/// beside its count, and a fallback list alone never
/// gets there, because a text face carrying U+2764
/// shapes the heart monochrome without ever asking the
/// color face, while the thumbs up beside it paints
/// tofu whenever that face was never registered.
#[must_use]
pub fn reaction_tally_text(reactions: &[(String, u32)]) -> (String, Vec<std::ops::Range<usize>>) {
    let bare = |glyph: &str| glyph.chars().filter(|c| *c != '\u{fe0f}').collect::<String>();
    let mut merged: Vec<(String, u32)> = Vec::new();
    for (emoji, count) in reactions {
        if emoji.is_empty() || *count == 0 {
            continue;
        }
        let glyph = if emoji == "\u{2764}" { "\u{2764}\u{fe0f}" } else { emoji.as_str() };
        let key = bare(glyph);
        match merged.iter_mut().find(|(seen, _)| bare(seen) == key) {
            Some((seen, total)) => {
                *total = total.saturating_add(*count);
                if !seen.contains('\u{fe0f}') && glyph.contains('\u{fe0f}') {
                    *seen = glyph.to_owned();
                }
            }
            None => merged.push((glyph.to_owned(), *count)),
        }
    }
    let mut label = String::new();
    let mut emoji_ranges = Vec::with_capacity(merged.len());
    for (emoji, count) in &merged {
        if !label.is_empty() {
            label.push(' ');
        }
        let start = label.len();
        label.push_str(emoji);
        emoji_ranges.push(start..label.len());
        if *count > 1 {
            label.push(' ');
            label.push_str(&count.to_string());
        }
    }
    (label, emoji_ranges)
}

/// The painted height of the reaction pill: its
/// hairline borders around one caption line, the egui
/// strip's 18 pt pill whole. The caption leading is
/// pinned on the pill itself, the system chip pattern,
/// so this number is the layout height, not an
/// estimate: unpinned, the text backend's default
/// line box stands taller than the caption leading
/// and the pill grows past its seat, which is how the
/// chip in the `c587163f` capture reached back over
/// the pinned banner divider and painted with its top
/// cut flat at the stream's top edge.
#[must_use]
pub fn reaction_pill_height(theme: Theme) -> f32 {
    2.0 + theme.type_scale.leading_caption
}

/// The reaction pill surface, shared by the bubble pill
/// and the album strip so the two never drift. The tally
/// paints as a styled text run, the bubble body pattern,
/// each emoji range shaped against the color emoji
/// family itself and the counts left on the text face,
/// the native chip. The pill also carries the emoji font
/// fallbacks on its own text style, the shell root
/// pattern: a plain string child under a surface that
/// never inherited the root fallbacks shapes the emoji
/// against the text face alone and paints tofu, and the
/// fallbacks stay the safety net under a run whose
/// family the device does not carry.
fn reaction_pill_surface(theme: Theme, reactions: &[(String, u32)]) -> Div {
    let colors = theme.colors;
    let (label, emoji_ranges) = reaction_tally_text(reactions);
    let mut pill = div()
        .px(px(6.0))
        .rounded_full()
        .border_1()
        .border_color(colors.hairline.gpui())
        .bg(colors.popup.gpui())
        .shadow_sm()
        .text_size(px(theme.type_scale.caption))
        .line_height(px(theme.type_scale.leading_caption))
        .child(crate::emoji_font::emoji_styled_text(label, emoji_ranges));
    pill.text_style().font_fallbacks = Some(crate::emoji_font::font_fallbacks());
    pill
}

/// Reaction pill straddling the bubble's bottom edge
/// on the sender side, half over the bubble and half
/// hanging below it, carrying the whole tally.
fn reaction_pill(theme: Theme, reactions: &[(String, u32)], outgoing: bool) -> Div {
    let pill =
        reaction_pill_surface(theme, reactions).absolute().bottom(px(-REACTION_PILL_OVERHANG));
    if outgoing {
        pill.right(px(theme.spacing.s2))
    } else {
        pill.left(px(theme.spacing.s2))
    }
}

/// The red disc beside a failed outgoing bubble; tapping it asks
/// the owner for the resend/delete menu.
fn failed_disc<T: 'static>(
    theme: Theme,
    id: MessageId,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: ConversationHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let weak = weak.clone();
    // The disc keeps its "!" mark: the icon registry has no
    // error glyph, and inventing one is out of bounds.
    a11y::button(i18n::t("menu.status_failed", locale))
        .apply(
            div()
                .id(("conversation-failed", id.0 as usize))
                .size(px(FAILED_DISC))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(colors.danger.gpui())
                .text_color(colors.on_danger.gpui())
                .text_size(px(theme.type_scale.caption))
                .child("!"),
        )
        .on_mouse_down(gpui::MouseButton::Left, {
            let weak = weak.clone();
            move |event, _window, app| {
                let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
                let _ = weak.update(app, |this, cx| {
                    on_action(this, ConversationAction::MessageAnchor(id, x, y), cx);
                });
            }
        })
        .on_click(move |_event, _window, app| {
            let _ = weak.update(app, |this, cx| {
                on_action(this, ConversationAction::FailedMessage(id), cx);
            });
        })
}

// ----------------------------------------------------------------
// Scroll pill and empty pane
// ----------------------------------------------------------------

fn scroll_pill<T: 'static>(
    theme: Theme,
    unread_below: u32,
    locale: Locale,
    margin: f32,
    cx: &mut Context<T>,
    on_action: ConversationHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    // The unread count rides in the description through
    // its keys.
    let node = a11y::button(i18n::t("conversation.scroll_to_bottom", locale));
    let node = if unread_below > 0 {
        node.with_description(i18n::plural(
            "conversation.unread_one",
            "conversation.unread_messages",
            u64::from(unread_below),
            locale,
        ))
    } else {
        node
    };
    node.apply(
        div()
            .id("conversation-scroll-pill")
            .absolute()
            .right(px(margin))
            .bottom(px(theme.spacing.s4))
            .size(px(SCROLL_PILL))
            .rounded_full()
            .border_1()
            .border_color(colors.border.gpui())
            .bg(colors.popup.gpui())
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icons::element_resting(Icon::ChevronDown, 24.0, colors.text_secondary))
            .when(unread_below > 0, |pill| {
                pill.child(
                    div()
                        .absolute()
                        .right(px(-2.0))
                        .top(px(-2.0))
                        .min_w(px(20.0))
                        .h(px(20.0))
                        .px(px(theme.spacing.s1))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(colors.badge_bg.gpui())
                        .text_color(colors.badge_text.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .child(unread_below.to_string()),
                )
            }),
    )
    .on_click(cx.listener(move |this, _event, _window, cx| {
        on_action(this, ConversationAction::ScrollToBottom, cx);
    }))
}

/// No chat open: the native empty right side, centered mark and
/// one line of guidance over the chat ground.
fn empty_pane(theme: Theme, locale: Locale) -> Div {
    let colors = theme.colors;
    div()
        .flex_1()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s4))
        .bg(colors.bg_chat.gpui())
        .child(
            div()
                .size(px(96.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.bg_tile.gpui())
                .child(icons::element_resting(Icon::ChatLines, icons::SIZE_DISPLAY, colors.accent)),
        )
        .child(
            div()
                .text_color(colors.text_primary.gpui())
                .text_size(px(theme.type_scale.title))
                .line_height(px(theme.type_scale.leading_title))
                .child("WhatNext"),
        )
        .child(
            div()
                .max_w(px(420.0))
                .flex()
                .justify_center()
                .text_color(colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .child(i18n::t("conversation.empty_guidance", locale)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme.spacing.s1_5))
                .text_color(colors.text_faint.gpui())
                .text_size(px(theme.type_scale.caption))
                .child(icons::element_resting(Icon::Lock, icons::SIZE_ROW, colors.text_faint))
                .child(i18n::t("conversation.empty_encrypted", locale)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ChatId, DemoModel};

    fn demo_rows() -> (DemoModel, Vec<ConversationRow>) {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let messages = model.messages_for(ChatId(1));
        let rows = build_rows(&chat, &messages, model.now_minutes(), None);
        (model, rows)
    }

    fn photo(id: u64, sender: Sender, sent_at: i64) -> Message {
        let mut message = Message::outgoing(id, 1, "", sent_at);
        message.sender = sender;
        message.kind = MessageKind::Image;
        message
    }

    #[test]
    fn voice_bars_resample_a_large_waveform_into_the_painted_bars() {
        // The bars match the collect-then-resample rule
        // exactly, peak bucket by peak bucket, while the
        // result never grows past the painted bar count
        // however large the wire waveform stands.
        let waveform: Vec<u8> = (0..100_000u32).map(|index| (index % 251) as u8).collect();
        let levels: Vec<f32> = waveform
            .iter()
            .map(|byte| 0.12 + f32::from(*byte) / 255.0 * 0.88)
            .collect();
        assert_eq!(
            voice_bars(Some(&waveform)).as_slice(),
            crate::voice::resample_bars(&levels, crate::voice::WAVEFORM_BARS).as_slice()
        );
        assert_eq!(voice_bars(Some(&waveform)).len(), crate::voice::WAVEFORM_BARS);
        // One byte past the painted count keeps the
        // bucket bounds the resample rule names, the
        // loud second byte peaking the second bar
        // alone, and a waveform standing exactly at
        // the count maps byte for byte.
        let mut past = [0_u8; crate::voice::WAVEFORM_BARS + 1];
        past[1] = 255;
        let past_bars = voice_bars(Some(&past));
        assert_eq!(past_bars[0], 0.12);
        assert_eq!(past_bars[1], 1.0);
        assert!(past_bars[2..].iter().all(|level| *level == 0.12));
        let exact = [255_u8; crate::voice::WAVEFORM_BARS];
        assert!(voice_bars(Some(&exact)).iter().all(|level| *level == 1.0));
        let short = voice_bars(Some(&[255, 0]));
        assert_eq!(short.len(), crate::voice::WAVEFORM_BARS);
        assert_eq!(short[0], 1.0);
        assert_eq!(short[1], 0.12);
        assert!(
            short[2..].iter().all(|level| *level == 0.0),
            "a short waveform pads with empty bars"
        );
        assert_eq!(voice_bars(None), [0.3; crate::voice::WAVEFORM_BARS]);
        assert_eq!(voice_bars(Some(&[])), [0.3; crate::voice::WAVEFORM_BARS]);
    }

    #[test]
    fn older_history_scroll_arms_away_and_triggers_at_the_top() {
        use OlderHistoryScroll::{Arm, Hold, Trigger};
        // The threshold zone: the top standing on any
        // of the first three rows triggers, so the page
        // is asked with rows still above the reading
        // position instead of at the hard top.
        for row in 0..=OLDER_HISTORY_TRIGGER_ROW {
            assert_eq!(older_history_scroll(row, 0.0), Trigger, "row {row}");
            assert_eq!(
                older_history_scroll(row, OLDER_HISTORY_TRIGGER_OFFSET),
                Trigger,
                "row {row} at the offset edge"
            );
        }
        // One tall top row never widens the zone
        // without bound: past the offset edge the
        // standing holds until the scroll nears the
        // row's own top.
        assert_eq!(older_history_scroll(0, OLDER_HISTORY_TRIGGER_OFFSET + 0.5), Hold);
        assert_eq!(older_history_scroll(2, 400.0), Hold);
        // Between the zones the latch holds, so jitter
        // neither re-arms nor re-asks.
        for row in (OLDER_HISTORY_TRIGGER_ROW + 1)..OLDER_HISTORY_ARM_ROW {
            assert_eq!(older_history_scroll(row, 0.0), Hold, "row {row}");
        }
        // Well away from the top the trigger re-arms,
        // whatever the offset inside that row.
        assert_eq!(older_history_scroll(OLDER_HISTORY_ARM_ROW, 0.0), Arm);
        assert_eq!(older_history_scroll(500, 12.0), Arm);
        assert_eq!(older_history_scroll(500, 400.0), Arm);
        // A stray offset never moves the latch.
        assert_eq!(older_history_scroll(0, f32::NAN), Hold);
        assert_eq!(older_history_scroll(500, f32::INFINITY), Hold);
        assert_eq!(older_history_scroll(0, -1.0), Hold);
        // The latch sequence the shell runs over these
        // standings: opening arms, the zone asks once
        // and disarms, resting in the zone never asks
        // again, the hold band never re-arms, and only
        // scrolling well away arms the next ask. A
        // landed page disarms the same way, so the
        // splice moving the top below the arm row is
        // what arms the page after it.
        let mut armed = true;
        let mut asks = 0;
        fn step(row: usize, offset: f32, armed: &mut bool, asks: &mut i32) {
            match older_history_scroll(row, offset) {
                OlderHistoryScroll::Arm => *armed = true,
                OlderHistoryScroll::Hold => {}
                OlderHistoryScroll::Trigger => {
                    if std::mem::replace(armed, false) {
                        *asks += 1;
                    }
                }
            }
        }
        step(40, 0.0, &mut armed, &mut asks);
        step(5, 0.0, &mut armed, &mut asks);
        step(3, 0.0, &mut armed, &mut asks);
        step(2, 30.0, &mut armed, &mut asks);
        assert_eq!(asks, 1, "entering the zone asks once");
        step(1, 0.0, &mut armed, &mut asks);
        step(0, 0.0, &mut armed, &mut asks);
        step(4, 0.0, &mut armed, &mut asks);
        step(2, 0.0, &mut armed, &mut asks);
        assert_eq!(asks, 1, "resting in the zone never re-asks");
        step(OLDER_HISTORY_ARM_ROW, 0.0, &mut armed, &mut asks);
        step(2, 0.0, &mut armed, &mut asks);
        assert_eq!(asks, 2, "scrolling away re-arms the next ask");
        // The prepend anchor reckoning the shell
        // splices by: a pure page above the standing
        // first message answers its row delta, the
        // loading row retiring in the same rebuild
        // already netted out.
        assert_eq!(prepended_row_delta(50, 100, 2, 52), Some(50));
        assert_eq!(prepended_row_delta(51, 100, 3, 52), Some(49));
        // Any other shape resets whole: an append, a
        // deletion, a same-length rebuild, a shrink,
        // and a first message that moved without the
        // stream gaining exactly those rows.
        assert_eq!(prepended_row_delta(50, 51, 2, 2), None);
        assert_eq!(prepended_row_delta(50, 60, 2, 5), None);
        assert_eq!(prepended_row_delta(50, 50, 2, 2), None);
        assert_eq!(prepended_row_delta(50, 40, 2, 0), None);
        assert_eq!(prepended_row_delta(50, 60, 5, 2), None);
        // The boundary pill names the oldest loaded
        // day in the standing locale.
        let oldest = 1_700_000_300 / 60;
        let label = history_boundary_label(oldest, oldest + 30 * 24 * 60, Locale::En);
        assert!(
            label.starts_with("Use WhatsApp on your phone to see messages from before "),
            "{label}"
        );
        assert!(!label.contains("{date}"), "{label}");
    }

    #[test]
    fn floating_date_pill_stands_whole_below_the_header() {
        // Points: header 64, stream at its bottom edge,
        // pill top pad 12, chip 30 tall (6 + 6 padding,
        // 1 + 1 border, 16 caption leading). The pill
        // stands at 76..106 from the pane top, clear of
        // the header's 0..64 and of the stream edge.
        let theme = Theme::dark();
        assert_eq!(theme.layout.header, 64.0);
        assert_eq!(theme.spacing.s3, 12.0);
        assert_eq!(system_chip_height(theme), 30.0);
        let pill_top = theme.layout.header + theme.spacing.s3;
        assert_eq!(pill_top, 76.0);
        assert_eq!(pill_top + system_chip_height(theme), 106.0);
        assert!(pill_top >= theme.layout.header);
    }

    #[test]
    fn reaction_pill_straddles_the_bubble_edge_inside_its_row() {
        // The egui strip whole: an 18 pt pill, half over
        // the bubble's bottom edge and half hanging
        // below it, inside the reacted row's 12 pt
        // after-space with 3 pt to spare before the
        // next bubble. The height is the pinned caption
        // leading plus the hairlines, never the text
        // backend's default line box, so the chip cannot
        // grow back over the pinned banner divider the
        // way the unpinned pill did in the c587163f
        // capture, its top cut flat at the stream edge.
        let theme = Theme::dark();
        assert_eq!(reaction_pill_height(theme), 18.0);
        assert_eq!(REACTION_PILL_OVERHANG * 2.0, reaction_pill_height(theme));
        assert_eq!(bubble_bottom_gap(false, true), 12.0);
        assert_eq!(bubble_bottom_gap(false, true) - REACTION_PILL_OVERHANG, 3.0);
        // The surface pins that leading and carries no
        // vertical padding of its own, so the painted
        // pill stands at the height above on the bubble
        // and on the album strip alike.
        let source = include_str!(concat!("conversation", ".rs"));
        let surface = source
            .split("fn reaction_pill_surface")
            .nth(1)
            .and_then(|rest| rest.split("fn reaction_pill(").next())
            .expect("the reaction pill surface stands in this file");
        assert!(
            surface.contains(".line_height(px(theme.type_scale.leading_caption))"),
            "the pill pins the caption leading"
        );
        assert!(!surface.contains(".py("), "the pill carries no vertical padding");
        assert_eq!(
            source.matches(concat!("bottom(px(-REACTION_PILL_", "OVERHANG))")).count(),
            2,
            "the bubble pill and the album strip hang by the one overhang"
        );
    }

    #[test]
    fn floating_date_label_follows_the_topmost_visible_day() {
        let rows = vec![
            ConversationRow::DateChip("Yesterday".to_owned()),
            ConversationRow::EncryptionNotice,
            ConversationRow::DateChip("Today".to_owned()),
            ConversationRow::UnreadDivider(2),
        ];
        // The first chip row carries the stream's top
        // step; a later chip row carries none, the
        // previous bubble's after-space stands there.
        let pad = date_chip_top_pad(0);
        assert_eq!(pad, SEPARATOR_GAP);
        assert_eq!(date_chip_top_pad(2), 0.0);
        // Chip row on top, offset inside its pad: the
        // in-flow pill is whole, no floating duplicate.
        assert_eq!(floating_date_label(&rows, 0, 0.0, pad), None);
        assert_eq!(floating_date_label(&rows, 0, pad, pad), None);
        // Past the pad the pill itself clips at the
        // stream edge and the floating pill takes over.
        assert_eq!(floating_date_label(&rows, 0, pad + 1.0, pad), Some("Yesterday"));
        // A later row on top carries its most recent day.
        assert_eq!(floating_date_label(&rows, 1, 0.0, pad), Some("Yesterday"));
        assert_eq!(floating_date_label(&rows, 2, 0.0, date_chip_top_pad(2)), None);
        assert_eq!(floating_date_label(&rows, 3, 0.0, pad), Some("Today"));
        // A stale index clamps; empty or non-finite
        // scroll state shows nothing.
        assert_eq!(floating_date_label(&rows, 99, 0.0, pad), Some("Today"));
        assert_eq!(floating_date_label(&[], 0, 0.0, pad), None);
        assert_eq!(floating_date_label(&rows, 1, f32::NAN, pad), None);
    }

    #[test]
    fn floating_date_pill_never_duplicates_the_in_flow_chip() {
        let rows = vec![
            ConversationRow::DateChip("Yesterday".to_owned()),
            ConversationRow::EncryptionNotice,
            ConversationRow::DateChip("Today".to_owned()),
            ConversationRow::UnreadDivider(2),
        ];
        let theme = Theme::dark();
        let pad = date_chip_top_pad(0);
        let chip_height = system_chip_height(theme);
        // The first chip row is 46 pt: the 8 pt top
        // step, the 30 pt chip, the 8 pt after-space.
        // The floating pill spans 12..42 under the
        // stream's top edge, and the in-flow chip's
        // bottom edge sits at 38 minus the scroll
        // offset, so without suppression the same day
        // would paint twice for every offset in 8..38.
        assert_eq!(pad, 8.0);
        assert_eq!(chip_height, 30.0);
        assert_eq!(pad + chip_height + SEPARATOR_GAP, 46.0);
        assert_eq!(pad + chip_height, 38.0);
        // Painted pills for one chip row under the render
        // rule: the floating pill when the state stands,
        // plus the in-flow chip unless the state names
        // that exact row as the one it stands for.
        let painted = |state: Option<(usize, &str)>, chip_ix: usize| {
            usize::from(state.is_some())
                + usize::from(state.map(|(ix, _label)| ix) != Some(chip_ix))
        };
        // Before the window the chip stands whole in flow
        // (its top edge at or below the stream's top
        // edge) and no floating pill stands.
        for offset in [0.0, 6.0, pad] {
            assert!(pad - offset >= 0.0);
            let state = floating_date_chip(&rows, 0, offset, pad);
            assert_eq!(state, None);
            assert_eq!(painted(state, 0), 1);
        }
        // Inside the window the floating pill stands for
        // row 0 while that chip would still be partly
        // visible in flow, down to its bottom edge flush
        // with the stream's top edge at offset 38. The
        // state names row 0, so its in-flow paint is the
        // empty spacer and exactly one pill paints. The
        // spacer carries the chip height inside the same
        // system row pads, keeping the row at 46 pt.
        for offset in [pad + 0.5, 27.0, 37.5, 38.0] {
            assert!(pad + chip_height - offset >= 0.0);
            let state = floating_date_chip(&rows, 0, offset, pad);
            assert_eq!(state, Some((0, "Yesterday")));
            assert_eq!(painted(state, 0), 1);
        }
        // After the window the chip row has passed and
        // the floating pill stands alone for it.
        let state = floating_date_chip(&rows, 1, 0.0, pad);
        assert_eq!(state, Some((0, "Yesterday")));
        assert_eq!(painted(state, 0), 1);
        // The next day's chip then stands whole in flow
        // with no floating pill; it carries no top pad
        // of its own, so any scroll into its row hands
        // the day to the floating pill for that row.
        let later_pad = date_chip_top_pad(2);
        let state = floating_date_chip(&rows, 2, 0.0, later_pad);
        assert_eq!(state, None);
        assert_eq!(painted(state, 2), 1);
        let state = floating_date_chip(&rows, 2, later_pad + 0.5, later_pad);
        assert_eq!(state, Some((2, "Today")));
        assert_eq!(painted(state, 2), 1);
    }

    #[test]
    fn date_separator_has_one_accessibility_representation_across_seats() {
        // The node itself: a static label naming the
        // day, clean under the audit, never hidden and
        // never a focus stop.
        let node = date_separator_a11y("Today");
        assert_eq!(node.validate(), Vec::new());
        assert_eq!(node.role, Some(Role::Label));
        assert_eq!(node.label.as_deref(), Some("Today"));
        assert!(!node.hidden);
        assert!(!node.is_focusable_role());
        // Across the scroll range the day text paints
        // in exactly one seat, and that seat carries
        // the node: the in-flow chip while it stands
        // whole, the floating pill, under the same
        // chip row index, while the in-flow seat is
        // the empty spacer. Never both seats, never
        // neither.
        let rows = vec![
            ConversationRow::DateChip("Yesterday".to_owned()),
            ConversationRow::EncryptionNotice,
            ConversationRow::DateChip("Today".to_owned()),
            ConversationRow::UnreadDivider(2),
        ];
        let pad = date_chip_top_pad(0);
        for (top, offset, chip_ix) in [
            (0, 0.0, 0),
            (0, pad, 0),
            (0, pad + 0.5, 0),
            (1, 0.0, 0),
            (2, 0.0, 2),
            (2, 0.5, 2),
            (3, 0.0, 2),
        ] {
            let state = floating_date_chip(&rows, top, offset, date_chip_top_pad(top));
            let floating_node = state.map(|(ix, _label)| ix);
            let in_flow_node = (floating_node != Some(chip_ix)).then_some(chip_ix);
            let representations =
                usize::from(floating_node.is_some()) + usize::from(in_flow_node.is_some());
            assert_eq!(representations, 1, "top {top} offset {offset}");
            // The floating seat names the exact chip
            // row it stands for, so the node keeps one
            // identity across seats instead of a second
            // node appearing beside the first.
            if let Some(ix) = floating_node {
                assert_eq!(ix, chip_ix);
            }
        }
    }

    #[test]
    fn album_groups_consecutive_media_from_one_sender() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let alex = || Sender::Other("Alex".to_owned());
        let mut video = photo(3, alex(), 102);
        video.kind = MessageKind::Video;
        let mut quoted = photo(5, alex(), 104);
        quoted.reply_to = Some(MessageId(1));
        let mut sealed = photo(6, alex(), 105);
        sealed.view_once = true;
        let messages = [
            photo(1, alex(), 100),
            photo(2, alex(), 101),
            video,
            Message::outgoing(4, 1, "mine", 103),
            quoted,
            sealed,
            photo(7, alex(), 24 * 60 + 100),
            photo(8, alex(), 24 * 60 + 101),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&chat, &refs, 24 * 60 + 200, None);
        let albums: Vec<Vec<MessageId>> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Album(items) => {
                    Some(items.iter().map(|item| item.message.id).collect())
                }
                _ => None,
            })
            .collect();
        // The photo pair and the video collapse; the
        // quoted and view-once photos stand alone, and
        // the next day opens its own album.
        assert_eq!(
            albums,
            vec![vec![MessageId(1), MessageId(2), MessageId(3)], vec![MessageId(7), MessageId(8)],]
        );
        // Album items stay addressable to shell walks.
        assert!(rows.iter().any(|row| row.contains_message(MessageId(3))));
        assert_eq!(
            shown_photo_ids(&rows),
            vec![MessageId(1), MessageId(2), MessageId(5), MessageId(7), MessageId(8)]
        );
        // A round video note between photos stands as
        // its own bubble and breaks the run: the photo
        // before it stands alone and the pair after it
        // opens its own album, so the note never paints
        // as a rectangular album tile.
        let mut note = photo(10, alex(), 201);
        note.kind = MessageKind::Video;
        note.video_note = true;
        let messages =
            [photo(9, alex(), 200), note, photo(11, alex(), 202), photo(12, alex(), 203)];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&chat, &refs, 300, None);
        let albums: Vec<Vec<MessageId>> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Album(items) => {
                    Some(items.iter().map(|item| item.message.id).collect())
                }
                _ => None,
            })
            .collect();
        assert_eq!(albums, vec![vec![MessageId(11), MessageId(12)]]);
        assert!(rows.iter().any(|row| matches!(
            row,
            ConversationRow::Message(item) if item.message.id == MessageId(10)
        )));
    }

    #[test]
    fn notice_rows_break_runs_and_stand_down_the_synthetic_card() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let mut notice = Message::outgoing(2, 1, "This chat is with a business account.", 101);
        notice.kind = MessageKind::Notice;
        notice.notice = Some(NoticeKind::Business);
        let mut stored = Message::outgoing(4, 1, "Messages are encrypted.", 103);
        stored.kind = MessageKind::Notice;
        stored.notice = Some(NoticeKind::Encryption);
        let messages = [
            Message::outgoing(1, 1, "before", 100),
            notice,
            Message::outgoing(3, 1, "after", 102),
            stored,
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&chat, &refs, 200, None);
        // The stored encryption notice renders, so the
        // synthetic card stands down: no duplicate.
        assert!(!rows.contains(&ConversationRow::EncryptionNotice));
        let after = rows
            .iter()
            .find_map(|row| match row {
                ConversationRow::Message(row) if row.message.id == MessageId(3) => Some(row),
                _ => None,
            })
            .expect("the after bubble stands");
        assert!(after.first_in_run, "a notice breaks the sender run");
    }

    #[test]
    fn bubble_geometry_follows_the_egui_stream_law() {
        // 0.72 of the stream beside the margins, capped
        // at 620; a channel post takes its column to 760.
        let stream = 1000.0 - 2.0 * stream_margin_for_width(1000.0);
        assert_eq!(bubble_max_width(1000.0, 0.0, false), (stream * 0.72).min(620.0));
        assert_eq!(bubble_max_width(4000.0, 0.0, false), 620.0);
        assert_eq!(bubble_max_width(4000.0, 0.0, true), 760.0);
        assert_eq!(bubble_max_width(0.0, 0.0, false), 620.0);
        assert!(bubble_max_width(360.0, 36.0, false) < 360.0 * 0.72);
        // The album grid keeps full size at desktop
        // widths and shrinks with a narrow stream.
        assert_eq!(album_grid(900.0, 620.0), (166.0, 124.0, 334.0));
        assert_eq!(album_grid(f32::NAN, 620.0), (0.0, 0.0, 0.0));
        assert_eq!(album_grid(900.0, f32::INFINITY), (449.0, 449.0 * 124.0 / 166.0, 900.0));
        assert_eq!(album_grid(f32::INFINITY, f32::INFINITY), (166.0, 124.0, 334.0));
        let (tile_w, tile_h, grid_w) = album_grid(300.0, 216.0);
        assert_eq!(grid_w, 216.0);
        assert!((tile_h - tile_w * 124.0 / 166.0).abs() < 0.01);
        // The tail triangle: base on the top edge, tip
        // past the side, side point on the edge, mirrored.
        assert_eq!(tail_points(true), [(0.0, 0.0), (17.0, 1.0), (10.0, 9.0)]);
        assert_eq!(tail_points(false), [(17.0, 0.0), (0.0, 1.0), (7.0, 9.0)]);
    }

    #[test]
    fn preview_site_and_notice_span_read_the_egui_rules() {
        assert_eq!(preview_site("https://www.example.com/guide"), "example.com");
        assert_eq!(preview_site("https://blog.example.com/guide"), "blog.example.com");
        assert_eq!(preview_site("example.com"), "example.com");
        let body = "Messages are encrypted. Click to learn more.";
        let span = notice_learn_more_span(body).expect("the span stands");
        assert_eq!(&body[span], "Click to learn more.");
        assert_eq!(notice_learn_more_span("Messages are encrypted."), None);
        let id_body = "Pesan terenkripsi. Pelajari selengkapnya.";
        let span = notice_learn_more_span(id_body).expect("the span stands");
        assert_eq!(&id_body[span], "Pelajari selengkapnya.");
    }

    #[test]
    fn list_opener_label_falls_back_when_the_wire_named_none() {
        // The sender's button text stands whole; an
        // empty wire label falls back to the localized
        // opener, so the sections stay reachable.
        assert_eq!(list_opener_label("View trails", Locale::En), "View trails");
        assert_eq!(list_opener_label("", Locale::En), "View list");
        assert_eq!(list_opener_label("", Locale::Id), "Lihat daftar");
    }

    #[test]
    fn math_typesets_only_for_meta_ai_text_bodies() {
        let room = StreamRoom {
            margin: STREAM_MARGIN,
            pane_width: 1000.0,
            extra: 0.0,
            selected: None,
            focused_pick: None,
            locate: None,
            search_term: "",
            date_chip_suppressed: false,
            index: 0,
            spinner_now_ms: 0,
            spinner_animated: false,
        };
        let row = |meta_ai: bool, kind: MessageKind, body: &str| {
            let mut message = Message::outgoing(1, 1, body, 0);
            message.kind = kind;
            MessageRow {
                message,
                first_in_run: true,
                last_in_run: true,
                sender_name: None,
                sender_color_slot: None,
                avatar_column: false,
                show_avatar: false,
                sender_photo: crate::avatar::AvatarPhotoBytes::Absent,
                quote: None,
                photo: None,
                voice_speed: VoiceSpeed::default(),
                voice_session: false,
                voice_playing: false,
                voice_progress: 0.0,
                voice_fetching: false,
                media_downloading: false,
                poll_votes_open: false,
                meta_ai,
                channel_post: false,
                label_tags: Vec::new(),
            }
        };
        // The egui gate whole: Meta AI chat, text kind, real
        // math outside fenced code.
        assert!(math_room(&row(true, MessageKind::Text, "Energy $E = mc^2$"), room).is_some());
        assert!(math_room(&row(false, MessageKind::Text, "Energy $E = mc^2$"), room).is_none());
        assert!(math_room(&row(true, MessageKind::Image, "Energy $E = mc^2$"), room).is_none());
        assert!(math_room(&row(true, MessageKind::Text, "costs $5 and $10"), room).is_none());
        assert!(math_room(&row(true, MessageKind::Text, "```\n$x$\n```"), room).is_none());
        // The row snapshot stamps the chat flag, never the
        // chat name.
        let model = DemoModel::demo();
        let bot = model.chats().iter().find(|chat| chat.meta_ai).expect("demo bot");
        let messages = model.messages_for(bot.id);
        let rows = build_rows(bot, &messages, model.now_minutes(), None);
        assert!(rows.iter().all(|row| match row {
            ConversationRow::Message(row) => row.meta_ai,
            _ => true,
        }));
    }

    #[test]
    fn document_sub_line_states_size_pages_and_view_once() {
        let mut document = Message::outgoing(1, 1, "", 0);
        document.kind = MessageKind::Document;
        // No stated size or pages: the kind label alone,
        // never invented metadata.
        assert_eq!(document_sub_line(&document, Locale::En), "Document");
        document.document_size_bytes = 470 * 1024;
        assert_eq!(document_sub_line(&document, Locale::En), "470 KB");
        document.document_page_count = Some(1);
        assert_eq!(document_sub_line(&document, Locale::En), "470 KB \u{00b7} 1 page");
        document.document_page_count = Some(12);
        document.document_size_bytes = 1_572_864;
        assert_eq!(document_sub_line(&document, Locale::En), "1.5 MB \u{00b7} 12 pages");
        document.view_once = true;
        assert_eq!(
            document_sub_line(&document, Locale::En),
            "1.5 MB \u{00b7} 12 pages \u{00b7} View once"
        );
        document.view_once_opened = true;
        assert!(document_sub_line(&document, Locale::En).ends_with("Opened"));
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn audio_sub_line_states_duration_and_size_only_when_stated() {
        let mut audio = Message::outgoing(1, 1, "MP3", 0);
        audio.kind = MessageKind::Audio;
        assert_eq!(audio_sub_line(&audio, Locale::En), "Audio file");
        audio.voice_secs = 214;
        assert_eq!(audio_sub_line(&audio, Locale::En), "3:34");
        audio.document_size_bytes = 5_242_880;
        assert_eq!(audio_sub_line(&audio, Locale::En), "3:34 \u{00b7} 5.0 MB");
    }

    #[test]
    fn document_caption_never_repeats_the_file_name() {
        // The uncaptioned shape: the body repeats the
        // file name the card already states, so no
        // caption paints under it.
        let mut document = Message::outgoing(1, 1, "weekend-plan.pdf", 0);
        document.kind = MessageKind::Document;
        document.document_name = Some("weekend-plan.pdf".to_owned());
        assert_eq!(document_caption(&document), None);
        // A real caption paints whole.
        document.body = "the final plan".to_owned();
        assert_eq!(document_caption(&document), Some("the final plan"));
        // No caption at all paints nothing.
        document.body = String::new();
        assert_eq!(document_caption(&document), None);
        // An unnamed file's caption is not swallowed by
        // the fallback label: only the file's own name
        // suppresses the caption.
        document.document_name = None;
        document.body = "Document".to_owned();
        assert_eq!(document_caption(&document), Some("Document"));
    }

    #[test]
    fn quote_preview_labels_media_and_document_file() {
        let mut photo = Message::outgoing(1, 1, "the *caption*", 0);
        photo.kind = MessageKind::Image;
        let reply = Message::outgoing(2, 1, "nice", 1);
        let quote = resolve_quote(&[&photo], &reply, MessageId(1), Locale::En);
        assert_eq!(quote.preview, "Photo: the *caption*");
        let mut document = Message::outgoing(3, 1, "see *this*", 0);
        document.kind = MessageKind::Document;
        document.document_name = Some("report.pdf".to_owned());
        let quote = resolve_quote(&[&document], &reply, MessageId(3), Locale::En);
        assert_eq!(quote.preview, "Document: report.pdf: see *this*");
        // No caption: the labelled preview stands alone.
        let mut bare = Message::outgoing(4, 1, "", 0);
        bare.kind = MessageKind::Document;
        bare.document_name = Some("report.pdf".to_owned());
        let quote = resolve_quote(&[&bare], &reply, MessageId(4), Locale::Id);
        assert_eq!(quote.preview, "Dokumen: report.pdf");
        // A quoted GIF, poll and event name their kind
        // beside the caption, question and name, never
        // as an ordinary video or plain text.
        let mut gif = Message::outgoing(5, 1, "the loop", 0);
        gif.kind = MessageKind::Video;
        gif.gif_playback = true;
        let quote = resolve_quote(&[&gif], &reply, MessageId(5), Locale::En);
        assert_eq!(quote.preview, "GIF: the loop");
        let mut poll = Message::outgoing(6, 1, "Lunch where?", 0);
        poll.kind = MessageKind::Poll;
        let quote = resolve_quote(&[&poll], &reply, MessageId(6), Locale::En);
        assert_eq!(quote.preview, "Poll: Lunch where?");
        let mut event = Message::outgoing(7, 1, "Trail day", 0);
        event.kind = MessageKind::Event;
        let quote = resolve_quote(&[&event], &reply, MessageId(7), Locale::Id);
        assert_eq!(quote.preview, "Acara: Trail day");
        let mut product = Message::outgoing(8, 1, "Demo Trail Shoes", 0);
        product.kind = MessageKind::Product;
        let quote = resolve_quote(&[&product], &reply, MessageId(8), Locale::En);
        assert_eq!(quote.preview, "Product: Demo Trail Shoes");
    }

    #[test]
    fn quote_media_thumbnail_rides_only_an_unsealed_loaded_original() {
        let reply = Message::outgoing(9, 1, "nice", 1);
        let bytes: PhotoBytes = std::sync::Arc::from(&b"pixels"[..]);
        // A loaded photo carries its own bytes into the
        // card square; a loaded video with no poster yet
        // still stands the footprint, disc and all.
        let mut photo = Message::outgoing(1, 1, "look", 0);
        photo.kind = MessageKind::Image;
        photo.media_bytes = Some(bytes.clone());
        let quote = resolve_quote(&[&photo], &reply, MessageId(1), Locale::En);
        assert_eq!(quote.media, Some(QuoteMedia::Photo(Some(bytes))));
        let mut video = Message::outgoing(2, 1, "", 0);
        video.kind = MessageKind::Video;
        let quote = resolve_quote(&[&video], &reply, MessageId(2), Locale::En);
        assert_eq!(quote.media, Some(QuoteMedia::Video(None)));
        assert!(quote.media.as_ref().is_some_and(QuoteMedia::is_video));
        // Sealed and tombstone originals paint no
        // pixels, whatever bytes stand behind them.
        let mut sealed = photo.clone();
        sealed.view_once = true;
        let quote = resolve_quote(&[&sealed], &reply, MessageId(1), Locale::En);
        assert_eq!(quote.media, None);
        let mut deleted = video.clone();
        deleted.deleted = true;
        deleted.media_bytes = Some(std::sync::Arc::from(&b"poster"[..]));
        let quote = resolve_quote(&[&deleted], &reply, MessageId(2), Locale::En);
        assert_eq!(quote.media, None);
        // A text original and an original outside the
        // loaded window carry no square at all.
        let text = Message::outgoing(3, 1, "words", 0);
        let quote = resolve_quote(&[&text], &reply, MessageId(3), Locale::En);
        assert_eq!(quote.media, None);
        let quote = resolve_quote(&[], &reply, MessageId(1), Locale::En);
        assert_eq!(quote.media, None);
    }

    #[test]
    fn header_offers_no_calls_to_meta_ai_channels_or_broadcasts() {
        let model = DemoModel::demo();
        let bot = model.chats().iter().find(|chat| chat.meta_ai).expect("demo bot");
        assert_eq!(header_actions(bot), vec![ConversationAction::Search, ConversationAction::More]);
        let plain = model.chat(ChatId(1)).unwrap();
        assert_eq!(header_actions(plain).len(), 4);
        for kind in [ChatKind::Channel, ChatKind::Broadcast] {
            let mut chat = plain.clone();
            chat.kind = kind;
            assert_eq!(
                header_actions(&chat),
                vec![ConversationAction::Search, ConversationAction::More]
            );
        }
    }

    #[test]
    fn header_rule_stands_only_between_calls_and_search() {
        let model = DemoModel::demo();
        let plain = model.chat(ChatId(1)).unwrap();
        // A callable header divides its call actions
        // from search and the overflow with the one
        // rule seat, in native order.
        assert_eq!(
            header_seats(plain),
            vec![
                Some(ConversationAction::VideoCall),
                Some(ConversationAction::VoiceCall),
                None,
                Some(ConversationAction::Search),
                Some(ConversationAction::More),
            ]
        );
        // A group header calls the same way and keeps
        // the rule; a channel, a broadcast and the
        // Meta AI bot offer no calls, so no rule stands
        // before their search seat.
        let mut group = plain.clone();
        group.kind = ChatKind::Group;
        assert_eq!(header_seats(&group), header_seats(plain));
        for kind in [ChatKind::Channel, ChatKind::Broadcast] {
            let mut chat = plain.clone();
            chat.kind = kind;
            assert_eq!(
                header_seats(&chat),
                vec![Some(ConversationAction::Search), Some(ConversationAction::More)],
                "{kind:?} carries no rule"
            );
        }
        let bot = model.chats().iter().find(|chat| chat.meta_ai).expect("demo bot");
        assert!(header_seats(bot).iter().all(Option::is_some));
        // The egui measures the paint reads: the rule
        // allocation and the fixed medium title size,
        // which the chat font size step never scales.
        assert_eq!((HEADER_RULE_W, HEADER_RULE_H), (9.0, 24.0));
        assert_eq!(HEADER_TITLE_SIZE, 16.0);
        assert_ne!(scaled_theme(Theme::dark(), 18).type_scale.body, HEADER_TITLE_SIZE);
    }

    #[test]
    fn header_badge_stands_from_the_chat_verified_standing() {
        let model = DemoModel::demo();
        // The demo bot carries the standing, the egui
        // convert rule, so its header badges; a plain
        // direct chat without it does not.
        let bot = model.chats().iter().find(|chat| chat.meta_ai).expect("demo bot");
        assert!(bot.verified);
        assert!(header_badge_stands(bot));
        let plain = model.chat(ChatId(1)).unwrap();
        assert!(!plain.verified);
        assert!(!header_badge_stands(plain));
        // The standing alone decides, whatever the kind:
        // a verified business, group or channel badges,
        // and retracting the standing takes it down.
        for kind in [ChatKind::Direct, ChatKind::Group, ChatKind::Channel, ChatKind::Broadcast] {
            let mut chat = plain.clone();
            chat.kind = kind;
            chat.verified = true;
            assert!(header_badge_stands(&chat), "{kind:?} badges");
            chat.verified = false;
            assert!(!header_badge_stands(&chat), "{kind:?} unbadges");
        }
    }

    #[test]
    fn header_title_ellipsizes_on_one_line() {
        // A long group or chat title never wraps to a
        // second line in the header: the title seat
        // carries the one-line ellipsis pattern whole,
        // ahead of the presence line below it.
        let source = include_str!(concat!("conversation", ".rs"));
        let header = source
            .split("fn header<")
            .nth(1)
            .and_then(|rest| rest.split("fn avatar(").next())
            .expect("the conversation header stands in this file");
        let nowrap_at = header.find(".whitespace_nowrap()").expect("the title never wraps");
        let title_at = header.find(".child(title),").expect("the title text stands");
        assert!(nowrap_at < title_at, "nowrap stands on the title seat");
        let compact: String = header.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            compact.contains(".min_w(px(0.0)).overflow_hidden().truncate().whitespace_nowrap()"),
            "the title seat carries the one-line ellipsis pattern whole"
        );
    }

    #[test]
    fn header_presence_ellipsizes_on_one_line() {
        // A long presence line never wraps to a second
        // line in the header: the presence seat carries
        // the one-line ellipsis pattern whole.
        let source = include_str!(concat!("conversation", ".rs"));
        let header = source
            .split("fn header<")
            .nth(1)
            .and_then(|rest| rest.split("fn avatar(").next())
            .expect("the conversation header stands in this file");
        let nowrap_at =
            header.rfind(".whitespace_nowrap()").expect("the presence line never wraps");
        let presence_at = header.find(".child(presence),").expect("the presence text stands");
        assert!(nowrap_at < presence_at, "nowrap stands on the presence seat");
        let compact: String = header.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            compact.contains(
                ".min_w(px(0.0)).overflow_hidden().truncate().whitespace_nowrap().text_color(presence_color.gpui())"
            ),
            "the presence seat carries the one-line ellipsis pattern whole"
        );
    }

    #[test]
    fn blocked_strip_stands_only_on_a_blocked_direct_chat() {
        let model = DemoModel::demo();
        let plain = model.chat(ChatId(1)).unwrap();
        assert_eq!(plain.kind, ChatKind::Direct);
        assert!(!blocked_strip_stands(plain), "an unblocked direct chat paints no strip");
        let mut blocked = plain.clone();
        blocked.blocked = true;
        assert!(blocked_strip_stands(&blocked));
        // A blocked group or channel speaks on its own
        // surface, never through this strip, the egui
        // gate.
        for kind in [ChatKind::Group, ChatKind::Channel, ChatKind::Broadcast] {
            let mut chat = blocked.clone();
            chat.kind = kind;
            assert!(!blocked_strip_stands(&chat), "{kind:?} paints no blocked strip");
        }
    }

    #[test]
    fn safety_card_stands_only_for_an_unknown_business_without_a_reply() {
        let model = DemoModel::demo();
        // The demo business chat: direct and unsaved, so
        // a Loaded profile with no reply and no dismissal
        // stands the card, and every other egui condition
        // takes it down on its own.
        let shop = model.chat(ChatId(1)).unwrap().clone();
        assert_eq!(shop.kind, ChatKind::Direct);
        assert!(!shop.saved, "the demo business is not a saved contact");
        assert!(safety_card_candidate(&shop, false, false));
        assert!(safety_card_stands(&shop, true, false, false));
        assert!(!safety_card_stands(&shop, false, false, false), "unproven business");
        assert!(!safety_card_stands(&shop, true, true, false), "dismissed");
        assert!(!safety_card_stands(&shop, true, false, true), "already replied");
        let mut saved = shop.clone();
        saved.saved = true;
        assert!(!safety_card_stands(&saved, true, false, false), "saved contact");
        let mut blocked = shop.clone();
        blocked.blocked = true;
        assert!(!safety_card_stands(&blocked, true, false, false), "blocked");
        for kind in [ChatKind::Group, ChatKind::Channel, ChatKind::Broadcast] {
            let mut chat = shop.clone();
            chat.kind = kind;
            assert!(!safety_card_stands(&chat, true, false, false), "{kind:?}");
        }
        // The named demo partners stand saved, so no
        // profile answer can card them.
        let partner = model.chat(ChatId(3)).unwrap();
        assert!(partner.saved);
        assert!(!safety_card_candidate(partner, false, false));
    }

    #[test]
    fn pill_stops_map_to_their_strip_and_card_actions() {
        // Each pill stop activates its own action, and
        // no other stop answers for a pill.
        assert_eq!(
            pill_control_action(FOCUS_BLOCKED_UNBLOCK),
            Some(ConversationAction::UnblockChat)
        );
        assert_eq!(pill_control_action(FOCUS_SAFETY_BLOCK), Some(ConversationAction::SafetyBlock));
        assert_eq!(pill_control_action(FOCUS_SAFETY_KEEP), Some(ConversationAction::SafetyKeep));
        assert_eq!(pill_control_action(FOCUS_SELECTION_CLOSE), None);
        assert_eq!(pill_control_action("conversation"), None);
        assert_eq!(pill_control_action("composer"), None);
    }

    #[test]
    fn selection_stops_map_to_bar_actions_and_bubble_picks() {
        // The bar stops activate their own actions; a
        // pick stop names its message and no bar action,
        // and neither answers for the other.
        assert_eq!(
            selection_control_action(FOCUS_SELECTION_CLOSE),
            Some(ConversationAction::SelectClose)
        );
        assert_eq!(
            selection_control_action(FOCUS_SELECTION_COPY),
            Some(ConversationAction::SelectCopy)
        );
        assert_eq!(
            selection_control_action(FOCUS_SELECTION_STAR),
            Some(ConversationAction::SelectStar)
        );
        assert_eq!(
            selection_control_action(FOCUS_SELECTION_DELETE),
            Some(ConversationAction::SelectDelete)
        );
        for id in [MessageId(0), MessageId(42), MessageId(u64::MAX)] {
            let mut spelling = [0u8; 48];
            assert_eq!(
                selection_pick_spelling(id, &mut spelling),
                selection_pick_focus_stop(id),
                "the stack spelling stands the pick stop id"
            );
        }
        let pick = selection_pick_focus_stop(MessageId(42));
        assert_eq!(selection_pick_id(&pick), Some(MessageId(42)));
        assert_eq!(selection_control_action(&pick), None);
        assert_eq!(selection_pick_id(FOCUS_SELECTION_CLOSE), None);
        assert_eq!(selection_pick_id("message-selection-pick-"), None);
        assert_eq!(selection_pick_id("conversation"), None);
    }

    #[test]
    fn selection_pick_row_names_the_row_tab_reveals() {
        // Every bubble registers as a pick, oldest
        // first, while the bottom aligned stream paints
        // only the tail: the row Tab lands on is the
        // row the walk reveals, system rows included in
        // the count, so the oldest pick resolves past
        // the date chip and the notice instead of
        // ringing outside the viewport.
        let (_model, rows) = demo_rows();
        let bubbles: Vec<(usize, MessageId)> = rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| match row {
                ConversationRow::Message(message) => Some((index, message.message.id)),
                _ => None,
            })
            .collect();
        assert!(bubbles.len() > 1);
        for (index, id) in &bubbles {
            assert_eq!(selection_pick_row(&rows, &selection_pick_focus_stop(*id)), Some(*index));
        }
        assert_eq!(bubbles[0].0, 2, "the oldest bubble stands under chip and notice");
        // The bar stops and a pick whose message left
        // the rows reveal nothing.
        assert_eq!(selection_pick_row(&rows, FOCUS_SELECTION_CLOSE), None);
        assert_eq!(selection_pick_row(&rows, &selection_pick_focus_stop(MessageId(999_999))), None);
        assert_eq!(selection_pick_row(&rows, "conversation"), None);
    }

    #[test]
    fn selection_wash_is_the_egui_accent_alpha_expanded() {
        // Alpha 36 unmultiplied over the expanded rect,
        // never a percentage mix into the bubble fill.
        let wash = selection_wash(crate::theme::Color::opaque(0x21_c063));
        assert_eq!(wash.hex, 0x21_c063);
        assert_eq!(wash.alpha, 36);
        assert_eq!(SELECTION_OVERLAY_EXPAND, 3.0);
    }

    #[test]
    fn locate_wash_fades_and_rests_like_the_egui_law() {
        // The ui-kit span whole: animated fades from
        // 70 across 1.8 seconds, animation off rests
        // steady at 40, and the span ends the wash
        // either way.
        assert_eq!(locate_highlight_alpha(0.0, true), Some(70));
        assert_eq!(locate_highlight_alpha(0.9, true), Some(35));
        assert_eq!(locate_highlight_alpha(0.0, false), Some(40));
        assert_eq!(locate_highlight_alpha(1.7, false), Some(40), "steady, not fading");
        assert_eq!(locate_highlight_alpha(LOCATE_HIGHLIGHT_SECS, true), None);
        assert_eq!(locate_highlight_alpha(LOCATE_HIGHLIGHT_SECS, false), None);
        assert_eq!(locate_highlight_alpha(-0.1, true), None);
        assert_eq!(locate_highlight_alpha(f64::NAN, true), None);
        assert_eq!(locate_highlight_alpha(f64::INFINITY, false), None);
        let wash = locate_wash(crate::theme::Color::opaque(0x21_c063), 70);
        assert_eq!(wash.hex, 0x21_c063);
        assert_eq!(wash.alpha, 70);
        assert_eq!(LOCATE_OVERLAY_EXPAND, 3.0);
    }

    #[test]
    fn a_system_summary_breaks_the_run_and_carries_no_sender_seat() {
        // A pin notice between two bubbles from one
        // sender: the chip row stands as a message row
        // with no sender name or avatar column, and the
        // bubbles around it close and open their runs,
        // the egui system row whole.
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let theirs = |id: u64, sent_at: i64| {
            let mut message = Message::outgoing(id, 1, "hi", sent_at);
            message.sender = Sender::Other("Ana".to_owned());
            message
        };
        let mut pin = theirs(2, 101);
        pin.kind = MessageKind::System;
        pin.body = "Pinned a message".to_owned();
        let messages = [theirs(1, 100), pin, theirs(3, 102)];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows_localized(&chat, &refs, 200, None, Locale::En, None);
        let bubbles: Vec<&MessageRow> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => Some(row.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(bubbles.len(), 3);
        assert_eq!(bubbles[1].message.kind, MessageKind::System);
        assert_eq!(bubbles[1].message.body, "Pinned a message");
        assert!(bubbles[1].sender_name.is_none());
        assert!(!bubbles[1].avatar_column);
        assert!(bubbles[0].last_in_run, "the chip closes the run before it");
        assert!(bubbles[2].first_in_run, "the chip opens a fresh run after it");
        // The chip never anchors or consumes the unread
        // divider, the notice rule.
        let divider = unread_divider_for(1, &refs).expect("one unread anchors");
        assert_eq!(divider.first_unread_id, MessageId(3));
    }

    #[test]
    fn a_long_system_chip_wraps_at_the_native_share_centered() {
        // The native measure: 85 percent of the stream
        // width between the margins, the egui event pill
        // whole. A phone pane wraps the long demo label
        // over several lines; a wide pane keeps the same
        // share instead of stretching edge to edge.
        assert_eq!(system_chip_wrap_width(390.0, 10.0), 314.5);
        assert!((system_chip_wrap_width(1200.0, 66.0) - 907.8).abs() < 0.01);
        assert_eq!(system_chip_wrap_width(390.0, 0.0), 331.5);
        // An unknown or stray pane keeps the notice
        // card fallback, and a stray margin rests at
        // zero instead of eating the whole stream.
        assert_eq!(system_chip_wrap_width(0.0, 10.0), 560.0);
        assert_eq!(system_chip_wrap_width(f32::NAN, 10.0), 560.0);
        assert_eq!(system_chip_wrap_width(390.0, f32::NAN), 331.5);
        assert_eq!(system_chip_wrap_width(100.0, 60.0), 0.0);
        // The painted chip wraps and centers: no
        // truncation, no nowrap, the family padding and
        // corner, the caption leading each wrapped line
        // grows by. The short date chip keeps its
        // one-line seat for the floating pill.
        let source = include_str!(concat!("conversation", ".rs"));
        let chip = source
            .split("fn system_notice_chip")
            .nth(1)
            .and_then(|rest| rest.split("fn unread_divider_row").next())
            .expect("the system notice chip stands in this file");
        assert!(chip.contains(".text_center()"), "the label centers on every line");
        assert!(chip.contains("system_chip_wrap_width"), "the chip caps at the native share");
        assert!(chip.contains(".px(px(theme.spacing.s3))"), "12 pt side padding stands");
        assert!(chip.contains(".py(px(theme.spacing.s1_5))"), "6 pt vertical padding stands");
        assert!(!chip.contains(".truncate()"), "a long label never truncates");
        assert!(!chip.contains("whitespace_nowrap"), "a long label wraps");
        assert!(!chip.contains("overflow_hidden"), "wrapped lines stay painted");
        // The labelled demo fixture carries the long
        // English chip in the group, filed as a system
        // row with no sender seat, and the group's last
        // message still names the preview.
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(2)).unwrap().clone();
        let messages = model.messages_for(ChatId(2));
        let rows = build_rows(&chat, &messages, model.now_minutes(), None);
        let chip_row = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => Some(row.as_ref()),
                _ => None,
            })
            .find(|row| row.message.kind == MessageKind::System)
            .expect("the demo group carries the long system chip");
        assert!(chip_row.message.body.len() > 100, "{}", chip_row.message.body);
        assert!(chip_row.message.body.contains("pinned a message"));
        assert!(chip_row.sender_name.is_none());
        assert!(!chip_row.avatar_column);
        assert_eq!(model.last_message(ChatId(2)).map(|m| m.id), Some(MessageId(7)));
    }

    #[test]
    fn unread_divider_sits_above_the_first_unread_incoming() {
        // History: mine, theirs, mine, theirs, theirs,
        // then a notice. With two unread the divider
        // belongs above the earlier of the last two
        // incoming messages; my own messages and the
        // notice do not consume the count, the egui
        // snapshot rule.
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let theirs = |id: u64, sent_at: i64| {
            let mut message = Message::outgoing(id, 1, "hi", sent_at);
            message.sender = Sender::Other("Ana".to_owned());
            message
        };
        let mut notice = Message::outgoing(6, 1, "notice", 105);
        notice.kind = MessageKind::Notice;
        notice.notice = Some(NoticeKind::Business);
        let messages = [
            Message::outgoing(1, 1, "a", 100),
            theirs(2, 101),
            Message::outgoing(3, 1, "c", 102),
            theirs(4, 103),
            theirs(5, 104),
            notice,
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let divider = unread_divider_for(2, &refs).expect("two unread anchor a divider");
        assert_eq!(divider.count, 2);
        assert_eq!(divider.first_unread_id, MessageId(4));
        let divider = unread_divider_for(3, &refs).expect("three unread reach further back");
        assert_eq!(divider.first_unread_id, MessageId(2));
        assert!(unread_divider_for(0, &refs).is_none());
        assert!(unread_divider_for(1, &refs[..1]).is_none());

        // The row lands directly above its anchor and
        // breaks the sender run there: the anchor opens
        // a run and the bubble before it closes one,
        // even from the same sender on the same day.
        let same_sender = [theirs(1, 100), theirs(2, 101), theirs(3, 102)];
        let refs: Vec<&Message> = same_sender.iter().collect();
        let divider = unread_divider_for(1, &refs).expect("one unread anchors");
        let rows = build_rows_localized(&chat, &refs, 200, None, Locale::En, Some(divider));
        let at = rows
            .iter()
            .position(|row| *row == ConversationRow::UnreadDivider(1))
            .expect("the divider row stands");
        assert!(matches!(
            &rows[at + 1],
            ConversationRow::Message(row)
                if row.message.id == MessageId(3) && row.first_in_run
        ));
        // The pill label is the catalog pair, singular
        // and plural, in the pane locale.
        assert_eq!(a11y::unread_badge_label(1, Locale::En).as_deref(), Some("1 unread message"));
        assert_eq!(a11y::unread_badge_label(2, Locale::En).as_deref(), Some("2 unread messages"));

        // An anchor inside an album run stands the
        // divider above the whole grid card instead of
        // dropping it.
        let album = [
            photo(1, Sender::Other("Ana".to_owned()), 100),
            photo(2, Sender::Other("Ana".to_owned()), 101),
            photo(3, Sender::Other("Ana".to_owned()), 102),
        ];
        let refs: Vec<&Message> = album.iter().collect();
        let divider = unread_divider_for(2, &refs).expect("two unread photos anchor");
        assert_eq!(divider.first_unread_id, MessageId(2));
        let rows = build_rows_localized(&chat, &refs, 200, None, Locale::En, Some(divider));
        let at = rows
            .iter()
            .position(|row| *row == ConversationRow::UnreadDivider(2))
            .expect("the divider stands over the album");
        assert!(matches!(&rows[at + 1], ConversationRow::Album(items) if items.len() == 3));
    }

    #[test]
    fn stream_opens_with_date_chip_then_encryption_notice() {
        let (_model, rows) = demo_rows();
        assert_eq!(rows[0], ConversationRow::DateChip("Today".to_owned()));
        assert_eq!(rows[1], ConversationRow::EncryptionNotice);
        // Six demo messages follow the two system rows.
        assert_eq!(rows.len(), 8);
    }

    #[test]
    fn runs_quotes_and_reactions_survive_the_snapshot() {
        let (_model, rows) = demo_rows();
        let bubbles: Vec<&MessageRow> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => Some(row.as_ref()),
                _ => None,
            })
            .collect();
        // Incoming, outgoing, then four incoming sharing
        // one run after the first of them.
        let firsts: Vec<bool> = bubbles.iter().map(|row| row.first_in_run).collect();
        assert_eq!(firsts, vec![true, true, true, false, false, false]);
        // The after-space reads the run's last bubble:
        // run closers and the reacted bubble keep the
        // 12 pt gap, the run's middle bubbles the 2 pt
        // step, never both spaces stacked.
        let lasts: Vec<bool> = bubbles.iter().map(|row| row.last_in_run).collect();
        assert_eq!(lasts, vec![true, true, false, false, false, true]);
        let gaps: Vec<f32> = bubbles
            .iter()
            .map(|row| bubble_bottom_gap(row.last_in_run, !row.message.reactions.is_empty()))
            .collect();
        assert_eq!(gaps, vec![12.0, 12.0, 12.0, 2.0, 2.0, 12.0]);
        assert!(bubbles[1].message.starred);
        assert_eq!(
            bubbles[2].message.reactions,
            vec![("\u{2764}\u{fe0f}".to_owned(), 2), ("\u{1f44d}".to_owned(), 1)]
        );
        assert_eq!(bubbles[2].message.my_reaction.as_deref(), Some("\u{2764}\u{fe0f}"));
        assert_eq!(
            reaction_tally_label(&bubbles[2].message.reactions),
            "\u{2764}\u{fe0f} 2 \u{1f44d}"
        );
        let quote = bubbles[4].quote.as_ref().unwrap();
        assert_eq!(quote.sender, "You");
        assert_eq!(quote.preview, "Dinner at my place on Saturday at seven.");
        // The bare heart paints in emoji presentation,
        // folds with its variation-selector form into one
        // tally, and a removal glyph or zero count paints
        // nothing, so the pill never shapes a bare text
        // glyph against the text face.
        assert_eq!(reaction_tally_label(&[("\u{2764}".to_owned(), 1)]), "\u{2764}\u{fe0f}");
        assert_eq!(
            reaction_tally_label(&[
                ("\u{2764}".to_owned(), 1),
                ("\u{2764}\u{fe0f}".to_owned(), 2),
                (String::new(), 5),
                ("\u{1f44d}".to_owned(), 0),
            ]),
            "\u{2764}\u{fe0f} 3"
        );
        // Each emoji range covers exactly its glyph in
        // the label and never the count beside it, so
        // the pill shapes the emoji against the color
        // family and the count against the text face:
        // the heart with its selector, then the thumbs
        // up standing alone at count one.
        let (label, ranges) = reaction_tally_text(&bubbles[2].message.reactions);
        assert_eq!(label, "\u{2764}\u{fe0f} 2 \u{1f44d}");
        assert_eq!(ranges, vec![0..6, 9..13]);
        assert_eq!(&label[ranges[0].clone()], "\u{2764}\u{fe0f}");
        assert_eq!(&label[ranges[1].clone()], "\u{1f44d}");
        // A folded tally keeps one range, over the
        // folded glyph alone.
        let (label, ranges) = reaction_tally_text(&[
            ("\u{2764}".to_owned(), 1),
            ("\u{2764}\u{fe0f}".to_owned(), 2),
        ]);
        assert_eq!(label, "\u{2764}\u{fe0f} 3");
        assert_eq!(ranges, vec![0..6]);
        // Direct chat: no sender name lines.
        assert!(bubbles.iter().all(|row| row.sender_name.is_none()));
    }

    #[test]
    fn group_rows_carry_sender_names_and_typing_lands_last() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(2)).unwrap().clone();
        let messages = model.messages_for(ChatId(2));
        let rows = build_rows(&chat, &messages, model.now_minutes(), Some("Sofia"));
        assert_eq!(rows.last(), Some(&ConversationRow::Typing("Sofia".to_owned())));
        let names: Vec<Option<&str>> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => Some(row.sender_name.as_deref()),
                _ => None,
            })
            .collect();
        // Liam's text and poll share one run, my event
        // carries no name, his interactive messages
        // open a second run, the long demo system chip
        // carries no sender name, Sofia closes.
        assert_eq!(
            names,
            vec![
                Some("Liam Carter"),
                None,
                None,
                Some("Liam Carter"),
                None,
                None,
                None,
                Some("Liam Carter"),
                Some("Sofia Reyes")
            ]
        );
        // Incoming group bubbles reserve the avatar
        // column; the disc paints on each run's last
        // bubble, the poll for Liam's run. The system
        // chip reserves no avatar seat at all.
        let seats: Vec<(bool, bool)> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => Some((row.avatar_column, row.show_avatar)),
                _ => None,
            })
            .collect();
        assert_eq!(
            seats,
            vec![
                (true, false),
                (true, true),
                (false, false),
                (true, false),
                (true, false),
                (true, true),
                (false, false),
                (true, true),
                (true, true)
            ]
        );
    }

    #[test]
    fn group_sender_seats_carry_the_fetch_state_whole() {
        use crate::avatar::AvatarPhotoBytes;
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(2)).unwrap().clone();
        let messages = model.messages_for(ChatId(2));
        let mut rows = build_rows(&chat, &messages, model.now_minutes(), None);
        // The snapshot alone knows no sender record:
        // every seat stands known-absent until the shell
        // stamps the fetch facts.
        assert!(rows
            .iter()
            .flat_map(|row| row.message_rows())
            .all(|row| matches!(row.sender_photo, AvatarPhotoBytes::Absent)));
        let bytes: PhotoBytes = std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG);
        let looked_up = std::cell::RefCell::new(Vec::new());
        attach_sender_photos(&mut rows, |row| {
            let Sender::Other(name) = &row.message.sender else {
                return AvatarPhotoBytes::Absent;
            };
            looked_up.borrow_mut().push(name.clone());
            match name.as_str() {
                "Liam Carter" => AvatarPhotoBytes::Photo(bytes.clone()),
                "Sofia Reyes" => AvatarPhotoBytes::Loading,
                _ => AvatarPhotoBytes::Absent,
            }
        });
        let states: Vec<&AvatarPhotoBytes> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => Some(&row.sender_photo),
                _ => None,
            })
            .collect();
        // Both of Liam's run rows carry the landed photo
        // behind the one shared allocation, my own row
        // and the system chip keep absent, and Sofia's
        // seat loads instead of painting her silhouette
        // while the fetch stands.
        assert!(matches!(
            states[0],
            AvatarPhotoBytes::Photo(got) if std::sync::Arc::ptr_eq(got, &bytes)
        ));
        assert!(matches!(
            states[1],
            AvatarPhotoBytes::Photo(got) if std::sync::Arc::ptr_eq(got, &bytes)
        ));
        assert!(matches!(states[2], AvatarPhotoBytes::Absent));
        assert!(matches!(
            states[5],
            AvatarPhotoBytes::Photo(got) if std::sync::Arc::ptr_eq(got, &bytes)
        ));
        assert!(matches!(states[6], AvatarPhotoBytes::Absent));
        assert!(matches!(
            states[7],
            AvatarPhotoBytes::Photo(got) if std::sync::Arc::ptr_eq(got, &bytes)
        ));
        assert!(matches!(states[8], AvatarPhotoBytes::Loading));
        // The lookup ran only where a seat stands: never
        // for my own bubble or the system chip.
        assert_eq!(
            looked_up.borrow().as_slice(),
            ["Liam Carter", "Liam Carter", "Liam Carter", "Liam Carter", "Liam Carter", "Liam Carter", "Sofia Reyes"]
        );
        // An album stamps every item, because the card's
        // seat clones the first one: a loading sender
        // never falls back to the silhouette there either.
        let album = |id: u64, sent_at: i64| {
            let mut message = Message::outgoing(id, 2, "", sent_at);
            message.sender = Sender::Other("Sofia Reyes".to_owned());
            message.kind = MessageKind::Image;
            message
        };
        let messages = [album(21, 100), album(22, 101)];
        let refs: Vec<&Message> = messages.iter().collect();
        let mut rows = build_rows(&chat, &refs, 200, None);
        attach_sender_photos(&mut rows, |_| AvatarPhotoBytes::Loading);
        let items: Vec<&MessageRow> = rows.iter().flat_map(|row| row.message_rows()).collect();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|row| {
            row.avatar_column && matches!(row.sender_photo, AvatarPhotoBytes::Loading)
        }));
    }

    #[test]
    fn poll_voter_seats_stamp_by_address_only_while_open() {
        use crate::avatar::AvatarPhotoBytes;
        use crate::model::PollVoter;
        // The demo poll's voters carry no wire identity;
        // the live ballot's voter carries the address and
        // its identity seed. The stamp resolves by that
        // address, only while the expansion stands open,
        // and the addressless voter keeps its name-seeded
        // default form with no lookup claimed.
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(2)).unwrap().clone();
        let messages = model.messages_for(ChatId(2));
        let mut rows = build_rows(&chat, &messages, model.now_minutes(), None);
        let poll_row = rows
            .iter_mut()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => Some(row.as_mut()),
                _ => None,
            })
            .find(|row| row.message.poll.is_some())
            .expect("demo poll row");
        poll_row.message.poll.as_mut().unwrap().voters.push(PollVoter {
            label: "Ben".to_owned(),
            picks: vec![0],
            address: Some("10000000001@s.whatsapp.net".to_owned()),
            avatar_seed: crate::avatar::seed_for_identity("10000000001@s.whatsapp.net"),
            photo: None,
            photo_loading: false,
        });
        let bytes: PhotoBytes = std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG);
        let looked_up = std::cell::RefCell::new(Vec::new());
        // Closed: no lookup, no stamp.
        attach_poll_voter_photos(&mut rows, |address| {
            looked_up.borrow_mut().push(address.to_owned());
            AvatarPhotoBytes::Photo(bytes.clone())
        });
        assert!(looked_up.borrow().is_empty(), "a closed expansion asks nothing");
        for row in rows.iter_mut().flat_map(|row| match row {
            ConversationRow::Message(row) => Some(row.as_mut()),
            _ => None,
        }) {
            if row.message.poll.is_some() {
                row.poll_votes_open = true;
            }
        }
        attach_poll_voter_photos(&mut rows, |address| {
            looked_up.borrow_mut().push(address.to_owned());
            AvatarPhotoBytes::Loading
        });
        assert_eq!(looked_up.borrow().as_slice(), ["10000000001@s.whatsapp.net"]);
        let poll = rows
            .iter()
            .flat_map(|row| row.message_rows())
            .find_map(|row| row.message.poll.as_ref())
            .expect("demo poll");
        let ben = poll.voters.iter().find(|voter| voter.label == "Ben").unwrap();
        assert!(ben.photo.is_none() && ben.photo_loading, "the fetch stands, no silhouette");
        assert_eq!(ben.avatar_seed, crate::avatar::seed_for_identity("10000000001@s.whatsapp.net"));
        assert_ne!(ben.avatar_seed, crate::avatar::seed_for("Ben"));
        let liam = poll.voters.iter().find(|voter| voter.label == "Liam Carter").unwrap();
        assert!(liam.address.is_none() && liam.photo.is_none() && !liam.photo_loading);
        assert_eq!(liam.avatar_seed, crate::avatar::seed_for("Liam Carter"));
        // Landed bytes replace the loading disc whole.
        attach_poll_voter_photos(&mut rows, |_| AvatarPhotoBytes::Photo(bytes.clone()));
        let poll = rows
            .iter()
            .flat_map(|row| row.message_rows())
            .find_map(|row| row.message.poll.as_ref())
            .expect("demo poll");
        let ben = poll.voters.iter().find(|voter| voter.label == "Ben").unwrap();
        assert!(!ben.photo_loading);
        assert!(matches!(&ben.photo, Some(got) if std::sync::Arc::ptr_eq(got, &bytes)));
    }

    #[test]
    fn group_sender_seats_key_on_the_author_address_not_the_name() {
        use crate::avatar::AvatarPhotoBytes;
        // Two members share one display name and a third
        // message stated no author address at all: the
        // seat lookup sees each row's own identity, so
        // the landed photo, the loading fetch and the
        // known-absent default never borrow across them.
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(2)).unwrap().clone();
        let from = |id: u64, jid: Option<&str>, sent_at: i64| {
            let mut message = Message::outgoing(id, 2, "hello", sent_at);
            message.sender = Sender::Other("Alex Example".to_owned());
            message.sender_jid = jid.map(str::to_owned);
            message
        };
        let messages = [
            from(31, Some("10000000001@s.whatsapp.net"), 100),
            from(32, Some("10000000002@s.whatsapp.net"), 101),
            from(33, None, 102),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let mut rows = build_rows(&chat, &refs, 200, None);
        let bytes: PhotoBytes = std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG);
        attach_sender_photos(&mut rows, |row| match row.message.sender_jid.as_deref() {
            Some("10000000001@s.whatsapp.net") => AvatarPhotoBytes::Photo(bytes.clone()),
            Some("10000000002@s.whatsapp.net") => AvatarPhotoBytes::Loading,
            _ => AvatarPhotoBytes::Absent,
        });
        let states: Vec<&AvatarPhotoBytes> =
            rows.iter().flat_map(|row| row.message_rows()).map(|row| &row.sender_photo).collect();
        assert_eq!(states.len(), 3);
        assert!(matches!(states[0], AvatarPhotoBytes::Photo(_)));
        assert!(matches!(states[1], AvatarPhotoBytes::Loading));
        assert!(matches!(states[2], AvatarPhotoBytes::Absent));
        // The tint seed keys on the same identity: the
        // two same-name members wear their own identity
        // tints, never one shared name tint, and only
        // the unaddressed message keeps the name seed.
        let seeds: Vec<u8> =
            rows.iter().flat_map(|row| row.message_rows()).map(sender_avatar_seed).collect();
        assert_eq!(
            seeds,
            vec![
                crate::avatar::seed_for_identity("10000000001@s.whatsapp.net"),
                crate::avatar::seed_for_identity("10000000002@s.whatsapp.net"),
                crate::avatar::seed_for("Alex Example"),
            ]
        );
        assert_ne!(seeds[0], seeds[1]);
    }

    #[test]
    fn group_sender_names_take_palette_slots_without_replacement() {
        // Mike and Emma hash to one slot under the
        // name-hash fallback, the egui collision pair:
        // assigned per conversation they still differ,
        // a repeat keeps its slot, and the seventh
        // member falls back to the hash slot.
        let model = DemoModel::demo();
        let group = model.chat(ChatId(2)).unwrap().clone();
        let from = |id: u64, name: &str, sent_at: i64| {
            let mut message = Message::outgoing(id, 2, "hello", sent_at);
            message.sender = Sender::Other(name.to_owned());
            message
        };
        let mut mine = Message::outgoing(5, 2, "agreed", 104);
        mine.reply_to = Some(MessageId(2));
        let mut quoting_mine = from(6, "Emma", 105);
        quoting_mine.reply_to = Some(MessageId(5));
        // Quotes of my own messages whose originals stand
        // outside the loaded window, under the you label
        // in each locale: neither keys a slot, so Mike
        // still opens the palette below.
        let mut quoting_own_outside = Message::outgoing(11, 2, "again", 98);
        quoting_own_outside.reply_to = Some(MessageId(99));
        quoting_own_outside.quoted_sender = Some("You".to_owned());
        let mut quoting_own_outside_id = Message::outgoing(12, 2, "once more", 99);
        quoting_own_outside_id.reply_to = Some(MessageId(98));
        quoting_own_outside_id.quoted_sender = Some("Anda".to_owned());
        let messages = [
            quoting_own_outside,
            quoting_own_outside_id,
            from(1, "Mike", 100),
            from(2, "Emma", 101),
            from(3, "Sarah", 102),
            from(4, "Mike", 103),
            mine,
            quoting_mine,
            from(7, "Ana", 106),
            from(8, "Ben", 107),
            from(9, "Cid", 108),
            from(10, "Zoe", 109),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&group, &refs, 200, None);
        let named: Vec<(&str, Option<usize>)> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => {
                    row.sender_name.as_deref().map(|name| (name, row.sender_color_slot))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            named,
            [
                ("Mike", Some(0)),
                ("Emma", Some(1)),
                ("Sarah", Some(2)),
                ("Mike", Some(0)),
                ("Emma", Some(1)),
                ("Ana", Some(3)),
                ("Ben", Some(4)),
                ("Cid", Some(5)),
                // Past the palette, the name-hash slot.
                ("Zoe", Some(2)),
            ]
        );
        // My quotes of my own outside-window messages
        // keep the accent in either locale, my quote of
        // Emma wears Emma's slot, and Emma's quote of me
        // keeps the accent.
        let quote_slots: Vec<Option<usize>> = rows
            .iter()
            .filter_map(|row| match row {
                ConversationRow::Message(row) => row.quote.as_ref().map(|quote| quote.color_slot),
                _ => None,
            })
            .collect();
        assert_eq!(quote_slots, [None, None, Some(1), None]);
        // The slot paints the egui palette in each
        // scheme, and no slot the accent.
        assert_eq!(sender_name_color(Theme::dark(), Some(0)).hex, 0xff_8a80);
        assert_eq!(sender_name_color(Theme::light(), Some(0)).hex, 0xd9_2b2b);
        assert_eq!(sender_name_color(Theme::dark(), None).hex, Theme::dark().colors.accent.hex);
        // A direct chat colors no name and no quote.
        let direct = model.chat(ChatId(1)).unwrap().clone();
        let rows = build_rows(&direct, &refs[3..8], 200, None);
        assert!(rows.iter().all(|row| match row {
            ConversationRow::Message(row) =>
                row.sender_color_slot.is_none()
                    && row.quote.as_ref().is_none_or(|quote| quote.color_slot.is_none()),
            _ => true,
        }));
    }

    #[test]
    fn sender_runs_and_slots_key_on_the_address_not_the_name() {
        // Two members share the name Alex at different
        // addresses, the second then renames mid-run:
        // the same-name pair opens separate runs with
        // separate slots, and the rename neither splits
        // the run nor recolors its author. Unaddressed
        // senders keep the name fallback whole: one
        // name groups and slots together, a different
        // name never merges into it, and an unaddressed
        // Alex keys apart from both addressed Alexes,
        // the egui per-message fallback.
        let model = DemoModel::demo();
        let group = model.chat(ChatId(2)).unwrap().clone();
        let from = |id: u64, name: &str, jid: Option<&str>, sent_at: i64| {
            let mut message = Message::outgoing(id, 2, "hello", sent_at);
            message.sender = Sender::Other(name.to_owned());
            message.sender_jid = jid.map(str::to_owned);
            message
        };
        let alex_one = Some("10000000001@s.whatsapp.net");
        let alex_two = Some("10000000002@s.whatsapp.net");
        let mut quoting_alex_two = from(7, "Alex", alex_one, 106);
        quoting_alex_two.reply_to = Some(MessageId(2));
        let mut quoting_bea_outside = Message::outgoing(8, 2, "again", 107);
        quoting_bea_outside.reply_to = Some(MessageId(99));
        quoting_bea_outside.quoted_sender = Some("Bea".to_owned());
        let messages = [
            from(1, "Alex", alex_one, 100),
            from(2, "Alex", alex_two, 101),
            from(3, "Alexandra", alex_two, 102),
            from(4, "Bea", None, 103),
            from(5, "Bea", None, 104),
            from(6, "Cid", None, 105),
            quoting_alex_two,
            quoting_bea_outside,
            from(9, "Alex", None, 108),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&group, &refs, 200, None);
        let bubbles: Vec<&MessageRow> = rows.iter().flat_map(|row| row.message_rows()).collect();
        let runs: Vec<(bool, Option<&str>, Option<usize>)> = bubbles
            .iter()
            .map(|row| (row.first_in_run, row.sender_name.as_deref(), row.sender_color_slot))
            .collect();
        assert_eq!(
            runs,
            [
                (true, Some("Alex"), Some(0)),
                (true, Some("Alex"), Some(1)),
                (false, None, None),
                (true, Some("Bea"), Some(2)),
                (false, None, None),
                (true, Some("Cid"), Some(3)),
                (true, Some("Alex"), Some(0)),
                (true, None, None),
                (true, Some("Alex"), Some(4)),
            ]
        );
        // The quote of the second Alex wears that
        // author's slot, not the first Alex's, and the
        // outside-window quote naming Bea resolves to
        // Bea's fallback slot.
        let quote_slots: Vec<Option<usize>> = bubbles
            .iter()
            .filter_map(|row| row.quote.as_ref().map(|quote| quote.color_slot))
            .collect();
        assert_eq!(quote_slots, [Some(1), Some(2)]);
        // The avatar seat closes each identity run, so
        // the renamed run seats on its last bubble and
        // the same-name runs seat apart.
        let seats: Vec<bool> = bubbles.iter().map(|row| row.show_avatar).collect();
        assert_eq!(seats, [true, false, true, false, true, true, true, false, true]);
    }

    #[test]
    fn direct_rows_reserve_no_sender_avatar_column() {
        let (_model, mut rows) = demo_rows();
        assert!(rows.iter().all(|row| match row {
            ConversationRow::Message(row) => !row.avatar_column && !row.show_avatar,
            _ => true,
        }));
        // No seat stands in a direct chat, so the
        // sender lookup never runs there and every row
        // keeps the absent stamp.
        attach_sender_photos(&mut rows, |_| panic!("direct rows take no sender seat"));
        assert!(rows
            .iter()
            .flat_map(|row| row.message_rows())
            .all(|row| matches!(row.sender_photo, crate::avatar::AvatarPhotoBytes::Absent)));
    }

    #[test]
    fn empty_conversation_still_opens_on_the_notice() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(3)).unwrap().clone();
        let rows = build_rows(&chat, &[], model.now_minutes(), None);
        assert_eq!(
            rows,
            vec![ConversationRow::DateChip("Today".to_owned()), ConversationRow::EncryptionNotice,]
        );
    }

    #[test]
    fn row_message_count_counts_messages_not_stream_rows() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let alex = || Sender::Other("Alex".to_owned());
        // Three album photos, one text on the next day
        // and a typing bubble: the stream stands taller
        // than the loaded messages (two date chips, the
        // notice and the typing row ride it) while the
        // album stands shorter, so neither direction of
        // the row count may pass for the message count
        // the state dump names.
        let messages = [
            photo(1, alex(), 100),
            photo(2, alex(), 101),
            photo(3, alex(), 102),
            Message::outgoing(4, 1, "next day", 24 * 60 + 100),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&chat, &refs, 24 * 60 + 200, Some("Alex"));
        assert_ne!(rows.len(), messages.len());
        assert_eq!(rows.iter().map(|row| row.message_count()).sum::<usize>(), messages.len());
        // An empty conversation paints its chip and
        // notice over no loaded message at all.
        let rows = build_rows(&chat, &[], model.now_minutes(), None);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows.iter().map(|row| row.message_count()).sum::<usize>(), 0);
    }

    #[test]
    fn stream_margin_follows_the_pane_width_clamp() {
        // The egui side margin whole: a phone-width pane
        // under 480 pt keeps the fixed 10 pt inset (the
        // 7 pt tail still lands inside the pane), wider
        // panes take 5.5 percent clamped into 14..=72.
        assert_eq!(stream_margin_for_width(360.0), 10.0);
        assert_eq!(stream_margin_for_width(479.0), 10.0);
        assert!((stream_margin_for_width(480.0) - 26.4).abs() < 0.01);
        assert!((stream_margin_for_width(936.0) - 51.48).abs() < 0.01);
        assert_eq!(stream_margin_for_width(200.0), 10.0);
        assert_eq!(stream_margin_for_width(2000.0), 72.0);
        assert_eq!(stream_margin_for_width(f32::NAN), STREAM_MARGIN);
        assert!(stream_margin_for_width(360.0) > TAIL_REACH);
    }

    #[test]
    fn poll_and_event_cards_cap_at_the_narrow_pane() {
        // Desktop keeps the fixed measures; a 360 pt
        // portrait pane caps both cards at the stream
        // room so neither outruns the viewport, and
        // the avatar seat narrows the cap further.
        assert_eq!(card_width_for_pane(POLL_W, 936.0, 0.0), POLL_W);
        assert_eq!(card_width_for_pane(EVENT_W, 936.0, 0.0), EVENT_W);
        let room = 360.0 - 2.0 * stream_margin_for_width(360.0) - 2.0 * BUBBLE_PAD_X;
        // The poll card fixed width stands narrower
        // than the room, so it keeps its measure; a
        // narrower pane caps it at the room instead.
        assert_eq!(card_width_for_pane(POLL_W, 360.0, 0.0), POLL_W);
        assert_eq!(card_width_for_pane(POLL_W, 340.0, 0.0), 304.0);
        assert_eq!(card_width_for_pane(EVENT_W, 360.0, 0.0), room);
        assert_eq!(
            card_width_for_pane(EVENT_W, 360.0, SENDER_AVATAR_SLOT),
            room - SENDER_AVATAR_SLOT
        );
        assert_eq!(card_width_for_pane(EVENT_W, 0.0, 0.0), EVENT_W);
        assert_eq!(card_width_for_pane(EVENT_W, f32::NAN, 0.0), EVENT_W);
    }

    #[test]
    fn carousel_cards_stand_two_per_row_at_the_native_width() {
        // The egui carousel whole: a full row is two
        // native 150 pt cards plus the 8 pt gap, and
        // the cards yield together when the pane
        // leaves less than the row measure, so the
        // second card never paints past the edge.
        assert_eq!(CAROUSEL_ROW_W, 308.0);
        assert_eq!(carousel_card_width(CAROUSEL_ROW_W), 150.0);
        assert_eq!(carousel_card_width(400.0), 150.0);
        assert_eq!(carousel_card_width(200.0), 96.0);
        assert_eq!(carousel_card_width(8.0), 0.0);
        assert_eq!(carousel_card_width(0.0), 0.0);
        assert_eq!(carousel_card_width(f32::NAN), 0.0);
        // Two per row up to the painted cap; a lone
        // last card keeps its own row.
        assert_eq!(carousel_rows(0), 0);
        assert_eq!(carousel_rows(1), 1);
        assert_eq!(carousel_rows(2), 1);
        assert_eq!(carousel_rows(3), 2);
        assert_eq!(carousel_rows(4), 2);
        assert_eq!(carousel_rows(10), 5);
        assert_eq!(carousel_rows(25), 5);
        // The flat choice index counts every button
        // the payload carries card by card, so the
        // painted caps never shift the label a tap
        // names: the second card's first label stands
        // past all twelve of the first card's, not
        // past the ten that paint.
        let counts = [12, 2, 1];
        assert_eq!(carousel_choice_index(&counts, 0, 0), 0);
        assert_eq!(carousel_choice_index(&counts, 0, 9), 9);
        assert_eq!(carousel_choice_index(&counts, 1, 0), 12);
        assert_eq!(carousel_choice_index(&counts, 1, 1), 13);
        assert_eq!(carousel_choice_index(&counts, 2, 0), 14);
        // The image tile stands only for a present
        // non-blank label, trimmed, at the card's
        // inner width in the media fallback
        // proportion, yielding with the card and
        // resting at no size on a stray measure.
        assert_eq!(carousel_image_label(None), None);
        assert_eq!(carousel_image_label(Some("")), None);
        assert_eq!(carousel_image_label(Some("   ")), None);
        assert_eq!(
            carousel_image_label(Some("  Ridge at sunrise  ")),
            Some("Ridge at sunrise")
        );
        assert_eq!(carousel_image_tile_size(150.0), (134.0, 134.0 * 200.0 / 300.0));
        assert_eq!(carousel_image_tile_size(96.0), (80.0, 80.0 * 200.0 / 300.0));
        assert_eq!(carousel_image_tile_size(16.0), (0.0, 0.0));
        assert_eq!(carousel_image_tile_size(0.0), (0.0, 0.0));
        assert_eq!(carousel_image_tile_size(f32::NAN), (0.0, 0.0));
        assert_eq!(
            carousel_image_tile_size(400.0),
            (134.0, 134.0 * 200.0 / 300.0)
        );
        // Thumbnail bytes paint the tile even with no
        // label to name them, a label alone paints the
        // labelled placeholder, and bytes no format
        // claims fall back to that placeholder instead
        // of a broken picture. Neither bytes nor a
        // label paints no tile at all.
        let theme = Theme::dark();
        assert!(carousel_image_tile(
            theme,
            None,
            Some(crate::model::DEMO_MEDIA_PHOTO_JPEG),
            150.0
        )
        .is_some());
        assert!(carousel_image_tile(theme, Some("Ridge at sunrise"), None, 150.0).is_some());
        assert!(
            carousel_image_tile(theme, Some("Ridge at sunrise"), Some(b"not an image"), 150.0)
                .is_some()
        );
        assert!(carousel_image_tile(theme, None, Some(b"not an image"), 150.0).is_none());
        assert!(carousel_image_tile(theme, None, None, 150.0).is_none());
        assert!(carousel_image_tile(theme, Some("   "), None, 150.0).is_none());
    }

    #[test]
    fn photo_tile_and_meta_overlay_follow_native_anatomy() {
        // The egui fallback proportion, not a larger card.
        assert_eq!((MEDIA_W, MEDIA_H), (300.0, 200.0));
        let (_model, rows) = demo_rows();
        let photo = rows
            .iter()
            .find_map(|row| match row {
                ConversationRow::Message(row) if row.message.kind == MessageKind::Image => {
                    Some(row.message.clone())
                }
                _ => None,
            })
            .unwrap();
        // The demo photo carries a caption, so its meta line
        // stands under the caption, not over the tile.
        assert!(!photo.body.is_empty());
        assert!(!meta_overlays_media(&photo));
        let mut captionless = photo.clone();
        captionless.body.clear();
        assert!(meta_overlays_media(&captionless));
        let mut text = captionless;
        text.kind = MessageKind::Text;
        assert!(!meta_overlays_media(&text));
    }

    #[test]
    fn demo_media_rows_carry_their_thumbnail_fixtures() {
        let (_model, rows) = demo_rows();
        for row in &rows {
            if let ConversationRow::Message(row) = row {
                // The labelled thumbnail fixtures ride the
                // demo media rows in the wire thumbnail
                // field, so the photo and video tiles
                // paint scenic previews the native way,
                // never the undownloaded placeholder and
                // never the stretched profile fixture.
                // Every other row carries no media bytes.
                match row.message.kind {
                    MessageKind::Image => assert_eq!(
                        row.photo.as_deref(),
                        Some(crate::model::DEMO_MEDIA_PHOTO_JPEG)
                    ),
                    MessageKind::Video => assert_eq!(
                        row.photo.as_deref(),
                        Some(crate::model::DEMO_MEDIA_VIDEO_POSTER_JPEG)
                    ),
                    _ => assert!(row.photo.is_none(), "only media rows carry bytes"),
                }
            }
        }
        // The shown-row fetch asks about exactly the
        // image rows, in stream order.
        let photo_id = rows
            .iter()
            .find_map(|row| match row {
                ConversationRow::Message(row) if row.message.kind == MessageKind::Image => {
                    Some(row.message.id)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(shown_photo_ids(&rows), vec![photo_id]);
    }

    #[test]
    fn video_tile_chip_states_length_and_size_only_when_stated() {
        let (_model, rows) = demo_rows();
        let mut video = rows
            .iter()
            .find_map(|row| match row {
                ConversationRow::Message(row) if row.message.kind == MessageKind::Video => {
                    Some(row.message.clone())
                }
                _ => None,
            })
            .unwrap();
        // The demo clip states a length and no size:
        // the chip is the length alone, nothing invented.
        assert_eq!(video_tile_facts(&video).as_deref(), Some("1:05"));
        video.video_size_bytes = 2_400_000;
        assert_eq!(video_tile_facts(&video).as_deref(), Some("1:05 \u{00b7} 2.3 MB"));
        // A stated size with no stated length stands
        // alone; neither stated wears no chip at all.
        video.video_secs = 0;
        assert_eq!(video_tile_facts(&video).as_deref(), Some("2.3 MB"));
        video.video_size_bytes = 0;
        assert_eq!(video_tile_facts(&video), None);
        // The round video note states its length alone,
        // its centred chip, size or not.
        video.video_secs = 9;
        video.video_size_bytes = 2_400_000;
        video.video_note = true;
        assert_eq!(video_tile_facts(&video).as_deref(), Some("0:09"));
    }

    #[test]
    fn sticker_dims_album_and_shown_fetch_stand_apart_from_photos() {
        // The egui sticker measure whole: longest side
        // 160 with the aspect kept, square 140 unknown.
        assert_eq!(sticker_dims(None), (140.0, 140.0));
        assert_eq!(sticker_dims(Some(2.0)), (160.0, 80.0));
        assert_eq!(sticker_dims(Some(0.5)), (80.0, 160.0));
        assert_eq!(sticker_dims(Some(f32::NAN)), (140.0, 140.0));
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let base = model.messages_for(ChatId(1))[0].clone();
        let make = |id: u64, kind: MessageKind| {
            let mut message = base.clone();
            message.id = MessageId(id);
            message.kind = kind;
            message.body = String::new();
            message.reply_to = None;
            message.quoted_body = None;
            message.view_once = false;
            message.deleted = false;
            message
        };
        // Two stickers and a photo from one sender never
        // collapse into the photo album grid, and the
        // shown fetch set names all three rows.
        let messages = [
            make(1, MessageKind::Sticker),
            make(2, MessageKind::Sticker),
            make(3, MessageKind::Image),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&chat, &refs, model.now_minutes(), None);
        assert!(
            rows.iter().all(|row| !matches!(row, ConversationRow::Album(_))),
            "stickers never enter the album grid"
        );
        assert_eq!(
            shown_photo_ids(&rows),
            vec![MessageId(1), MessageId(2), MessageId(3)],
            "the shown set carries sticker rows to their fetch"
        );
        // A spent view-once sticker is the opened
        // receipt; an unopened one paints no sealed
        // photo sentence and carries no bytes.
        let mut spent = make(4, MessageKind::Sticker);
        spent.view_once = true;
        spent.view_once_opened = true;
        assert_eq!(view_once_row(&spent), Some(ViewOnceRow::OpenedReceipt));
        let mut sealed = make(5, MessageKind::Sticker);
        sealed.view_once = true;
        assert_eq!(view_once_row(&sealed), None);
    }

    #[test]
    fn sticker_tap_opens_the_pack_only_for_bare_artwork() {
        let model = DemoModel::demo();
        let base = model.messages_for(ChatId(1))[0].clone();
        let mut sticker = base.clone();
        sticker.kind = MessageKind::Sticker;
        sticker.deleted = false;
        sticker.view_once = false;
        sticker.view_once_opened = false;
        // The bare sticker, loaded or still fetching,
        // opens the pack panel on its primary tap.
        assert!(sticker_tap_opens_pack(&sticker, false));
        // An unopened view-once sticker still opens
        // it, the egui sticker click whole.
        sticker.view_once = true;
        assert!(sticker_tap_opens_pack(&sticker, false));
        // The spent receipt, the tombstone and the
        // channel card keep the menu tap: no artwork
        // stands for a pack to open behind.
        sticker.view_once_opened = true;
        assert!(!sticker_tap_opens_pack(&sticker, false));
        sticker.view_once = false;
        sticker.view_once_opened = false;
        sticker.deleted = true;
        assert!(!sticker_tap_opens_pack(&sticker, false));
        sticker.deleted = false;
        assert!(!sticker_tap_opens_pack(&sticker, true));
        // No other kind takes the sticker door.
        sticker.kind = MessageKind::Image;
        assert!(!sticker_tap_opens_pack(&sticker, false));
    }

    #[test]
    fn attach_overrides_image_rows_and_a_miss_keeps_the_thumbnail() {
        let (_model, mut rows) = demo_rows();
        let full: PhotoBytes = std::sync::Arc::from(&[0xff, 0xd8, 0xff, 1][..]);
        attach_photo_bytes(&mut rows, |_| Some(full.clone()));
        for row in &rows {
            if let ConversationRow::Message(row) = row {
                if row.message.kind == MessageKind::Image {
                    assert_eq!(row.photo.as_deref(), Some(&full[..]));
                } else if row.message.kind == MessageKind::Video {
                    // The photo override never replaces a
                    // video's poster: the demo video keeps
                    // its poster fixture whole.
                    assert_eq!(
                        row.photo.as_deref(),
                        Some(crate::model::DEMO_MEDIA_VIDEO_POSTER_JPEG)
                    );
                } else {
                    assert!(row.photo.is_none(), "only image rows take the override");
                }
            }
        }
        // A lookup miss keeps the standing bytes instead
        // of clearing back to the placeholder.
        attach_photo_bytes(&mut rows, |_| None);
        for row in &rows {
            if let ConversationRow::Message(row) = row {
                if row.message.kind == MessageKind::Image {
                    assert_eq!(row.photo.as_deref(), Some(&full[..]));
                }
            }
        }
    }

    #[test]
    fn view_once_rows_never_carry_or_fetch_bytes() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let mut messages: Vec<Message> =
            model.messages_for(ChatId(1)).into_iter().cloned().collect();
        for message in &mut messages {
            if matches!(message.kind, MessageKind::Image | MessageKind::Video) {
                message.view_once = true;
            }
        }
        let refs: Vec<&Message> = messages.iter().collect();
        let mut rows = build_rows(&chat, &refs, model.now_minutes(), None);
        // Bytes sit on the message by mistake; the row
        // still stands on its placeholder and no fetch is
        // asked for it.
        assert!(rows.iter().all(|row| match row {
            ConversationRow::Message(row) => row.photo.is_none(),
            _ => true,
        }));
        assert!(shown_photo_ids(&rows).is_empty());
        assert!(shown_video_ids(&rows).is_empty());
        let bytes: PhotoBytes = std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG);
        attach_photo_bytes(&mut rows, |_| Some(bytes.clone()));
        assert!(rows.iter().all(|row| match row {
            ConversationRow::Message(row) => row.photo.is_none(),
            _ => true,
        }));
    }

    #[test]
    fn the_first_visible_gif_owns_the_tile_player_and_view_once_never_does() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let base = model.messages_for(ChatId(1))[0].clone();
        let gif = |id: u64, view_once: bool| {
            let mut message = base.clone();
            message.id = MessageId(id);
            message.kind = MessageKind::Video;
            message.gif_playback = true;
            message.view_once = view_once;
            message
        };
        let mut plain = gif(9, false);
        plain.gif_playback = false;
        let messages = [gif(1, true), plain, gif(2, false), gif(3, false)];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&chat, &refs, model.now_minutes(), None);
        let row_of =
            |id: u64| rows.iter().position(|row| row.contains_message(MessageId(id))).unwrap();
        // Every row visible: the view-once GIF and the
        // plain video stand aside, the first real GIF
        // owns the player, the second keeps its poster.
        assert_eq!(gif_tile_candidate(&rows, |_| true), Some((row_of(2), MessageId(2))));
        // The plain video and both GIFs stand in one
        // album row, so the row is the visibility unit:
        // scrolled off, no GIF in it owns the player.
        assert_eq!(row_of(2), row_of(3));
        assert_eq!(gif_tile_candidate(&rows, |index| index != row_of(2)), None);
        // Nothing visible, or only the sealed GIF
        // visible: no candidate, so nothing fetches or
        // loops, view-once least of all.
        assert_eq!(gif_tile_candidate(&rows, |_| false), None);
        assert_eq!(gif_tile_candidate(&rows, |index| index == row_of(1)), None);
    }

    #[test]
    fn a_gif_past_the_album_grid_never_wastes_the_tile_player() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let base = model.messages_for(ChatId(1))[0].clone();
        let make = |id: u64, kind: MessageKind, gif: bool| {
            let mut message = base.clone();
            message.id = MessageId(id);
            message.kind = kind;
            message.gif_playback = gif;
            message.view_once = false;
            message
        };
        // Four photos fill the grid and the GIF stands
        // fifth, past every shown tile: it paints no
        // frame, so the player passes to the single GIF
        // after the text break instead of dying on the
        // hidden tile.
        let messages = [
            make(1, MessageKind::Image, false),
            make(2, MessageKind::Image, false),
            make(3, MessageKind::Image, false),
            make(4, MessageKind::Image, false),
            make(5, MessageKind::Video, true),
            make(6, MessageKind::Text, false),
            make(7, MessageKind::Video, true),
        ];
        let refs: Vec<&Message> = messages.iter().collect();
        let rows = build_rows(&chat, &refs, model.now_minutes(), None);
        let row_of =
            |id: u64| rows.iter().position(|row| row.contains_message(MessageId(id))).unwrap();
        assert_eq!(row_of(1), row_of(5));
        assert_eq!(gif_tile_candidate(&rows, |_| true), Some((row_of(7), MessageId(7))));
        // With the single GIF scrolled away the hidden
        // album GIF still owns nothing.
        assert_eq!(gif_tile_candidate(&rows, |index| index != row_of(7)), None);
    }

    #[test]
    fn view_once_rows_paint_sealed_then_opened_in_both_locales() {
        let model = DemoModel::demo();
        let mut message = model.messages_for(ChatId(1))[0].clone();
        // Ordinary media never reaches a view-once row.
        message.kind = MessageKind::Image;
        assert_eq!(view_once_row(&message), None);
        assert!(!meta_overlays_media(&message) || message.body.is_empty());
        // Sealed: the phone sentence per kind, in both
        // locales, and no meta overlay on a tile that
        // does not stand.
        message.view_once = true;
        message.body.clear();
        assert!(!meta_overlays_media(&message));
        for (kind, key, en, id) in [
            (
                MessageKind::Image,
                "view_once.photo",
                "View once photo. For your privacy, it opens only on your phone.",
                "Foto lihat sekali. Demi privasi Anda, foto ini hanya terbuka di telepon Anda.",
            ),
            (
                MessageKind::Video,
                "view_once.video",
                "View once video. For your privacy, it opens only on your phone.",
                "Video lihat sekali. Demi privasi Anda, video ini hanya terbuka di telepon Anda.",
            ),
            (
                MessageKind::Voice,
                "view_once.voice",
                "View once voice message. For your privacy, it opens only on your phone.",
                "Pesan suara lihat sekali. Demi privasi Anda, pesan ini hanya terbuka di telepon Anda.",
            ),
        ] {
            message.kind = kind;
            assert_eq!(view_once_row(&message), Some(ViewOnceRow::Sealed(key)));
            assert_eq!(i18n::t(key, Locale::En), en);
            assert_eq!(i18n::t(key, Locale::Id), id);
        }
        // Opened: photo and video keep the media row,
        // voice collapses to the receipt, both labelled
        // opened in the pane locale.
        message.view_once_opened = true;
        message.kind = MessageKind::Image;
        assert_eq!(view_once_row(&message), Some(ViewOnceRow::OpenedMedia));
        message.kind = MessageKind::Video;
        assert_eq!(view_once_row(&message), Some(ViewOnceRow::OpenedMedia));
        message.kind = MessageKind::Voice;
        assert_eq!(view_once_row(&message), Some(ViewOnceRow::OpenedReceipt));
        assert_eq!(i18n::t("message.opened", Locale::En), "Opened");
        assert_eq!(i18n::t("message.opened", Locale::Id), "Dibuka");
    }

    #[test]
    fn location_rows_carry_the_map_snapshot_bytes() {
        let model = DemoModel::demo();
        let chat = model.chat(ChatId(1)).unwrap().clone();
        let mut location = model.messages_for(ChatId(1))[0].clone();
        location.kind = MessageKind::Location;
        location.body = "Studio".to_owned();
        location.media_bytes = Some(std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG));
        let rows = build_rows(&chat, &[&location], model.now_minutes(), None);
        let row = rows
            .iter()
            .find_map(|row| match row {
                ConversationRow::Message(row) => Some(row),
                _ => None,
            })
            .unwrap();
        assert_eq!(row.photo.as_deref(), Some(crate::model::DEMO_PHOTO_PNG));
        // A location is not a photo fetch candidate.
        assert!(shown_photo_ids(&rows).is_empty());
    }

    #[test]
    fn ticks_follow_native_grammar() {
        // The bubble ticks stand at the 16 pt meta glyph
        // step, not the 12 pt badge step.
        assert_eq!(META_GLYPH, 16.0);
        assert_eq!(META_GLYPH, icons::SIZE_ROW);
        let theme = Theme::dark();
        assert_eq!(tick_icon(MessageStatus::Sent, theme).0, Some(Icon::Done));
        assert_eq!(tick_icon(MessageStatus::Read, theme).0, Some(Icon::DoneAll));
        assert_eq!(tick_icon(MessageStatus::Read, theme).1, theme.colors.tick_read);
        assert_eq!(tick_icon(MessageStatus::Delivered, theme).1, theme.colors.text_faint);
        assert_eq!(tick_icon(MessageStatus::Failed, theme).0, None);
    }

    #[test]
    fn event_when_and_tally_lines_match_the_egui_wording() {
        let model = DemoModel::demo();
        let mut event = model.message(crate::model::MessageId(15)).unwrap().event.clone().unwrap();
        // Demo grid day 5 stands at 19:00 to 21:00; the
        // civil date is whatever the grid says, the
        // shape is the egui one.
        let line = event_when_line(&event, Locale::En).unwrap();
        assert!(line.ends_with("19:00 \u{2013} 21:00"), "{line}");
        assert_eq!(event_tally_line(&event, Locale::En), "2 going \u{b7} 1 maybe");
        assert_eq!(event_tally_line(&event, Locale::Id), "2 hadir \u{b7} 1 mungkin");
        event.going = 0;
        event.maybe = 0;
        assert_eq!(event_tally_line(&event, Locale::En), "No responses yet");
        event.start_time = 0;
        assert_eq!(event_when_line(&event, Locale::En), None);
    }

    #[test]
    fn font_step_scales_body_text_only() {
        let base = Theme::dark();
        let large = scaled_theme(base, 18);
        assert_eq!(large.type_scale.body, base.type_scale.body * 18.0 / 16.0);
        assert_eq!(large.type_scale.leading_body, base.type_scale.leading_body * 18.0 / 16.0);
        assert_eq!(scaled_theme(base, 16).type_scale.body, base.type_scale.body);
        assert!(scaled_theme(base, 14).type_scale.body < base.type_scale.body);
    }

    #[test]
    fn voice_prefetch_skips_held_and_view_once() {
        let (_model, mut rows) = demo_rows();
        for row in &mut rows {
            if let ConversationRow::Message(row) = row {
                row.message.kind = MessageKind::Voice;
                row.message.view_once = false;
            }
        }
        let all = shown_voice_ids(&rows, |_| false);
        assert_eq!(all.len(), 6);
        assert!(shown_voice_ids(&rows, |_| true).is_empty());
        if let ConversationRow::Message(row) = &mut rows[2] {
            row.message.view_once = true;
        }
        assert_eq!(shown_voice_ids(&rows, |_| false).len(), 5);
    }

    #[test]
    fn voice_prefetch_caps_at_the_cache_bound() {
        let (_model, mut rows) = demo_rows();
        // Twelve voice rows: only the most recent
        // cache-bound count prefetches.
        while rows.len() < 12 {
            let extra = rows.last().unwrap().clone();
            rows.push(extra);
        }
        for (index, row) in rows.iter_mut().enumerate() {
            if let ConversationRow::Message(row) = row {
                row.message.kind = MessageKind::Voice;
                row.message.view_once = false;
                row.message.id = MessageId(index as u64 + 100);
            }
        }
        let ids = shown_voice_ids(&rows, |_| false);
        assert_eq!(ids.len(), VOICE_PREFETCH_LIMIT);
        assert_eq!(ids.last(), Some(&MessageId(111)), "the newest note prefetches");
    }

    #[test]
    fn doodle_origins_cover_a_4k_pane() {
        let origins = doodle_origins(3840.0, 2160.0, 540.0, 981.0);
        // 8 columns by 3 rows; the last tile passes
        // the bottom-right corner.
        assert_eq!(origins.len(), 24);
        let (x, y) = *origins.last().unwrap();
        assert!(x + 540.0 >= 3840.0);
        assert!(y + 981.0 >= 2160.0);
        assert!(doodle_origins(0.0, 2160.0, 540.0, 981.0).is_empty());
        assert_eq!(doodle_origins(100.0, 100.0, 540.0, 981.0), vec![(0.0, 0.0)]);
        // A small pane paints a small grid, never the
        // 8K cover grid.
        assert_eq!(doodle_origins(1000.0, 900.0, 540.0, 981.0).len(), 2);
        // Non-finite bounds or tiles cover nothing.
        assert!(doodle_origins(f32::NAN, 900.0, 540.0, 981.0).is_empty());
        assert!(doodle_origins(1000.0, f32::INFINITY, 540.0, 981.0).is_empty());
        assert!(doodle_origins(1000.0, 900.0, f32::NAN, 981.0).is_empty());
        assert!(doodle_origins(1000.0, 900.0, 540.0, f32::INFINITY).is_empty());
    }

    #[test]
    fn header_photo_state_covers_photo_loading_and_absent() {
        use crate::avatar::AvatarPhotoBytes;

        let model = DemoModel::demo();
        let mut chat = model.chat(ChatId(1)).unwrap().clone();
        // Delivered bytes win even while a fetch stands.
        // The demo chat itself is photo-less, so the
        // delivered bytes are staged here outright.
        chat.photo = Some(std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG));
        chat.photo_loading = true;
        assert!(matches!(
            header_photo_state(&chat),
            AvatarPhotoBytes::Photo(bytes) if bytes[..] == *crate::model::DEMO_PHOTO_PNG
        ));
        // No bytes yet and the fetch in flight: loading.
        chat.photo = None;
        assert!(matches!(header_photo_state(&chat), AvatarPhotoBytes::Loading));
        // No bytes and no fetch: known-absent.
        chat.photo_loading = false;
        assert!(matches!(header_photo_state(&chat), AvatarPhotoBytes::Absent));
    }
}

#[cfg(test)]
mod batch12_safety_card_tests {
    use super::*;

    #[test]
    fn stray_card_width_rests_at_floor() {
        assert_eq!(safety_card_min_width(f32::NAN), 48.0);
        assert_eq!(safety_card_min_width(200.0), 168.0);
        assert_eq!(safety_card_min_width(999.0), 240.0);
    }
}
