//! GPUI entity adapter for [`ComposerState`]: the platform glue the
//! pure state module deliberately does not own.
//!
//! Wiring: `lib.rs` declares the module, the shell calls
//! [`register_key_bindings`] at startup through its own
//! register entry, creates the entity with
//! `cx.new(ComposerView::new)`, subscribes to
//! [`ComposerEvent`], feeds mention candidates with
//! [`ComposerView::set_mentions`] and quick replies with
//! [`ComposerView::set_quick_replies`], and keeps the scheme,
//! the Advanced render scale and the locale current with
//! [`ComposerView::set_scheme`],
//! [`ComposerView::set_render_scale`] and
//! [`ComposerView::set_locale`], and reports the cover
//! and the standing attach menu with
//! [`ComposerView::set_covered`] and
//! [`ComposerView::set_attach_open`] each render.
//!
//! API basis, read before writing: docs.rs/gpui-ce (the crate
//! `Cargo.toml` pins as `gpui = { package = "gpui-ce", version =
//! "0.2" }`), trait `EntityInputHandler`, its worked example
//! (`canvas` paint calling `Window::handle_input(&focus_handle,
//! ElementInputHandler::new(bounds, view), cx)`), the keyboard
//! guide (`actions!`, `KeyBinding::new(key, action, Some(context))`,
//! `App::bind_keys`, `key_context` + `track_focus` + `on_action`,
//! `secondary` modifier, key names `enter`/`backspace`/`left`),
//! the text-input guide (typed text and IME arrive through the
//! input handler, editing commands through key bindings; UTF-16
//! ranges at the platform boundary), `ClipboardItem`
//! (`new_string`, `text()`, `entries()`, `App::read_from_clipboard`
//! / `App::write_to_clipboard`), `ClipboardEntry`
//! (`String`/`Image`/`ExternalPaths`), `ExternalPaths(pub
//! SmallVec<[PathBuf; 2]>)`, `StatefulInteractiveElement`
//! (`role`, `aria_label`, `aria_description`, `aria_value`,
//! `aria_placeholder`, `aria_selected`; all need an `id` first),
//! `Role::{MultilineTextInput, Button, ListBox, ListBoxOption,
//! Toolbar}`, and `Focusable::focus_handle`.
//!
//! The module compiles and tests against the pinned
//! gpui-ce 0.2 on the worker-box gate. What stays
//! UNVERIFIED is device behaviour: IME composition and
//! candidate placement, clipboard round trips, and focus
//! on a real GPU window.
//! - `bounds_for_range` / `character_index_for_point` geometry:
//!   approximated from the last painted field bounds and the type
//!   ladder, not shaped text. Candidate-window placement is rough
//!   until a shaped-line cache lands; the ranges themselves are
//!   exact UTF-16 forwards into `ComposerState`.
//! - Button marks paint through the vector icon facade
//!   (`crate::icons`); the formatting letters stay text, as
//!   native paints them.
//! - Formatting shortcuts (`secondary-b/i`, `secondary-shift-x/m`)
//!   are a local choice, not a measured native binding.

use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    actions, canvas, div, prelude::*, px, App, Bounds, ClipboardEntry, ClipboardItem, Context,
    ElementInputHandler, EntityInputHandler, EventEmitter, FocusHandle, Focusable, KeyBinding,
    MouseButton, Pixels, Point, Role, UTF16Selection, Window,
};

use crate::a11y;
use crate::composer::{
    format_core_range, snap_boundary_down, Clipboard, ClipboardPayload, ComposerState, Format,
    PasteOutcome, TextDirection,
};
use crate::i18n::{self, Locale};
use crate::icons::{self, Icon};
use crate::platform::{LayoutMode, WindowSize};
use crate::primitives::{contains_lowercased, starts_lowercased};
use crate::theme::{Color, Scheme, Theme};

/// Key context every composer binding is scoped to. The root
/// element declares it; a mismatch here is silent, so it lives in
/// one constant shared by registration and render.
pub const KEY_CONTEXT: &str = "Composer";

actions!(
    composer,
    [
        Send,
        NewLine,
        Backspace,
        Delete,
        DeleteWordBackward,
        DeleteWordForward,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        DocumentStart,
        DocumentEnd,
        SelectDocumentStart,
        SelectDocumentEnd,
        SelectAll,
        Undo,
        Redo,
        Copy,
        Cut,
        Paste,
        CompleteMention,
        DismissPopup,
        ToggleBold,
        ToggleItalic,
        ToggleStrikethrough,
        ToggleMonospace,
        ToggleFormattingToolbar
    ]
);

/// Install the editing key bindings. Call once at startup, before
/// opening a window; typing itself needs no binding, it arrives
/// through `EntityInputHandler`.
pub fn register_key_bindings(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("enter", Send, context),
        KeyBinding::new("shift-enter", NewLine, context),
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("alt-backspace", DeleteWordBackward, context),
        KeyBinding::new("secondary-backspace", DeleteWordBackward, context),
        KeyBinding::new("alt-delete", DeleteWordForward, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("alt-left", WordLeft, context),
        KeyBinding::new("alt-right", WordRight, context),
        KeyBinding::new("alt-shift-left", SelectWordLeft, context),
        KeyBinding::new("alt-shift-right", SelectWordRight, context),
        KeyBinding::new("home", LineStart, context),
        KeyBinding::new("end", LineEnd, context),
        KeyBinding::new("shift-home", SelectLineStart, context),
        KeyBinding::new("shift-end", SelectLineEnd, context),
        KeyBinding::new("secondary-left", LineStart, context),
        KeyBinding::new("secondary-right", LineEnd, context),
        KeyBinding::new("secondary-shift-left", SelectLineStart, context),
        KeyBinding::new("secondary-shift-right", SelectLineEnd, context),
        KeyBinding::new("secondary-home", DocumentStart, context),
        KeyBinding::new("secondary-end", DocumentEnd, context),
        KeyBinding::new("secondary-shift-home", SelectDocumentStart, context),
        KeyBinding::new("secondary-shift-end", SelectDocumentEnd, context),
        KeyBinding::new("secondary-a", SelectAll, context),
        KeyBinding::new("secondary-z", Undo, context),
        KeyBinding::new("secondary-shift-z", Redo, context),
        KeyBinding::new("secondary-y", Redo, context),
        KeyBinding::new("secondary-c", Copy, context),
        KeyBinding::new("secondary-x", Cut, context),
        KeyBinding::new("secondary-v", Paste, context),
        KeyBinding::new("tab", CompleteMention, context),
        KeyBinding::new("escape", DismissPopup, context),
        KeyBinding::new("secondary-b", ToggleBold, context),
        KeyBinding::new("secondary-i", ToggleItalic, context),
        KeyBinding::new("secondary-shift-x", ToggleStrikethrough, context),
        KeyBinding::new("secondary-shift-m", ToggleMonospace, context),
        KeyBinding::new("secondary-shift-f", ToggleFormattingToolbar, context),
    ]);
}

/// One `@mention` candidate the caller supplies, from the
/// open group's roster. The view filters by the active
/// query; it never invents participants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionCandidate {
    /// Display name the popup row paints.
    pub name: String,
    /// Secondary line (the number). Empty hides the line.
    pub detail: String,
    /// Wire address the pick mentions. Empty only for a
    /// candidate with no address behind it, which inserts
    /// its name and mentions nobody.
    pub address: String,
    /// The identity tint seed for the popup row's
    /// silhouette: derived from the wire address when
    /// one stands, so the row wears the chat list tint
    /// for that member, and from the name only for a
    /// candidate with no address behind it. No photo
    /// rides the candidate: the popup paints the whole
    /// roster filtered, and fetching every member's
    /// picture for a popup that shows a filtered few
    /// would ask far past the shown rows.
    pub avatar_seed: u8,
}

impl MentionCandidate {
    pub fn new(
        name: impl Into<String>,
        detail: impl Into<String>,
        address: impl Into<String>,
    ) -> Self {
        let name = name.into();
        let address = address.into();
        let avatar_seed = if crate::backend::valid_user_jid(&address) {
            crate::avatar::seed_for_identity(&address)
        } else {
            crate::avatar::seed_for(&name)
        };
        Self { name, detail: detail.into(), address, avatar_seed }
    }

    /// The body span a pick inserts, the egui
    /// `mention_span_for`: `@` plus the address user part,
    /// the form the receive side substitutes back to the
    /// display name. An address with no `@` (the demo
    /// roster) inserts the display name instead.
    #[must_use]
    pub fn span(&self) -> String {
        match self.address.split_once('@') {
            Some((user, _)) if !user.is_empty() => {
                format!("@{}", user.split(':').next().unwrap_or(user))
            }
            _ => format!("@{}", self.name),
        }
    }
}

/// One mention the user picked from the popup: the wire
/// address and the exact span the pick inserted, recorded
/// for the send path the egui `MentionPick` way. Only a
/// span still standing in the sent body attaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionPick {
    pub address: String,
    pub span: String,
}

/// The mention set one sent body still stands for, the
/// egui `mention_send_set`: a pick attaches only while
/// its span stands as its own token (a longer digit run
/// that merely starts with the picked number attaches
/// nothing), ordered by where the span stands, one entry
/// per address.
#[must_use]
pub fn mention_send_set(body: &str, picks: &[MentionPick]) -> Vec<String> {
    let mut standing: Vec<(usize, &str)> = picks
        .iter()
        .filter(|pick| !pick.address.is_empty())
        .filter_map(|pick| {
            body.match_indices(&pick.span)
                .find(|(at, span)| {
                    // The span must stand as its own token:
                    // glued to a word on either side (an
                    // address typed by hand, a name edited
                    // longer) it is plain text, not a pick.
                    let before_ok = body[..*at]
                        .chars()
                        .next_back()
                        .is_none_or(|c| !c.is_alphanumeric() && c != '@' && c != '_');
                    let after_ok = body[at + span.len()..]
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_alphanumeric() && c != '_');
                    before_ok && after_ok
                })
                .map(|(at, _)| (at, pick.address.as_str()))
        })
        .collect();
    standing.sort_by_key(|(at, _)| *at);
    let mut set: Vec<String> = Vec::with_capacity(standing.len());
    for (_, address) in standing {
        if !set.iter().any(|standing| standing == address) {
            set.push(address.to_owned());
        }
    }
    set
}

/// The mention row a stored highlight names under
/// the standing caret prefix, the egui stored
/// selection rule: the same prefix keeps the row,
/// clamped to the matches standing, and any other
/// prefix resets to the first match, so an edit or a
/// caret move that re-ranks the list never leaves
/// Enter pointing at a row chosen for another
/// fragment.
fn mention_highlight_for(
    stored_prefix: &str,
    highlight: usize,
    prefix: &str,
    count: usize,
) -> usize {
    if stored_prefix == prefix {
        highlight.min(count.saturating_sub(1))
    } else {
        0
    }
}

/// Take the draft for sending exactly as typed, with
/// the mention set its standing picks still name.
/// Completing a standing popup is Enter's alone (see
/// `enter_action`): the send button always sends, the
/// egui `send_clicked` rule, so a mention fragment the
/// popup still stands over leaves as the plain text
/// the user typed and attaches no address. A blank
/// draft takes nothing and leaves the picks standing.
fn take_outgoing(
    state: &mut ComposerState,
    picks: &mut Vec<MentionPick>,
) -> Option<(String, Vec<String>)> {
    let message = state.take_message()?;
    let mentions = mention_send_set(&message, picks);
    picks.clear();
    Some((message, mentions))
}

/// One synced business quick reply the caller supplies
/// for the slash chooser, the egui `LiveQuickReply`
/// fields the chooser reads. The shell feeds an empty
/// set whenever the egui gate stands shut (no live
/// session, files staged, a recording standing), so
/// the slash stays a plain character there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickReplyCandidate {
    pub shortcut: String,
    pub message: String,
    pub keywords: Vec<String>,
    pub count: i32,
}

/// The slash fragment a quick-reply chooser opens for,
/// in the text up to the caret: the byte index of the
/// slash and the fragment typed after it, the egui
/// `quick_reply_fragment` rule. A slash starts a
/// fragment only at the start of the text or right
/// after whitespace, and the fragment runs to the
/// caret with no whitespace in it.
#[must_use]
pub fn quick_reply_fragment(text: &str) -> Option<(usize, &str)> {
    let slash = text.rfind('/')?;
    let before = &text[..slash];
    if !before.is_empty() && !before.ends_with(char::is_whitespace) {
        return None;
    }
    let fragment = &text[slash + 1..];
    if fragment.contains(char::is_whitespace) {
        return None;
    }
    Some((slash, fragment))
}

/// The replies one fragment matches, the egui
/// `quick_reply_matches_for` rule: the shortcut or a
/// keyword starts with the fragment, case-insensitive,
/// most-used first, capped at six. Roster order stands
/// inside one usage count.
#[must_use]
pub fn quick_reply_matches<'a>(
    replies: &'a [QuickReplyCandidate],
    fragment: &str,
) -> Vec<&'a QuickReplyCandidate> {
    let token = fragment.to_lowercase();
    let starts = |text: &str| starts_lowercased(text, &token);
    let mut hits: Vec<usize> = replies
        .iter()
        .enumerate()
        .filter(|(_, reply)| {
            starts(&reply.shortcut) || reply.keywords.iter().any(|keyword| starts(keyword))
        })
        .map(|(index, _)| index)
        .collect();
    hits.sort_by_key(|&index| std::cmp::Reverse(replies[index].count));
    hits.truncate(6);
    hits.into_iter().map(|index| &replies[index]).collect()
}

/// One chooser row's preview, the egui row rule whole:
/// the message whole up to 48 characters, and past
/// that the longest prefix inside 48 characters,
/// floored to a grapheme boundary so the cut never
/// splits a cluster, with the ellipsis standing after
/// the prefix rather than inside its count.
#[must_use]
pub fn quick_reply_preview(message: &str) -> String {
    if message.chars().count() <= 48 {
        return message.to_owned();
    }
    let end = message.char_indices().nth(48).map_or(message.len(), |(index, _)| index);
    let cut = snap_boundary_down(message, end);
    format!("{}\u{2026}", &message[..cut])
}

/// What the composer asks its owner to do. Text edits also emit
/// [`ComposerEvent::Changed`] so drafts and the mic/send switch in
/// the shell stay current without polling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerEvent {
    /// Enter or the send button, with the trimmed message
    /// and the mention addresses its picks still stand
    /// for. The composer is already cleared when this
    /// arrives.
    Send { text: String, mentions: Vec<String> },
    /// Attach button. A toggle request, the native and
    /// egui rule: the owner opens its attach menu while
    /// the menu stands shut and dismisses it while it
    /// stands open, the same door the Alt+A shortcut
    /// answers through. Picks stage files from there.
    AttachRequested,
    /// Mic press began, shown only while there is
    /// nothing to send: the native press-and-hold
    /// recording gesture starts here.
    MicPressed,
    /// Mic press released. The owner sends a held take,
    /// keeps a locked one, and locks a plain click.
    MicReleased,
    /// The held press slid up past the lock threshold:
    /// recording continues hands-free.
    MicLock,
    /// The held press slid away past the cancel
    /// threshold: the take is discarded.
    MicCancel,
    /// Emoji button toggled; the owner shows or hides its picker
    /// and calls [`ComposerView::insert_emoji`] on a pick.
    EmojiToggled(bool),
    /// Files pasted from the clipboard, for attachment staging.
    /// The text was left untouched.
    PasteAttachments(Vec<PathBuf>),
    /// Image bytes pasted from the clipboard, for photo
    /// staging through the pasted-temp flow. The text was
    /// left untouched.
    PasteImage(Vec<u8>),
    /// Text, selection, or composition changed.
    /// `user_edit` is true only when the user changed
    /// the text (typing, paste, emoji, formatting,
    /// mention completion); a programmatic `set_text`
    /// (chat switch draft restore, edit start) and a
    /// bare selection move carry false, so the shell
    /// never sends typing for text the user did not
    /// just type, the egui `input_changed` rule.
    Changed { user_edit: bool },
}

/// Which primary action the round button currently is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryAction {
    Mic,
    Send,
}

/// Mic while the field holds nothing sendable, send otherwise.
/// The same predicate Enter uses, so the button and the key can
/// never disagree.
/// What a plain Enter does in the composer. A standing
/// popup wins in both modes (the mention chooser or
/// the slash quick-reply chooser picks); past that,
/// the Enter to send setting decides, the egui rule.
/// Shift Enter always breaks the line and the send
/// button always sends, so neither consults this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterAction {
    CompletePopup,
    Send,
    NewLine,
}

#[must_use]
pub fn enter_action(enter_to_send: bool, popup_open: bool) -> EnterAction {
    if popup_open {
        EnterAction::CompletePopup
    } else if enter_to_send {
        EnterAction::Send
    } else {
        EnterAction::NewLine
    }
}

/// What one press of the attach button does. The menu
/// itself is the owner's surface, so the press only
/// ever asks; the one thing the composer settles
/// itself is the emoji picker standing beside it,
/// because the two composer popovers are mutually
/// exclusive by state, the egui
/// `close_composer_surfaces` rule: at most one of
/// them stands open, so two panels never stack over
/// the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachPress {
    /// A layer covers the composer: the press holds
    /// and nothing moves behind the backdrop.
    Held,
    /// Ask the owner to toggle its menu. `close_emoji`
    /// stands only on an opening press over a standing
    /// emoji picker; a dismissing press leaves the
    /// picker exactly as it stands.
    Request { close_emoji: bool },
}

#[must_use]
pub fn attach_press(covered: bool, attach_open: bool, emoji_open: bool) -> AttachPress {
    if covered {
        AttachPress::Held
    } else {
        AttachPress::Request { close_emoji: !attach_open && emoji_open }
    }
}

pub fn primary_action(state: &ComposerState) -> PrimaryAction {
    if state.can_send() {
        PrimaryAction::Send
    } else {
        PrimaryAction::Mic
    }
}

/// Whether `format` markers already wrap the selection's
/// non-whitespace core (inside or directly outside it), mirroring
/// `ComposerState::toggle_format` so the toolbar can show the
/// active state it would remove.
pub fn format_active(state: &ComposerState, format: Format) -> bool {
    let marker = format.marker();
    let selection = state.selection();
    let text = state.text();
    if selection.is_empty() {
        // A stray caret rests clamped and snapped to a
        // boundary, the format_core_range rule, instead
        // of panicking on a mid-character slice.
        let caret = snap_boundary_down(text, selection.start);
        return text[..caret].ends_with(marker) && text[caret..].starts_with(marker);
    }
    let selection = format_core_range(text, selection);
    if selection.is_empty() {
        return false;
    }
    let inner = &text[selection.clone()];
    let wrapped_inside =
        inner.len() > marker.len() * 2 && inner.starts_with(marker) && inner.ends_with(marker);
    let wrapped_outside =
        text[..selection.start].ends_with(marker) && text[selection.end..].starts_with(marker);
    wrapped_inside || wrapped_outside
}

/// The layout mode for a raw viewport size, through the
/// same sanitized window size the shell arranges by: the
/// 320x480 window minimums clamp first, so a viewport
/// reported below them cannot read as a phone shape the
/// shell never entered.
fn composer_layout_mode(width: f32, height: f32) -> LayoutMode {
    WindowSize::sanitized(width, height).layout_mode()
}

/// The theme the composer paints with in one layout mode.
/// The shell feeds this entity only the scheme, so the
/// portrait ground the shell derives for its own surfaces
/// never reaches the field through that path; the mode is
/// read from the window at render instead, the same bounds
/// truth the shell mirrors. Only the true 9:16 portrait
/// mode moves, through the shared
/// [`Theme::portrait_ground`] derivation the shell and
/// settings already paint from, so the field rests on the
/// same rungs instead of a second copy of the derivation.
/// Those derived tones remain UNVERIFIED against a native
/// phone frame, not a measurement, and no native value is
/// claimed for them. Two-pane and single-pane keep the
/// desktop rungs exactly.
fn composer_theme(scheme: Scheme, render_scale: f32, mode: LayoutMode) -> Theme {
    let theme = Theme::for_scheme(scheme).scaled(render_scale);
    if mode != LayoutMode::Portrait {
        return theme;
    }
    theme.portrait_ground()
}

/// Widest the mention popup may grow: the chat list width.
/// The popup itself is full pane width up to this cap, so a
/// narrow single-pane conversation never clips it.
#[must_use]
pub fn mention_popup_max_width(theme: Theme) -> f32 {
    theme.layout.chat_list
}

/// Lines the pill shows before it stops growing and the
/// draft scrolls inside it, the native composer cap.
pub const COMPOSER_MAX_LINES: usize = 5;

/// One control seat inside the pill: the emoji and attach
/// buttons and the mic/send slot share the egui row height,
/// 36 at the native scale, three quarters of the 48
/// one-line pill. The seats stand inside the pill, never
/// as 48 discs beside it.
#[must_use]
pub fn composer_seat(theme: Theme) -> f32 {
    let seat = theme.layout.composer * 0.75;
    if seat.is_finite() { seat.clamp(0.0, 1_024.0) } else { 0.0 }
}

/// The pill's hairline edge, the `border_1` the render
/// row paints. It stands in layout, so every pill
/// measure counts it: padding alone once stood the
/// one-line pill at 50, not the measured 48.
pub const COMPOSER_PILL_BORDER: f32 = 1.0;

/// The pill's horizontal padding inside its border: the
/// 12 inner margin less the hairline, 11 at the native
/// scale, so margin and border together keep 12.
#[must_use]
pub fn composer_pill_pad_x(theme: Theme) -> f32 {
    let margin = if theme.spacing.s3.is_finite() {
        theme.spacing.s3.clamp(0.0, 1_024.0)
    } else {
        0.0
    };
    (margin - COMPOSER_PILL_BORDER).max(0.0)
}

/// The pill's vertical padding inside its border: the 6
/// inner margin less the hairline, 5 at the native
/// scale, so margin and border together keep 6.
#[must_use]
pub fn composer_pill_pad_y(theme: Theme) -> f32 {
    let margin = if theme.spacing.s1_5.is_finite() {
        theme.spacing.s1_5.clamp(0.0, 1_024.0)
    } else {
        0.0
    };
    (margin - COMPOSER_PILL_BORDER).max(0.0)
}

/// The send glyph ink over the accent disc: white only
/// while the accent stands at the scheme's native
/// value, the egui morph over the native green. A
/// custom accent takes the theme's `on_accent` ink
/// instead, so the custom token is never bypassed by a
/// hardcoded white.
#[must_use]
pub fn composer_send_glyph(theme: Theme) -> Color {
    if theme.colors.accent == Theme::for_scheme(theme.scheme).colors.accent {
        Color::opaque(0xff_ffff)
    } else {
        theme.colors.on_accent
    }
}

/// The field's standing height inside the pill for a draft
/// of `line_count` lines: one leading per line plus the
/// field's own vertical padding, never below the control
/// seat and capped at [`COMPOSER_MAX_LINES`] lines, past
/// which the field scrolls instead of growing. One line
/// rests at the 36 seat, three lines stand 84, five lines
/// 132; with the pill padding and border counted in
/// [`composer_pill_height`] the pill stands 48, 96 and
/// 144, the egui one-line pill and its growth whole.
#[must_use]
pub fn composer_field_height(theme: Theme, line_count: usize) -> f32 {
    let lines = line_count.clamp(1, COMPOSER_MAX_LINES) as f32;
    let clean = |value: f32| if value.is_finite() { value.clamp(0.0, 1_024.0) } else { 0.0 };
    let height = lines * clean(theme.type_scale.leading_body) + clean(theme.spacing.s3);
    height.max(composer_seat(theme)).min(16_384.0)
}

/// The whole pill height for a draft of `line_count`
/// lines, border counted: the field plus the vertical
/// padding and the hairline on both sides, 36 plus 5
/// plus 1 twice over at one line, so 48, and 96 and 144
/// at three and five lines.
#[must_use]
pub fn composer_pill_height(theme: Theme, line_count: usize) -> f32 {
    (composer_field_height(theme, line_count)
        + (composer_pill_pad_y(theme) + COMPOSER_PILL_BORDER) * 2.0)
        .min(16_384.0)
}

/// The pill corner radius: half the one-line pill
/// height, border counted, 24 at the native scale, so
/// the one-line pill keeps its round ends however the
/// tokens stand. A grown pill keeps this radius.
#[must_use]
pub fn composer_pill_radius(theme: Theme) -> f32 {
    composer_pill_height(theme, 1) / 2.0
}

/// How far above the composer root's bottom edge a
/// fragment popup (mention or quick reply) floats: the
/// field's standing height plus the one gap, the egui
/// anchor above the whole composer stack. The field
/// grows a leading per line between its one-line seat
/// and its five-line cap, so a fixed one-line offset
/// painted the popup over the upper lines of a
/// multiline draft instead of above the composer.
#[must_use]
pub fn composer_popup_bottom(theme: Theme, line_count: usize) -> f32 {
    let gap = if theme.spacing.s2.is_finite() {
        theme.spacing.s2.clamp(0.0, 1_024.0)
    } else {
        0.0
    };
    // The whole pill, padding and border counted,
    // rides below the popup seat, so the gap above the
    // painted pill is the full 8, never the 6 a
    // border-blind seat left over a 50 pill.
    (composer_pill_height(theme, line_count) + gap).min(16_384.0)
}

/// Candidates matching the active mention query, best
/// first, capped at eight, the egui `mention_matches`
/// rule: a name starting with the fragment ranks above a
/// name merely containing it, which ranks above a
/// number-only match (the detail line's digits, or the
/// address user part's); roster order stands inside each
/// rank and a bare `@` lists the roster.
pub fn filter_mentions<'a>(
    candidates: &'a [MentionCandidate],
    query: &str,
) -> Vec<&'a MentionCandidate> {
    let token = query.to_lowercase();
    let digits: String = query.chars().filter(char::is_ascii_digit).collect();
    let digits_contain = |text: &str| {
        text.chars().filter(char::is_ascii_digit).collect::<String>().contains(&digits)
    };
    let mut ranked: Vec<(u8, usize)> = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let rank = if !token.is_empty() && starts_lowercased(&candidate.name, &token) {
            0
        } else if !token.is_empty() && contains_lowercased(&candidate.name, &token) {
            1
        } else if !digits.is_empty()
            && (digits_contain(&candidate.detail)
                || candidate.address.split('@').next().is_some_and(&digits_contain))
        {
            2
        } else if token.is_empty() {
            1
        } else {
            continue;
        };
        ranked.push((rank, index));
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.truncate(8);
    ranked.into_iter().map(|(_, index)| &candidates[index]).collect()
}

// ---------------------------------------------------------------------------
// Clipboard adapter
// ---------------------------------------------------------------------------

/// The pure [`Clipboard`] surface over GPUI's platform clipboard,
/// so copy/cut/paste run the exact `ComposerState` code the tests
/// cover. Construct it per command from the handler's context.
pub struct GpuiClipboard<'a> {
    cx: &'a mut App,
}

impl<'a> GpuiClipboard<'a> {
    pub fn new(cx: &'a mut App) -> Self {
        Self { cx }
    }
}

impl Clipboard for GpuiClipboard<'_> {
    fn read(&mut self) -> Option<ClipboardPayload> {
        self.cx.read_from_clipboard().and_then(|item| payload_from_item(&item))
    }

    fn write(&mut self, payload: ClipboardPayload) {
        if let ClipboardPayload::Text(text) = payload {
            self.cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        // Files are never written by the composer: copy and cut
        // only produce text payloads.
    }
}

/// Convert a platform clipboard item to the composer's payload.
/// File paths win over everything (a file copy also carries a
/// text rendering of the paths, which must not land in the
/// message), then image bytes win over text (a copied image
/// often carries a text or HTML rendering beside its pixels,
/// and the native paste stages the photo), then plain text.
/// An image in a format the staged-photo flow cannot decode
/// (SVG) is no payload at all, never a silent drop into text.
pub fn payload_from_item(item: &ClipboardItem) -> Option<ClipboardPayload> {
    let mut files = Vec::new();
    let mut images = Vec::new();
    for entry in item.entries() {
        match entry {
            ClipboardEntry::ExternalPaths(paths) => {
                files.extend(paths.0.iter().cloned());
            }
            ClipboardEntry::Image(image) => {
                let decodable = matches!(
                    image.format,
                    gpui::ImageFormat::Png
                        | gpui::ImageFormat::Jpeg
                        | gpui::ImageFormat::Gif
                        | gpui::ImageFormat::Webp
                );
                images
                    .push((decodable && !image.bytes().is_empty()).then(|| image.bytes().to_vec()));
            }
            _ => {}
        }
    }
    payload_from_parts(files, images, item.text())
}

/// The paste precedence over one clipboard item's parts:
/// files first, then the first image the staged-photo
/// flow can decode, then plain text. An image entry
/// stands for a copied picture even when no entry
/// decodes (an SVG-only copy, an empty image), so the
/// text rendering beside it never lands in the draft
/// instead of the photo that could not stage; the
/// paste is no payload at all. A later decodable image
/// still stages past an earlier undecodable one.
fn payload_from_parts(
    files: Vec<PathBuf>,
    images: Vec<Option<Vec<u8>>>,
    text: Option<String>,
) -> Option<ClipboardPayload> {
    if !files.is_empty() {
        return Some(ClipboardPayload::Files(files));
    }
    if !images.is_empty() {
        return images.into_iter().flatten().next().map(ClipboardPayload::Image);
    }
    text.filter(|text| !text.is_empty()).map(ClipboardPayload::Text)
}

// ---------------------------------------------------------------------------
// Entity
// ---------------------------------------------------------------------------

/// The composer view entity. Owns the editing state, the focus
/// handle, and the transient popup/toolbar state; the owner keeps
/// the `Entity<ComposerView>` alive and subscribes to events.
pub struct ComposerView {
    state: ComposerState,
    focus_handle: FocusHandle,
    scheme: Scheme,
    /// Advanced render scale factor (0.75 to 1.5); the
    /// shell feeds it beside the scheme so the composer
    /// tokens move with the rest of the interface.
    render_scale: f32,
    /// Interface locale for the placeholder and every
    /// accessibility label; the shell feeds it with the
    /// scheme.
    locale: Locale,
    mentions: Vec<MentionCandidate>,
    /// Picks standing in the draft, recorded at pick time
    /// for the send path; a programmatic text replacement
    /// clears them with the draft they belonged to.
    mention_picks: Vec<MentionPick>,
    /// Highlighted popup row and the caret prefix it
    /// was chosen under: the selection resets whenever
    /// the fragment text moves, the egui rule, so a
    /// widened or narrowed fragment starts at the
    /// first match instead of keeping a row the
    /// re-ranked list no longer means.
    mention_highlight: usize,
    mention_highlight_prefix: String,
    quick_replies: Vec<QuickReplyCandidate>,
    /// Highlighted chooser row and the caret prefix it
    /// was chosen under: the selection resets whenever
    /// the fragment text moves, the egui rule, so a
    /// fresh fragment starts at the first match.
    quick_reply_highlight: usize,
    quick_reply_highlight_prefix: String,
    /// Draft the user dismissed the chooser for with
    /// Escape; it stays shut for exactly that draft and
    /// reopens when the draft changes, the egui rule.
    quick_reply_dismissed: Option<String>,
    /// Draft the user dismissed the popup for with Escape;
    /// the popup stays shut for exactly that draft and
    /// reopens when the draft changes, the egui rule.
    mention_dismissed: Option<String>,
    formatting_visible: bool,
    emoji_open: bool,
    /// The owner's attach menu stands open, fed back
    /// with [`ComposerView::set_attach_open`] each
    /// render. The menu is the owner's surface and
    /// closes through doors the composer never sees
    /// (Escape, a pick, navigation), so the composer
    /// never flips this itself: a local flip would
    /// paint the button active over a menu already
    /// gone, or resting over one still standing. It
    /// drives the button's active paint, its expanded
    /// accessibility state, and whether a press asks
    /// to open or to dismiss.
    attach_open: bool,
    /// Settings > Chats > Enter to send. On (the native
    /// default) Enter sends and Shift Enter breaks the
    /// line; off, Enter breaks the line and only the
    /// send button sends. The shell feeds it from the
    /// port settings, like the scheme.
    enter_to_send: bool,
    /// A deferred layer or the app gate stands over the
    /// composer, which holds its own focus past the
    /// shell's key handler: typing, editing commands and
    /// the send hold where they stand until the shell
    /// reports the cover lifted. The emoji panel and
    /// the attach menu are the composer's own popovers
    /// and never set this.
    covered: bool,
    /// Settings > Chats > Replace text with emoji: a
    /// completed emoticon converts as the user types,
    /// the egui rule. The shell feeds it from the port
    /// settings, like Enter to send.
    replace_emoticons: bool,
    /// Settings > Chats > Spell check: misspellings
    /// underline in the field over the shared English
    /// and Indonesian dictionaries.
    spell_check: bool,
    /// The lazily built checker and the personal words
    /// it was built with; rebuilt when they change.
    spell_checker: Option<spell::SpellChecker>,
    spell_personal: Vec<String>,
    /// Last painted field bounds, recorded by the input canvas so
    /// `bounds_for_range` can answer between frames.
    field_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// Where the mic press began, while it stands; the
    /// slide thresholds measure from here.
    mic_press: Option<Point<Pixels>>,
    /// The standing press already reported its lock or
    /// cancel slide, so it reports once.
    mic_slide_reported: bool,
}

impl ComposerView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::with_state(ComposerState::new(), cx)
    }

    pub fn with_state(state: ComposerState, cx: &mut Context<Self>) -> Self {
        Self {
            state,
            focus_handle: cx.focus_handle(),
            scheme: Scheme::default(),
            render_scale: 1.0,
            locale: Locale::default(),
            mentions: Vec::new(),
            mention_picks: Vec::new(),
            mention_highlight: 0,
            mention_highlight_prefix: String::new(),
            mention_dismissed: None,
            quick_replies: Vec::new(),
            quick_reply_highlight: 0,
            quick_reply_highlight_prefix: String::new(),
            quick_reply_dismissed: None,
            formatting_visible: false,
            emoji_open: false,
            attach_open: false,
            enter_to_send: true,
            covered: false,
            replace_emoticons: true,
            spell_check: true,
            spell_checker: None,
            spell_personal: Vec::new(),
            field_bounds: Rc::new(RefCell::new(None)),
            mic_press: None,
            mic_slide_reported: false,
        }
    }

    pub fn state(&self) -> &ComposerState {
        &self.state
    }

    pub fn text(&self) -> &str {
        self.state.text()
    }

    /// Replace the draft outright (chat switch, draft
    /// restore, edit start). Programmatic: the change
    /// reports `user_edit: false` and never reads as
    /// typing.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.state.set_text(text);
        self.mention_picks.clear();
        self.reset_popups();
        self.changed_programmatic(cx);
    }

    /// Re-record the picks behind a restored send (a send
    /// a covering layer handed back): each address takes
    /// its span from the standing roster, or from the
    /// address itself when the roster no longer names it,
    /// so the restored draft mentions the same people
    /// when it finally leaves.
    pub fn restore_mentions(&mut self, mentions: &[String]) {
        self.mention_picks = mentions
            .iter()
            .map(|address| {
                let span = self
                    .mentions
                    .iter()
                    .find(|candidate| &candidate.address == address)
                    .map_or_else(
                        || {
                            let user = address.split('@').next().unwrap_or(address);
                            format!("@{}", user.split(':').next().unwrap_or(user))
                        },
                        MentionCandidate::span,
                    );
                MentionPick { address: address.clone(), span }
            })
            .collect();
    }

    pub fn set_enter_to_send(&mut self, enter_to_send: bool) {
        self.enter_to_send = enter_to_send;
    }

    /// Report whether a layer covers the composer. The
    /// shell calls this each render; only a change
    /// repaints, so a steady frame stays quiet.
    pub fn set_covered(&mut self, covered: bool, cx: &mut Context<Self>) {
        if self.covered != covered {
            self.covered = covered;
            cx.notify();
        }
    }

    /// Report whether the owner's attach menu stands
    /// open. The shell calls this each render beside
    /// [`ComposerView::set_covered`]; only a change
    /// repaints, so a steady frame stays quiet. Until
    /// the shell feeds it, the button rests shut and
    /// every press reads as an opening press, the
    /// standing behaviour, never a false active paint.
    pub fn set_attach_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.attach_open != open {
            self.attach_open = open;
            cx.notify();
        }
    }

    /// Feed the Chats settings the composer honors
    /// itself: emoticon replacement, spell check and
    /// the personal dictionary. The checker builds on
    /// first need and rebuilds when the words change.
    pub fn set_chat_settings(
        &mut self,
        replace_emoticons: bool,
        spell_check: bool,
        spell_personal: &[String],
    ) {
        self.replace_emoticons = replace_emoticons;
        self.spell_check = spell_check;
        if self.spell_personal != spell_personal {
            self.spell_personal = spell_personal.to_vec();
            self.spell_checker = None;
        }
    }

    /// Session-known names (chat titles) are never
    /// misspellings, the egui seeding.
    pub fn add_spell_names(&mut self, names: Vec<String>) {
        if !self.spell_check {
            return;
        }
        if let Some(checker) = self.checker() {
            checker.add_names(names);
        }
    }

    fn checker(&mut self) -> Option<&mut spell::SpellChecker> {
        if self.spell_checker.is_none() {
            self.spell_checker = spell::SpellChecker::new(&self.spell_personal);
        }
        self.spell_checker.as_mut()
    }

    /// The draft's misspelled ranges under the standing
    /// settings; empty when spell check is off or the
    /// engine failed to build.
    fn misspellings(&mut self) -> Vec<Range<usize>> {
        if !self.spell_check || self.state.is_composing() {
            return Vec::new();
        }
        let text = self.state.text().to_owned();
        let caret = self.state.cursor();
        match self.checker() {
            Some(checker) => checker.misspellings(&text, Some(caret)),
            None => Vec::new(),
        }
    }

    /// Convert completed emoticons after an edit, when
    /// the setting stands on.
    fn convert_emoticons(&mut self) {
        if self.replace_emoticons {
            self.state.replace_emoticons_in_place();
        }
    }

    pub fn set_scheme(&mut self, scheme: Scheme, cx: &mut Context<Self>) {
        if self.scheme != scheme {
            self.scheme = scheme;
            cx.notify();
        }
    }

    /// Feed the Advanced render scale factor beside the
    /// scheme; every theme this view builds stands scaled
    /// by it, the shell rule.
    pub fn set_render_scale(&mut self, factor: f32, cx: &mut Context<Self>) {
        if self.render_scale != factor {
            self.render_scale = factor;
            cx.notify();
        }
    }

    /// Feed the interface locale: the placeholder, the
    /// field's accessibility words and every button
    /// label repaint in it.
    pub fn set_locale(&mut self, locale: Locale, cx: &mut Context<Self>) {
        if self.locale != locale {
            self.locale = locale;
            self.state.set_locale(locale);
            cx.notify();
        }
    }

    fn theme(&self) -> Theme {
        Theme::for_scheme(self.scheme).scaled(self.render_scale)
    }

    /// The painted theme: the standing scheme and scale
    /// under the layout mode the window bounds imply, so
    /// the field and its accessory surfaces rest on the
    /// portrait ground in the phone shape like every
    /// other surface. Geometry callers keep `theme()`:
    /// the ground moves no measure.
    fn painted_theme(&self, window: &Window) -> Theme {
        let viewport = window.viewport_size();
        let mode = composer_layout_mode(f32::from(viewport.width), f32::from(viewport.height));
        composer_theme(self.scheme, self.render_scale, mode)
    }

    /// Supply the current chat's mention candidates.
    pub fn set_mentions(&mut self, mentions: Vec<MentionCandidate>, cx: &mut Context<Self>) {
        self.mentions = mentions;
        self.mention_highlight = 0;
        self.mention_highlight_prefix.clear();
        cx.notify();
    }

    /// Supply the synced quick replies for the slash
    /// chooser. An empty set (the shell's gate shut)
    /// leaves the slash a plain character.
    pub fn set_quick_replies(&mut self, replies: Vec<QuickReplyCandidate>, cx: &mut Context<Self>) {
        self.quick_replies = replies;
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
    }

    /// Insert a picked emoji as its own undo step and refocus the
    /// field, so typing continues where the picker interrupted it.
    pub fn insert_emoji(&mut self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Covered, the pick holds in the shell until the
        // cover lifts; it never lands or steals focus
        // behind a backdrop.
        if self.covered {
            return;
        }
        if self.state.insert_emoji(emoji) {
            self.after_edit(window, cx);
        }
        self.focus(window, cx);
    }

    pub fn formatting_visible(&self) -> bool {
        self.formatting_visible
    }

    pub fn emoji_open(&self) -> bool {
        self.emoji_open
    }

    pub fn attach_open(&self) -> bool {
        self.attach_open
    }

    // -- popup state ---------------------------------------------------------

    /// Candidates for the popup right now, or empty when no
    /// mention is being typed, it was dismissed, or nothing
    /// matches. One predicate drives render, Enter, Tab, arrows
    /// and Escape so they cannot disagree about "open".
    fn mention_candidates(&self) -> Vec<&MentionCandidate> {
        let Some(query) = self.state.mention_query() else {
            return Vec::new();
        };
        if self.mention_dismissed.as_deref() == Some(self.state.text()) {
            return Vec::new();
        }
        filter_mentions(&self.mentions, &query.query)
    }

    fn mention_open(&self) -> bool {
        !self.mention_candidates().is_empty()
    }

    /// The highlighted row for the standing prefix: a
    /// highlight chosen under another fragment resets
    /// to the first match, the egui rule the quick
    /// reply chooser already reads.
    fn mention_highlight(&self, count: usize) -> usize {
        mention_highlight_for(
            &self.mention_highlight_prefix,
            self.mention_highlight,
            &self.state.text()[..self.state.cursor()],
            count,
        )
    }

    /// Re-key the standing highlight to the caret
    /// prefix after an edit or a caret move: while a
    /// fragment stands, a prefix the highlight was not
    /// chosen under resets it to the first match and
    /// takes the prefix over, so moving the caret out
    /// of a fragment and back starts fresh exactly as
    /// the egui chooser's stored selection does. No
    /// fragment standing leaves the stored selection
    /// untouched, the egui closed-chooser rule.
    fn sync_mention_highlight(&mut self) {
        if self.state.mention_query().is_none() {
            return;
        }
        let prefix = &self.state.text()[..self.state.cursor()];
        if self.mention_highlight_prefix != prefix {
            self.mention_highlight_prefix = prefix.to_owned();
            self.mention_highlight = 0;
        }
    }

    /// The caret prefix and slash byte index while a
    /// quick-reply fragment stands open, or `None`:
    /// no selection, no composition, not dismissed for
    /// this exact draft, and at least one match. One
    /// predicate drives render, Enter, arrows and
    /// Escape so they cannot disagree about "open",
    /// the mention discipline.
    fn quick_reply_fragment_at_caret(&self) -> Option<usize> {
        if self.state.has_selection() || self.state.is_composing() {
            return None;
        }
        if self.quick_reply_dismissed.as_deref() == Some(self.state.text()) {
            return None;
        }
        let prefix = &self.state.text()[..self.state.cursor()];
        let (slash, fragment) = quick_reply_fragment(prefix)?;
        if quick_reply_matches(&self.quick_replies, fragment).is_empty() {
            return None;
        }
        Some(slash)
    }

    fn quick_reply_candidates(&self) -> Vec<&QuickReplyCandidate> {
        if self.quick_reply_fragment_at_caret().is_none() {
            return Vec::new();
        }
        let prefix = &self.state.text()[..self.state.cursor()];
        let Some((_, fragment)) = quick_reply_fragment(prefix) else {
            return Vec::new();
        };
        quick_reply_matches(&self.quick_replies, fragment)
    }

    fn quick_reply_open(&self) -> bool {
        self.quick_reply_fragment_at_caret().is_some()
    }

    /// The highlighted row for the standing prefix: a
    /// highlight chosen under another fragment resets
    /// to the first (most-used) match, the egui rule.
    fn quick_reply_highlight(&self, count: usize) -> usize {
        let prefix = &self.state.text()[..self.state.cursor()];
        if self.quick_reply_highlight_prefix == prefix {
            self.quick_reply_highlight.min(count.saturating_sub(1))
        } else {
            0
        }
    }

    /// Apply one chooser pick: only the fragment is
    /// replaced, the text before the slash and after
    /// the caret stays, the reply lands where the
    /// fragment was with the caret after it, and the
    /// draft stays unsent for editing, the egui pick.
    fn apply_quick_reply_pick(&mut self, message: &str) -> bool {
        let Some(slash) = self.quick_reply_fragment_at_caret() else {
            return false;
        };
        let caret = self.state.cursor();
        self.state.replace_range(slash..caret, message);
        self.quick_reply_highlight = 0;
        self.quick_reply_highlight_prefix.clear();
        self.quick_reply_dismissed = None;
        true
    }

    fn complete_highlighted_quick_reply(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.covered {
            return false;
        }
        let candidates = self.quick_reply_candidates();
        let Some(candidate) = candidates.get(self.quick_reply_highlight(candidates.len())) else {
            return false;
        };
        let message = candidate.message.clone();
        if self.apply_quick_reply_pick(&message) {
            self.after_edit(window, cx);
            true
        } else {
            false
        }
    }

    /// Apply one popup pick: the fragment becomes the
    /// candidate's span plus a space, and the pick is
    /// recorded (one entry per address) for the send
    /// path, the egui chooser pick.
    fn apply_mention_pick(&mut self, candidate: &MentionCandidate) -> bool {
        let span = candidate.span();
        let Some(inserted) = span.strip_prefix('@') else {
            return false;
        };
        if !self.state.complete_mention(inserted) {
            return false;
        }
        if !candidate.address.is_empty() {
            self.mention_picks.retain(|pick| pick.address != candidate.address);
            self.mention_picks.push(MentionPick { address: candidate.address.clone(), span });
        }
        self.mention_highlight = 0;
        self.mention_highlight_prefix.clear();
        self.mention_dismissed = None;
        true
    }

    fn complete_highlighted_mention(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.covered {
            return false;
        }
        let candidates = self.mention_candidates();
        let Some(candidate) = candidates.get(self.mention_highlight(candidates.len())) else {
            return false;
        };
        let candidate = (*candidate).clone();
        if self.apply_mention_pick(&candidate) {
            self.after_edit(window, cx);
            true
        } else {
            false
        }
    }

    fn reset_popups(&mut self) {
        self.mention_highlight = 0;
        self.mention_highlight_prefix.clear();
        self.mention_dismissed = None;
        self.quick_reply_highlight = 0;
        self.quick_reply_highlight_prefix.clear();
        self.quick_reply_dismissed = None;
        self.formatting_visible = false;
        self.emoji_open = false;
    }

    // -- change plumbing -------------------------------------------------------

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.sync_mention_highlight();
        cx.emit(ComposerEvent::Changed { user_edit: true });
        cx.notify();
    }

    /// A change the user did not type: programmatic
    /// text replacement or a bare selection move.
    fn changed_programmatic(&mut self, cx: &mut Context<Self>) {
        self.sync_mention_highlight();
        cx.emit(ComposerEvent::Changed { user_edit: false });
        cx.notify();
    }

    /// After an application-driven edit: keep the platform text
    /// services in sync, then report. Platform-driven edits
    /// (typed text, IME) skip the notify calls; the platform
    /// already knows.
    fn after_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        self.convert_emoticons();
        self.changed(cx);
    }

    fn after_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        self.changed_programmatic(cx);
    }

    /// Send the draft as typed. Enter reaches here only
    /// past a standing popup, which it completes first
    /// (see `on_send`); the send button lands here
    /// directly and always sends, the egui rule.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        if let Some((message, mentions)) = take_outgoing(&mut self.state, &mut self.mention_picks) {
            self.reset_popups();
            let _ = window;
            cx.emit(ComposerEvent::Send { text: message, mentions });
            self.changed(cx);
        }
    }

    fn paste_payload(
        &mut self,
        payload: Option<ClipboardPayload>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        let Some(payload) = payload else { return };
        match self.state.paste(payload) {
            PasteOutcome::Inserted => self.after_edit(window, cx),
            PasteOutcome::Attachments(files) => {
                cx.emit(ComposerEvent::PasteAttachments(files));
                cx.notify();
            }
            PasteOutcome::Image(bytes) => {
                cx.emit(ComposerEvent::PasteImage(bytes));
                cx.notify();
            }
            PasteOutcome::Empty => {}
        }
    }

    // -- action handlers ---------------------------------------------------------
    //
    // Left/right are visual: in an RTL paragraph the left arrow
    // moves to the next logical grapheme. ComposerState movement
    // is logical, so the mapping flips here, once.
    //
    // Every handler holds while a layer covers the composer
    // (`covered`), Escape and Tab excepted: those propagate so
    // the covering layer peels or holds the press itself, and
    // no popup of the composer's own closes behind a backdrop.

    fn move_horizontal(
        &mut self,
        visual_left: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rtl = self.state.cursor_line_direction() == TextDirection::Rtl;
        if visual_left != rtl {
            self.state.move_left(extend);
        } else {
            self.state.move_right(extend);
        }
        self.after_selection(window, cx);
    }

    fn move_word(
        &mut self,
        visual_left: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rtl = self.state.cursor_line_direction() == TextDirection::Rtl;
        if visual_left != rtl {
            self.state.move_word_left(extend);
        } else {
            self.state.move_word_right(extend);
        }
        self.after_selection(window, cx);
    }

    fn on_send(&mut self, _: &Send, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        match enter_action(self.enter_to_send, self.mention_open() || self.quick_reply_open()) {
            // A standing chooser owns Enter, the egui
            // gate: the keystroke picks the highlighted
            // reply or mention instead of sending the
            // fragment, and never falls through to a
            // send the popup stood over.
            EnterAction::CompletePopup => {
                let _ = self.complete_highlighted_quick_reply(window, cx)
                    || self.complete_highlighted_mention(window, cx);
            }
            EnterAction::Send => self.send(window, cx),
            EnterAction::NewLine => {
                self.state.insert_newline();
                self.after_edit(window, cx);
            }
        }
    }

    fn on_new_line(&mut self, _: &NewLine, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.insert_newline();
        self.after_edit(window, cx);
    }

    fn on_backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        if self.state.delete_backward() {
            self.after_edit(window, cx);
        }
    }

    fn on_delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        if self.state.delete_forward() {
            self.after_edit(window, cx);
        }
    }

    fn on_delete_word_backward(
        &mut self,
        _: &DeleteWordBackward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        if self.state.delete_word_backward() {
            self.after_edit(window, cx);
        }
    }

    fn on_delete_word_forward(
        &mut self,
        _: &DeleteWordForward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        if self.state.delete_word_forward() {
            self.after_edit(window, cx);
        }
    }

    fn on_left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.move_horizontal(true, false, window, cx);
    }

    fn on_right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.move_horizontal(false, false, window, cx);
    }

    fn on_select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.move_horizontal(true, true, window, cx);
    }

    fn on_select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.move_horizontal(false, true, window, cx);
    }

    fn on_up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        let count = self.mention_candidates().len();
        let quick_count = self.quick_reply_candidates().len();
        if count > 0 {
            // The egui chooser wraps at both ends.
            self.mention_highlight = self.mention_highlight(count).saturating_add(count).saturating_sub(1) % count;
            self.mention_highlight_prefix = self.state.text()[..self.state.cursor()].to_owned();
            cx.notify();
        } else if quick_count > 0 {
            let highlight = self.quick_reply_highlight(quick_count);
            self.quick_reply_highlight = highlight.saturating_add(quick_count).saturating_sub(1) % quick_count;
            self.quick_reply_highlight_prefix = self.state.text()[..self.state.cursor()].to_owned();
            cx.notify();
        } else if self.state.move_up(false) {
            self.after_selection(window, cx);
        } else {
            self.state.move_document_start(false);
            self.after_selection(window, cx);
        }
    }

    fn on_down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        let count = self.mention_candidates().len();
        let quick_count = self.quick_reply_candidates().len();
        if count > 0 {
            self.mention_highlight = (self.mention_highlight(count) + 1) % count;
            self.mention_highlight_prefix = self.state.text()[..self.state.cursor()].to_owned();
            cx.notify();
        } else if quick_count > 0 {
            let highlight = self.quick_reply_highlight(quick_count);
            self.quick_reply_highlight = (highlight + 1) % quick_count;
            self.quick_reply_highlight_prefix = self.state.text()[..self.state.cursor()].to_owned();
            cx.notify();
        } else if self.state.move_down(false) {
            self.after_selection(window, cx);
        } else {
            self.state.move_document_end(false);
            self.after_selection(window, cx);
        }
    }

    fn on_select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.move_up(true);
        self.after_selection(window, cx);
    }

    fn on_select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.move_down(true);
        self.after_selection(window, cx);
    }

    fn on_word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.move_word(true, false, window, cx);
    }

    fn on_word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.move_word(false, false, window, cx);
    }

    fn on_select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.move_word(true, true, window, cx);
    }

    fn on_select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.move_word(false, true, window, cx);
    }

    fn on_line_start(&mut self, _: &LineStart, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.move_line_start(false);
        self.after_selection(window, cx);
    }

    fn on_line_end(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.move_line_end(false);
        self.after_selection(window, cx);
    }

    fn on_select_line_start(
        &mut self,
        _: &SelectLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.state.move_line_start(true);
        self.after_selection(window, cx);
    }

    fn on_select_line_end(
        &mut self,
        _: &SelectLineEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.state.move_line_end(true);
        self.after_selection(window, cx);
    }

    fn on_document_start(
        &mut self,
        _: &DocumentStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.state.move_document_start(false);
        self.after_selection(window, cx);
    }

    fn on_document_end(&mut self, _: &DocumentEnd, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.move_document_end(false);
        self.after_selection(window, cx);
    }

    fn on_select_document_start(
        &mut self,
        _: &SelectDocumentStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.state.move_document_start(true);
        self.after_selection(window, cx);
    }

    fn on_select_document_end(
        &mut self,
        _: &SelectDocumentEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.state.move_document_end(true);
        self.after_selection(window, cx);
    }

    fn on_select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.select_all();
        self.after_selection(window, cx);
    }

    fn on_undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        if self.state.undo() {
            self.after_edit(window, cx);
        }
    }

    fn on_redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        if self.state.redo() {
            self.after_edit(window, cx);
        }
    }

    fn on_copy(&mut self, _: &Copy, _window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        let mut clipboard = GpuiClipboard::new(cx);
        self.state.copy_to(&mut clipboard);
    }

    fn on_cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        let mut clipboard = GpuiClipboard::new(cx);
        if self.state.cut_to(&mut clipboard) {
            self.after_edit(window, cx);
        }
    }

    fn on_paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        let mut clipboard = GpuiClipboard::new(cx);
        let payload = clipboard.read();
        self.paste_payload(payload, window, cx);
    }

    fn on_complete_mention(
        &mut self,
        _: &CompleteMention,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Tab only completes while the popup is open; otherwise it
        // propagates so focus traversal keeps working.
        if !self.complete_highlighted_mention(window, cx) {
            cx.propagate();
        }
    }

    fn on_dismiss_popup(&mut self, _: &DismissPopup, _window: &mut Window, cx: &mut Context<Self>) {
        // Covered, Escape belongs to the covering layer:
        // propagate instead of closing a popup of the
        // composer's own behind its backdrop.
        if self.covered {
            cx.propagate();
            return;
        }
        if let Some(query) = self.state.mention_query() {
            if self.mention_open() {
                let _ = query;
                self.mention_dismissed = Some(self.state.text().to_owned());
                cx.notify();
                return;
            }
        }
        if self.quick_reply_open() {
            self.quick_reply_dismissed = Some(self.state.text().to_owned());
            cx.notify();
            return;
        }
        if self.emoji_open {
            self.emoji_open = false;
            cx.emit(ComposerEvent::EmojiToggled(false));
            cx.notify();
        } else if self.formatting_visible {
            self.formatting_visible = false;
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    fn toggle_format(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.toggle_format(format);
        self.after_edit(window, cx);
        self.focus(window, cx);
    }

    fn on_toggle_bold(&mut self, _: &ToggleBold, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.toggle_format(Format::Bold, window, cx);
    }

    fn on_toggle_italic(&mut self, _: &ToggleItalic, window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.toggle_format(Format::Italic, window, cx);
    }

    fn on_toggle_strikethrough(
        &mut self,
        _: &ToggleStrikethrough,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.toggle_format(Format::Strikethrough, window, cx);
    }

    fn on_toggle_monospace(
        &mut self,
        _: &ToggleMonospace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.toggle_format(Format::Monospace, window, cx);
    }

    fn on_toggle_formatting_toolbar(
        &mut self,
        _: &ToggleFormattingToolbar,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.formatting_visible = !self.formatting_visible;
        cx.notify();
    }
}

impl EventEmitter<ComposerEvent> for ComposerView {}

impl Focusable for ComposerView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

// ---------------------------------------------------------------------------
// Platform text input (IME)
// ---------------------------------------------------------------------------
//
// Every range crossing this boundary is UTF-16 code units, the
// platform's unit. ComposerState's `*_utf16` facade does the
// conversion and grapheme snapping; this impl only forwards and
// reports the change. Only the layout answers are computed here,
// from the last painted bounds (see the module UNVERIFIED note).

impl ComposerView {
    /// Rough caret geometry for a byte offset: line from the
    /// newline count, column from graphemes on that line, scaled
    /// by the type ladder. Exact once shaped lines are cached.
    fn approximate_point(&self, byte_offset: usize, bounds: Bounds<Pixels>) -> Point<Pixels> {
        let theme = self.theme();
        let text = self.state.text();
        // A stray offset rests clamped and snapped to a
        // boundary instead of panicking mid-character.
        let offset = snap_boundary_down(text, byte_offset);
        let before = &text[..offset];
        let line = before.matches('\n').count();
        let column = before.rsplit('\n').next().map_or(0, |tail| tail.chars().count());
        let char_width = theme.type_scale.body * 0.5;
        // A huge line or column rests at the paint ceiling
        // instead of reporting a non-finite caret point.
        let x = (theme.spacing.s4 + column as f32 * char_width).clamp(0.0, 16_384.0);
        let y = (theme.spacing.s3 + line as f32 * theme.type_scale.leading_body)
            .clamp(0.0, 16_384.0);
        Point {
            x: px((f32::from(bounds.origin.x) + if x.is_finite() { x } else { 0.0 })
                .clamp(-16_384.0, 16_384.0)),
            y: px((f32::from(bounds.origin.y) + if y.is_finite() { y } else { 0.0 })
                .clamp(-16_384.0, 16_384.0)),
        }
    }

    fn byte_offset_for_point(&self, point: Point<Pixels>) -> usize {
        let Some(bounds) = *self.field_bounds.borrow() else {
            return self.state.cursor();
        };
        let theme = self.theme();
        let line_height = theme.type_scale.leading_body;
        let char_width = theme.type_scale.body * 0.5;
        let rel_y = (point.y - bounds.origin.y).as_f32() - theme.spacing.s3;
        let rel_x = (point.x - bounds.origin.x).as_f32() - theme.spacing.s4;
        let lines = self.state.lines();
        let (line, column) =
            point_line_column(rel_x, rel_y, char_width, line_height, lines.len());
        // Saturating: the line lengths plus their
        // separators cannot overflow the offset
        // a pointer point resolves to.
        let mut offset: usize = lines[..line]
            .iter()
            .fold(0_usize, |total, l| total.saturating_add(l.len()).saturating_add(1));
        offset = offset.saturating_add(
            lines[line].char_indices().nth(column).map_or(lines[line].len(), |(i, _)| i),
        );
        offset
    }
}

/// The line and column a pointer point names inside the
/// composer field: a stray non-finite read or a degenerate
/// measure rests at the field start, and the column caps
/// far past any real line instead of casting infinity to
/// an unbounded index walk.
fn point_line_column(
    rel_x: f32,
    rel_y: f32,
    char_width: f32,
    line_height: f32,
    line_count: usize,
) -> (usize, usize) {
    if line_count == 0 {
        return (0, 0);
    }
    let line = if rel_y.is_finite() && line_height.is_finite() && line_height > 0.0 {
        ((rel_y / line_height).floor().max(0.0) as usize).min(4096)
    } else {
        0
    };
    let column = if rel_x.is_finite() && char_width.is_finite() && char_width > 0.0 {
        ((rel_x / char_width).round().max(0.0) as usize).min(4096)
    } else {
        0
    };
    (line.min(line_count - 1), column)
}

/// Width of the marked range on its first line at
/// `char_width` a character, at least one character
/// wide so an empty range still anchors the candidate
/// window, and never wider than the field. Offsets
/// rest clamped to the text and a reversed range
/// reads as its span; a degenerate measure rests at
/// one character instead of a non-finite width.
fn marked_range_width(
    text: &str,
    start_byte: usize,
    end_byte: usize,
    char_width: f32,
    field_width: f32,
) -> f32 {
    let char_width = if char_width.is_finite() && char_width > 0.0 { char_width } else { 1.0 };
    let start = snap_boundary_down(text, start_byte.min(end_byte));
    let end = snap_boundary_down(text, start_byte.max(end_byte)).max(start);
    let first_line = text[start..end].split('\n').next().unwrap_or("");
    let width = (first_line.chars().count().max(1) as f32 * char_width).max(char_width);
    if field_width.is_finite() && field_width > char_width {
        width.min(field_width)
    } else {
        width
    }
}

impl EntityInputHandler for ComposerView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        self.state.text_for_range_utf16(range, adjusted_range)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.state.selected_text_range_utf16();
        Some(UTF16Selection { range: selection.range, reversed: selection.reversed })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.state.marked_text_range_utf16()
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.covered {
            return;
        }
        self.state.unmark_text();
        self.changed(cx);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        // Enter arriving as typed text (some platforms) sends,
        // matching the key binding; a pasted or composed newline
        // inside longer text stays text.
        if text == "\n" && range.is_none() && !self.state.is_composing() {
            if self.complete_highlighted_mention_text_only(cx)
                || self.complete_highlighted_quick_reply_text_only(cx)
            {
                return;
            }
            if !self.enter_to_send {
                self.state.insert_newline();
                self.changed(cx);
                return;
            }
            if let Some((message, mentions)) =
                take_outgoing(&mut self.state, &mut self.mention_picks)
            {
                self.reset_popups();
                cx.emit(ComposerEvent::Send { text: message, mentions });
            }
            self.changed(cx);
            return;
        }
        self.state.replace_text_in_range_utf16(range, text);
        self.convert_emoticons();
        self.mention_highlight = 0;
        self.mention_highlight_prefix.clear();
        self.changed(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.state.replace_and_mark_text_in_range_utf16(range, new_text, new_selected_range);
        self.changed(cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let theme = self.theme();
        let mut adjusted = None;
        let _ = self.state.text_for_range_utf16(range_utf16.clone(), &mut adjusted);
        let byte_range = adjusted.unwrap_or(range_utf16);
        // `adjusted` is UTF-16 again; convert its start through
        // the state's own selection machinery by way of a probe:
        // text_for_range already snapped it, and the byte offset
        // of that many UTF-16 units is what approximate_point
        // needs. Recompute directly from the text.
        let start_byte = utf16_offset_to_byte(self.state.text(), byte_range.start);
        let end_byte = utf16_offset_to_byte(self.state.text(), byte_range.end);
        let origin = self.approximate_point(start_byte, element_bounds);
        // The candidate window anchors to the whole
        // marked range, not one character of it: the
        // width spans the range on its first line at
        // the same rough char measure the origin uses,
        // capped at the field so a long composition
        // never reports a window wider than its field.
        let width = marked_range_width(
            self.state.text(),
            start_byte,
            end_byte,
            theme.type_scale.body * 0.5,
            f32::from(element_bounds.size.width),
        );
        Some(Bounds {
            origin,
            size: gpui::Size {
                width: px(width),
                height: px(theme.type_scale.leading_body),
            },
        })
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let byte = self.byte_offset_for_point(point);
        Some(self.state.text()[..byte.min(self.state.text().len())].encode_utf16().count())
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.covered {
            return;
        }
        self.state.set_selected_text_range_utf16(range_utf16);
        self.changed_programmatic(cx);
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.state.text_length_utf16())
    }
}

impl ComposerView {
    /// Quick-reply pick for the platform-text Enter
    /// path, which has no `Window` to notify.
    fn complete_highlighted_quick_reply_text_only(&mut self, cx: &mut Context<Self>) -> bool {
        if self.covered {
            return false;
        }
        let candidates = self.quick_reply_candidates();
        let Some(candidate) = candidates.get(self.quick_reply_highlight(candidates.len())) else {
            return false;
        };
        let message = candidate.message.clone();
        if self.apply_quick_reply_pick(&message) {
            self.changed(cx);
            true
        } else {
            false
        }
    }

    fn complete_highlighted_mention_text_only(&mut self, cx: &mut Context<Self>) -> bool {
        if self.covered {
            return false;
        }
        let candidates = self.mention_candidates();
        let Some(candidate) = candidates.get(self.mention_highlight(candidates.len())) else {
            return false;
        };
        let candidate = (*candidate).clone();
        if self.apply_mention_pick(&candidate) {
            self.changed(cx);
            true
        } else {
            false
        }
    }
}

/// Byte offset for a UTF-16 offset, snapping inside a surrogate
/// pair to the character start and clamping past the end. Local
/// copy of the state's private conversion for geometry only;
/// editing always goes through the state's facade.
fn utf16_offset_to_byte(text: &str, utf16_offset: usize) -> usize {
    let mut units = 0usize;
    for (index, ch) in text.char_indices() {
        if units >= utf16_offset {
            return index;
        }
        units = units.saturating_add(ch.len_utf16());
        if units > utf16_offset {
            return index;
        }
    }
    text.len()
}

// ---------------------------------------------------------------------------
// Render
// ---------------------------------------------------------------------------

/// How a composer icon button reports itself: the
/// emoji button stays pressed while its picker
/// stands, the attach button expands and collapses
/// the owner's menu. A selected state on either
/// would be invalid accessibility state, and the
/// attach button standing as a plain button hid the
/// one fact its press changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IconButtonKind {
    Toggle,
    Disclosure,
}

impl ComposerView {
    fn icon_button(
        &self,
        theme: Theme,
        id: &'static str,
        icon: Icon,
        label: &'static str,
        active: bool,
        kind: IconButtonKind,
        shortcut: &'static str,
    ) -> gpui::Stateful<gpui::Div> {
        let colors = theme.colors;
        // Both doors name the keyboard door that
        // answers the same press, the shortcut table's
        // own words, so the announced shortcut and the
        // bound chord never drift apart unnoticed.
        let node = match kind {
            IconButtonKind::Toggle => a11y::toggle_button(label, active),
            IconButtonKind::Disclosure => a11y::disclosure_button(label, active),
        }
        .with_keyshortcuts(shortcut);
        node.apply(div().id(id))
            .size(px(composer_seat(theme)))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(active, |button| button.bg(colors.chip_active.gpui()))
            .child(icons::element(
                icon,
                icons::SIZE_CONTROL,
                if active { colors.accent } else { colors.text_secondary },
                active,
            ))
    }

    fn formatting_toolbar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let colors = theme.colors;
        let buttons = [
            (Format::Bold, "B", i18n::t("composer.format_bold", self.locale)),
            (Format::Italic, "I", i18n::t("composer.format_italic", self.locale)),
            (Format::Strikethrough, "S", i18n::t("composer.format_strikethrough", self.locale)),
            (Format::Monospace, "</>", i18n::t("composer.format_monospace", self.locale)),
        ];
        div()
            .id("composer-formatting")
            .role(Role::Toolbar)
            .aria_label(i18n::t("composer.formatting", self.locale))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s1))
            .px(px(theme.spacing.s2))
            .py(px(theme.spacing.s1))
            .rounded(px(theme.radius.panel))
            .bg(colors.popup.gpui())
            .border_1()
            .border_color(colors.hairline.gpui())
            .shadow_lg()
            .children(buttons.into_iter().enumerate().map(|(index, (format, glyph, label))| {
                let active = format_active(&self.state, format);
                a11y::toggle_button(label, active)
                    .apply(div().id(("composer-format", index)))
                    .min_w(px(theme.layout.hit_target_min))
                    .h(px(theme.layout.hit_target_min))
                    .px(px(theme.spacing.s2))
                    .rounded(px(theme.radius.micro))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(theme.type_scale.body2))
                    .text_color(if active {
                        colors.accent.gpui()
                    } else {
                        colors.text_primary.gpui()
                    })
                    .when(active, |button| button.bg(colors.chip_active.gpui()))
                    .child(glyph)
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        this.toggle_format(format, window, cx);
                    }))
            }))
    }

    /// The slash quick-reply chooser, the egui popup:
    /// bolt mark, `/shortcut` and the message preview
    /// per row, the keyboard row highlighted, floating
    /// above the composer at the mention popup's
    /// measure. A caret sits in only one fragment at a
    /// time, so the two popups never stack.
    fn quick_reply_popup(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let candidates = self.quick_reply_candidates();
        if candidates.is_empty() {
            return None;
        }
        let colors = theme.colors;
        let highlight = self.quick_reply_highlight(candidates.len());
        let rows: Vec<gpui::Stateful<gpui::Div>> = candidates
            .into_iter()
            .enumerate()
            .map(|(index, candidate)| {
                let preview = quick_reply_preview(&candidate.message);
                let label = format!("/{}  {}", candidate.shortcut, preview);
                let aria = format!("/{}  {}", candidate.shortcut, candidate.message);
                let message = candidate.message.clone();
                div()
                    .id(("composer-quick-reply", index))
                    .role(Role::ListBoxOption)
                    .aria_label(aria)
                    .aria_selected(index == highlight)
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s2))
                    .px(px(theme.spacing.s2))
                    .py(px(theme.spacing.s1))
                    .rounded(px(theme.radius.micro))
                    .cursor_pointer()
                    .when(index == highlight, |row| row.bg(colors.menu_hover().gpui()))
                    .child(icons::element(
                        icons::Icon::Bolt,
                        icons::SIZE_BADGE,
                        colors.accent,
                        true,
                    ))
                    .child(
                        div()
                            .text_color(colors.text_primary.gpui())
                            .text_size(px(theme.type_scale.body2))
                            .child(label),
                    )
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        if !this.covered && this.apply_quick_reply_pick(&message) {
                            this.after_edit(window, cx);
                            this.focus(window, cx);
                        }
                    }))
            })
            .collect();
        Some(
            div()
                .id("composer-quick-replies")
                .role(Role::ListBox)
                .aria_label(i18n::t("composer.quick_reply_suggestions", self.locale))
                .absolute()
                .left_0()
                .bottom(px(composer_popup_bottom(theme, self.state.line_count())))
                .w_full()
                .max_w(px(mention_popup_max_width(theme)))
                .flex()
                .flex_col()
                .p(px(theme.spacing.s1))
                .rounded(px(theme.radius.panel))
                .bg(colors.popup.gpui())
                .border_1()
                .border_color(colors.hairline.gpui())
                .shadow_lg()
                .children(rows),
        )
    }

    fn mention_popup(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let candidates = self.mention_candidates();
        if candidates.is_empty() {
            return None;
        }
        let colors = theme.colors;
        let highlight = self.mention_highlight(candidates.len());
        let rows: Vec<gpui::Stateful<gpui::Div>> = candidates
            .into_iter()
            .enumerate()
            .map(|(index, candidate)| {
                let name = candidate.name.clone();
                let detail = candidate.detail.clone();
                let picked = candidate.clone();
                div()
                    .id(("composer-mention", index))
                    .role(Role::ListBoxOption)
                    .aria_label(name.clone())
                    .aria_selected(index == highlight)
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .px(px(theme.spacing.s4))
                    .py(px(theme.spacing.s2))
                    .rounded(px(theme.radius.micro))
                    .cursor_pointer()
                    .when(index == highlight, |row| row.bg(colors.menu_hover().gpui()))
                    .child(crate::avatar::seeded(
                        theme,
                        &name,
                        crate::avatar::AvatarKind::Person,
                        None,
                        theme.layout.avatar_header,
                        candidate.avatar_seed,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_color(colors.text_primary.gpui())
                                    .text_size(px(theme.type_scale.body))
                                    .child(name.clone()),
                            )
                            .when(!detail.is_empty(), |col| {
                                col.child(
                                    div()
                                        .text_color(colors.text_secondary.gpui())
                                        .text_size(px(theme.type_scale.body2))
                                        .child(detail),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        if !this.covered && this.apply_mention_pick(&picked) {
                            this.after_edit(window, cx);
                            this.focus(window, cx);
                        }
                    }))
            })
            .collect();
        Some(
            div()
                .id("composer-mentions")
                .role(Role::ListBox)
                .aria_label(i18n::t("composer.mention_suggestions", self.locale))
                .absolute()
                .left_0()
                .bottom(px(composer_popup_bottom(theme, self.state.line_count())))
                .w_full()
                .max_w(px(mention_popup_max_width(theme)))
                .max_h(px(theme.layout.composer * 6.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .p(px(theme.spacing.s1))
                .rounded(px(theme.radius.panel))
                .bg(colors.popup.gpui())
                .border_1()
                .border_color(colors.hairline.gpui())
                .shadow_lg()
                .children(rows),
        )
    }

    /// One visual line with selection wash, marked-text underline
    /// and caret. Segments split at every range edge inside the
    /// line; empty segments still render so the caret has a home.
    fn text_line(
        &self,
        theme: Theme,
        line_range: Range<usize>,
        focused: bool,
        misspelled: &[Range<usize>],
    ) -> gpui::Div {
        let colors = theme.colors;
        let text = self.state.text();
        let selection = self.state.selection();
        let marked = self.state.marked_range();
        let cursor = self.state.cursor();

        let mut cuts = vec![line_range.start, line_range.end];
        for edge in [selection.start, selection.end, cursor] {
            if line_range.contains(&edge) || edge == line_range.end {
                cuts.push(edge);
            }
        }
        if let Some(marked) = &marked {
            for edge in [marked.start, marked.end] {
                if line_range.contains(&edge) || edge == line_range.end {
                    cuts.push(edge);
                }
            }
        }
        for range in misspelled {
            for edge in [range.start, range.end] {
                // A checker edge off a character boundary
                // rests dropped instead of panicking the
                // segment slice below.
                if (line_range.contains(&edge) || edge == line_range.end)
                    && text.is_char_boundary(edge)
                {
                    cuts.push(edge);
                }
            }
        }
        cuts.sort_unstable();
        cuts.dedup();

        let mut segments: Vec<gpui::Div> = Vec::new();
        for pair in cuts.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            if focused && cursor == start && !self.state.has_selection() {
                segments.push(caret(theme));
            }
            if start == end {
                continue;
            }
            let selected = selection.start <= start
                && end <= selection.end
                && selection.start != selection.end;
            let composing =
                marked.as_ref().is_some_and(|range| range.start <= start && end <= range.end);
            let misspelled_segment =
                misspelled.iter().any(|range| range.start <= start && end <= range.end);
            segments.push(
                div()
                    .text_color(colors.text_primary.gpui())
                    .text_size(px(theme.type_scale.body))
                    .when(selected, |segment| segment.bg(colors.selection.gpui()))
                    .when(composing, |segment| {
                        segment.border_b_1().border_color(colors.accent.gpui())
                    })
                    .when(misspelled_segment && !composing, |segment| {
                        segment.border_b_1().border_color(colors.danger.gpui())
                    })
                    .child(text[start..end].to_owned()),
            );
        }
        if focused && cursor == line_range.end && !self.state.has_selection() {
            segments.push(caret(theme));
        }
        if segments.is_empty() {
            segments.push(div().h(px(theme.type_scale.leading_body)));
        }

        let rtl = self.state.cursor_line_direction() == TextDirection::Rtl
            && line_range.contains(&cursor);
        div()
            .flex()
            .items_center()
            .min_h(px(theme.type_scale.leading_body))
            .when(rtl, |line| line.justify_end())
            .children(segments)
    }

    fn field(
        &mut self,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let colors = theme.colors;
        let focused = window.focused(cx) == Some(self.focus_handle.clone());
        let accessibility = self.state.accessibility_localized(self.locale);
        let view = cx.entity();
        let focus_handle = self.focus_handle.clone();
        let field_bounds = Rc::clone(&self.field_bounds);

        let content = if self.state.is_empty() {
            div()
                .flex()
                .items_center()
                .min_h(px(theme.type_scale.leading_body))
                .when(focused, |row| row.child(caret(theme)))
                .child(
                    div()
                        .text_color(colors.text_faint.gpui())
                        .text_size(px(theme.type_scale.body))
                        .child(self.state.config().placeholder.clone()),
                )
        } else {
            let misspelled = self.misspellings();
            let mut lines = Vec::new();
            let mut offset = 0usize;
            for line in self.state.lines() {
                lines.push(self.text_line(
                    theme,
                    offset..offset.saturating_add(line.len()),
                    focused,
                    &misspelled,
                ));
                offset = offset.saturating_add(line.len()).saturating_add(1);
            }
            div().flex().flex_col().children(lines)
        };

        a11y::multiline_input(
            accessibility.label,
            accessibility.value,
            self.state.config().placeholder.clone(),
        )
        .with_description(accessibility.hint)
        .apply(div().id("composer-field"))
        .relative()
        .flex_1()
        // The floor is the logical line height and the
        // cap is five lines, so a long draft that wraps
        // grows the pill like native while past five
        // visual lines the draft scrolls inside it.
        .min_h(px(composer_field_height(theme, self.state.line_count())))
        .max_h(px(composer_field_height(theme, COMPOSER_MAX_LINES)))
        .overflow_y_scroll()
        // The field paints no surface of its own: the
        // pill behind it is the only fill, the egui
        // frame-none field inside the solid pill, with
        // the egui 4 by 6 field margins. Focus rings
        // the whole pill in the render row below.
        .px(px(theme.spacing.s1))
        .py(px(theme.spacing.s1_5))
        .cursor_text()
        .child(content)
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |bounds, _state, window, cx| {
                    *field_bounds.borrow_mut() = Some(bounds);
                    window.handle_input(&focus_handle, ElementInputHandler::new(bounds, view), cx);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .on_click(cx.listener(|this, _event, window, cx| {
            // Covered, a press that reached the field
            // past a backdrop never steals the focus the
            // covering layer holds.
            if !this.covered {
                this.focus(window, cx);
            }
        }))
    }

    fn primary_button(&self, theme: Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let colors = theme.colors;
        let send = primary_action(&self.state) == PrimaryAction::Send;
        let button = a11y::button(i18n::t(
            if send { "composer.send_label" } else { "composer.record_label" },
            self.locale,
        ))
        .apply(div().id("composer-primary"))
        // The mic/send slot inside the pill's right end,
        // one control seat across and bottom anchored by
        // the row's end alignment. The mic is a bare
        // secondary glyph on the pill, no disc, the
        // desktop native shape; the green disc is the
        // send face alone, its plane glyph white only
        // on the native accent and the on-accent ink on
        // a custom accent.
        .size(px(composer_seat(theme)))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(send, |button| button.bg(colors.accent.gpui()))
        .child(icons::element(
            if send { Icon::Send } else { Icon::Mic },
            icons::SIZE_CONTROL,
            if send {
                composer_send_glyph(theme)
            } else {
                colors.text_secondary
            },
            send,
        ));
        if send {
            return button.on_click(cx.listener(move |this, _event, window, cx| {
                // Covered, a press that reached the seat
                // past a backdrop never sends the draft
                // the covering layer stands over, the same
                // hold the mic, emoji and attach seats keep.
                if !this.covered {
                    this.send(window, cx);
                }
            }));
        }
        // The mic is press-and-hold, the native gesture:
        // press starts the take, release sends it, a
        // slide up locks hands-free and a slide away
        // cancels. A plain click still locks, the
        // desktop gesture; the owner tells them apart
        // by the press duration.
        button
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _window, cx| {
                    // Covered, no take starts; a press that
                    // began uncovered still finishes its
                    // gesture through move and release.
                    if this.covered {
                        return;
                    }
                    this.mic_press = Some(event.position);
                    this.mic_slide_reported = false;
                    cx.emit(ComposerEvent::MicPressed);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _window, cx| {
                let Some(origin) = this.mic_press else { return };
                if this.mic_slide_reported {
                    return;
                }
                let dx = f32::from(event.position.x) - f32::from(origin.x);
                let dy = f32::from(event.position.y) - f32::from(origin.y);
                if dy <= -64.0 {
                    this.mic_slide_reported = true;
                    cx.emit(ComposerEvent::MicLock);
                } else if dx <= -96.0 {
                    this.mic_slide_reported = true;
                    this.mic_press = None;
                    cx.emit(ComposerEvent::MicCancel);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &gpui::MouseUpEvent, _window, cx| {
                    if this.mic_press.take().is_some() {
                        cx.emit(ComposerEvent::MicReleased);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _event: &gpui::MouseUpEvent, _window, cx| {
                    if this.mic_press.take().is_some() && !this.mic_slide_reported {
                        cx.emit(ComposerEvent::MicReleased);
                    }
                }),
            )
    }
}

/// The text caret: a 2 pt accent bar at line height. Blink is a
/// shell concern (animation timer); resting state is visible.
fn caret(theme: Theme) -> gpui::Div {
    div().w(px(2.0)).h(px(theme.type_scale.leading_body)).flex_none().bg(theme.colors.accent.gpui())
}

impl Render for ComposerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.painted_theme(window);
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.s2))
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_send))
            .on_action(cx.listener(Self::on_new_line))
            .on_action(cx.listener(Self::on_backspace))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_delete_word_backward))
            .on_action(cx.listener(Self::on_delete_word_forward))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_select_left))
            .on_action(cx.listener(Self::on_select_right))
            .on_action(cx.listener(Self::on_select_up))
            .on_action(cx.listener(Self::on_select_down))
            .on_action(cx.listener(Self::on_word_left))
            .on_action(cx.listener(Self::on_word_right))
            .on_action(cx.listener(Self::on_select_word_left))
            .on_action(cx.listener(Self::on_select_word_right))
            .on_action(cx.listener(Self::on_line_start))
            .on_action(cx.listener(Self::on_line_end))
            .on_action(cx.listener(Self::on_select_line_start))
            .on_action(cx.listener(Self::on_select_line_end))
            .on_action(cx.listener(Self::on_document_start))
            .on_action(cx.listener(Self::on_document_end))
            .on_action(cx.listener(Self::on_select_document_start))
            .on_action(cx.listener(Self::on_select_document_end))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_complete_mention))
            .on_action(cx.listener(Self::on_dismiss_popup))
            .on_action(cx.listener(Self::on_toggle_bold))
            .on_action(cx.listener(Self::on_toggle_italic))
            .on_action(cx.listener(Self::on_toggle_strikethrough))
            .on_action(cx.listener(Self::on_toggle_monospace))
            .on_action(cx.listener(Self::on_toggle_formatting_toolbar))
            .when(self.formatting_visible, |root| root.child(self.formatting_toolbar(theme, cx)))
            .when_some(self.quick_reply_popup(theme, cx), |root, popup| root.child(popup))
            .when_some(self.mention_popup(theme, cx), |root, popup| root.child(popup))
            .child(
                // The one solid pill: emoji, attach, the
                // field and the mic/send slot inside one
                // surface, 12 by 6 inner margins counting
                // the 1 hairline, so 11 by 5 padding
                // inside it, and the tight 4 gap the egui
                // cluster keeps, on the measured composer
                // rung. Focus rings the whole pill, never
                // the field alone.
                div()
                    .flex()
                    .items_end()
                    .gap(px(theme.spacing.s1))
                    .px(px(composer_pill_pad_x(theme)))
                    .py(px(composer_pill_pad_y(theme)))
                    .rounded(px(composer_pill_radius(theme)))
                    .bg(theme.colors.bg_panel_alt.gpui())
                    .border_1()
                    .border_color(
                        if window.focused(cx) == Some(self.focus_handle.clone()) {
                            theme.colors.focus_ring.gpui()
                        } else {
                            theme.colors.border.gpui()
                        },
                    )
                    .child(
                        self.icon_button(
                            theme,
                            "composer-emoji",
                            Icon::Smile,
                            i18n::t("emoji.tab", self.locale),
                            self.emoji_open,
                            IconButtonKind::Toggle,
                            "Ctrl+Alt+E",
                        )
                        .on_click(cx.listener(
                            |this, _event, _window, cx| {
                                // Covered, the toggle holds:
                                // flipping the local flag while
                                // the shell drops the event
                                // would leave the two apart.
                                if this.covered {
                                    return;
                                }
                                this.emoji_open = !this.emoji_open;
                                cx.emit(ComposerEvent::EmojiToggled(this.emoji_open));
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        self.icon_button(
                            theme,
                            "composer-attach",
                            Icon::Plus,
                            i18n::t("composer.attach_label", self.locale),
                            self.attach_open,
                            IconButtonKind::Disclosure,
                            "Alt+A",
                        )
                        .on_click(cx.listener(
                            |this, _event, _window, cx| {
                                // Covered, the press holds
                                // whole: neither popover
                                // moves behind a backdrop.
                                // An opening press closes
                                // the emoji picker first,
                                // the mutual exclusion the
                                // egui surfaces keep by
                                // state, so the menu never
                                // stacks over the picker;
                                // the local flag and the
                                // owner's panel close
                                // together, never one
                                // without the other.
                                match attach_press(this.covered, this.attach_open, this.emoji_open)
                                {
                                    AttachPress::Held => {}
                                    AttachPress::Request { close_emoji } => {
                                        if close_emoji {
                                            this.emoji_open = false;
                                            cx.emit(ComposerEvent::EmojiToggled(false));
                                        }
                                        cx.emit(ComposerEvent::AttachRequested);
                                        cx.notify();
                                    }
                                }
                            },
                        )),
                    )
                    .child(self.field(theme, window, cx))
                    .child(self.primary_button(theme, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_action_switches_on_sendable_text() {
        assert_eq!(primary_action(&ComposerState::new()), PrimaryAction::Mic);
        assert_eq!(primary_action(&ComposerState::from_text("   ")), PrimaryAction::Mic);
        assert_eq!(primary_action(&ComposerState::from_text("hi")), PrimaryAction::Send);
    }

    #[test]
    fn marked_range_width_spans_the_composition() {
        // One character is the floor, the whole first
        // line is the span, and the field caps it.
        assert_eq!(marked_range_width("ab", 2, 2, 7.0, 400.0), 7.0);
        assert_eq!(marked_range_width("abxy", 2, 4, 7.0, 400.0), 14.0);
        assert_eq!(marked_range_width("abxy", 4, 2, 7.0, 400.0), 14.0);
        assert_eq!(marked_range_width("abx\ny", 2, 5, 7.0, 400.0), 7.0);
        assert_eq!(marked_range_width("abxy", 2, 4, 7.0, 10.0), 10.0);
        assert_eq!(marked_range_width("abxy", 2, 99, 7.0, 400.0), 14.0);
        assert_eq!(marked_range_width("abxy", 2, 4, f32::NAN, 400.0), 2.0);
    }

    #[test]
    fn enter_follows_the_enter_to_send_setting() {
        assert_eq!(enter_action(true, false), EnterAction::Send);
        assert_eq!(enter_action(false, false), EnterAction::NewLine);
        assert_eq!(enter_action(true, true), EnterAction::CompletePopup);
        assert_eq!(enter_action(false, true), EnterAction::CompletePopup);
    }

    #[test]
    fn attach_press_holds_covered_and_keeps_the_popovers_exclusive() {
        // Covered, every press holds, whatever stands
        // open behind the backdrop.
        for attach_open in [false, true] {
            for emoji_open in [false, true] {
                assert_eq!(attach_press(true, attach_open, emoji_open), AttachPress::Held);
            }
        }
        // An opening press over a standing emoji
        // picker closes the picker first; over no
        // picker it asks plainly.
        assert_eq!(attach_press(false, false, true), AttachPress::Request { close_emoji: true });
        assert_eq!(attach_press(false, false, false), AttachPress::Request { close_emoji: false });
        // A dismissing press never touches the picker,
        // standing or not: toggling the menu shut is
        // not an opening of anything.
        assert_eq!(attach_press(false, true, true), AttachPress::Request { close_emoji: false });
        assert_eq!(attach_press(false, true, false), AttachPress::Request { close_emoji: false });
    }

    #[test]
    fn send_takes_the_draft_as_typed_past_a_mention_fragment() {
        // The send button always sends: a fragment the
        // mention popup still stands over leaves as the
        // plain text typed, attaching no address, where
        // Enter over the same draft completes the pick
        // instead. Only a span a pick actually inserted
        // and still standing attaches.
        let mut state = ComposerState::from_text("hi @rif");
        let mut picks =
            vec![MentionPick { address: "628111@s.whatsapp.net".into(), span: "@628111".into() }];
        assert_eq!(take_outgoing(&mut state, &mut picks), Some(("hi @rif".to_owned(), Vec::new())));
        assert!(state.is_empty());
        assert!(picks.is_empty());

        let mut state = ComposerState::from_text("hi @628111");
        let mut picks =
            vec![MentionPick { address: "628111@s.whatsapp.net".into(), span: "@628111".into() }];
        assert_eq!(
            take_outgoing(&mut state, &mut picks),
            Some(("hi @628111".to_owned(), vec!["628111@s.whatsapp.net".to_owned()]))
        );

        // A blank draft sends nothing and keeps its picks.
        let mut state = ComposerState::from_text("   ");
        let mut picks =
            vec![MentionPick { address: "628111@s.whatsapp.net".into(), span: "@628111".into() }];
        assert_eq!(take_outgoing(&mut state, &mut picks), None);
        assert_eq!(picks.len(), 1);
    }

    #[test]
    fn format_active_mirrors_toggle() {
        let mut state = ComposerState::from_text("hello");
        state.select_all();
        assert!(!format_active(&state, Format::Bold));
        state.toggle_format(Format::Bold);
        assert!(format_active(&state, Format::Bold));
        assert!(!format_active(&state, Format::Italic));

        // Edge whitespace in the selection does not hide the
        // markers hugging its core, the toggle's own rule.
        let mut state = ComposerState::from_text("make *bold* please");
        state.set_selection(4, 12);
        assert_eq!(state.selected_text(), " *bold* ");
        assert!(format_active(&state, Format::Bold));
        let mut state = ComposerState::from_text("make it bold please");
        state.set_selection(8, 13);
        assert_eq!(state.selected_text(), "bold ");
        assert!(!format_active(&state, Format::Bold));
        state.set_selection(7, 8);
        assert!(!format_active(&state, Format::Bold));
    }

    #[test]
    fn mention_filter_is_case_insensitive_substring() {
        let candidates = vec![
            MentionCandidate::new("Alex", "", "628111@s.whatsapp.net"),
            MentionCandidate::new("Bella", "", "628122@s.whatsapp.net"),
        ];
        assert_eq!(filter_mentions(&candidates, "alex").len(), 1);
        assert_eq!(filter_mentions(&candidates, "").len(), 2);
        assert!(filter_mentions(&candidates, "zzz").is_empty());
    }

    #[test]
    fn mention_filter_ranks_prefix_then_contains_then_number_and_caps() {
        // The egui roster rule: prefix beats contains beats
        // a number-only match, roster order inside a rank,
        // eight rows at most.
        let mut candidates = vec![
            MentionCandidate::new("Ben Ana", "+62 812-2222", "628122222222@s.whatsapp.net"),
            MentionCandidate::new("Ana Silva", "+62 811-1111", "628111111111@s.whatsapp.net"),
            MentionCandidate::new("Sofia", "+62 813-3333", "628133333333@s.whatsapp.net"),
        ];
        let names: Vec<&str> =
            filter_mentions(&candidates, "ana").iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Ana Silva", "Ben Ana"]);
        let by_number: Vec<&str> =
            filter_mentions(&candidates, "8133").iter().map(|c| c.name.as_str()).collect();
        assert_eq!(by_number, ["Sofia"]);
        for index in 0..10 {
            candidates.push(MentionCandidate::new(
                format!("Member {index}"),
                "",
                format!("6281000000{index}@s.whatsapp.net"),
            ));
        }
        assert_eq!(filter_mentions(&candidates, "").len(), 8);
    }

    #[test]
    fn mention_span_and_send_set_follow_the_egui_pick_rule() {
        let candidate =
            MentionCandidate::new("Ana Silva", "+62 811", "628111111111:4@s.whatsapp.net");
        assert_eq!(candidate.span(), "@628111111111");
        // The popup silhouette seed reads the wire
        // identity, the chat list tint for that member;
        // only a candidate with no address seeds by name.
        assert_eq!(
            candidate.avatar_seed,
            crate::avatar::seed_for_identity("628111111111:4@s.whatsapp.net")
        );
        let demo = MentionCandidate::new("Ana Silva", "", "demo:Ana Silva");
        assert_eq!(demo.avatar_seed, crate::avatar::seed_for("Ana Silva"));
        assert_eq!(demo.span(), "@Ana Silva");
        let picks = vec![
            MentionPick { address: "628122@s.whatsapp.net".into(), span: "@628122".into() },
            MentionPick { address: "628111@s.whatsapp.net".into(), span: "@628111".into() },
        ];
        // Ordered by where the span stands in the body.
        assert_eq!(
            mention_send_set("hi @628111 and @628122", &picks),
            ["628111@s.whatsapp.net", "628122@s.whatsapp.net"]
        );
        // A span edited into a longer number attaches
        // nothing, and a removed span attaches nothing.
        assert!(mention_send_set("hi @6281119", &picks[1..]).is_empty());
        assert!(mention_send_set("hi there", &picks).is_empty());
        // A span glued to a word on either side stands
        // as plain text and attaches nobody.
        assert!(mention_send_set("mail@628111", &picks[1..]).is_empty());
        assert!(mention_send_set("hi @628111x", &picks[1..]).is_empty());
    }

    #[test]
    fn mention_popup_caps_at_the_chat_list_width() {
        // Full pane width up to this cap in render, so narrow
        // panes shrink the popup instead of clipping it.
        assert_eq!(mention_popup_max_width(Theme::dark()), 440.0);
        assert_eq!(mention_popup_max_width(Theme::light()), 440.0);
    }

    #[test]
    fn fragment_popups_float_above_the_grown_field() {
        // The egui anchor above the whole composer
        // stack: one line keeps the standing seat plus
        // the gap, each further line lifts the popup a
        // leading, and past the field cap the popup
        // stops rising with the scrolling field.
        let theme = Theme::dark();
        assert_eq!(composer_popup_bottom(theme, 0), 56.0);
        assert_eq!(composer_popup_bottom(theme, 1), 56.0);
        assert_eq!(composer_popup_bottom(theme, 3), 104.0);
        assert_eq!(composer_popup_bottom(theme, 5), 152.0);
        assert_eq!(composer_popup_bottom(theme, 20), 152.0);
        assert_eq!(composer_popup_bottom(Theme::light(), 3), 104.0);
        // The gap over the painted pill, border counted,
        // is the full 8 at every height.
        for lines in [1, 3, 5] {
            assert_eq!(
                composer_popup_bottom(theme, lines) - composer_pill_height(theme, lines),
                8.0
            );
        }
    }

    #[test]
    fn composer_pill_grows_one_leading_per_line_to_five() {
        // The native growth the parity map diffs at one,
        // three and five lines: the one-line seat, a
        // leading per added line, then the cap, past
        // which the draft scrolls inside the pill
        // instead of growing it further.
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(composer_seat(theme), 36.0);
            assert_eq!(composer_field_height(theme, 0), 36.0);
            assert_eq!(composer_field_height(theme, 1), 36.0);
            assert_eq!(composer_field_height(theme, 3), 84.0);
            assert_eq!(composer_field_height(theme, 5), 132.0);
            assert_eq!(composer_field_height(theme, 6), 132.0);
            assert_eq!(composer_field_height(theme, 20), 132.0);
            // Padding inside the hairline is 11 by 5, so
            // the 12 by 6 margins and the border together
            // keep the whole pill at the egui heights,
            // never 50 at one line, and the radius is
            // half the one-line pill.
            assert_eq!(composer_pill_pad_x(theme), 11.0);
            assert_eq!(composer_pill_pad_y(theme), 5.0);
            assert_eq!(composer_pill_height(theme, 1), 48.0);
            assert_eq!(composer_pill_height(theme, 3), 96.0);
            assert_eq!(composer_pill_height(theme, 5), 144.0);
            assert_eq!(composer_pill_radius(theme), 24.0);
            assert_eq!(composer_pill_radius(theme) * 2.0, composer_pill_height(theme, 1));
        }
    }

    #[test]
    fn send_glyph_is_white_only_on_the_native_accent() {
        // The egui white plane over the native green in
        // both schemes; a custom accent takes the
        // on-accent ink, never the hardcoded white.
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(composer_send_glyph(theme), Color::opaque(0xff_ffff));
            let mut custom = theme;
            custom.colors.accent = Color::opaque(0x3d_9bf5);
            assert_eq!(composer_send_glyph(custom), custom.colors.on_accent);
        }
    }

    #[test]
    fn composer_field_rests_on_the_portrait_ground_rungs() {
        // The rung matrix the field and its accessory
        // surfaces paint from, scheme by shape: panel,
        // chat, the raised field rung, the search rung
        // the popup rows highlight with, and the incoming
        // bubble. Dark portrait rests on the mobile
        // ground #0B1014 and its derived steps (a ground
        // derivation UNVERIFIED against a native phone
        // frame, matching the shell's portrait ground);
        // every desktop shape and the whole light scheme
        // keep their table rungs exactly, so the field
        // never moves outside portrait dark.
        let rungs = |theme: Theme| {
            (
                theme.colors.bg_panel.hex,
                theme.colors.bg_chat.hex,
                theme.colors.bg_panel_alt.hex,
                theme.colors.bg_search.hex,
                theme.colors.bubble_in.hex,
            )
        };
        for mode in [LayoutMode::TwoPane, LayoutMode::SinglePane] {
            assert_eq!(
                rungs(composer_theme(Scheme::Dark, 1.0, mode)),
                (0x16_1717, 0x16_1717, 0x24_2626, 0x2e_2f2f, 0x24_2626),
                "dark desktop rungs in {mode:?}"
            );
            assert_eq!(
                rungs(composer_theme(Scheme::Light, 1.0, mode)),
                (0xff_ffff, 0xf5_f1eb, 0xff_ffff, 0xf0_f2f5, 0xff_ffff),
                "light desktop rungs in {mode:?}"
            );
        }
        let portrait = composer_theme(Scheme::Dark, 1.0, LayoutMode::Portrait);
        assert_eq!(rungs(portrait), (0x0b_1014, 0x0b_1014, 0x1a_1f22, 0x24_282c, 0x1a_1f22));
        // The field rung stands above the ground it rests
        // on and below the popup highlight rung, the
        // desktop order, instead of wearing the neutral
        // desktop raised tone over the phone ground.
        assert_ne!(portrait.colors.bg_panel_alt, Theme::dark().colors.bg_panel_alt);
        assert_ne!(portrait.colors.bg_search, Theme::dark().colors.bg_search);
        for shift in [16, 8, 0] {
            let ground = (portrait.colors.bg_panel.hex >> shift) & 0xff;
            let field = (portrait.colors.bg_panel_alt.hex >> shift) & 0xff;
            let highlight = (portrait.colors.bg_search.hex >> shift) & 0xff;
            assert!(ground < field && field < highlight, "rungs keep their order per channel");
        }
        assert_eq!(
            rungs(composer_theme(Scheme::Light, 1.0, LayoutMode::Portrait)),
            (0xff_ffff, 0xf5_f1eb, 0xff_ffff, 0xf0_f2f5, 0xff_ffff),
            "light portrait rungs"
        );
    }

    #[test]
    fn composer_mode_reads_the_sanitized_viewport() {
        // Below the 320x480 window minimums the raw
        // viewport can clear the portrait aspect the
        // sanitized size cannot: 200x400 and 319x559 both
        // read portrait raw, but clamp to 320 wide, where
        // 480 and 559 fall short of the 560 portrait
        // height, so the composer stays single-pane with
        // the shell. At and above the minimums the modes
        // read exactly as the shell's do.
        assert_eq!(composer_layout_mode(200.0, 400.0), LayoutMode::SinglePane);
        assert_eq!(composer_layout_mode(319.0, 559.0), LayoutMode::SinglePane);
        assert_eq!(composer_layout_mode(320.0, 480.0), LayoutMode::SinglePane);
        assert_eq!(composer_layout_mode(320.0, 560.0), LayoutMode::Portrait);
        assert_eq!(composer_layout_mode(405.0, 720.0), LayoutMode::Portrait);
        assert_eq!(composer_layout_mode(1440.0, 900.0), LayoutMode::TwoPane);
        // A non-finite component never clamps and never
        // passes through: sanitizing falls back to the
        // 1440x900 defaults for that component alone, so a
        // corrupt width reads two-pane at any height, while
        // a corrupt height under a phone width reads the
        // 900 default and clears the portrait aspect. The
        // 800-wide case pins the fallback as the finite
        // default, not an unbounded height: 900 falls short
        // of the portrait aspect there.
        assert_eq!(composer_layout_mode(f32::NAN, 720.0), LayoutMode::TwoPane);
        assert_eq!(composer_layout_mode(f32::INFINITY, 720.0), LayoutMode::TwoPane);
        assert_eq!(composer_layout_mode(f32::NEG_INFINITY, 720.0), LayoutMode::TwoPane);
        assert_eq!(composer_layout_mode(405.0, f32::NAN), LayoutMode::Portrait);
        assert_eq!(composer_layout_mode(405.0, f32::INFINITY), LayoutMode::Portrait);
        assert_eq!(composer_layout_mode(405.0, f32::NEG_INFINITY), LayoutMode::Portrait);
        assert_eq!(composer_layout_mode(800.0, f32::NAN), LayoutMode::SinglePane);
        assert_eq!(composer_layout_mode(f32::NAN, f32::NAN), LayoutMode::TwoPane);
        assert_eq!(composer_layout_mode(f32::INFINITY, f32::NEG_INFINITY), LayoutMode::TwoPane);
    }

    #[test]
    fn mention_highlight_resets_when_the_fragment_moves() {
        // The egui stored selection: arrowing under one
        // fragment keeps the row for that fragment,
        // clamped as the matches narrow, and any other
        // prefix, a backspace widening the fragment or
        // the caret stepping inside it, starts again
        // at the first match Enter would pick.
        assert_eq!(mention_highlight_for("hi @an", 2, "hi @an", 5), 2);
        assert_eq!(mention_highlight_for("hi @an", 2, "hi @an", 2), 1);
        assert_eq!(mention_highlight_for("hi @an", 2, "hi @a", 5), 0);
        assert_eq!(mention_highlight_for("hi @an", 2, "hi @ana", 5), 0);
        assert_eq!(mention_highlight_for("", 0, "hi @", 3), 0);
        assert_eq!(mention_highlight_for("hi @an", 2, "hi @an", 0), 0);
    }

    fn quick_reply(
        shortcut: &str,
        message: &str,
        keywords: &[&str],
        count: i32,
    ) -> QuickReplyCandidate {
        QuickReplyCandidate {
            shortcut: shortcut.to_owned(),
            message: message.to_owned(),
            keywords: keywords.iter().map(|keyword| (*keyword).to_owned()).collect(),
            count,
        }
    }

    #[test]
    fn quick_reply_fragment_follows_the_egui_rule() {
        assert_eq!(quick_reply_fragment("/h"), Some((0, "h")));
        assert_eq!(quick_reply_fragment("/"), Some((0, "")));
        assert_eq!(quick_reply_fragment("see you /h"), Some((8, "h")));
        assert_eq!(quick_reply_fragment("one\n/two"), Some((4, "two")));
        // A slash inside a word is plain text, and
        // whitespace after the slash ends the fragment.
        assert_eq!(quick_reply_fragment("and/or"), None);
        assert_eq!(quick_reply_fragment("a/b c/d"), None);
        assert_eq!(quick_reply_fragment("/h there"), None);
        assert_eq!(quick_reply_fragment("ok /h "), None);
        assert_eq!(quick_reply_fragment("hours"), None);
        assert_eq!(quick_reply_fragment(""), None);
    }

    #[test]
    fn quick_reply_matches_by_shortcut_prefix_and_keyword_most_used_first() {
        let replies = vec![
            quick_reply("hours", "We open 8 to 21.", &["open"], 4),
            quick_reply("ship", "Ships today.", &["shipping", "delivery"], 9),
        ];
        assert_eq!(quick_reply_matches(&replies, "h").len(), 1);
        assert_eq!(quick_reply_matches(&replies, "deliv")[0].shortcut, "ship");
        assert_eq!(quick_reply_matches(&replies, "OPEN")[0].shortcut, "hours");
        // A bare slash lists the set, most-used first.
        let bare: Vec<&str> =
            quick_reply_matches(&replies, "").iter().map(|reply| reply.shortcut.as_str()).collect();
        assert_eq!(bare, ["ship", "hours"]);
        assert!(quick_reply_matches(&replies, "zzz").is_empty());
        // Capped at six rows.
        let many: Vec<QuickReplyCandidate> = (0..9)
            .map(|index| quick_reply(&format!("reply{index}"), "Body.", &[], index))
            .collect();
        assert_eq!(quick_reply_matches(&many, "").len(), 6);
        assert_eq!(quick_reply_matches(&many, "")[0].shortcut, "reply8");
    }

    #[test]
    fn quick_reply_preview_cuts_at_forty_eight_characters() {
        assert_eq!(quick_reply_preview("Ships today."), "Ships today.");
        let exact = "x".repeat(48);
        assert_eq!(quick_reply_preview(&exact), exact);
        // Past the cap the prefix keeps its whole 48
        // characters and the ellipsis stands after it,
        // the egui row rule.
        let long = "y".repeat(60);
        let preview = quick_reply_preview(&long);
        assert_eq!(preview, format!("{}\u{2026}", "y".repeat(48)));
        // A cut landing inside a grapheme cluster drops
        // the cluster whole: no bare base letter, and no
        // lone regional indicator from a flag pair.
        let accented = format!("{}e\u{301} and more text follows", "x".repeat(47));
        assert_eq!(quick_reply_preview(&accented), format!("{}\u{2026}", "x".repeat(47)));
        let flagged = format!("{}\u{1f1ee}\u{1f1e9} and more text follows", "x".repeat(47));
        assert_eq!(quick_reply_preview(&flagged), format!("{}\u{2026}", "x".repeat(47)));
    }

    #[test]
    fn clipboard_text_payload_round_trips() {
        let item = ClipboardItem::new_string("hello".to_owned());
        assert_eq!(payload_from_item(&item), Some(ClipboardPayload::Text("hello".to_owned())));
    }

    #[test]
    fn clipboard_undecodable_image_never_falls_through_to_text() {
        // An SVG-only copy carries a text rendering beside
        // its pixels; the staged-photo flow cannot decode
        // it, so the paste stages nothing instead of
        // dropping the rendering into the draft. An empty
        // image stands the same.
        assert_eq!(payload_from_parts(Vec::new(), vec![None], Some("<svg/>".to_owned())), None);
        // A later decodable image still stages past an
        // earlier undecodable one, and files still win
        // over every image entry.
        assert_eq!(
            payload_from_parts(
                Vec::new(),
                vec![None, Some(vec![0x89, b'P', b'N', b'G'])],
                Some("alt text".to_owned()),
            ),
            Some(ClipboardPayload::Image(vec![0x89, b'P', b'N', b'G']))
        );
        assert_eq!(
            payload_from_parts(
                vec![PathBuf::from("/tmp/photo.png")],
                vec![None],
                Some("/tmp/photo.png".to_owned()),
            ),
            Some(ClipboardPayload::Files(vec![PathBuf::from("/tmp/photo.png")]))
        );
        // With no image entry at all the plain text paste
        // stands untouched.
        assert_eq!(
            payload_from_parts(Vec::new(), Vec::new(), Some("hello".to_owned())),
            Some(ClipboardPayload::Text("hello".to_owned()))
        );
    }

    #[test]
    fn clipboard_image_payload_stages_as_photo_bytes() {
        let item: ClipboardItem =
            gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![0x89, b'P', b'N', b'G']).into();
        assert_eq!(
            payload_from_item(&item),
            Some(ClipboardPayload::Image(vec![0x89, b'P', b'N', b'G']))
        );
    }
}

#[cfg(test)]
mod batch11_point_tests {
    use super::*;

    #[test]
    fn stray_point_rests_at_the_field_start() {
        assert_eq!(point_line_column(f32::NAN, f32::INFINITY, 7.0, 20.0, 3), (0, 0));
        assert_eq!(point_line_column(70.0, 45.0, 7.0, 20.0, 3), (2, 10));
        assert_eq!(point_line_column(1.0e9, 0.0, 7.0, 20.0, 1), (0, 4096));
        assert_eq!(point_line_column(10.0, 10.0, 0.0, 0.0, 0), (0, 0));
    }
}
