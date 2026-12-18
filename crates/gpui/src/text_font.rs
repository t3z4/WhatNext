//! Registration of the bundled text faces for the GPUI
//! shell: Roboto at the four weights the interface asks
//! for, plus the Arabic and Hebrew fallback faces behind
//! it.
//!
//! The shell root used to name the generic `sans-serif`
//! family and nothing registered a text face, so every
//! weight token resolved against whatever single face the
//! device or the headless capture box happened to supply
//! for the generic. The mobile home title asks for
//! `FontWeight::BOLD` at 24 pt and the capture painted it
//! thin: the generic behind that box carries no bold
//! face, and a weight request against a one-face family
//! can only return that face. Medium and semibold stood
//! on the same ground everywhere else.
//!
//! The faces are the egui shell's own bundled subsets,
//! read from `crates/ui-kit/assets/fonts` at compile time
//! exactly as the photo editor composite already reads
//! Roboto Bold, so the binary carries no second copy of
//! the font files in the tree and both shells paint the
//! same typeface WhatsApp ships on Android. Roboto, not
//! the Inter subsets beside it, for a name-table reason
//! measured on the files: Inter Medium and SemiBold name
//! themselves as their own legacy families (`Inter
//! Medium`, `Inter SemiBold`) with no typographic family
//! (name ID 16), so a run asking family `Inter` at weight
//! 500 or 600 never reaches them and the nearest-face
//! rule answers Regular or Bold instead. Roboto Medium
//! and SemiBold carry typographic family `Roboto`, which
//! is the family fontdb and the Parley backend group by,
//! and their OS/2 weight classes read 500 and 600 beside
//! Regular at 400 and Bold at 700, so one family name
//! plus a weight token selects a real face at every step
//! the interface uses. The Roboto subset also covers
//! Latin Extended, Greek and Cyrillic where the Inter
//! subset stops at basic Latin, and no glyph stands in
//! Inter that Roboto lacks, so Inter registers nothing
//! here.
//!
//! Arabic and Hebrew register with it because the Roboto
//! subset carries neither script and the generic it
//! replaces did: dropping to a Latin subset without them
//! would tofu names and messages the egui shell paints
//! from these same Noto subsets. They register unnamed,
//! though. Neither face maps `m`, and the Linux text
//! backend drops a face with no `m` glyph when its
//! family is loaded by name, the trap `emoji_font`
//! documents for the color emoji face, so naming them in
//! the explicit fallback list would delete the very
//! faces it named. Registered and unnamed, they stay in
//! the font database where the backend's own shaping
//! fallback finds them by glyph coverage, the same way
//! it finds the color emoji face for a cluster the text
//! face lacks. The explicit fallback list therefore
//! stays the emoji list, byte for byte, and this module
//! changes nothing about how emoji resolve.
//!
//! Registration is synchronous before the first window
//! lays out text, in `main.rs` for the real window and
//! in the headless capture driver for its hidden
//! windows, for the layout-cache reason `emoji_font`
//! states. The bundled faces register whether or not the
//! device already resolves a Roboto: the capture box
//! carries no system Roboto and must shape the same
//! weights the window does, and a device Roboto standing
//! beside the bundled faces is the same family at the
//! same weight steps either way. Failure is logged,
//! never fatal: startup continues on the platform
//! fallback, exactly the pre-lane behaviour, and the log
//! says so instead of dressing it up as weighted text.
//!
//! No bundled Roboto italic face stands in ui-kit, so
//! italic runs keep whatever synthesis or fallback the
//! platform backend supplies; that outcome is
//! UNVERIFIED, as is every paint claim in this module
//! until a capture on a worker box shows the mobile
//! title bold and the medium and semibold steps beside
//! it.

use std::borrow::Cow;

use gpui::App;

/// The one text family every root names. The name is the
/// typographic family inside the bundled files, not a
/// file name: `add_fonts` registers by name table, and
/// the tests below pin that table against this constant
/// so a future subset swap cannot silently split the
/// weights into separate families again.
pub const TEXT_FAMILY: &str = "Roboto";

/// One bundled face: the family its name table groups it
/// under, its OS/2 weight class, and its bytes. The
/// family and weight restate the file's own metadata so
/// the registration log can name what it registered; the
/// tests read the metadata back out of the bytes and pin
/// the two against each other.
struct BundledFace {
    family: &'static str,
    weight: u16,
    bytes: &'static [u8],
}

/// The primary faces, one per weight step the interface
/// asks for: regular, medium, semibold, bold.
const TEXT_FACES: &[BundledFace] = &[
    BundledFace {
        family: TEXT_FAMILY,
        weight: 400,
        bytes: include_bytes!("../../ui-kit/assets/fonts/roboto-Regular.ttf"),
    },
    BundledFace {
        family: TEXT_FAMILY,
        weight: 500,
        bytes: include_bytes!("../../ui-kit/assets/fonts/roboto-Medium.ttf"),
    },
    BundledFace {
        family: TEXT_FAMILY,
        weight: 600,
        bytes: include_bytes!("../../ui-kit/assets/fonts/roboto-SemiBold.ttf"),
    },
    BundledFace {
        family: TEXT_FAMILY,
        weight: 700,
        bytes: include_bytes!("../../ui-kit/assets/fonts/roboto-Bold.ttf"),
    },
];

/// The script fallback faces behind Roboto, regular and
/// bold per script, the egui chain's tail. The Hebrew
/// family reads `Noto Sans Hebrew Thin` in its name
/// table at both weights; that is the subset's own
/// grouping name, and the weight classes still read 400
/// and 700 inside it. These register unnamed (module
/// note), so the family strings here serve the log and
/// the metadata pin, never a fallback list.
const SCRIPT_FACES: &[BundledFace] = &[
    BundledFace {
        family: "Noto Sans Arabic",
        weight: 400,
        bytes: include_bytes!("../../ui-kit/assets/fonts/noto-arabic-Regular.ttf"),
    },
    BundledFace {
        family: "Noto Sans Arabic",
        weight: 700,
        bytes: include_bytes!("../../ui-kit/assets/fonts/noto-arabic-Bold.ttf"),
    },
    BundledFace {
        family: "Noto Sans Hebrew Thin",
        weight: 400,
        bytes: include_bytes!("../../ui-kit/assets/fonts/noto-hebrew-Regular.ttf"),
    },
    BundledFace {
        family: "Noto Sans Hebrew Thin",
        weight: 700,
        bytes: include_bytes!("../../ui-kit/assets/fonts/noto-hebrew-Bold.ttf"),
    },
];

/// What [`register`] managed, for the caller's log.
/// Every variant is a normal startup outcome; none of
/// them stops the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFontStatus {
    /// The text faces and the script faces registered.
    Registered,
    /// The text faces registered; the script faces did
    /// not, so Arabic and Hebrew keep the platform
    /// fallback.
    TextOnly,
    /// Nothing registered; text keeps the platform
    /// fallback at whatever weights it supplies.
    Failed,
}

/// Registers one group of faces in a single `add_fonts`
/// call, so the group lands whole or not at all, and
/// logs the outcome with the faces named.
fn register_group(cx: &App, label: &str, faces: &[BundledFace]) -> bool {
    let fonts: Vec<Cow<'static, [u8]>> =
        faces.iter().map(|face| Cow::Borrowed(face.bytes)).collect();
    match cx.text_system().add_fonts(fonts) {
        Ok(()) => {
            let named: Vec<String> = faces
                .iter()
                .map(|face| format!("{} {}", face.family, face.weight))
                .collect();
            eprintln!(
                "whatnext-gpui: registered bundled {label} faces ({})",
                named.join(", ")
            );
            true
        }
        Err(error) => {
            eprintln!(
                "whatnext-gpui: bundled {label} faces did not register ({error}); \
                 text keeps the platform fallback"
            );
            false
        }
    }
}

/// Registers the bundled text and script faces with
/// GPUI's text system. Call once at startup, before the
/// first window lays out text (see the module note on
/// the layout cache). The two groups register in
/// separate calls so a script face a backend rejects
/// cannot take the weighted text faces down with it.
/// Synchronous by design and never fatal.
pub fn register(cx: &App) -> TextFontStatus {
    let text = register_group(cx, "text", TEXT_FACES);
    let script = register_group(cx, "script", SCRIPT_FACES);
    match (text, script) {
        (true, true) => TextFontStatus::Registered,
        (true, false) => TextFontStatus::TextOnly,
        _ => TextFontStatus::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::{BundledFace, SCRIPT_FACES, TEXT_FACES, TEXT_FAMILY};

    /// The table directory entry for `tag`: its offset
    /// and length, read the way a font parser reads the
    /// offset table. Bounds checked throughout; a
    /// malformed face answers `None`, never a panic.
    fn table(bytes: &[u8], tag: &[u8; 4]) -> Option<(usize, usize)> {
        let count = usize::from(u16::from_be_bytes([*bytes.get(4)?, *bytes.get(5)?]));
        (0..count).find_map(|index| {
            let record = 12 + index * 16;
            if bytes.get(record..record + 4)? != tag.as_slice() {
                return None;
            }
            let offset = u32::from_be_bytes([
                *bytes.get(record + 8)?,
                *bytes.get(record + 9)?,
                *bytes.get(record + 10)?,
                *bytes.get(record + 11)?,
            ]);
            let length = u32::from_be_bytes([
                *bytes.get(record + 12)?,
                *bytes.get(record + 13)?,
                *bytes.get(record + 14)?,
                *bytes.get(record + 15)?,
            ]);
            Some((usize::try_from(offset).ok()?, usize::try_from(length).ok()?))
        })
    }

    /// One name-table string by ID, preferring the
    /// Windows Unicode record the backends read.
    fn name_id(bytes: &[u8], wanted: u16) -> Option<String> {
        let (offset, _) = table(bytes, b"name")?;
        let count = usize::from(u16::from_be_bytes([
            *bytes.get(offset + 2)?,
            *bytes.get(offset + 3)?,
        ]));
        let storage = offset
            + usize::from(u16::from_be_bytes([
                *bytes.get(offset + 4)?,
                *bytes.get(offset + 5)?,
            ]));
        let mut found = None;
        for index in 0..count {
            let record = offset + 6 + index * 12;
            let field = |at: usize| -> Option<u16> {
                Some(u16::from_be_bytes([
                    *bytes.get(record + at)?,
                    *bytes.get(record + at + 1)?,
                ]))
            };
            if field(6)? != wanted {
                continue;
            }
            let length = usize::from(field(8)?);
            let start = storage + usize::from(field(10)?);
            let raw = bytes.get(start..start + length)?;
            // Platform 3 records are UTF-16BE; anything
            // else here would be a Macintosh record,
            // which these subsets do not carry for the
            // IDs read below.
            if field(0)? != 3 {
                continue;
            }
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            found = String::from_utf16(&units).ok();
        }
        found
    }

    /// The family a backend groups the face under: the
    /// typographic family (name ID 16) when the file
    /// carries one, else the legacy family (name ID 1).
    /// This grouping is the whole lane: a face whose
    /// grouped family is not the named family is a face
    /// no weight token can reach.
    fn grouped_family(bytes: &[u8]) -> Option<String> {
        name_id(bytes, 16).or_else(|| name_id(bytes, 1))
    }

    /// The OS/2 weight class the backend matches weight
    /// tokens against.
    fn weight_class(bytes: &[u8]) -> Option<u16> {
        let (offset, _) = table(bytes, b"OS/2")?;
        Some(u16::from_be_bytes([
            *bytes.get(offset + 4)?,
            *bytes.get(offset + 5)?,
        ]))
    }

    fn assert_face(face: &BundledFace) {
        assert_eq!(
            grouped_family(face.bytes).as_deref(),
            Some(face.family),
            "grouped family for {} {}",
            face.family,
            face.weight
        );
        assert_eq!(
            weight_class(face.bytes),
            Some(face.weight),
            "weight class for {} {}",
            face.family,
            face.weight
        );
    }

    #[test]
    fn text_faces_group_under_one_family_at_four_weights() {
        // The four steps the interface asks for, in
        // order, every one reachable by naming the one
        // family at that weight.
        let weights: Vec<u16> = TEXT_FACES.iter().map(|face| face.weight).collect();
        assert_eq!(weights, [400, 500, 600, 700]);
        for face in TEXT_FACES {
            assert_eq!(face.family, TEXT_FAMILY);
            assert_face(face);
        }
    }

    #[test]
    fn script_faces_group_at_regular_and_bold() {
        let families: Vec<(&str, u16)> = SCRIPT_FACES
            .iter()
            .map(|face| (face.family, face.weight))
            .collect();
        assert_eq!(
            families,
            [
                ("Noto Sans Arabic", 400),
                ("Noto Sans Arabic", 700),
                ("Noto Sans Hebrew Thin", 400),
                ("Noto Sans Hebrew Thin", 700),
            ]
        );
        for face in SCRIPT_FACES {
            assert_face(face);
        }
    }
}
