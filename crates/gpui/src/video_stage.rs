//! The GPUI video stage: one shared-crate player presented
//! on a viewer surface, with the transport bar the settled
//! egui viewer paints (`paint_video_stage` plus
//! `video_transport` in the app crate).
//!
//! [`VideoStage`] owns the [`video::VideoPlayer`] for the
//! item on screen. The shell starts it when the shown
//! item's fetched source lands, pumps it on the frame
//! cadence, and drops it when the viewer steps away or
//! closes, which stops the decode worker. The player
//! starts paused on its first frame, the egui rule: the
//! poster paints until that frame presents, then the
//! frame replaces it and the transport offers play.
//! The same stage loops a GIF in its conversation tile:
//! the shell starts it on the first visible GIF, pumps
//! it with [`VideoStage::pump_loop`], and drops it when
//! the tile leaves the viewport or the viewer opens,
//! the egui stream's one-player rule.
//!
//! Frames cross into GPUI as decoded pixels: the decoder
//! hands RGBA, GPUI's [`RenderImage`] carries BGRA, so
//! the red and blue channels swap once per presented
//! frame and the result rides an
//! [`ImageSource::Render`]. A fresh `RenderImage` is
//! built only when the presented frame's timestamp
//! changes, never per repaint. That source bypasses
//! GPUI's asset and image caches, and every
//! `RenderImage` mints a new image id, so a painted
//! frame's atlas tile stays until it is evicted by
//! hand: presenting a frame evicts the one it replaces
//! through `App::drop_image`, and closing the stage
//! evicts the last one, so a long video holds one
//! frame tile, never one per presented frame.
//!
//! The transport is the egui bar rule for rule: a 40pt
//! black-alpha bar inside the stage's bottom edge, the
//! play or pause toggle in its 36pt seat 6pt in from
//! the left edge, the 4pt seek track starting 48pt in
//! and filled in the accent with its 12pt knob centered
//! on the presented fraction, growing to 16pt while the
//! pointer stands on the seek strip and painting no knob
//! at all before a duration stands, the
//! `position / duration` clock with a 10pt gap on both
//! sides, the mute toggle
//! only while a sound track is actually playing, and the
//! fullscreen toggle flush at the bar's right edge. A
//! press or drag on the track seeks to the pointer's
//! fraction, and every control is a keyboard stop
//! the caller registers in painted order: while the
//! seek ring stands the arrow keys step the position
//! a twentieth of the duration (at least a second)
//! and Home and End reach the ends, the egui
//! slider's keys, and Enter and Space dispatch the
//! ringed toggle. The buttons wash the egui stage
//! button's 40pt disc on hover, wider than their
//! 36pt seats.
//! The sound-track note line beside the bar is a
//! keyboard stop of its own, named by the note it
//! paints, its click claiming the ring instead of
//! falling through to the stage behind it.
//! Fullscreen reports through [`TransportAction`] like
//! every other gesture: the shell owns the window and
//! calls gpui-ce's `Window::toggle_fullscreen`, and the
//! caller feeds the window's real state back in
//! [`TransportState::fullscreen`] so the glyph and label
//! never claim a mode the window is not in. Failure and
//! sound-track notes are the typed
//! [`video::VideoError`] values in the viewer's words,
//! copied from the egui locale catalogs.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    canvas, div, prelude::*, px, AnyElement, App, Bounds, Context, Div, ImageSource, MouseButton,
    Pixels, RenderImage, Stateful,
};

use crate::a11y;
use crate::i18n::Locale;
use crate::icons::{self, Icon};
use crate::status;
use crate::theme::{Color, Theme};

/// Transport bar height, the egui bar's measure.
pub const TRANSPORT_H: f32 = 40.0;
/// One transport button slot, the egui measure.
const SLOT: f32 = 36.0;
/// The play seat's inset from the bar's left edge: the
/// egui seat centers 24 points in, so its 36 point
/// rect starts 6 points from the edge, never flush.
const PLAY_INSET: f32 = 6.0;
/// The gap between the play seat and the seek track,
/// the egui bar's: the track starts 48 points in.
const SEEK_GAP: f32 = 6.0;
/// Where the seek track starts, play inset, seat and
/// gap together.
const SEEK_LEFT: f32 = PLAY_INSET + SLOT + SEEK_GAP;
/// The clock's gap on both sides, the egui bar's: the
/// clock text ends 10 points before the mute or
/// fullscreen seat and the track gives up the same
/// 10 points before the clock.
const CLOCK_GAP: f32 = 10.0;
/// Seek track height.
const TRACK_H: f32 = 4.0;
/// Seek knob diameter at rest.
const KNOB: f32 = 12.0;
/// Seek knob diameter while the pointer stands on the
/// seek strip: the egui thumb's radius grows from 6
/// points to 8, so the grabbable point reads larger
/// under the pointer, centered where it rested.
const KNOB_HOVER: f32 = 16.0;
/// The seek strip's hover group: the knob inside it
/// grows while the pointer stands anywhere on the
/// strip, not only on the knob itself, the egui bar's
/// hover rule.
const SEEK_GROUP: &str = "video-transport-seek-group";
/// The bar's fill: black at the egui control-bar alpha.
const BAR_FILL: Color = Color::with_alpha(0x00_0000, 140);
/// The seek track's unfilled part: white at the egui
/// seek-track alpha.
const TRACK_FILL: Color = Color::with_alpha(0xFF_FFFF, 60);
/// Transport ink on the dark bar.
const INK: Color = Color::opaque(0xFF_FFFF);
/// The button hover wash: white at the egui stage
/// button's wash alpha.
const WASH: Color = Color::with_alpha(0xFF_FFFF, 22);
/// The hover wash disc's diameter: the egui stage
/// button washes a 40 point disc around its 36 point
/// seat, so the disc overhangs the seat by 2 points
/// on each side and stands the bar's full height.
const WASH_DISC: f32 = 40.0;
/// How far the wash disc overhangs its seat on each
/// side; negative side margins of this measure keep
/// the seat pitch at [`SLOT`] while the painted disc
/// and the glyph center stay on the seat's center.
const WASH_OVERHANG: f32 = (WASH_DISC - SLOT) / 2.0;
/// The note line's ink under the transport.
const INK_SECONDARY: Color = Color::with_alpha(0xFF_FFFF, 180);

/// What one transport gesture asked for. The caller owns
/// the stage, so the bar only reports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransportAction {
    /// Play or pause toggle.
    TogglePlay,
    /// Seek to this position in seconds.
    Seek(f64),
    /// Mute or unmute toggle.
    ToggleMute,
    /// Fullscreen toggle; the caller owns the window.
    ToggleFullscreen,
}

/// One frame of transport facts, snapshot for painting:
/// the caller reads them off the stage each render.
#[derive(Debug, Clone, PartialEq)]
pub struct TransportState {
    /// The player is running.
    pub playing: bool,
    /// Presented position in seconds.
    pub position_secs: f64,
    /// The stream's duration in seconds.
    pub duration_secs: f64,
    /// Mute state, `None` with no sound track playing.
    pub muted: Option<bool>,
    /// The window is fullscreen, as the shell reads it
    /// from the platform; the stage itself never knows.
    pub fullscreen: bool,
}

/// The one presented frame and its timestamp. A frame
/// the slot stops holding is handed to the caller's
/// eviction, never just dropped: dropping the `Arc`
/// frees the pixels but leaves the painted atlas tile
/// behind, which is the growth a long video must not
/// accumulate. The eviction is a callback so the
/// bounding is measurable without a window; the stage
/// binds it to `App::drop_image`.
#[derive(Default)]
struct FrameSlot {
    frame: Option<Arc<RenderImage>>,
    pts_bits: Option<u64>,
}

impl FrameSlot {
    /// Presents `next` for `pts_bits`, evicting the
    /// frame it replaces. The same timestamp presents
    /// nothing and evicts nothing, so a paused stage
    /// repaints its one tile. Returns whether what
    /// paints changed.
    fn present(
        &mut self,
        pts_bits: u64,
        next: Option<Arc<RenderImage>>,
        evict: impl FnOnce(Arc<RenderImage>),
    ) -> bool {
        if self.pts_bits == Some(pts_bits) {
            return false;
        }
        self.pts_bits = Some(pts_bits);
        if let Some(old) = std::mem::replace(&mut self.frame, next) {
            evict(old);
        }
        true
    }

    /// Evicts the held frame, if any: the stage is
    /// closing or stepping away.
    fn retire(&mut self, evict: impl FnOnce(Arc<RenderImage>)) {
        self.pts_bits = None;
        if let Some(old) = self.frame.take() {
            evict(old);
        }
    }
}

/// A playing (or paused) video on one viewer surface.
pub struct VideoStage {
    /// The item this stage shows, so the shell can tell
    /// its stage apart from a stale one.
    key: String,
    player: video::VideoPlayer,
    /// The presented frame as GPUI pixels, rebuilt only
    /// when the frame's timestamp changes.
    slot: FrameSlot,
    /// The viewer froze playback (hold, menu, viewers
    /// sheet, reply focus): resume on release only when
    /// the freeze, not the user, paused it.
    viewer_paused: bool,
}

impl VideoStage {
    /// Starts a stage for `key` from its fetched source,
    /// paused on the first frame. `seconds` is the item's
    /// stated duration; the player corrects it from the
    /// stream itself once demuxed.
    #[must_use]
    pub fn start(key: String, source: video::VideoSource, seconds: u32) -> Self {
        let info = video::VideoInfo { width: 0, height: 0, duration_secs: f64::from(seconds) };
        // The shared player keys on a numeric id; the
        // stage's own key is the caller's item id, so the
        // numeric slot rests unused here.
        let player = video::VideoPlayer::start(0, source, info);
        Self { key, player, slot: FrameSlot::default(), viewer_paused: false }
    }

    /// The item this stage shows.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Advances the player and presents the frame whose
    /// time has come, evicting the replaced frame's
    /// atlas tile. Returns true when what paints
    /// changed and the caller should repaint. The
    /// eviction runs outside any window update, so no
    /// current window is passed: every window's atlas
    /// drops the tile, and the repaint this returns
    /// true for paints the new frame before anything
    /// presents again.
    pub fn pump(&mut self, cx: &mut App) -> bool {
        let changed = self.player.pump();
        let Some(frame) = &self.player.current else {
            return changed;
        };
        let pts_bits = frame.pts.to_bits();
        if self.slot.pts_bits == Some(pts_bits) {
            return changed;
        }
        let next = frame_source(frame.width, frame.height, &frame.rgba);
        self.slot.present(pts_bits, next, |old| cx.drop_image(old, None));
        true
    }

    /// Closes the stage: the player drops, which stops
    /// the decode worker, and the held frame comes
    /// back for the caller to evict from the atlas.
    /// The frame returns instead of evicting here
    /// because closing often runs inside a window
    /// update (a viewer tap), where `App::drop_image`
    /// without the current window would miss that
    /// window's atlas; the caller drains retired
    /// frames on its next render, window in hand.
    #[must_use]
    pub fn into_retired_frame(mut self) -> Option<Arc<RenderImage>> {
        let mut retired = None;
        self.slot.retire(|old| retired = Some(old));
        retired
    }

    /// Advances the player as a looping GIF tile: the
    /// egui stream pump, where an ended GIF starts over
    /// at once while animated autoplay stands, and
    /// stays on its last frame with autoplay off. The
    /// restart seeks to zero, so the next tick presents
    /// the first frame again; the last frame paints
    /// until it lands, never a poster flash.
    pub fn pump_loop(&mut self, autoplay: bool, cx: &mut App) -> bool {
        let changed = self.pump(cx);
        if gif_loop_restart(self.player.ended, autoplay) {
            self.player.play();
            return true;
        }
        changed
    }

    /// Starts playback from the presented frame, the
    /// GIF tile's autoplay on sight.
    pub fn play(&mut self) {
        self.player.play();
    }

    /// Pauses on the presented frame: animated
    /// autoplay switched off under a looping tile.
    pub fn pause(&mut self) {
        self.player.pause();
    }

    /// The player is running.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.player.is_playing()
    }

    /// The stream presented its last frame.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.player.ended
    }

    /// The presented frame's pixels, once one presents.
    /// `None` while the poster still covers the stage.
    #[must_use]
    pub fn frame(&self) -> Option<ImageSource> {
        self.slot.frame.clone().map(ImageSource::Render)
    }

    /// Whether a frame has presented yet.
    #[must_use]
    pub fn has_frame(&self) -> bool {
        self.slot.frame.is_some()
    }

    /// The transport facts for this frame's paint.
    #[must_use]
    pub fn transport(&self) -> TransportState {
        TransportState {
            playing: self.player.is_playing(),
            position_secs: self.player.position(),
            duration_secs: self.player.info.duration_secs,
            muted: self.player.has_audio().then(|| self.player.is_muted()),
            // The shell overwrites this with the window's
            // real state; a stage alone cannot know it.
            fullscreen: false,
        }
    }

    /// A typed playback failure, when the stream cannot
    /// proceed.
    #[must_use]
    pub fn failed(&self) -> Option<&video::VideoError> {
        self.player.failed.as_ref()
    }

    /// A typed note about a sound track that exists but
    /// is not playing.
    #[must_use]
    pub fn audio_note(&self) -> Option<&video::VideoError> {
        self.player.audio_note.as_ref()
    }

    /// Applies one transport gesture.
    pub fn apply(&mut self, action: TransportAction) {
        // Fullscreen is the window's, not the player's:
        // the caller intercepts it, and it must not take
        // playback back from the viewer's freeze either.
        if matches!(action, TransportAction::ToggleFullscreen) {
            return;
        }
        // A hand on the transport takes playback back from
        // the viewer's freeze bookkeeping.
        self.viewer_paused = false;
        match action {
            TransportAction::TogglePlay => self.player.toggle(),
            TransportAction::Seek(target) => self.player.seek(target),
            TransportAction::ToggleMute => self.player.toggle_mute(),
            TransportAction::ToggleFullscreen => {}
        }
    }

    /// Freezes or releases playback with the viewer's
    /// pause reasons. A freeze pauses a running player
    /// and remembers it did; the release resumes only
    /// that player, never one the user paused by hand.
    pub fn sync_viewer_paused(&mut self, paused: bool) {
        if paused {
            if self.player.is_playing() {
                self.player.pause();
                self.viewer_paused = true;
            }
        } else if self.viewer_paused {
            self.viewer_paused = false;
            self.player.play();
        }
    }
}

/// Whether an ended GIF starts over: only under
/// animated autoplay, the egui stream and viewer rule.
/// With autoplay off the tile holds its last frame and
/// the viewer offers the transport instead.
#[must_use]
pub fn gif_loop_restart(ended: bool, autoplay: bool) -> bool {
    ended && autoplay
}

/// One decoded RGBA frame as GPUI pixels: channels swap
/// to the BGRA order [`RenderImage`] carries. A frame
/// whose byte count does not match its measure presents
/// nothing rather than a torn picture. The call stage
/// presents its decoded remote frames through the same
/// conversion, so both stages mint and retire atlas
/// tiles the same way.
pub fn frame_source(width: u32, height: u32, rgba: &[u8]) -> Option<Arc<RenderImage>> {
    // Checked size: a stray huge frame measure must
    // refuse, never wrap onto a short buffer length
    // and present a torn picture.
    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return None;
    }
    let mut bgra = rgba.to_vec();
    swap_red_blue(&mut bgra);
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Swaps the red and blue channel of every pixel in
/// place: RGBA becomes BGRA, alpha untouched.
fn swap_red_blue(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

/// A playback clock reading: `m:ss` under an hour,
/// `h:mm:ss` above it, the egui transport's format.
#[must_use]
pub fn video_clock(secs: f64) -> String {
    let total = if secs.is_finite() { secs.clamp(0.0, 16_777_216.0) as u64 } else { 0 };
    if total >= 3600 {
        format!("{}:{:02}:{:02}", total / 3600, (total % 3600) / 60, total % 60)
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

/// The seek track's width inside a transport bar of
/// `width`: what the play seat and its inset and gap,
/// the clock, the mute slot and the fullscreen slot
/// leave, the egui bar's seat arithmetic whole. The
/// clock's reserve grows with the clock it paints, at
/// a generous share of the caption size a character
/// plus its gap both sides, the egui bar's
/// measured-clock rule: a fixed reserve fits a short
/// clip's clock and a ten-minute or hour-plus clock
/// then paints past it, pushing the fullscreen slot
/// off the bar's right edge. Overcounting only
/// shortens the track a little and lands in the gap
/// before the clock, so the clock keeps its gap to
/// the seat after it and fullscreen stays flush
/// right; undercounting clips a control. The floor
/// keeps a seekable track on a narrow stage, the
/// egui bar's floor whole.
#[must_use]
pub fn transport_track_width(
    width: f32,
    clock: &str,
    caption: f32,
    clock_pad: f32,
    muted: bool,
) -> f32 {
    // Stray non-finite measures rest empty
    // instead of an infinite seek track.
    let clean = |value: f32| if value.is_finite() { value.clamp(0.0, 16_384.0) } else { 0.0 };
    let clock_w = clock.chars().count() as f32 * clean(caption) * 0.62 + clean(clock_pad);
    let mute_w = if muted { SLOT } else { 0.0 };
    (clean(width) - SEEK_LEFT - clock_w - mute_w - SLOT).max(40.0)
}

/// The seek knob's left edge for a filled track of
/// `filled_w`: the knob centers on the presented
/// fraction, the egui transport's thumb, so at the
/// start its center rests on the track's first point
/// and half of it rides the gap before the track,
/// never clamped inside it reading a position the
/// clock does not state.
#[must_use]
pub fn knob_left(filled_w: f32) -> f32 {
    let filled_w = if filled_w.is_finite() { filled_w.clamp(0.0, 16_384.0) } else { 0.0 };
    filled_w - KNOB / 2.0
}

/// The seek knob's left edge, top edge and diameter for
/// a filled track of `filled_w`, or nothing while no
/// duration stands: the egui transport paints its
/// filled track and knob only over a real duration, so
/// a stream still loading wears no thumb claiming a
/// position. While the pointer stands on the seek
/// strip the knob grows to [`KNOB_HOVER`] around the
/// same center, on the fraction and on the track's
/// height both, the egui thumb's hover growth.
#[must_use]
pub fn seek_knob(filled_w: f32, duration: f64, hovered: bool) -> Option<(f32, f32, f32)> {
    if !filled_w.is_finite() || filled_w < 0.0 || !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let diameter = if hovered { KNOB_HOVER } else { KNOB };
    Some((knob_left(filled_w) - (diameter - KNOB) / 2.0, (SLOT - diameter) / 2.0, diameter))
}

/// The seek fraction a pointer at `pointer_x` asks for
/// on a track starting at `track_left` spanning
/// `track_width`, clamped to the track.
#[must_use]
pub fn seek_fraction(pointer_x: f32, track_left: f32, track_width: f32) -> f64 {
    if track_width <= 0.0
        || !track_width.is_finite()
        || !track_left.is_finite()
        || !pointer_x.is_finite()
    {
        return 0.0;
    }
    f64::from(((pointer_x - track_left) / track_width).clamp(0.0, 1.0))
}

/// One keyboard seek step: a twentieth of the
/// duration, at least a second so short clips still
/// move visibly, the egui slider's step. The slider's
/// announced numeric step is the same measure.
#[must_use]
pub fn seek_step(duration: f64) -> f64 {
    if duration.is_finite() && duration > 0.0 {
        (duration / 20.0).max(1.0)
    } else {
        1.0
    }
}

/// The seek target one key press asks for while the
/// shell ring stands on the seek slider: the arrows
/// step the position by [`seek_step`], Home and End
/// reach the ends, and every target stays inside the
/// media, the egui slider's keys whole. Any other
/// key, and any key over a stream with no duration,
/// asks for nothing, so the viewer's own keys keep
/// working around the ringed slider.
#[must_use]
pub fn seek_key_target(key: &str, position: f64, duration: f64) -> Option<f64> {
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let target = match key {
        "left" => position - seek_step(duration),
        "right" => position + seek_step(duration),
        "home" => 0.0,
        "end" => duration,
        _ => return None,
    };
    target.is_finite().then(|| target.clamp(0.0, duration))
}

/// The localized sentence for one typed video failure,
/// key for key the egui viewer's lines.
#[must_use]
pub fn video_error_text(error: &video::VideoError, locale: Locale) -> String {
    use video::{AudioCodecName, VideoError};
    match error {
        VideoError::NotPlayable => status::s("video.not_playable", locale).to_owned(),
        VideoError::NoTrack => status::s("video.no_track", locale).to_owned(),
        VideoError::CodecUnsupported { name } => {
            status::sf("video.codec_unsupported", locale, "name", name)
        }
        VideoError::DecoderStartFailed => {
            status::s("video.decoder_start_failed", locale).to_owned()
        }
        VideoError::DecodeFailed => status::s("video.decode_failed", locale).to_owned(),
        VideoError::AudioDecodeFailed => status::s("video.audio_decode_failed", locale).to_owned(),
        VideoError::AudioTooLong => status::s("video.audio_too_long", locale).to_owned(),
        VideoError::AudioReadFailed => status::s("video.audio_read_failed", locale).to_owned(),
        VideoError::FileReadFailed => status::s("video.file_read_failed", locale).to_owned(),
        VideoError::AudioCodecUnsupported { codec } => {
            let codec = match codec {
                AudioCodecName::Named(name) => name.clone(),
                AudioCodecName::Mpeg4AudioType(kind) => {
                    status::sf("video.audio_codec_type", locale, "type", &format!("0x{kind:02X}"))
                }
            };
            status::sf("video.audio_codec_unsupported", locale, "codec", &codec)
        }
        VideoError::PlaybackStartFailed { error } => {
            status::sf("viewer.playback_start_failed", locale, "error", error)
        }
        VideoError::PlaybackStopped => status::s("viewer.playback_stopped", locale).to_owned(),
        VideoError::NoAudioOutput => status::s("viewer.no_audio_output", locale).to_owned(),
        VideoError::AudioOutputUnavailable { error } => {
            status::sf("viewer.audio_output_unavailable", locale, "error", error)
        }
        VideoError::AudioFormatUnsupported { format } => {
            status::sf("viewer.audio_format_unsupported", locale, "format", format)
        }
        VideoError::AudioOutputStartFailed { error } => {
            status::sf("viewer.audio_output_start_failed", locale, "error", error)
        }
        VideoError::AudioOutputOpenFailed { error } => {
            status::sf("viewer.audio_output_open_failed", locale, "error", error)
        }
    }
}

/// The play toggle's accessible name for the standing
/// state, the transport button's and the poster play
/// disc's one derivation, so the two doors name the
/// same gesture the same way.
#[must_use]
pub fn play_label(playing: bool, locale: Locale) -> String {
    status::s(if playing { "viewer.pause" } else { "viewer.play" }, locale).to_owned()
}

/// The transport bar inside the stage's bottom edge:
/// play or pause, the seek track with its knob, the
/// clock, mute while sound plays, and fullscreen at the
/// right edge, the egui bar's order. Gestures report
/// through `on_action`; the bar owns no player. Each
/// control registers its focus stop through
/// `register_stop` in painted order, under its painted
/// id and accessible name, with the gesture Enter and
/// Space dispatch; the seek stop carries the standing
/// position, so activating it claims the ring and
/// seeks nowhere, the arrows doing the seeking while
/// the ring stands on it. The answer paints the ring.
#[allow(clippy::too_many_arguments)]
pub fn render_transport<T: 'static, F, R>(
    theme: Theme,
    locale: Locale,
    state: &TransportState,
    width: f32,
    cx: &mut Context<T>,
    on_action: F,
    register_stop: &mut R,
) -> Stateful<Div>
where
    F: Fn(&mut T, TransportAction, &mut Context<T>) + Clone + 'static,
    R: FnMut(&str, &str, TransportAction) -> bool,
{
    // A non-finite duration or position rests
    // at zero: infinity over infinity handed
    // the seek fill a NaN fraction.
    let duration = if state.duration_secs.is_finite() { state.duration_secs.clamp(0.0, 16_777_216.0) } else { 0.0 };
    let position = if state.position_secs.is_finite() {
        state.position_secs.clamp(0.0, duration)
    } else {
        0.0
    };
    let fraction = if duration > 0.0 { (position / duration).clamp(0.0, 1.0) } else { 0.0 };
    let clock = format!("{} / {}", video_clock(position), video_clock(duration));
    // The seek track takes what the play slot, the clock,
    // the mute slot and the fullscreen slot leave of the
    // stage width, so the filled part and knob measure in
    // exact points. The clock reserve follows the clock
    // painted, never a fixed slot a long clock outgrows.
    let track_w = transport_track_width(
        width,
        &clock,
        theme.type_scale.caption,
        CLOCK_GAP * 2.0,
        state.muted.is_some(),
    );
    let filled_w = track_w * fraction as f32;

    let play_label = play_label(state.playing, locale);
    let play_focused = register_stop(
        "video-transport-play",
        &play_label,
        TransportAction::TogglePlay,
    );
    let play = transport_button(
        theme,
        "video-transport-play",
        if state.playing { Icon::Pause } else { Icon::Play },
        play_label,
        TransportAction::TogglePlay,
        play_focused,
        cx,
        on_action.clone(),
    );

    // The seek track: painted bounds ride a canvas
    // overlay (the voice waveform's capture), so a press
    // or drag seeks to the pointer's fraction of the
    // track the user sees. The shell ring is its one
    // keyboard door, the viewer's trap walking it
    // between the play and mute toggles, so the track
    // itself takes no native tab stop beside it.
    let track_bounds: Rc<RefCell<Option<Bounds<Pixels>>>> = Rc::new(RefCell::new(None));
    let weak = cx.entity().downgrade();
    let seek_at = {
        let track_bounds = Rc::clone(&track_bounds);
        let on_action = on_action.clone();
        move |pointer_x: f32, app: &mut gpui::App| {
            let Some(bounds) = *track_bounds.borrow() else { return };
            let fraction =
                seek_fraction(pointer_x, f32::from(bounds.origin.x), f32::from(bounds.size.width));
            let _ = weak.update(app, |this, cx| {
                on_action(this, TransportAction::Seek(fraction * duration), cx);
            });
        }
    };
    let painted_bounds = Rc::clone(&track_bounds);
    let press_seek = seek_at.clone();
    let drag_seek = seek_at;
    let seek_label = status::s("viewer.seek", locale).to_owned();
    let seek_focused = register_stop(
        "video-transport-seek",
        &seek_label,
        TransportAction::Seek(position),
    );
    let seek_node = a11y::slider(
        seek_label,
        a11y::NumericValue {
            value: position,
            min: 0.0,
            max: duration,
            step: Some(seek_step(duration)),
        },
        a11y::Axis::Horizontal,
    );
    let track = seek_node
        .apply(
            div()
                .id("video-transport-seek")
                .relative()
                .w(px(track_w))
                .flex_none()
                .h(px(SLOT))
                .flex()
                .items_center()
                .rounded(px(theme.radius.small))
                .when(seek_focused, |track| {
                    track.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .cursor_pointer()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(TRACK_H))
                        .rounded(px(theme.radius.hairline))
                        .bg(TRACK_FILL.gpui())
                        .child(
                            div()
                                .absolute()
                                .left(px(0.0))
                                .top(px(0.0))
                                .h(px(TRACK_H))
                                .w(px(filled_w))
                                .rounded(px(theme.radius.hairline))
                                .bg(theme.colors.accent.gpui()),
                        ),
                )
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
            press_seek(f32::from(event.position.x), app);
            app.stop_propagation();
        })
        .on_mouse_move(move |event, _window, app| {
            if event.pressed_button == Some(MouseButton::Left) {
                drag_seek(f32::from(event.position.x), app);
            }
        });
    // The knob rides its own overlay so its center lands
    // on the presented fraction without stretching the
    // track's flex measure, centered on the track's
    // height and on the fraction both, the egui thumb.
    // It stands only over a real duration and grows
    // around its center while the pointer stands on the
    // seek strip, the strip carrying the hover group so
    // the growth answers the whole strip, never the
    // knob alone. The knob keeps a stable id because
    // the hover style moves and resizes it.
    let mut seek = div()
        .relative()
        .ml(px(SEEK_GAP))
        .flex_none()
        .flex()
        .items_center()
        .group(SEEK_GROUP)
        .child(track);
    if let Some((left, top, diameter)) = seek_knob(filled_w, duration, false) {
        let (hover_left, hover_top, hover_diameter) =
            seek_knob(filled_w, duration, true).expect("a standing knob grows");
        seek = seek.child(
            div()
                .id("video-transport-seek-knob")
                .absolute()
                .left(px(left))
                .top(px(top))
                .size(px(diameter))
                .rounded_full()
                .bg(theme.colors.accent.gpui())
                .group_hover(SEEK_GROUP, move |style| {
                    style.left(px(hover_left)).top(px(hover_top)).size(px(hover_diameter))
                }),
        );
    }

    // The seats stand where the egui bar puts them: the
    // play seat inset from the left edge, the track
    // after its gap, and the clock, mute and fullscreen
    // seats flush right. The flexible space between the
    // track and the clock absorbs the clock reserve's
    // overcount, so the clock keeps its 10 point gap to
    // the seat after it and fullscreen never leaves the
    // bar's right edge.
    // The bar owns its whole strip: a click on the
    // clock or the gaps stops here, never falling
    // through to the stage toggle or tap zone behind
    // it, the buttons' nested-control rule whole.
    let mut bar = div()
        .id("video-transport-bar")
        .w_full()
        .h(px(TRANSPORT_H))
        .pl(px(PLAY_INSET))
        .flex()
        .items_center()
        .bg(BAR_FILL.gpui())
        .text_color(INK.gpui())
        .on_click(cx.listener(|_this, _event, _window, cx| {
            cx.stop_propagation();
        }))
        .child(play)
        .child(seek)
        .child(div().flex_1())
        .child(
            div()
                .px(px(CLOCK_GAP))
                .flex_none()
                .text_size(px(theme.type_scale.caption))
                .child(clock),
        );
    if let Some(muted) = state.muted {
        let mute_label =
            status::s(if muted { "common.unmute" } else { "common.mute" }, locale).to_owned();
        let mute_focused = register_stop(
            "video-transport-mute",
            &mute_label,
            TransportAction::ToggleMute,
        );
        bar = bar.child(transport_button(
            theme,
            "video-transport-mute",
            if muted { Icon::VolumeOff } else { Icon::VolumeUp },
            mute_label,
            TransportAction::ToggleMute,
            mute_focused,
            cx,
            on_action.clone(),
        ));
    }
    // Fullscreen, the bar's right edge, the egui seat.
    let fullscreen_label = status::s(
        if state.fullscreen { "viewer.exit_fullscreen" } else { "viewer.fullscreen" },
        locale,
    )
    .to_owned();
    let fullscreen_focused = register_stop(
        "video-transport-fullscreen",
        &fullscreen_label,
        TransportAction::ToggleFullscreen,
    );
    bar.child(transport_button(
        theme,
        "video-transport-fullscreen",
        if state.fullscreen { Icon::FullscreenExit } else { Icon::Fullscreen },
        fullscreen_label,
        TransportAction::ToggleFullscreen,
        fullscreen_focused,
        cx,
        on_action,
    ))
}

/// One transport button on its 36pt seat: white
/// glyph, the egui stage button's 40pt wash disc on
/// hover at its own alpha, an a11y button node naming
/// the action. The box paints at the disc's measure
/// and negative side margins hold its layout pitch at
/// the seat's, so the disc overhangs the seat exactly
/// as the egui disc overhangs its interact rect and
/// every seat center stands where the bar puts it.
/// The shell ring paints the focus border on the
/// disc itself, the viewer's other controls' ring.
#[allow(clippy::too_many_arguments)]
fn transport_button<T: 'static, F>(
    theme: Theme,
    id: &'static str,
    icon: Icon,
    label: String,
    action: TransportAction,
    focused: bool,
    cx: &mut Context<T>,
    on_action: F,
) -> Stateful<Div>
where
    F: Fn(&mut T, TransportAction, &mut Context<T>) + Clone + 'static,
{
    let node = a11y::button(label);
    let button = div()
        .id(id)
        .size(px(WASH_DISC))
        .mx(px(-WASH_OVERHANG))
        .flex_none()
        .rounded_full()
        .when(focused, |disc| {
            disc.border_2().border_color(theme.colors.focus_ring.gpui())
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(WASH.gpui()))
        .child(icons::element(icon, icons::SIZE_MENU, INK, false))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            cx.stop_propagation();
            on_action(this, action, cx);
        }));
    node.apply(button)
}

/// The sound-track note line beside the transport, in
/// the viewer's words. Sound that plays needs no note.
/// The line is a keyboard stop in its own right: the
/// caller registers it under this painted id with the
/// note itself as its accessible name, in painted
/// order beside the transport controls, and answers
/// the ring here. Its click stops at the line and
/// claims that stop through `on_click`, never falling
/// through to the stage chrome toggle or the tap zone
/// behind it, the transport bar's own rule; Enter and
/// Space dispatch the same claim, so Tab can land on
/// and read the note without moving the viewer. The
/// 2 pt ring seat is reserved from the first paint,
/// its width taken out of the padding and its rest
/// colour transparent over the bar fill, so the line
/// and the transport it stands beside never shift
/// when the ring lands.
pub fn render_audio_note<T: 'static, F>(
    theme: Theme,
    note: &str,
    focused: bool,
    cx: &mut Context<T>,
    on_click: F,
) -> AnyElement
where
    F: Fn(&mut T, &mut Context<T>) + 'static,
{
    let node = a11y::status(note.to_owned());
    let line = div()
        .id("video-audio-note")
        .w_full()
        .px(px(theme.spacing.s3 - 2.0))
        .py(px(theme.spacing.s1 - 2.0))
        .bg(BAR_FILL.gpui())
        .border_2()
        .border_color(
            if focused { theme.colors.focus_ring } else { Color::TRANSPARENT }.gpui(),
        )
        .text_size(px(theme.type_scale.caption))
        .text_color(INK_SECONDARY.gpui())
        .cursor_pointer()
        .child(note.to_owned())
        .on_click(cx.listener(move |this, _event, _window, cx| {
            cx.stop_propagation();
            on_click(this, cx);
        }));
    node.apply(line).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_reads_minutes_then_hours() {
        assert_eq!(video_clock(0.0), "0:00");
        assert_eq!(video_clock(65.9), "1:05");
        assert_eq!(video_clock(3661.0), "1:01:01");
        assert_eq!(video_clock(-3.0), "0:00");
        assert_eq!(video_clock(f64::NAN), "0:00");
        // The track gives up the clock's own width: a
        // ten-minute and an hour-plus clock each take
        // more of the bar than a short clip's, so the
        // fullscreen slot stays on the bar, the mute
        // slot takes its measure beside them, and a
        // narrow stage keeps the floor.
        let pad = CLOCK_GAP * 2.0;
        let short = transport_track_width(800.0, "0:42 / 0:48", 12.0, pad, false);
        let ten_minute = transport_track_width(800.0, "10:42 / 12:05", 12.0, pad, false);
        let hour = transport_track_width(800.0, "1:01:01 / 2:02:02", 12.0, pad, false);
        assert!(ten_minute < short, "{ten_minute} !< {short}");
        assert!(hour < ten_minute, "{hour} !< {ten_minute}");
        assert_eq!(transport_track_width(800.0, "1:01:01 / 2:02:02", 12.0, pad, true), hour - SLOT);
        assert_eq!(transport_track_width(200.0, "1:01:01 / 2:02:02", 12.0, pad, true), 40.0);
    }

    #[test]
    fn transport_seats_and_knob_match_the_egui_bar() {
        // The play seat centers 24 points in and the
        // track starts 48 points in, the egui seats: the
        // inset, the seat and the gap sum to the track's
        // left edge, and the seats, the track and the
        // clock reserve sum back to the bar's width, so
        // the fullscreen seat ends flush right.
        assert_eq!(PLAY_INSET + SLOT / 2.0, 24.0);
        assert_eq!(SEEK_LEFT, 48.0);
        let clock = "0:42 / 0:48";
        let track = transport_track_width(800.0, clock, 12.0, CLOCK_GAP * 2.0, true);
        let reserve = clock.chars().count() as f32 * 12.0 * 0.62 + CLOCK_GAP * 2.0;
        let seats = SEEK_LEFT + track + reserve + SLOT + SLOT;
        assert!((seats - 800.0).abs() < 0.01, "{seats}");
        // The knob centers on the presented fraction at
        // the start, the middle and the end alike: its
        // center is the filled width, never clamped
        // inside the track at the start.
        assert_eq!(knob_left(0.0) + KNOB / 2.0, 0.0);
        assert_eq!(knob_left(100.0) + KNOB / 2.0, 100.0);
        assert_eq!(knob_left(track) + KNOB / 2.0, track);
        // The hover wash is the egui stage button's
        // 40 point disc, not the 36 point seat: the
        // negative margins hold the pitch at the seat
        // while the play disc starts 4 points in,
        // centered on the seat's 24, and stands the
        // bar's full height.
        assert_eq!(WASH_DISC, 40.0);
        assert_eq!(WASH_DISC - WASH_OVERHANG * 2.0, SLOT);
        assert_eq!(PLAY_INSET - WASH_OVERHANG, 4.0);
        assert_eq!(PLAY_INSET - WASH_OVERHANG + WASH_DISC / 2.0, 24.0);
        assert_eq!(WASH_DISC, TRANSPORT_H);
    }

    #[test]
    fn seek_keys_step_and_reach_the_ends_like_the_egui_slider() {
        // A twentieth of the duration, at least a
        // second: the egui step, announced and walked
        // alike.
        assert_eq!(seek_step(60.0), 3.0);
        assert_eq!(seek_step(10.0), 1.0);
        assert_eq!(seek_key_target("right", 30.0, 60.0), Some(33.0));
        assert_eq!(seek_key_target("left", 30.0, 60.0), Some(27.0));
        assert_eq!(seek_key_target("home", 30.0, 60.0), Some(0.0));
        assert_eq!(seek_key_target("end", 30.0, 60.0), Some(60.0));
        // Stepping past either end lands on the end,
        // never outside the media.
        assert_eq!(seek_key_target("left", 1.0, 60.0), Some(0.0));
        assert_eq!(seek_key_target("right", 59.0, 60.0), Some(60.0));
        // Other keys and a stream with no duration ask
        // for nothing, so the viewer's keys pass.
        assert_eq!(seek_key_target("space", 30.0, 60.0), None);
        assert_eq!(seek_key_target("tab", 30.0, 60.0), None);
        assert_eq!(seek_key_target("right", 0.0, 0.0), None);
        assert_eq!(seek_key_target("end", 0.0, 0.0), None);
    }

    #[test]
    fn seek_knob_grows_on_hover_and_waits_for_a_duration() {
        // At rest the 12 point knob centers on the
        // fraction and on the seat's height; under the
        // pointer it grows to 16 around the same center,
        // the egui thumb's radius growing 6 to 8.
        assert_eq!(seek_knob(100.0, 60.0, false), Some((94.0, 12.0, 12.0)));
        assert_eq!(seek_knob(100.0, 60.0, true), Some((92.0, 10.0, 16.0)));
        for hovered in [false, true] {
            let (left, top, diameter) = seek_knob(100.0, 60.0, hovered).expect("a knob stands");
            assert_eq!(left + diameter / 2.0, 100.0, "the center holds the fraction");
            assert_eq!(top + diameter / 2.0, SLOT / 2.0, "the center holds the track");
        }
        // Before a duration stands there is no knob at
        // all, hovered or not: no thumb claims a
        // position the stream has not stated.
        assert_eq!(seek_knob(0.0, 0.0, false), None);
        assert_eq!(seek_knob(0.0, 0.0, true), None);
        assert_eq!(seek_knob(50.0, -1.0, true), None);
        assert_eq!(seek_knob(f32::NAN, 60.0, false), None);
        assert_eq!(seek_knob(50.0, f64::NAN, false), None);
    }

    #[test]
    fn play_label_names_the_standing_toggle() {
        // The transport button and the poster disc
        // share the one derivation, in both locales.
        assert_eq!(play_label(false, Locale::En), "Play");
        assert_eq!(play_label(true, Locale::En), "Pause");
        assert_eq!(play_label(false, Locale::Id), "Putar");
        assert_eq!(play_label(true, Locale::Id), "Jeda");
    }

    #[test]
    fn seek_fraction_clamps_to_the_track() {
        assert_eq!(seek_fraction(150.0, 100.0, 200.0), 0.25);
        assert_eq!(seek_fraction(50.0, 100.0, 200.0), 0.0);
        assert_eq!(seek_fraction(400.0, 100.0, 200.0), 1.0);
        assert_eq!(seek_fraction(150.0, 100.0, 0.0), 0.0);
    }

    #[test]
    fn frames_swap_red_and_blue_only() {
        let mut pixels = vec![10, 20, 30, 255, 1, 2, 3, 128];
        swap_red_blue(&mut pixels);
        assert_eq!(pixels, vec![30, 20, 10, 255, 3, 2, 1, 128]);
        assert!(frame_source(2, 1, &[0; 7]).is_none());
        assert!(frame_source(1, 1, &[255, 0, 0, 255]).is_some());
    }

    #[test]
    fn a_gif_restarts_only_at_the_end_under_autoplay() {
        assert!(gif_loop_restart(true, true), "the loop wraps");
        assert!(!gif_loop_restart(true, false), "autoplay off holds the last frame");
        assert!(!gif_loop_restart(false, true), "mid-stream never restarts");
        assert!(!gif_loop_restart(false, false));
    }

    #[test]
    fn fullscreen_words_resolve_in_both_locales() {
        for locale in [Locale::En, Locale::Id] {
            for key in ["viewer.fullscreen", "viewer.exit_fullscreen"] {
                assert_ne!(status::s(key, locale), key);
            }
        }
        assert_eq!(status::s("viewer.fullscreen", Locale::En), "Fullscreen");
        assert_eq!(status::s("viewer.exit_fullscreen", Locale::Id), "Keluar dari layar penuh");
    }

    #[test]
    fn presented_frames_evict_the_frame_they_replace() {
        // A long video presents frame after frame; the
        // slot must hold one live image at a time and
        // hand every replaced one to eviction, so the
        // atlas tiles the stage owns stay at one. The
        // eviction here drops the image, as drop_image
        // drops its tile; the weak handles measure what
        // is still alive.
        let mut slot = FrameSlot::default();
        let mut evicted = 0usize;
        let mut presented = Vec::new();
        for pts in 0..120u64 {
            let frame = frame_source(2, 2, &[0; 16]).expect("a 2x2 frame presents");
            presented.push(Arc::downgrade(&frame));
            assert!(slot.present(pts, Some(frame), |_old| evicted = evicted.saturating_add(1)));
            let live = presented.iter().filter(|weak| weak.upgrade().is_some()).count();
            assert_eq!(live, 1, "one live frame after presenting {pts}");
            assert_eq!(evicted, pts as usize, "every replaced frame evicted");
        }
        // The same timestamp again (a paused repaint)
        // presents and evicts nothing.
        let frame = frame_source(2, 2, &[0; 16]).expect("a 2x2 frame presents");
        assert!(!slot.present(119, Some(frame), |_old| evicted = evicted.saturating_add(1)));
        assert_eq!(evicted, 119);
        // A frame that presents nothing (a torn decode)
        // still evicts the frame it replaces.
        assert!(slot.present(120, None, |_old| evicted = evicted.saturating_add(1)));
        assert_eq!(evicted, 120);
        assert!(slot.frame.is_none());
        // Closing evicts the last held frame, leaving
        // none live.
        let frame = frame_source(2, 2, &[0; 16]).expect("a 2x2 frame presents");
        presented.push(Arc::downgrade(&frame));
        assert!(slot.present(121, Some(frame), |_old| evicted = evicted.saturating_add(1)));
        slot.retire(|_old| evicted = evicted.saturating_add(1));
        assert_eq!(evicted, 121);
        assert_eq!(presented.iter().filter(|weak| weak.upgrade().is_some()).count(), 0);
    }

    #[test]
    fn error_words_resolve_in_both_locales() {
        for locale in [Locale::En, Locale::Id] {
            let text = video_error_text(&video::VideoError::DecodeFailed, locale);
            assert_ne!(text, "video.decode_failed");
            let codec = video_error_text(
                &video::VideoError::CodecUnsupported { name: "hvc1".to_owned() },
                locale,
            );
            assert!(codec.contains("hvc1"), "{codec}");
        }
    }
}

#[cfg(test)]
mod batch12_video_seek_tests {
    use super::*;

    #[test]
    fn stray_seek_reads_rest() {
        assert_eq!(seek_fraction(50.0, f32::NAN, 100.0), 0.0);
        assert_eq!(seek_fraction(50.0, 0.0, f32::NAN), 0.0);
        assert_eq!(seek_step(f64::NAN), 1.0);
        assert_eq!(seek_key_target("left", f64::NAN, 60.0), None);
        assert_eq!(seek_key_target("end", 0.0, f64::NAN), None);
        assert_eq!(seek_key_target("end", 0.0, 60.0), Some(60.0));
    }
}
