//! Discovery and registration of the device's own color
//! emoji font for the GPUI shell.
//!
//! Emoji are content, and every platform already ships a
//! color emoji typeface the user expects to see: Noto Color
//! Emoji on Linux, Segoe UI Emoji on Windows, Apple Color
//! Emoji on macOS. This module looks that font up on THIS
//! device (the same candidate locations and fontconfig
//! lookup the egui shell uses in
//! `crates/ui-kit/src/emoji_font.rs`, rewritten here so the
//! GPUI crate does not depend on the egui ui-kit) and
//! registers it with GPUI's text system. A Linux device
//! with no color emoji font installed at all painted the
//! reaction pill as a monochrome heart beside a tofu box
//! (the `c25b18ec` shell capture), so the last resort is a
//! bundled 20 KB subset of Noto Color Emoji carrying only
//! the six quick reactions: the pill and the quick strip
//! paint in color on a fontless device, and every other
//! emoji keeps whatever fallback the platform text backend
//! supplies. The device font always wins where one stands,
//! because it carries the whole repertoire the subset
//! deliberately does not. A registration failure is logged,
//! never fatal and never dressed up as color support.
//!
//! How fallback resolves in the pinned gpui-ce 0.2.2, read
//! in its docs.rs documentation before writing this:
//!
//! * `TextSystem::add_fonts` registers font files by the
//!   family names in each font's name table (not the file
//!   name), takes one byte buffer per file (`Cow::Owned`
//!   for bytes loaded at runtime), and returns an error
//!   when an entry contains no supported face; the Parley
//!   backend checks every entry before registering any, so
//!   a failed call leaves the font set unchanged. That
//!   error is this module's parse validation: a candidate
//!   that passes the signature check but does not parse is
//!   rejected by `add_fonts` and the next candidate is
//!   tried, so no extra font parser dependency is needed.
//! * `FontFallbacks` is the explicit fallback list: family
//!   names tried in order when the primary family lacks a
//!   glyph for a cluster, set on `Font::fallbacks` or
//!   `TextStyle::font_fallbacks`. There is no
//!   `Styled::font_fallbacks` setter in 0.2.2, and
//!   `Styled::text_style` returns `&mut
//!   TextStyleRefinement` directly (not an `Option`), so
//!   the shell root `div` attaches [`font_fallbacks`] by
//!   writing that refinement field directly.
//! * A missing face or glyph can still trigger fallback
//!   through the platform text backend (the gpui-ce text
//!   guide), and `TextSystem::all_font_names` reports the
//!   families the backend can already resolve, which on
//!   native platforms includes system fonts. That report
//!   is not proof the face can shape, though. The Linux
//!   backend (gpui_ce_wgpu 0.1.0 `CosmicTextSystem`, the
//!   text system the Linux platform and the headless
//!   capture both construct) drops every face whose
//!   charmap carries no `m` when a family is loaded: it
//!   removes the face from its font database and returns
//!   no font id, a hack aimed at icon fonts. No color
//!   emoji face carries `m`, so naming Noto Color Emoji
//!   in a fallback list or as a run family deleted the
//!   very face it named, and the reaction chip shaped
//!   its heart on a monochrome text face beside a tofu
//!   thumbs up while registration logged the family as
//!   already resolvable. Naming nothing was no fix
//!   either: the backend's own shaping fallback then
//!   paints the thumbs up in color but keeps the heart
//!   on the monochrome face that carries U+2764.
//!   Linux registration therefore always reads the
//!   device file, extends its cmap in memory so `m`
//!   maps to a real glyph (`ensure_m_mapped`), and
//!   registers that copy even when the family already
//!   resolves. Loading the family then removes the
//!   system face and keeps the registered copy, whose
//!   postscript name still marks it as the known emoji
//!   face, so shaped clusters rasterize from its color
//!   bitmaps. The extension only reaches codepoints
//!   below `m` that the face already maps next to, all
//!   ASCII, and ASCII never routes to a fallback face
//!   in that backend, so no text glyph changes.
//! * The text guide also warns to register fonts before
//!   the first layout requests the family, because a
//!   fallback shaped first can enter the layout cache.
//!   Unlike the egui shell, which lazy-loads behind a font
//!   epoch that invalidates laid-out text, GPUI gives this
//!   module no such invalidation hook. Registration is
//!   therefore synchronous before the window opens, in
//!   `main.rs` for the real window and in the headless
//!   capture driver for its hidden windows: honest
//!   blocking on the startup path when a file actually
//!   has to be read, in exchange for the first frame
//!   already shaping with the color face. A capture that
//!   skipped registration shaped the reaction chip
//!   against a text system holding no color face and
//!   painted tofu where the window painted emoji.
//!
//! Color pixels stand proven in the headless capture on
//! a worker box carrying Noto Color Emoji (the reaction
//! chip heart and thumbs up both rasterize from the
//! color bitmaps); a real GPU window on a device, and
//! Windows and macOS, remain UNVERIFIED.

use std::borrow::Cow;
#[cfg(any(target_os = "linux", test))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

use gpui::{App, FontFallbacks, HighlightStyle, SharedString, StyledText};

/// The color emoji families, native face of this platform
/// first (a Windows device with Noto installed still
/// expects Segoe UI Emoji). All three stay listed: a
/// family the device lacks never supplies a glyph.
#[cfg(target_os = "windows")]
pub const EMOJI_FAMILIES: &[&str] = &["Segoe UI Emoji", "Noto Color Emoji", "Apple Color Emoji"];
#[cfg(target_os = "macos")]
pub const EMOJI_FAMILIES: &[&str] = &["Apple Color Emoji", "Noto Color Emoji", "Segoe UI Emoji"];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const EMOJI_FAMILIES: &[&str] = &["Noto Color Emoji", "Segoe UI Emoji", "Apple Color Emoji"];

/// True for a family name known to be color emoji. This
/// is only a shortcut for claiming an already resolvable
/// fontconfig answer without reading its file; it is
/// never a gate. A color face whose name matches no known
/// pattern (Fluent Emoji Flat, EmojiOne COLR) is still a
/// candidate, judged by its glyph tables instead, and a
/// plain sans or monochrome answer (DejaVu Sans, Noto
/// Emoji) is rejected by those tables, not by its name.
#[cfg(any(target_os = "linux", test))]
fn is_color_emoji_family(family: &str) -> bool {
    let family = family.to_ascii_lowercase();
    (family.contains("color") && family.contains("emoji"))
        || family == "segoe ui emoji"
        || ["twemoji", "joypixels", "blobmoji", "openmoji"]
            .iter()
            .any(|known| family.starts_with(known))
}

/// The device emoji family [`register`] actually found,
/// remembered for [`font_fallbacks`]. A Linux device
/// whose fontconfig `emoji` answer is Twemoji registers
/// that font under its own family name, and a fallback
/// list that never names it paints tofu behind a font
/// sitting registered and unused. The egui shell has no
/// such hole (it registers the bytes under its own font
/// name); GPUI resolves by family name, so the name has
/// to be carried to the list.
static DEVICE_EMOJI_FAMILY: OnceLock<String> = OnceLock::new();

/// Records the discovered family, first answer wins, so
/// a later call cannot swap it under laid out text.
fn remember_device_family(family: &str) {
    let _ = DEVICE_EMOJI_FAMILY.set(family.to_owned());
}

/// Fallback order: the device's own face first (the one
/// this machine has), then the known three, never naming
/// the device family twice. The device family is only
/// ever remembered after validation (a known color name
/// already resolvable, or a file that passed the color
/// glyph table check), so it is never re-filtered by name
/// here: a validated Fluent Emoji Flat must lead the list
/// exactly like a validated Twemoji does.
fn fallback_families(device_family: Option<&str>) -> Vec<String> {
    let mut families: Vec<String> = Vec::new();
    // A blank device family names no face: it never
    // leads the fallback list ahead of the known three.
    if let Some(device) = device_family.map(str::trim).filter(|device| !device.is_empty()) {
        families.push(device.to_owned());
    }
    for family in EMOJI_FAMILIES {
        if !families.iter().any(|known| known.eq_ignore_ascii_case(family)) {
            families.push((*family).to_owned());
        }
    }
    families
}

/// The explicit emoji fallback list: the device family
/// [`register`] found, then [`EMOJI_FAMILIES`]. The
/// shell root writes it into its text style refinement
/// (gpui-ce 0.2.2 has no setter), and registration runs
/// before the window opens, so the device family is
/// remembered before the root first asks.
#[must_use]
pub fn font_fallbacks() -> FontFallbacks {
    FontFallbacks::from_fonts(fallback_families(DEVICE_EMOJI_FAMILY.get().map(String::as_str)))
}

/// The one family an emoji run shapes against first: the
/// device face [`register`] found, else this platform's
/// native entry in [`EMOJI_FAMILIES`]. A fallback list
/// alone never paints a cluster the text face already
/// carries: many text faces hold U+2764, so the heart
/// reaction shapes as a monochrome text glyph and the
/// color face behind the fallback list is never asked,
/// while a glyph the text face lacks (the thumbs up)
/// paints tofu whenever the fallback family was never
/// registered with the text system. Naming this family
/// as the run's own family (the rich text mono override
/// pattern) asks the color face first, exactly as
/// WhatsApp paints the reaction chip: the emoji as its
/// own glyph beside the count, never a text glyph that
/// happens to share the codepoint. When no color face
/// stands on the device the run falls through the
/// fallback list to the text face, no worse than before.
#[must_use]
pub fn emoji_family() -> String {
    primary_family_from(DEVICE_EMOJI_FAMILY.get().map(String::as_str))
}

/// The pure half of [`emoji_family`]: the head of the
/// fallback order, so the run family and the fallback
/// list can never name different first faces.
fn primary_family_from(device_family: Option<&str>) -> String {
    fallback_families(device_family)
        .into_iter()
        .next()
        .unwrap_or_else(|| EMOJI_FAMILIES[0].to_owned())
}

/// A label whose emoji ranges shape against the color
/// emoji family itself, the counts and words around them
/// on the inherited text face. The empty highlights are
/// load-bearing, not decoration: GPUI applies a font
/// family override only to a text run lying whole inside
/// the override range, and a label with no highlights is
/// one run whole, so the override alone silently does
/// nothing and the heart shapes monochrome on the text
/// face while a glyph that face lacks falls through the
/// backend shaping fallback in color. A default
/// highlight on each emoji range splits the runs exactly
/// at the emoji boundaries and changes no ink, which is
/// what lets the override land.
#[must_use]
pub fn emoji_styled_text(label: String, emoji_ranges: Vec<std::ops::Range<usize>>) -> StyledText {
    let family = SharedString::from(emoji_family());
    let highlights: Vec<_> = emoji_ranges
        .iter()
        .cloned()
        .map(|range| (range, HighlightStyle::default()))
        .collect();
    let overrides = emoji_ranges.into_iter().map(|range| (range, family.clone()));
    StyledText::new(label)
        .with_highlights(highlights)
        .with_font_family_overrides(overrides)
}

/// Whether one char can head an emoji presentation run:
/// the pictograph planes, the miscellaneous symbols and
/// dingbats WhatsApp paints in color (the bare heart
/// among them), and the scattered text symbols with an
/// emoji presentation form. Deliberately not every
/// symbol: a copyright sign or a plain digit only joins
/// a run through its emoji sequence below, and a base
/// followed by the text presentation selector U+FE0E
/// stays text, exactly as the sender asked.
fn is_emoji_base(ch: char) -> bool {
    matches!(ch,
        '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
        | '\u{2194}'..='\u{2199}' | '\u{21a9}' | '\u{21aa}'
        | '\u{231a}' | '\u{231b}' | '\u{2328}' | '\u{23cf}'
        | '\u{23e9}'..='\u{23f3}' | '\u{23f8}'..='\u{23fa}'
        | '\u{24c2}' | '\u{25aa}' | '\u{25ab}' | '\u{25b6}'
        | '\u{25c0}' | '\u{25fb}'..='\u{25fe}'
        | '\u{2600}'..='\u{27bf}'
        | '\u{2934}' | '\u{2935}'
        | '\u{2b05}'..='\u{2b07}' | '\u{2b1b}' | '\u{2b1c}'
        | '\u{2b50}' | '\u{2b55}' | '\u{3030}' | '\u{303d}'
        | '\u{3297}' | '\u{3299}'
        | '\u{1f000}'..='\u{1faff}')
}

/// The byte ranges of `text` that shape against the
/// color emoji family: one range per emoji cluster, so
/// a ZWJ sequence, a flag pair, a keycap, a skin tone
/// and a variation selector never split from their
/// base. Message text needs this beside the reaction
/// pill's known ranges: the root fallback list alone
/// never asks the color face for a codepoint the text
/// face already carries, so a heart typed into a
/// message painted monochrome while the same heart as
/// a reaction painted red. Adjacent clusters merge
/// into one range; nothing here rewrites the text.
#[must_use]
pub fn emoji_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = |index: usize| chars.get(index).map(|&(_, ch)| ch);
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let (start, ch) = chars[index];
        // A keycap is a digit, hash or star the combining
        // enclosing keycap claims, with or without the
        // emoji selector between them; the bare digit
        // alone stays text.
        let keycap = matches!(ch, '0'..='9' | '#' | '*')
            && (at(index + 1) == Some('\u{20e3}')
                || (at(index + 1) == Some('\u{fe0f}') && at(index + 2) == Some('\u{20e3}')));
        // The copyright and registered signs take an
        // emoji form only when the selector asks for it.
        let signed = matches!(ch, '\u{00a9}' | '\u{00ae}') && at(index + 1) == Some('\u{fe0f}');
        if !keycap && !signed && !is_emoji_base(ch) {
            index += 1;
            continue;
        }
        // The text presentation selector is the sender
        // asking for the monochrome form; honour it.
        if at(index + 1) == Some('\u{fe0e}') {
            index += 2;
            continue;
        }
        let mut end = start + ch.len_utf8();
        index += 1;
        // A flag is two regional indicators as one glyph.
        if ('\u{1f1e6}'..='\u{1f1ff}').contains(&ch) {
            if let Some(next) = at(index).filter(|next| ('\u{1f1e6}'..='\u{1f1ff}').contains(next))
            {
                end = chars[index].0 + next.len_utf8();
                index += 1;
            }
        }
        // Cluster tail: selectors, skin tones, tag
        // characters, the keycap mark, and ZWJ-joined
        // bases with tails of their own.
        loop {
            match at(index) {
                Some(
                    tail @ ('\u{fe0f}' | '\u{20e3}' | '\u{1f3fb}'..='\u{1f3ff}'
                    | '\u{e0020}'..='\u{e007f}'),
                ) => {
                    end = chars[index].0 + tail.len_utf8();
                    index += 1;
                }
                Some('\u{200d}') if at(index + 1).is_some_and(is_emoji_base) => {
                    let joined = at(index + 1).unwrap_or_default();
                    end = chars[index + 1].0 + joined.len_utf8();
                    index += 2;
                }
                _ => break,
            }
        }
        match ranges.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => ranges.push(start..end),
        }
    }
    ranges
}

/// What [`register`] found and did, for the caller's log
/// and for tests of the wiring. Every variant is a normal
/// startup outcome; none of them stops the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmojiFontStatus {
    /// The backend already resolves this family, so
    /// nothing was registered. A candidate file may still
    /// have been read first: an unrecognized family name
    /// earns this outcome only after its color glyph
    /// tables were validated from the bytes. Owned,
    /// because it can be the fontconfig answer, not a
    /// known entry.
    AlreadyAvailable(String),
    /// The device font at this path was read, validated
    /// and registered with the text system.
    Registered(PathBuf),
    /// No usable color emoji font was found on this
    /// device. Emoji keep the platform fallback.
    NotFound,
    /// No device color emoji font stood, so the bundled
    /// six-reaction subset registered instead: the quick
    /// reactions paint in color, the rest keep the
    /// platform fallback.
    BundledReactions,
}

/// The bundled last resort: a subset of Noto Color Emoji
/// 2.051 carrying the six quick reactions (U+2764,
/// U+1F44D, U+1F602, U+1F62E, U+1F622, U+1F64F), subsetted
/// with fontTools and documented in the fonts NOTICE
/// beside it. Its U+0023 anchor glyph stands remapped
/// onto `m` in the subset cmap itself: no group below
/// `m` can stretch to it inside a face this small, and
/// the Linux backend drops a face whose charmap carries
/// no `m`, so the subset arrives already mapped. Two
/// further anchor glyphs (U+002A, U+0030) keep every
/// reaction glyph off the low glyph ids: at id 3 the
/// headless color atlas painted the reaction blank
/// while its neighbours painted, measured on the
/// worker box capture. Registered only when the device search
/// found no usable color face, so a device with its own
/// emoji font never shapes against the subset.
const BUNDLED_REACTION_EMOJI: &[u8] =
    include_bytes!("../../ui-kit/assets/fonts/noto-color-emoji-reactions.ttf");

/// Well-known Linux install locations of Noto Color Emoji,
/// in the order they should be tried. Packaging varies the
/// most on Linux, so this covers the distro layouts plus
/// the per-user font dir under `home` when one is known.
#[cfg(any(target_os = "linux", test))]
fn linux_candidate_paths(home: Option<&Path>) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = [
        "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
        "/usr/share/fonts/google-noto-emoji/NotoColorEmoji.ttf",
        "/usr/share/fonts/google-noto-color-emoji/NotoColorEmoji.ttf",
        "/usr/share/fonts/noto-emoji/NotoColorEmoji.ttf",
        // Fedora ships the COLRv1 build under its own
        // package directory and file name, Arch under
        // noto/, openSUSE under truetype/ directly: a
        // candidate list without them left those devices
        // to the fontconfig answer alone, and a device
        // without fontconfig painted tofu beside a font
        // sitting installed.
        "/usr/share/fonts/google-noto-emoji-color-fonts/Noto-COLRv1.ttf",
        "/usr/share/fonts/noto/NotoColorEmoji.ttf",
        "/usr/share/fonts/truetype/NotoColorEmoji.ttf",
        "/usr/share/fonts/NotoColorEmoji.ttf",
        "/usr/local/share/fonts/NotoColorEmoji.ttf",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = home {
        paths.push(home.join(".local/share/fonts/NotoColorEmoji.ttf"));
    }
    paths
}

/// The Windows color emoji font: Segoe UI Emoji, shipped
/// with the OS in the system fonts directory.
#[cfg(any(target_os = "windows", test))]
fn windows_candidate_paths() -> Vec<PathBuf> {
    vec![PathBuf::from(r"C:\Windows\Fonts\seguiemj.ttf")]
}

/// The macOS color emoji font: Apple Color Emoji, shipped
/// with the OS as a TrueType collection.
#[cfg(any(target_os = "macos", test))]
fn macos_candidate_paths() -> Vec<PathBuf> {
    vec![PathBuf::from("/System/Library/Fonts/Apple Color Emoji.ttc")]
}

/// The candidate locations for this platform, in try
/// order. Empty on platforms with no known device emoji
/// font; registration then reports [`EmojiFontStatus::NotFound`]
/// unless the backend already resolves a family.
fn candidate_paths() -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        linux_candidate_paths(std::env::var_os("HOME").map(PathBuf::from).as_deref())
    }
    #[cfg(target_os = "windows")]
    {
        windows_candidate_paths()
    }
    #[cfg(target_os = "macos")]
    {
        macos_candidate_paths()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Vec::new()
    }
}

/// Asks fontconfig which file backs the generic `emoji`
/// family (Linux only). This honours the user's own
/// fontconfig setup, so a device whose emoji font lives
/// somewhere unusual (Twemoji, a user-installed Noto) is
/// still found. `None` when fontconfig is absent or
/// answers with something unusable.
#[cfg(target_os = "linux")]
fn fc_match_emoji() -> Option<(PathBuf, Option<String>)> {
    let output = std::process::Command::new("fc-match")
        .args(["-f", "%{file}\n%{family}", "emoji"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Some((parse_fc_match(&text)?, parse_fc_match_family(&text)))
}

/// The pure half of the fontconfig lookup: the first
/// printed line is the resolved file path with no
/// decoration; anything empty or not an absolute path is
/// rejected. Kept platform-independent so its tests run
/// everywhere, even though only Linux calls it.
#[cfg(any(target_os = "linux", test))]
fn parse_fc_match(text: &str) -> Option<PathBuf> {
    let path = text.lines().next().unwrap_or("").trim();
    if path.is_empty() || !path.starts_with('/') {
        return None;
    }
    Some(PathBuf::from(path))
}

/// The family half of the fontconfig lookup: the second
/// line names the family (aliases comma separated) the
/// file registers under; the first alias is primary.
#[cfg(any(target_os = "linux", test))]
fn parse_fc_match_family(text: &str) -> Option<String> {
    let family = text.lines().nth(1)?.split(',').next()?.trim();
    (!family.is_empty()).then(|| family.to_owned())
}

/// What to do with the fontconfig `emoji` answer.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
enum FcMatchAction {
    /// A known color family the backend already resolves:
    /// naming it in the fallback list is the whole job, no
    /// file is read.
    AlreadyAvailable(String),
    /// Everything else stays a file candidate, whatever
    /// its name. The candidate loop judges the bytes with
    /// [`has_color_glyph_tables`], so a color face with an
    /// unrecognized name is accepted on its tables and a
    /// generic or monochrome answer is rejected on its
    /// lack of them.
    TryCandidate(PathBuf, Option<String>),
}

/// Decides the fontconfig answer's fate. The name test
/// only earns the no-read shortcut above; failing it
/// never drops the answer before its tables are judged,
/// not even when the backend already resolves the family
/// (an unrecognized name still has to prove it is color
/// before it may be claimed as the device face).
#[cfg(any(target_os = "linux", test))]
fn fc_match_action(
    path: PathBuf,
    family: Option<String>,
    known_families: &[String],
) -> FcMatchAction {
    if let Some(family) = &family {
        if is_color_emoji_family(family)
            && known_families.iter().any(|known| known.eq_ignore_ascii_case(family))
        {
            return FcMatchAction::AlreadyAvailable(family.clone());
        }
    }
    FcMatchAction::TryCandidate(path, family)
}

/// The family a registration added: first name
/// resolvable after `add_fonts` that was not before it
/// (case-insensitive). Names the face with no fontconfig
/// hint; `None` when the diff cannot single one out.
fn newly_registered_family(before: &[String], after: &[String]) -> Option<String> {
    after
        .iter()
        .find(|family| !before.iter().any(|known| known.eq_ignore_ascii_case(family)))
        .cloned()
}

/// True when the bytes carry a font container signature:
/// a TrueType/OpenType face or a TrueType collection.
/// This is only the cheap prefilter. The real parse
/// validation is `add_fonts` itself, which errors on a
/// file with no supported face; a truncated or corrupt
/// file behind a valid signature is rejected there and
/// the next candidate is tried.
fn looks_like_font(bytes: &[u8]) -> bool {
    matches!(bytes.get(0..4), Some([0x00, 0x01, 0x00, 0x00] | b"true" | b"OTTO" | b"ttcf"))
}

/// The byte range `len` long starting `delta` past
/// `offset`, or `None` when that arithmetic overflows.
/// Face offsets come from the file as u32 values, so on
/// a 32-bit target a hostile or corrupt offset near
/// `u32::MAX` makes plain `offset + delta` panic in
/// debug builds and wrap onto unrelated bytes in
/// release builds. Every offset computation in the
/// table parser goes through here (or a `checked_mul`
/// feeding it) so overflow is a plain rejection.
fn checked_range(offset: usize, delta: usize, len: usize) -> Option<std::ops::Range<usize>> {
    let start = offset.checked_add(delta)?;
    Some(start..start.checked_add(len)?)
}

/// True when the bytes carry a color glyph table:
/// CBDT/CBLC (Noto), sbix (Apple), SVG, or COLR with CPAL
/// (Segoe, Twemoji). Monochrome files have none. Only
/// tags are read; painting stays UNVERIFIED (module note).
fn has_color_glyph_tables(bytes: &[u8]) -> bool {
    fn face_has_color(bytes: &[u8], offset: usize) -> bool {
        let Some(count) = checked_range(offset, 4, 2)
            .and_then(|range| bytes.get(range))
            .map(|raw| u16::from_be_bytes([raw[0], raw[1]]) as usize)
        else {
            return false;
        };
        let (mut colr, mut cpal) = (false, false);
        for index in 0..count {
            let Some(delta) = index.checked_mul(16).and_then(|step| 12usize.checked_add(step))
            else {
                return false;
            };
            let Some(tag) = checked_range(offset, delta, 4).and_then(|range| bytes.get(range))
            else {
                return false;
            };
            match tag {
                b"CBDT" | b"CBLC" | b"sbix" | b"SVG " => return true,
                b"COLR" => colr = true,
                b"CPAL" => cpal = true,
                _ => {}
            }
        }
        colr && cpal
    }
    if bytes.get(0..4) != Some(b"ttcf") {
        return face_has_color(bytes, 0);
    }
    // Collection: u32 face count at 8, then face offsets.
    let Some(count) = checked_range(8, 0, 4)
        .and_then(|range| bytes.get(range))
        .map(|raw| u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize)
    else {
        return false;
    };
    (0..count.min(64)).any(|index| {
        let Some(delta) = index.checked_mul(4) else {
            return false;
        };
        checked_range(12, delta, 4)
            .and_then(|range| bytes.get(range))
            .map(|raw| u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize)
            .is_some_and(|offset| face_has_color(bytes, offset))
    })
}

/// The known emoji family the text backend can already
/// resolve, if any. Family names compare case-insensitively
/// because backends do not all report the name table's
/// exact casing.
fn already_available(known_families: &[String]) -> Option<&'static str> {
    EMOJI_FAMILIES
        .iter()
        .copied()
        .find(|family| known_families.iter().any(|known| known.eq_ignore_ascii_case(family)))
}

/// What [`ensure_m_mapped`] did to a font file's cmap.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CmapM {
    /// `m` already maps to a real glyph; bytes untouched.
    AlreadyMapped,
    /// A cmap range below `m` now extends to it.
    Patched,
    /// No in-place extension is safe (a collection, a
    /// truncated table, a format 4 segment addressed
    /// through its glyph array); bytes untouched.
    Unpatchable,
}

/// Big-endian readers for the table parser. Every read
/// is bounds checked: offsets come from the file, and a
/// corrupt candidate is a rejection, never a panic.
#[cfg(any(target_os = "linux", test))]
fn be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let raw = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_be_bytes([raw[0], raw[1]]))
}

#[cfg(any(target_os = "linux", test))]
fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let raw = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

/// The OpenType table checksum: big-endian u32 words,
/// the tail padded with zero bytes.
#[cfg(any(target_os = "linux", test))]
fn table_checksum(bytes: &[u8]) -> u32 {
    let mut sum = 0u32;
    for word in bytes.chunks(4) {
        let mut padded = [0u8; 4];
        padded[..word.len()].copy_from_slice(word);
        sum = sum.wrapping_add(u32::from_be_bytes(padded));
    }
    sum
}

/// Extends the cmap of an in-memory color emoji font so
/// `m` (U+006D) maps to a real glyph, the module note's
/// Linux backend survival rule. The patch is in place
/// and length preserving: the format 12 group (or format
/// 4 delta segment) ending nearest below `m` stretches
/// its end to `m`, provided the glyph that lands on `m`
/// is a real one inside the face's glyph count and no
/// following range starts at or below `m`. Stretching
/// also maps the ASCII codepoints between the old end
/// and `m`; that backend never routes ASCII to a
/// fallback face, and an emoji run carries no ASCII, so
/// the extra mappings paint nothing. The cmap directory
/// checksum and the head checkSumAdjustment are rewritten
/// so the registered copy stays a well-formed font file.
/// A face that already maps `m` (some COLR emoji fonts
/// carry a full ASCII set) and a face with no safe range
/// to stretch are both returned byte for byte.
#[cfg(any(target_os = "linux", test))]
fn ensure_m_mapped(bytes: &mut [u8]) -> CmapM {
    const M: u32 = 0x6d;
    // A collection carries per-face offsets this in-place
    // patch does not rewrite; Linux emoji fonts are
    // single faces, and the macOS collection never takes
    // this path.
    if !matches!(bytes.get(0..4), Some([0x00, 0x01, 0x00, 0x00] | b"true" | b"OTTO")) {
        return CmapM::Unpatchable;
    }
    let Some(table_count) = be_u16(bytes, 4).map(usize::from) else {
        return CmapM::Unpatchable;
    };
    // (directory entry offset, table offset, table length)
    let mut cmap = None;
    let mut head = None;
    let mut num_glyphs = u32::from(u16::MAX);
    for index in 0..table_count {
        let Some(entry) = 12usize.checked_add(index.saturating_mul(16)) else {
            return CmapM::Unpatchable;
        };
        let (Some(tag), Some(offset), Some(length)) = (
            bytes.get(entry..entry + 4),
            be_u32(bytes, entry + 8).map(|value| value as usize),
            be_u32(bytes, entry + 12).map(|value| value as usize),
        ) else {
            return CmapM::Unpatchable;
        };
        if offset.checked_add(length).is_none_or(|end| end > bytes.len()) {
            return CmapM::Unpatchable;
        }
        match tag {
            b"cmap" => cmap = Some((entry, offset, length)),
            b"head" => head = Some(offset),
            b"maxp" => {
                if let Some(count) = be_u16(bytes, offset + 4) {
                    num_glyphs = u32::from(count);
                }
            }
            _ => {}
        }
    }
    let Some((cmap_entry, cmap_offset, cmap_length)) = cmap else {
        return CmapM::Unpatchable;
    };
    let Some(sub_count) = be_u16(bytes, cmap_offset + 2).map(usize::from) else {
        return CmapM::Unpatchable;
    };
    // Unicode subtables only (platform 0, or Windows 3),
    // format 12 ahead of format 4: the wide table is the
    // one a shaper picks for emoji codepoints, so it is
    // the one whose `m` answer counts.
    let mut subtables: Vec<(u16, usize)> = Vec::new();
    for index in 0..sub_count {
        let record = cmap_offset + 4 + index * 8;
        let (Some(platform), Some(sub_offset)) = (
            be_u16(bytes, record),
            be_u32(bytes, record + 4).map(|value| cmap_offset + value as usize),
        ) else {
            return CmapM::Unpatchable;
        };
        if !matches!(platform, 0 | 3) || sub_offset >= cmap_offset + cmap_length {
            continue;
        }
        if let Some(format @ (4 | 12)) = be_u16(bytes, sub_offset) {
            subtables.push((format, sub_offset));
        }
    }
    subtables.sort_by_key(|(format, _)| std::cmp::Reverse(*format));
    if subtables.is_empty() {
        return CmapM::Unpatchable;
    }

    // Already mapped in any unicode subtable: leave the
    // file exactly as the device ships it.
    for &(format, sub) in &subtables {
        let mapped = match format {
            12 => format12_glyph(bytes, sub, M),
            _ => format4_glyph(bytes, sub, M as u16),
        };
        if mapped.is_some_and(|glyph| glyph != 0) {
            return CmapM::AlreadyMapped;
        }
    }

    for &(format, sub) in &subtables {
        let patched = match format {
            12 => patch_format12(bytes, sub, M, num_glyphs),
            _ => patch_format4(bytes, sub, M as u16, num_glyphs),
        };
        if patched {
            // Keep the copy well-formed: the cmap entry
            // checksum, then the whole-font adjustment
            // with its own field zeroed, per spec.
            let cmap_sum = table_checksum(&bytes[cmap_offset..cmap_offset + cmap_length]);
            bytes[cmap_entry + 4..cmap_entry + 8].copy_from_slice(&cmap_sum.to_be_bytes());
            if let Some(head_offset) = head.filter(|offset| offset + 12 <= bytes.len()) {
                bytes[head_offset + 8..head_offset + 12].copy_from_slice(&[0; 4]);
                let adjustment = 0xb1b0_afbau32.wrapping_sub(table_checksum(bytes));
                bytes[head_offset + 8..head_offset + 12]
                    .copy_from_slice(&adjustment.to_be_bytes());
            }
            return CmapM::Patched;
        }
    }
    CmapM::Unpatchable
}

/// The glyph a format 12 subtable maps `codepoint` to,
/// or `None` when the table is truncated.
#[cfg(any(target_os = "linux", test))]
fn format12_glyph(bytes: &[u8], sub: usize, codepoint: u32) -> Option<u32> {
    let groups = be_u32(bytes, sub + 12)? as usize;
    for index in 0..groups {
        let group = sub + 16 + index.checked_mul(12)?;
        let (start, end, glyph) = (
            be_u32(bytes, group)?,
            be_u32(bytes, group + 4)?,
            be_u32(bytes, group + 8)?,
        );
        if (start..=end).contains(&codepoint) {
            return Some(glyph + (codepoint - start));
        }
    }
    Some(0)
}

/// Stretches the format 12 group ending nearest below
/// `m` so its end is `m`. Groups stand sorted, so the
/// candidate is the last group ending below `m` and the
/// next group must start above it.
#[cfg(any(target_os = "linux", test))]
fn patch_format12(bytes: &mut [u8], sub: usize, m: u32, num_glyphs: u32) -> bool {
    let Some(groups) = be_u32(bytes, sub + 12).map(|value| value as usize) else {
        return false;
    };
    for index in 0..groups {
        let group = sub + 16 + index * 12;
        let (Some(start), Some(end), Some(glyph)) = (
            be_u32(bytes, group),
            be_u32(bytes, group + 4),
            be_u32(bytes, group + 8),
        ) else {
            return false;
        };
        if end >= m {
            return false;
        }
        let next_start = if index + 1 < groups {
            match be_u32(bytes, group + 12) {
                Some(next) => next,
                None => return false,
            }
        } else {
            u32::MAX
        };
        if next_start <= m {
            continue;
        }
        // This group is the nearest below `m`; stretch
        // it only when the glyph landing on `m` is real.
        let glyph_at_m = glyph.saturating_add(m - start);
        if glyph_at_m == 0 || glyph_at_m >= num_glyphs {
            return false;
        }
        bytes[group + 4..group + 8].copy_from_slice(&m.to_be_bytes());
        return true;
    }
    false
}

/// The glyph a format 4 subtable maps `codepoint` to,
/// or `None` when the table is truncated.
#[cfg(any(target_os = "linux", test))]
fn format4_glyph(bytes: &[u8], sub: usize, codepoint: u16) -> Option<u32> {
    let segments = (be_u16(bytes, sub + 6)? / 2) as usize;
    let end_codes = sub + 14;
    let start_codes = end_codes + 2 * segments + 2;
    let deltas = start_codes + 2 * segments;
    let range_offsets = deltas + 2 * segments;
    for index in 0..segments {
        let (start, end) = (
            be_u16(bytes, start_codes + 2 * index)?,
            be_u16(bytes, end_codes + 2 * index)?,
        );
        if !(start..=end).contains(&codepoint) {
            continue;
        }
        let delta = be_u16(bytes, deltas + 2 * index)? as i16;
        let range_offset = be_u16(bytes, range_offsets + 2 * index)?;
        if range_offset == 0 {
            return Some(u32::from(codepoint.wrapping_add(delta as u16)));
        }
        let glyph_at = range_offsets
            + 2 * index
            + usize::from(range_offset)
            + 2 * usize::from(codepoint - start);
        return be_u16(bytes, glyph_at).map(u32::from);
    }
    Some(0)
}

/// The format 4 twin of [`patch_format12`]: stretches a
/// delta-addressed segment ending nearest below `m`.
/// A segment addressed through the glyph array cannot
/// stretch in place, because the codepoints past its
/// end would read array entries that belong to the next
/// segment.
#[cfg(any(target_os = "linux", test))]
fn patch_format4(bytes: &mut [u8], sub: usize, m: u16, num_glyphs: u32) -> bool {
    let Some(segments) = be_u16(bytes, sub + 6).map(|value| (value / 2) as usize) else {
        return false;
    };
    let end_codes = sub + 14;
    let start_codes = end_codes + 2 * segments + 2;
    let deltas = start_codes + 2 * segments;
    let range_offsets = deltas + 2 * segments;
    for index in 0..segments {
        let (Some(_start), Some(end)) = (
            be_u16(bytes, start_codes + 2 * index),
            be_u16(bytes, end_codes + 2 * index),
        ) else {
            return false;
        };
        if end >= m {
            return false;
        }
        // The 0xFFFF sentinel segment starts above `m`
        // by construction, so it never blocks the stretch
        // and is never itself the candidate.
        let next_start = if index + 1 < segments {
            match be_u16(bytes, start_codes + 2 * (index + 1)) {
                Some(next) => next,
                None => return false,
            }
        } else {
            u16::MAX
        };
        if next_start <= m {
            continue;
        }
        let (Some(delta), Some(range_offset)) = (
            be_u16(bytes, deltas + 2 * index).map(|value| value as i16),
            be_u16(bytes, range_offsets + 2 * index),
        ) else {
            return false;
        };
        let glyph_at_m = u32::from(m.wrapping_add(delta as u16));
        if range_offset != 0 || glyph_at_m == 0 || glyph_at_m >= num_glyphs {
            return false;
        }
        bytes[end_codes + 2 * index..end_codes + 2 * index + 2]
            .copy_from_slice(&m.to_be_bytes());
        return true;
    }
    false
}

/// Linux registration: read the device file and register
/// the cmap-extended copy, even when the family already
/// resolves, for the module note's backend reason.
/// `None` when no candidate file could be registered,
/// leaving the shared flow below to report the outcome.
#[cfg(target_os = "linux")]
fn register_linux(cx: &App, before: &[String]) -> Option<EmojiFontStatus> {
    let mut candidates: Vec<(PathBuf, Option<String>)> =
        candidate_paths().into_iter().map(|path| (path, None)).collect();
    if let Some((path, family)) = fc_match_emoji() {
        match candidates.iter_mut().find(|(known, _)| known == &path) {
            Some((_, hint)) => *hint = family,
            None => candidates.insert(0, (path, family)),
        }
    }
    for (path, family_hint) in candidates {
        if !path.is_file() {
            continue;
        }
        let mut bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("whatnext: could not read {}: {error}", path.display());
                continue;
            }
        };
        if !looks_like_font(&bytes) || !has_color_glyph_tables(&bytes) {
            continue;
        }
        if ensure_m_mapped(&mut bytes) == CmapM::Unpatchable {
            eprintln!(
                "whatnext: {} carries no m glyph and its cmap cannot be \
                 extended in place; the Linux text backend would drop the \
                 face, so it is not registered",
                path.display()
            );
            continue;
        }
        match cx.text_system().add_fonts(vec![Cow::Owned(bytes)]) {
            Ok(()) => {
                // The family may already stand in `before`
                // (the usual system-installed case), so the
                // diff alone cannot name it; the fontconfig
                // hint and the known families can.
                let family = family_hint
                    .or_else(|| already_available(before).map(str::to_owned))
                    .or_else(|| {
                        newly_registered_family(before, &cx.text_system().all_font_names())
                    });
                match &family {
                    Some(family) => {
                        remember_device_family(family);
                        eprintln!(
                            "whatnext: registered color emoji font {} as {family}",
                            path.display()
                        );
                    }
                    None => eprintln!(
                        "whatnext: registered color emoji font {} under a family \
                         the backend could not name; explicit fallback wiring \
                         will not name it",
                        path.display()
                    ),
                }
                return Some(EmojiFontStatus::Registered(path));
            }
            Err(error) => {
                eprintln!(
                    "whatnext: {} did not parse as a usable font ({error}), \
                     trying the next candidate",
                    path.display()
                );
            }
        }
    }
    None
}

/// Registers the bundled six-reaction subset, the last
/// resort when the device search found no usable color
/// face. The Linux cmap extension applies here exactly
/// as it does to a device file: the subset carries no
/// `m` either, and the backend would drop the face it
/// names. The family is remembered under the name the
/// subset's own name table carries, so the fallback list
/// and the emoji run family name the face that stands.
fn register_bundled_reactions(cx: &App) -> EmojiFontStatus {
    let bytes = BUNDLED_REACTION_EMOJI.to_vec();
    #[cfg(target_os = "linux")]
    let bytes = {
        let mut bytes = bytes;
        if ensure_m_mapped(&mut bytes) == CmapM::Unpatchable {
            eprintln!(
                "whatnext: the bundled reaction emoji subset carries no m glyph \
                 and its cmap cannot be extended in place; the Linux text backend \
                 would drop the face, so it is not registered"
            );
            return EmojiFontStatus::NotFound;
        }
        bytes
    };
    match cx.text_system().add_fonts(vec![Cow::Owned(bytes)]) {
        Ok(()) => {
            remember_device_family("Noto Color Emoji");
            eprintln!(
                "whatnext: no device color emoji font stood; registered the \
                 bundled six-reaction subset as Noto Color Emoji"
            );
            EmojiFontStatus::BundledReactions
        }
        Err(error) => {
            eprintln!(
                "whatnext: the bundled reaction emoji subset did not parse \
                 as a usable font ({error}); emoji keep the platform fallback"
            );
            EmojiFontStatus::NotFound
        }
    }
}

/// Registers the device's color emoji font with GPUI's
/// text system, or reports why there was nothing to
/// register. Call once at startup, before the first window
/// lays out text (see the module note on the layout
/// cache). Synchronous by design and never fatal: every
/// failure is logged and startup continues with the
/// platform fallback.
#[allow(unreachable_code)]
pub fn register(cx: &App) -> EmojiFontStatus {
    let before = cx.text_system().all_font_names();
    #[cfg(target_os = "linux")]
    {
        if let Some(status) = register_linux(cx, &before) {
            return status;
        }
        // The Linux device search already read every
        // candidate file and the fontconfig answer. What
        // stands past it is a family the backend resolves
        // but whose face the `m` rule drops on load, or
        // no face at all: claiming the resolvable family
        // here is the tofu pill, so the bundled subset
        // registers instead of the shared flow below.
        return register_bundled_reactions(cx);
    }
    if let Some(family) = already_available(&before) {
        remember_device_family(family);
        eprintln!(
            "whatnext: color emoji family {family} already resolvable from system \
             fonts; nothing to register"
        );
        return EmojiFontStatus::AlreadyAvailable(family.to_owned());
    }

    // Only the fontconfig answer knows its family name
    // up front; known locations are named by the diff.
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut candidates: Vec<(PathBuf, Option<String>)> =
        candidate_paths().into_iter().map(|path| (path, None)).collect();
    #[cfg(target_os = "linux")]
    if let Some((path, family)) = fc_match_emoji() {
        match fc_match_action(path, family, &before) {
            FcMatchAction::AlreadyAvailable(family) => {
                remember_device_family(&family);
                eprintln!(
                    "whatnext: color emoji family {family} already resolvable \
                     from system fonts; nothing to register"
                );
                return EmojiFontStatus::AlreadyAvailable(family);
            }
            FcMatchAction::TryCandidate(path, family) => {
                // The user's fontconfig choice is tried
                // first, whatever its name, and a duplicate
                // known path keeps its hint. The loop below
                // judges the file by its color glyph tables:
                // that is what accepts an unrecognized color
                // face and rejects a generic or monochrome
                // answer.
                match candidates.iter_mut().find(|(known, _)| known == &path) {
                    Some((_, hint)) => *hint = family,
                    None => candidates.insert(0, (path, family)),
                }
            }
        }
    }

    for (path, family_hint) in candidates {
        if !path.is_file() {
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("whatnext: could not read {}: {error}", path.display());
                continue;
            }
        };
        if !looks_like_font(&bytes) {
            eprintln!(
                "whatnext: {} exists but is not a font file, ignoring it",
                path.display()
            );
            continue;
        }
        if !has_color_glyph_tables(&bytes) {
            eprintln!(
                "whatnext: {} has no color glyph table, not registering it as \
                 the color emoji font",
                path.display()
            );
            continue;
        }
        // The tables proved this face is color. When the
        // backend already resolves its family (the usual
        // case for a system-installed face with a name the
        // shortcut above did not recognize), naming it in
        // the fallback list is the whole job; registering
        // a second copy of a face the backend has is not.
        if let Some(family) = &family_hint {
            if before.iter().any(|known| known.eq_ignore_ascii_case(family)) {
                remember_device_family(family);
                eprintln!(
                    "whatnext: color emoji family {family} already resolvable \
                     from system fonts; nothing to register"
                );
                return EmojiFontStatus::AlreadyAvailable(family.clone());
            }
        }
        match cx.text_system().add_fonts(vec![Cow::Owned(bytes)]) {
            Ok(()) => {
                // Carry the registered family name into
                // the fallback list, or a face outside the
                // known three stays unreachable.
                let family = newly_registered_family(&before, &cx.text_system().all_font_names())
                    .or(family_hint);
                match &family {
                    Some(family) => {
                        remember_device_family(family);
                        eprintln!(
                            "whatnext: registered color emoji font {} as {family}",
                            path.display()
                        );
                    }
                    None => eprintln!(
                        "whatnext: registered color emoji font {} under a family \
                         the backend diff could not name; explicit fallback wiring \
                         will not name it",
                        path.display()
                    ),
                }
                return EmojiFontStatus::Registered(path);
            }
            Err(error) => {
                eprintln!(
                    "whatnext: {} did not parse as a usable font ({error}), \
                     trying the next candidate",
                    path.display()
                );
            }
        }
    }

    register_bundled_reactions(cx)
}

#[cfg(test)]
mod tests {
    use super::{
        already_available, checked_range, emoji_ranges, ensure_m_mapped, fallback_families,
        fc_match_action,
        font_fallbacks, format12_glyph, has_color_glyph_tables, is_color_emoji_family,
        linux_candidate_paths, looks_like_font, macos_candidate_paths, newly_registered_family,
        parse_fc_match, parse_fc_match_family, primary_family_from, table_checksum,
        windows_candidate_paths, CmapM, FcMatchAction, BUNDLED_REACTION_EMOJI, EMOJI_FAMILIES,
    };
    use std::path::{Path, PathBuf};

    #[test]
    fn linux_candidates_cover_distro_layouts_and_user_dir() {
        let paths = linux_candidate_paths(Some(Path::new("/home/example")));
        assert_eq!(
            paths.first(),
            Some(&PathBuf::from("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"))
        );
        assert!(
            paths.contains(&PathBuf::from("/usr/share/fonts/google-noto-emoji/NotoColorEmoji.ttf"))
        );
        // The Fedora COLRv1 package seat, the Arch noto
        // seat and the openSUSE truetype seat stand in
        // the list, so those devices are found by file
        // even where fontconfig does not answer.
        for seat in [
            "/usr/share/fonts/google-noto-emoji-color-fonts/Noto-COLRv1.ttf",
            "/usr/share/fonts/noto/NotoColorEmoji.ttf",
            "/usr/share/fonts/truetype/NotoColorEmoji.ttf",
        ] {
            assert!(paths.contains(&PathBuf::from(seat)), "{seat}");
        }
        assert_eq!(
            paths.last(),
            Some(&PathBuf::from("/home/example/.local/share/fonts/NotoColorEmoji.ttf"))
        );
        // Without a home dir the per-user candidate is
        // absent, not a relative guess.
        let system_only = linux_candidate_paths(None);
        assert_eq!(system_only.len(), paths.len() - 1);
        assert!(system_only.iter().all(|path| path.is_absolute()));
    }

    #[test]
    fn bundled_reaction_subset_is_a_small_color_face_the_backend_keeps() {
        // The last resort behind a fontless device: a
        // real color face (CBDT/CBLC tables, not a
        // monochrome outline), small enough to bundle
        // for six glyphs, and its cmap already maps `m`
        // so the Linux backend keeps the face it names
        // instead of dropping it into tofu.
        assert!(looks_like_font(BUNDLED_REACTION_EMOJI));
        assert!(has_color_glyph_tables(BUNDLED_REACTION_EMOJI));
        assert!(
            BUNDLED_REACTION_EMOJI.len() < 64 * 1024,
            "the subset stays a six-glyph seat, {} bytes",
            BUNDLED_REACTION_EMOJI.len()
        );
        let mut bytes = BUNDLED_REACTION_EMOJI.to_vec();
        assert_eq!(ensure_m_mapped(&mut bytes), CmapM::AlreadyMapped);
    }

    #[test]
    fn windows_and_macos_candidates_are_the_os_emoji_fonts() {
        assert_eq!(windows_candidate_paths(), [PathBuf::from(r"C:\Windows\Fonts\seguiemj.ttf")]);
        assert_eq!(
            macos_candidate_paths(),
            [PathBuf::from("/System/Library/Fonts/Apple Color Emoji.ttc")]
        );
    }

    #[test]
    fn fc_match_output_parsing() {
        assert_eq!(
            parse_fc_match("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf\n"),
            Some(PathBuf::from("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"))
        );
        assert_eq!(parse_fc_match(""), None);
        assert_eq!(parse_fc_match("   \n"), None);
        assert_eq!(parse_fc_match("NotoColorEmoji.ttf"), None);
    }

    #[test]
    fn font_magic_is_recognized() {
        assert!(looks_like_font(&[0x00, 0x01, 0x00, 0x00, 1, 2]));
        assert!(looks_like_font(b"true...."));
        assert!(looks_like_font(b"OTTO...."));
        assert!(looks_like_font(b"ttcf...."));
        assert!(!looks_like_font(b"not a font"));
        assert!(!looks_like_font(&[0x00, 0x01]));
        assert!(!looks_like_font(&[]));
    }

    #[test]
    fn already_available_matches_known_families_only() {
        let known = vec!["DejaVu Sans".to_owned(), "noto color emoji".to_owned()];
        assert_eq!(already_available(&known), Some("Noto Color Emoji"));
        assert_eq!(already_available(&["DejaVu Sans".to_owned()]), None);
        assert_eq!(already_available(&[]), None);
    }

    #[test]
    fn fallback_list_names_the_emoji_families_in_order() {
        assert_eq!(font_fallbacks().fallback_list(), EMOJI_FAMILIES);
    }

    #[test]
    fn emoji_run_family_is_the_fallback_head() {
        // No device face remembered: the platform native
        // entry leads, the same head the fallback list
        // names, so an emoji run and its fallbacks ask
        // one face first.
        assert_eq!(primary_family_from(None), EMOJI_FAMILIES[0]);
        assert_eq!(primary_family_from(Some("  ")), EMOJI_FAMILIES[0]);
        // A validated device face outside the known
        // three leads both, never a known name the
        // device does not carry.
        assert_eq!(primary_family_from(Some("Twemoji")), "Twemoji");
        assert_eq!(primary_family_from(Some("Twemoji")), fallback_families(Some("Twemoji"))[0]);
    }

    #[test]
    fn emoji_ranges_claim_text_clusters_whole() {
        // The typed heart, with and without its selector,
        // the thumbs up and the joy face each stand as
        // one range inside the words around them, the
        // same clusters the reaction pill names.
        let text = "Love it \u{2764}\u{fe0f} and \u{2764} plus \u{1f44d} \u{1f602} done";
        let found: Vec<&str> = emoji_ranges(text).iter().map(|range| &text[range.clone()]).collect();
        assert_eq!(
            found,
            vec!["\u{2764}\u{fe0f}", "\u{2764}", "\u{1f44d}", "\u{1f602}"]
        );
        // Adjacent emoji merge; a ZWJ sequence, a flag
        // pair, a keycap and a skin tone never split.
        let clusters = "\u{1f469}\u{1f3fb}\u{200d}\u{2764}\u{fe0f}\u{200d}\u{1f468}\u{1f3ff} \
                        \u{1f1ee}\u{1f1e9} 1\u{fe0f}\u{20e3} \u{1f44d}\u{1f3fd}";
        let found: Vec<&str> =
            emoji_ranges(clusters).iter().map(|range| &clusters[range.clone()]).collect();
        assert_eq!(found.len(), 4, "{found:?}");
        assert_eq!(found[1], "\u{1f1ee}\u{1f1e9}");
        assert_eq!(found[2], "1\u{fe0f}\u{20e3}");
    }

    #[test]
    fn emoji_ranges_leave_plain_text_alone() {
        assert!(emoji_ranges("See you at seven, room 101").is_empty());
        assert!(emoji_ranges("").is_empty());
        // The bare copyright sign stays text; the
        // selector form is the emoji.
        assert!(emoji_ranges("\u{00a9} 2026").is_empty());
        assert_eq!(emoji_ranges("\u{00a9}\u{fe0f}").len(), 1);
        // The text presentation selector asks for the
        // monochrome form and is honoured.
        assert!(emoji_ranges("\u{2764}\u{fe0e}").is_empty());
    }

    #[test]
    fn fc_match_family_parsing() {
        let text = "/usr/share/fonts/twemoji/Twemoji.ttf\nTwemoji,twemoji\n";
        assert_eq!(
            parse_fc_match(text),
            Some(PathBuf::from("/usr/share/fonts/twemoji/Twemoji.ttf"))
        );
        assert_eq!(parse_fc_match_family(text), Some("Twemoji".to_owned()));
        assert_eq!(parse_fc_match_family("/usr/share/fonts/x.ttf\n"), None);
        assert_eq!(parse_fc_match_family("/usr/share/fonts/x.ttf"), None);
        assert_eq!(parse_fc_match_family(""), None);
    }

    #[test]
    fn newly_registered_family_is_the_backend_diff() {
        let before = vec!["DejaVu Sans".to_owned()];
        let after = vec!["DejaVu Sans".to_owned(), "Twemoji".to_owned()];
        assert_eq!(newly_registered_family(&before, &after), Some("Twemoji".to_owned()));
        let recased = vec!["dejavu sans".to_owned()];
        assert_eq!(newly_registered_family(&before, &recased), None);
        assert_eq!(newly_registered_family(&before, &before), None);
        assert_eq!(newly_registered_family(&[], &[]), None);
    }

    #[test]
    fn device_family_leads_the_fallback_list_once() {
        // Order after the device face is platform native
        // first, so assert membership, not a fixed tail.
        let twemoji = fallback_families(Some("Twemoji"));
        assert_eq!(twemoji[0], "Twemoji");
        assert_eq!(twemoji.len(), EMOJI_FAMILIES.len() + 1);
        let segoe = fallback_families(Some("Segoe UI Emoji"));
        assert_eq!(segoe[0], "Segoe UI Emoji");
        assert_eq!(segoe.len(), EMOJI_FAMILIES.len());
        assert_eq!(fallback_families(None), EMOJI_FAMILIES);
        assert_eq!(fallback_families(Some("  ")), EMOJI_FAMILIES);
    }

    /// A minimal face carrying only the given table tags,
    /// enough for the table judge.
    fn face_with_tags(tags: &[&[u8; 4]]) -> Vec<u8> {
        let mut bytes = vec![0, 1, 0, 0];
        bytes.extend_from_slice(&(tags.len() as u16).to_be_bytes());
        bytes.extend_from_slice(&[0; 6]);
        for tag in tags {
            bytes.extend_from_slice(*tag);
            bytes.extend_from_slice(&[0; 12]);
        }
        bytes
    }

    #[test]
    fn color_glyph_tables_are_detected_from_table_tags() {
        assert!(has_color_glyph_tables(&face_with_tags(&[b"glyf", b"CBDT"])));
        assert!(has_color_glyph_tables(&face_with_tags(&[b"COLR", b"CPAL"])));
        assert!(has_color_glyph_tables(&face_with_tags(&[b"sbix"])));
        // Monochrome outline and palette-less COLR are
        // not color support; truncation never panics.
        assert!(!has_color_glyph_tables(&face_with_tags(&[b"glyf", b"cmap"])));
        assert!(!has_color_glyph_tables(&face_with_tags(&[b"COLR"])));
        assert!(!has_color_glyph_tables(&face_with_tags(&[b"CBDT"])[..14]));
        assert!(!has_color_glyph_tables(&[]));
        // A collection is judged by its faces.
        let mut collection = b"ttcf".to_vec();
        collection.extend_from_slice(&[0; 4]);
        collection.extend_from_slice(&1u32.to_be_bytes());
        collection.extend_from_slice(&16u32.to_be_bytes());
        collection.extend_from_slice(&face_with_tags(&[b"sbix"]));
        assert!(has_color_glyph_tables(&collection));
    }

    #[test]
    fn collection_passes_when_a_later_face_has_color_tables() {
        // The first face offset is hostile, at the u32
        // ceiling, and must reject that face alone. The
        // second face is valid and carries a color table,
        // so the collection as a whole still passes: faces
        // are judged with `any`, not by the first entry.
        let mut collection = b"ttcf".to_vec();
        collection.extend_from_slice(&[0; 4]);
        collection.extend_from_slice(&2u32.to_be_bytes());
        collection.extend_from_slice(&u32::MAX.to_be_bytes());
        // Header is 12 bytes plus two 4 byte face offsets.
        collection.extend_from_slice(&20u32.to_be_bytes());
        collection.extend_from_slice(&face_with_tags(&[b"sbix"]));
        assert!(has_color_glyph_tables(&collection));
    }

    #[test]
    fn checked_range_rejects_overflowing_offsets() {
        // The exact boundary stays usable, one step past
        // it is a rejection instead of a wrap onto low
        // bytes. On a 32-bit target `usize::MAX` is the
        // u32 face offset a corrupt collection can carry.
        assert_eq!(checked_range(12, 4, 4), Some(16..20));
        assert_eq!(checked_range(usize::MAX - 8, 4, 4), Some(usize::MAX - 4..usize::MAX));
        assert_eq!(checked_range(usize::MAX - 7, 4, 4), None);
        assert_eq!(checked_range(usize::MAX, 4, 2), None);
        assert_eq!(checked_range(usize::MAX, 0, 4), None);
        assert_eq!(checked_range(0, usize::MAX, 4), None);
    }

    #[test]
    fn truncated_and_overflowing_table_offsets_are_rejected() {
        // Table count field itself cut short.
        assert!(!has_color_glyph_tables(&face_with_tags(&[b"CBDT"])[..5]));
        // Count promises a second record the bytes do
        // not carry, even though the first is COLR.
        let mut overpromised = face_with_tags(&[b"COLR"]);
        overpromised[4..6].copy_from_slice(&2u16.to_be_bytes());
        assert!(!has_color_glyph_tables(&overpromised));
        // Second record tag cut in half: CPAL never
        // completes, so COLR alone does not pass.
        let pair = face_with_tags(&[b"COLR", b"CPAL"]);
        assert!(!has_color_glyph_tables(&pair[..30]));
        assert!(has_color_glyph_tables(&pair));
        // Collection header cut before the face count
        // and before the first face offset completes.
        let mut collection = b"ttcf".to_vec();
        collection.extend_from_slice(&[0; 4]);
        collection.extend_from_slice(&1u32.to_be_bytes());
        assert!(!has_color_glyph_tables(&collection));
        collection.extend_from_slice(&[0, 0]);
        assert!(!has_color_glyph_tables(&collection));
        // A face offset at the u32 ceiling must reject
        // cleanly, never wrap back onto the header bytes
        // (which would read as a table count) and never
        // panic, on 32-bit and 64-bit targets alike.
        let mut hostile = b"ttcf".to_vec();
        hostile.extend_from_slice(&[0; 4]);
        hostile.extend_from_slice(&1u32.to_be_bytes());
        hostile.extend_from_slice(&u32::MAX.to_be_bytes());
        hostile.extend_from_slice(&face_with_tags(&[b"CBDT"]));
        assert!(!has_color_glyph_tables(&hostile));
        // Same for an offset landing inside the file but
        // too close to its end for a table count.
        let mut tail = b"ttcf".to_vec();
        tail.extend_from_slice(&[0; 4]);
        tail.extend_from_slice(&1u32.to_be_bytes());
        tail.extend_from_slice(&18u32.to_be_bytes());
        tail.extend_from_slice(&[0; 6]);
        assert!(!has_color_glyph_tables(&tail));
    }

    #[test]
    fn foreign_named_color_font_is_accepted_and_monochrome_is_rejected() {
        // Color faces whose names match no known pattern.
        // The name test fails them, so they earn no
        // shortcut, not even when the backend already
        // resolves them: the file stays a candidate and
        // its color tables accept it, after which the
        // family leads the fallback list unfiltered.
        for family in ["Fluent Emoji Flat", "EmojiOne COLR"] {
            assert!(!is_color_emoji_family(family), "{family}");
            let path = PathBuf::from("/usr/share/fonts/emoji/foreign.ttf");
            let known = vec![family.to_owned()];
            assert_eq!(
                fc_match_action(path.clone(), Some(family.to_owned()), &known),
                FcMatchAction::TryCandidate(path, Some(family.to_owned())),
                "{family}"
            );
            let bytes = face_with_tags(&[b"COLR", b"CPAL"]);
            assert!(has_color_glyph_tables(&bytes), "{family}");
            assert_eq!(fallback_families(Some(family))[0], family, "{family}");
        }
        // Generic and monochrome answers take the same
        // candidate path and are rejected by their tables,
        // so they are never remembered as the device face.
        for family in ["DejaVu Sans", "Noto Emoji", "Symbola"] {
            let path = PathBuf::from("/usr/share/fonts/generic.ttf");
            let known = vec![family.to_owned()];
            assert_eq!(
                fc_match_action(path.clone(), Some(family.to_owned()), &known),
                FcMatchAction::TryCandidate(path, Some(family.to_owned())),
                "{family}"
            );
            assert!(!has_color_glyph_tables(&face_with_tags(&[b"glyf", b"cmap"])), "{family}");
        }
        // The shortcut still works for a known color name
        // the backend already resolves.
        assert_eq!(
            fc_match_action(
                PathBuf::from("/usr/share/fonts/twemoji/Twemoji.ttf"),
                Some("Twemoji".to_owned()),
                &["Twemoji".to_owned()],
            ),
            FcMatchAction::AlreadyAvailable("Twemoji".to_owned())
        );
    }

    /// A minimal single-face font carrying the given cmap
    /// subtable, a head table and a maxp glyph count, so
    /// the cmap patch judges real directory arithmetic.
    fn font_with_cmap(subtable: &[u8], num_glyphs: u16) -> Vec<u8> {
        let mut cmap = Vec::new();
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&1u16.to_be_bytes());
        cmap.extend_from_slice(&3u16.to_be_bytes());
        cmap.extend_from_slice(&10u16.to_be_bytes());
        cmap.extend_from_slice(&12u32.to_be_bytes());
        cmap.extend_from_slice(subtable);
        let head = vec![0u8; 54];
        let mut maxp = vec![0u8; 6];
        maxp[4..6].copy_from_slice(&num_glyphs.to_be_bytes());
        let tables: [(&[u8; 4], &[u8]); 3] =
            [(b"cmap", &cmap), (b"head", &head), (b"maxp", &maxp)];
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[0, 1, 0, 0]);
        bytes.extend_from_slice(&(tables.len() as u16).to_be_bytes());
        bytes.extend_from_slice(&[0; 6]);
        let mut offset = 12 + tables.len() * 16;
        for (tag, table) in &tables {
            bytes.extend_from_slice(*tag);
            bytes.extend_from_slice(&table_checksum(table).to_be_bytes());
            bytes.extend_from_slice(&(offset as u32).to_be_bytes());
            bytes.extend_from_slice(&(table.len() as u32).to_be_bytes());
            offset += table.len();
            offset = offset.div_ceil(4) * 4;
        }
        for (_, table) in &tables {
            bytes.extend_from_slice(table);
            while bytes.len() % 4 != 0 {
                bytes.push(0);
            }
        }
        bytes
    }

    fn format12_subtable(groups: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut sub = Vec::new();
        sub.extend_from_slice(&12u16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        sub.extend_from_slice(&((16 + groups.len() * 12) as u32).to_be_bytes());
        sub.extend_from_slice(&0u32.to_be_bytes());
        sub.extend_from_slice(&(groups.len() as u32).to_be_bytes());
        for (start, end, glyph) in groups {
            sub.extend_from_slice(&start.to_be_bytes());
            sub.extend_from_slice(&end.to_be_bytes());
            sub.extend_from_slice(&glyph.to_be_bytes());
        }
        sub
    }

    #[test]
    fn cmap_patch_stretches_the_digit_group_to_m() {
        // The Noto Color Emoji shape: space, digits and
        // the copyright sign below the emoji ranges, and
        // no m anywhere. The digit group stretches to m,
        // the groups above it keep their glyphs, and the
        // whole-font checksum invariant holds again.
        let groups = [(0x20, 0x20, 3), (0x30, 0x39, 6), (0xa9, 0xa9, 16), (0x1f600, 0x1f64f, 100)];
        let mut bytes = font_with_cmap(&format12_subtable(&groups), 1482);
        let cmap_at = 12 + 3 * 16;
        let sub = cmap_at + 12;
        assert_eq!(format12_glyph(&bytes, sub, 0x6d), Some(0));
        assert_eq!(ensure_m_mapped(&mut bytes), CmapM::Patched);
        assert_eq!(format12_glyph(&bytes, sub, 0x6d), Some(6 + (0x6d - 0x30)));
        assert_eq!(format12_glyph(&bytes, sub, 0x35), Some(11));
        assert_eq!(format12_glyph(&bytes, sub, 0xa9), Some(16));
        assert_eq!(format12_glyph(&bytes, sub, 0x1f600), Some(100));
        assert_eq!(table_checksum(&bytes), 0xb1b0_afba);
    }

    #[test]
    fn cmap_patch_leaves_a_face_that_already_maps_m() {
        let groups = [(0x61, 0x7a, 10), (0x1f600, 0x1f64f, 100)];
        let mut bytes = font_with_cmap(&format12_subtable(&groups), 500);
        let before = bytes.clone();
        assert_eq!(ensure_m_mapped(&mut bytes), CmapM::AlreadyMapped);
        assert_eq!(bytes, before);
    }

    #[test]
    fn cmap_patch_refuses_unsafe_shapes() {
        // A collection is never rewritten in place.
        let mut collection = b"ttcf".to_vec();
        collection.extend_from_slice(&[0; 32]);
        assert_eq!(ensure_m_mapped(&mut collection), CmapM::Unpatchable);
        // Truncation and garbage reject without panicking.
        assert_eq!(ensure_m_mapped(&mut []), CmapM::Unpatchable);
        assert_eq!(ensure_m_mapped(&mut [0, 1, 0, 0, 0, 1]), CmapM::Unpatchable);
        // The glyph landing on m would leave the face:
        // the digit group stretches past the glyph count.
        let groups = [(0x30, 0x39, 6), (0xa9, 0xa9, 16)];
        let mut bytes = font_with_cmap(&format12_subtable(&groups), 20);
        let before = bytes.clone();
        assert_eq!(ensure_m_mapped(&mut bytes), CmapM::Unpatchable);
        assert_eq!(bytes, before);
    }

    #[test]
    fn cmap_patch_stretches_a_format4_delta_segment() {
        // Segments: digits by delta, the copyright sign
        // by delta, the sentinel. The digit segment
        // stretches to m; its delta lands m on a real
        // glyph and the segment above keeps its seat.
        let mut sub = Vec::new();
        sub.extend_from_slice(&4u16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        sub.extend_from_slice(&6u16.to_be_bytes());
        sub.extend_from_slice(&[0; 6]);
        for end in [0x39u16, 0xa9, 0xffff] {
            sub.extend_from_slice(&end.to_be_bytes());
        }
        sub.extend_from_slice(&0u16.to_be_bytes());
        for start in [0x30u16, 0xa9, 0xffff] {
            sub.extend_from_slice(&start.to_be_bytes());
        }
        // Digits land on glyph 6 at 0x30; the sign on 16.
        for delta in [-42i16, 16 - 0xa9, 1] {
            sub.extend_from_slice(&delta.to_be_bytes());
        }
        for range_offset in [0u16, 0, 0] {
            sub.extend_from_slice(&range_offset.to_be_bytes());
        }
        let mut bytes = font_with_cmap(&sub, 500);
        assert_eq!(ensure_m_mapped(&mut bytes), CmapM::Patched);
        // The first endCode now reads m.
        let end_codes = 12 + 3 * 16 + 12 + 14;
        assert_eq!(&bytes[end_codes..end_codes + 2], &0x6du16.to_be_bytes());
        assert_eq!(table_checksum(&bytes), 0xb1b0_afba);

        // The same segment addressed through the glyph
        // array cannot stretch in place.
        let mut array_sub = sub.clone();
        let range_offsets = 14 + 6 + 2 + 6 + 6;
        array_sub[range_offsets..range_offsets + 2].copy_from_slice(&2u16.to_be_bytes());
        let mut bytes = font_with_cmap(&array_sub, 500);
        assert_eq!(ensure_m_mapped(&mut bytes), CmapM::Unpatchable);
    }
}
