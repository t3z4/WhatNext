//! Discovery and registration of the device's own color
//! emoji font for the GPUI shell.
//!
//! Emoji are content, and every platform already ships a
//! color emoji typeface the user expects to see: Noto Color
//! Emoji on Linux, Segoe UI Emoji on Windows, Apple Color
//! Emoji on macOS. Nothing is bundled. This module looks
//! that font up on THIS device (the same candidate locations
//! and fontconfig lookup the egui shell uses in
//! `crates/ui-kit/src/emoji_font.rs`, rewritten here so the
//! GPUI crate does not depend on the egui ui-kit) and
//! registers it with GPUI's text system. When no usable
//! color emoji font exists, startup continues exactly as
//! before and emoji keep whatever fallback the platform
//! text backend supplies; that outcome is logged, never
//! fatal and never dressed up as color support.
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
//!   native platforms includes system fonts. So when the
//!   device emoji family is already resolvable, this module
//!   registers nothing and says so instead of reading a
//!   10-24 MB file to duplicate a face the backend has.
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
//! UNVERIFIED: that shaped emoji clusters actually paint
//! in color. That needs a real window on a device with a
//! color emoji font; registration, family resolution and
//! the fallback list are as far as this lane can prove
//! without pixels.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gpui::{App, FontFallbacks};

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
}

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

/// Registers the device's color emoji font with GPUI's
/// text system, or reports why there was nothing to
/// register. Call once at startup, before the first window
/// lays out text (see the module note on the layout
/// cache). Synchronous by design and never fatal: every
/// failure is logged and startup continues with the
/// platform fallback.
pub fn register(cx: &App) -> EmojiFontStatus {
    let before = cx.text_system().all_font_names();
    if let Some(family) = already_available(&before) {
        remember_device_family(family);
        eprintln!(
            "whatnext-gpui: color emoji family {family} already resolvable from system \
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
                    "whatnext-gpui: color emoji family {family} already resolvable \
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
                eprintln!("whatnext-gpui: could not read {}: {error}", path.display());
                continue;
            }
        };
        if !looks_like_font(&bytes) {
            eprintln!(
                "whatnext-gpui: {} exists but is not a font file, ignoring it",
                path.display()
            );
            continue;
        }
        if !has_color_glyph_tables(&bytes) {
            eprintln!(
                "whatnext-gpui: {} has no color glyph table, not registering it as \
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
                    "whatnext-gpui: color emoji family {family} already resolvable \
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
                            "whatnext-gpui: registered color emoji font {} as {family}",
                            path.display()
                        );
                    }
                    None => eprintln!(
                        "whatnext-gpui: registered color emoji font {} under a family \
                         the backend diff could not name; explicit fallback wiring \
                         will not name it",
                        path.display()
                    ),
                }
                return EmojiFontStatus::Registered(path);
            }
            Err(error) => {
                eprintln!(
                    "whatnext-gpui: {} did not parse as a usable font ({error}), \
                     trying the next candidate",
                    path.display()
                );
            }
        }
    }

    eprintln!(
        "whatnext-gpui: no color emoji font found on this device; emoji keep the \
         platform text fallback"
    );
    EmojiFontStatus::NotFound
}

#[cfg(test)]
mod tests {
    use super::{
        already_available, checked_range, fallback_families, fc_match_action, font_fallbacks,
        has_color_glyph_tables, is_color_emoji_family, linux_candidate_paths, looks_like_font,
        macos_candidate_paths, newly_registered_family, parse_fc_match, parse_fc_match_family,
        primary_family_from, windows_candidate_paths, FcMatchAction, EMOJI_FAMILIES,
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
}
