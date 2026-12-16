//! The app-wide bound on GPUI's image asset cache.
//!
//! Encoded-byte and file-path image sources decode through
//! GPUI's asset system (`loading_assets` in gpui-ce 0.2.2),
//! which caches one decoded `RenderImage` per distinct
//! image for the whole session and never evicts: the atlas
//! lane (batch 25) bounded replaced video frames, which
//! bypass that cache, and left this one open. The egui
//! shell caps the same surfaces by least-recently-used
//! entry counts (`crates/app/src/extras.rs`:
//! `MAX_MEDIA_TEXTURES` 128, `MAX_AVATAR_TEXTURES` 256,
//! `MAX_STICKER_TEXTURES` 256), and this module ports
//! those caps exactly. The egui decoded-byte budgets do
//! not port: GPUI exposes no decoded size before a decode
//! finishes, so the entry caps are the bound here. What
//! does bound before a decode starts is the hand-off:
//! byte and file-path sources alike stand inside the
//! egui decode bound and the encoded-size cap, and a
//! GIF's or animated WebP's frames together inside the
//! animated frame cap, before either reaches the loader.
//!
//! Eviction takes both calls the locked crate source
//! offers, in this order, because neither suffices alone:
//! `ImageSource::remove_asset` drops only the cached
//! decode task and leaves the sprite atlas tile behind,
//! while `App::drop_image` removes the tile but needs the
//! decoded `Arc<RenderImage>` the asset cache holds. That
//! handle is reachable in public API for both source
//! shapes (`Arc<Image>::get_render_image` for bytes,
//! `Window::get_asset::<ImgResourceLoader>` for paths),
//! so an eviction reads it first, removes the asset
//! entry, then drops the image from every window's atlas.
//! The read goes through `fetch_asset`, which creates the
//! entry when it is absent (a source built but never
//! painted); the removal right after it in the same
//! synchronous drain takes that entry back out, so no
//! stub decode is ever left cached. A decode still in
//! flight reads as `None`, its task is removed, and no
//! tile exists yet because tiles are inserted only when
//! a paint finds finished data.
//!
//! A path source is built only after the file stands
//! inside the same bound the byte sources pass
//! ([`image_bytes_within_decode_bound`]): its encoded
//! size inside the cap, its header inside the decode
//! bound and, for a GIF or animated WebP, every frame
//! scanned under the animated cap. GPUI's loader takes
//! no limits, so a sticker or staged file past any of
//! those, or one whose header no decoder reads, builds
//! no source at all and the caller paints its fallback
//! tile instead of handing the loader an unbounded
//! bitmap or an unbounded read.
//!
//! Recency is stamped where a source is built
//! ([`crate::avatar::photo_source`],
//! [`crate::avatar::media_source`], and
//! [`resource_source`]) and again where a stored source
//! is painted through a touch site (the media
//! `sized_image` helper under the caller's class, the
//! seeded avatar, the staged status composer, the
//! conversation wallpaper, and the call frame), so a
//! stored source the viewer keeps painting stays recent
//! even though it was built once. The remaining
//! `img(..)` sites do not touch at paint; they rebuild
//! their source on every render, so the build stamp is
//! already fresh each frame. Evictions run
//! only from [`drain_evictions`] at the top of the shell
//! render, before the new tree is built, and an entry
//! touched in the frame that just finished is never
//! eligible: a painted image cannot be evicted mid-frame
//! or on the frame right after it painted. The bound is
//! therefore the cap plus at most the distinct images
//! one frame paints, and it settles to the cap once
//! those stop painting. An evicted image that paints
//! again re-decodes through the same asset path and
//! re-registers on touch, the egui re-decode behaviour
//! with GPUI's asynchronous decode.
//!
//! Gallery `retain_all` caches are separate: path
//! sources painted inside one load through that cache
//! instead of the asset system and evict when the
//! gallery unmounts (batch 25). A path source registered
//! here that also painted inside a gallery evicts its
//! asset entry and atlas tile on the LRU schedule; the
//! gallery cache re-uploads the tile on its next paint,
//! so the visual result is unchanged.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use gpui::{App, Image, ImageFormat, ImageSource, ImgResourceLoader, Resource, Window};

/// Entry caps, the egui texture-cache caps verbatim
/// (`crates/app/src/extras.rs`).
pub const MAX_MEDIA_IMAGES: usize = 128;
pub const MAX_AVATAR_IMAGES: usize = 256;
pub const MAX_STICKER_IMAGES: usize = 256;

/// Which egui cache a source belongs to, named by the
/// caller that knows the surface, never guessed from
/// the bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageClass {
    Avatar,
    Media,
    Sticker,
}

impl ImageClass {
    fn cap(self) -> usize {
        match self {
            Self::Avatar => MAX_AVATAR_IMAGES,
            Self::Media => MAX_MEDIA_IMAGES,
            Self::Sticker => MAX_STICKER_IMAGES,
        }
    }
}

/// The asset-cache identity of one source: the content
/// hash GPUI itself keys on (`Image::id` is the byte
/// hash; a resource hashes the same way `fetch_asset`
/// hashes it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Bytes(u64),
    Resource(u64),
}

/// What an eviction needs to name the asset entry again
/// without keeping the encoded bytes alive in the
/// registry: a weak handle while some surface still
/// holds the source, and the format plus id to rebuild
/// the identity stub after it drops. The stub hashes
/// identically because `Image` hashes only its id
/// (gpui-ce 0.2.2, `platform.rs`), which is all
/// `remove_asset` and the render-image read key on.
enum Held {
    Bytes { format: ImageFormat, weak: Weak<Image> },
    Resource(Resource),
}

struct Entry {
    key: Key,
    class: ImageClass,
    stamp: u64,
    /// The render generation that last touched the entry.
    generation: u64,
    held: Held,
}

/// The LRU registry itself, kept free of `App` and
/// `Window` so the bound is measurable in unit tests:
/// [`drain_evictions`] executes what `drain` selects.
struct Registry {
    entries: Vec<Entry>,
    clock: u64,
    generation: u64,
    evicted: u64,
    caps: [usize; 3],
}

impl Registry {
    fn new() -> Self {
        Self::with_caps([MAX_AVATAR_IMAGES, MAX_MEDIA_IMAGES, MAX_STICKER_IMAGES])
    }

    fn with_caps(caps: [usize; 3]) -> Self {
        Self { entries: Vec::new(), clock: 0, generation: 0, evicted: 0, caps }
    }

    fn cap(&self, class: ImageClass) -> usize {
        match class {
            ImageClass::Avatar => self.caps[0],
            ImageClass::Media => self.caps[1],
            ImageClass::Sticker => self.caps[2],
        }
    }

    /// Records a use: a known entry becomes the most
    /// recently used one, a new entry joins its class.
    /// The same bytes can paint as an avatar and as
    /// media; GPUI dedups them into one asset entry, so
    /// the registry keeps one entry too and the stricter
    /// (smaller) cap wins.
    fn touch(&mut self, key: Key, class: ImageClass, held: Held) {
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        let generation = self.generation;
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) {
            entry.stamp = stamp;
            entry.generation = generation;
            if class.cap() < entry.class.cap() {
                entry.class = class;
            }
            return;
        }
        self.entries.push(Entry { key, class, stamp, generation, held });
    }

    fn count(&self, class: ImageClass) -> usize {
        self.entries.iter().filter(|entry| entry.class == class).count()
    }

    /// Selects the entries past each class cap, oldest
    /// stamp first, skipping anything touched in the
    /// generation that just finished, then advances the
    /// generation for the frame about to build. When a
    /// whole frame paints more distinct images of a
    /// class than the cap, the excess stays until a
    /// later drain finds it untouched; it is never
    /// evicted under the frame painting it.
    fn drain(&mut self) -> Vec<Entry> {
        let mut evicted = Vec::new();
        for class in [ImageClass::Avatar, ImageClass::Media, ImageClass::Sticker] {
            while self.count(class) > self.cap(class) {
                let Some(lru) = self
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| entry.class == class && entry.generation < self.generation)
                    .min_by_key(|(_, entry)| entry.stamp)
                    .map(|(index, _)| index)
                else {
                    break;
                };
                evicted.push(self.entries.remove(lru));
                self.evicted = self.evicted.saturating_add(1);
            }
        }
        self.generation = self.generation.wrapping_add(1);
        evicted
    }
}

/// One capped re-encode: its key, format and bytes.
type CappedEntry = ((u64, u32), ImageFormat, Vec<u8>);

thread_local! {
    /// The one registry, on the UI thread every source is
    /// built and painted on. A touch from any other
    /// thread lands in that thread's own registry and
    /// simply never drains; no source is built off the
    /// UI thread today.
    static REGISTRY: RefCell<Registry> = RefCell::new(Registry::new());
}

/// Scales every class cap by the Advanced cache-size
/// percent (50, 100, 200 or 400), the egui
/// `advanced_cache_scale` applied to its texture
/// caches. Eviction itself still runs on the frame
/// drain, so a shrink lands on the next frame.
pub fn set_cache_scale(percent: u32) {
    // Only the offered percents stand: a stray zero
    // would evict every image and a stray huge value
    // would overflow the cap arithmetic.
    if !matches!(percent, 50 | 100 | 200 | 400) {
        return;
    }
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        registry.caps = [
            MAX_AVATAR_IMAGES * percent as usize / 100,
            MAX_MEDIA_IMAGES * percent as usize / 100,
            MAX_STICKER_IMAGES * percent as usize / 100,
        ];
    });
}

/// The live display-photo cap (Advanced media
/// quality), the egui `DISPLAY_PHOTO_CAP_LIVE` rule:
/// a process-wide atomic because the source builders
/// are free functions without shell access; the shell
/// writes it at launch and on every settings sync,
/// the media source builder reads it. Only the three
/// offered sizes are accepted.
static DISPLAY_PHOTO_CAP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1024);

/// Sets the display-photo cap; a size the Advanced
/// page never offers settles nothing.
pub fn set_display_photo_cap(cap: u32) {
    if matches!(cap, 512 | 1024 | 2048) {
        DISPLAY_PHOTO_CAP.store(cap, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The standing display-photo cap in pixels.
#[must_use]
pub fn display_photo_cap() -> u32 {
    DISPLAY_PHOTO_CAP.load(std::sync::atomic::Ordering::Relaxed)
}

thread_local! {
    /// Capped re-encodes, keyed by the egui byte
    /// fingerprint and the cap they were made under,
    /// most recently used last. The media source
    /// builder runs per paint, so without this the
    /// downscale would decode on every frame; the
    /// bound keeps the scratch beside the registry it
    /// feeds, and a cap change keys fresh entries
    /// instead of painting a stale size.
    static CAPPED: RefCell<Vec<CappedEntry>> =
        const { RefCell::new(Vec::new()) };
}

/// How many capped re-encodes stand cached.
const MAX_CAPPED: usize = 32;

/// How many encoded bytes the capped re-encodes hold
/// between them, the egui media texture byte budget
/// (`MAX_MEDIA_TEXTURE_BYTES`): the entry cap alone
/// does not bound memory, since one re-encode under
/// the widest display cap is a 2048 px PNG.
const MAX_CAPPED_BYTES: usize = 96 * 1024 * 1024;

/// Evicts the oldest capped re-encodes until the cache
/// stands inside its entry and byte budgets. The
/// newest entry goes too when it alone stands past
/// the byte budget: the caller still paints the
/// re-encode it just made, it simply is not kept.
fn trim_capped(cache: &mut Vec<CappedEntry>, max_entries: usize, max_bytes: usize) {
    let mut total: usize =
        cache.iter().map(|(_, _, bytes)| bytes.len()).fold(0usize, usize::saturating_add);
    while cache.len() > max_entries || total > max_bytes {
        if cache.is_empty() {
            break;
        }
        total = total.saturating_sub(cache.remove(0).2.len());
    }
}

/// How many decoded RGBA bytes one animated image may
/// hold across all of its frames, the egui media
/// texture byte budget (`MAX_MEDIA_TEXTURE_BYTES`,
/// the same 96 MiB [`MAX_CAPPED_BYTES`] carries). The
/// per-frame decode bound alone does not bound an
/// animation: GPUI's loader decodes every GIF and
/// animated WebP frame into the cached `RenderImage`,
/// so a small canvas repeated over enough frames, each
/// frame inside the bound, still asks for an unbounded
/// bitmap in
/// total. A 512 px square animation stands at 1 MiB
/// a frame and keeps 96 frames under this cap; a
/// 480x270 one keeps over 180.
const MAX_ANIMATED_FRAME_BYTES: u64 = 96 * 1024 * 1024;

/// How many encoded bytes one image may carry into
/// the hand-off at all, the shell's GIF label cap
/// carried to every format and seat: the dimension
/// bound does not bound the encoded size, since
/// ancillary chunks, comment blocks and trailing
/// padding can pad a small canvas to any file size,
/// and each seat would otherwise pay for the whole
/// of it, the avatar and media builders copying the
/// bytes into their source and the loader reading a
/// resource file whole. Past the cap no copy, scan
/// or loader read starts: the caller paints its
/// fallback, and a staged file itself stays listed
/// and sendable exactly as before.
const MAX_ENCODED_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// Whether encoded image bytes may be handed to
/// GPUI's asset loader at all: the encoded size
/// stands inside [`MAX_ENCODED_IMAGE_BYTES`], the
/// header's dimensions inside the egui decode bound
/// (8192 px a side, 64 MiB of RGBA), the bound
/// `decode_photo` set on its decoder and this loader
/// cannot be set, and a GIF's or animated WebP's
/// frames together inside
/// [`MAX_ANIMATED_FRAME_BYTES`]. The size stands
/// first, so a small canvas padded past the cap is
/// refused before any header read, frame scan or
/// caller copy walks the padding. Bytes whose header
/// no decoder reads stand outside too, so a
/// truncated or hostile header paints the caller's
/// fallback instead of asking the loader for an
/// unbounded bitmap. The reads allocate nothing past
/// the bytes already in hand: the frame scans walk
/// block and chunk headers and skip compressed data
/// without decoding a pixel. GPUI's loader animates
/// GIF and WebP only, so a PNG, APNG included,
/// decodes as the one still frame the header bound
/// already caps and carries no frame scan.
#[must_use]
pub fn image_bytes_within_decode_bound(bytes: &[u8]) -> bool {
    if bytes.len() as u64 > MAX_ENCODED_IMAGE_BYTES {
        return false;
    }
    let Some(dimensions) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
    else {
        return false;
    };
    if !crate::photo_editor::dimensions_within_decode_bound(dimensions.0, dimensions.1) {
        return false;
    }
    if bytes.starts_with(b"GIF8") {
        gif_frames_within_bound(bytes)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        webp_frames_within_bound(bytes)
    } else {
        true
    }
}

/// Skips `len` bytes at `cursor`, or answers `false`
/// when the bytes run out first.
fn gif_skip(bytes: &[u8], cursor: &mut usize, len: usize) -> bool {
    let Some(end) = cursor.checked_add(len) else {
        return false;
    };
    if end > bytes.len() {
        return false;
    }
    *cursor = end;
    true
}

/// Skips one GIF data sub-block chain: size-prefixed
/// blocks closed by a zero size. Image data and every
/// extension carry their payload in this shape.
fn gif_skip_sub_blocks(bytes: &[u8], cursor: &mut usize) -> bool {
    loop {
        let Some(&size) = bytes.get(*cursor) else {
            return false;
        };
        *cursor += 1;
        if size == 0 {
            return true;
        }
        if !gif_skip(bytes, cursor, usize::from(size)) {
            return false;
        }
    }
}

/// Whether a GIF's decoded frames together stand
/// inside [`MAX_ANIMATED_FRAME_BYTES`], read from
/// the block structure alone. The decoder composites
/// every frame onto the full logical-screen canvas,
/// so each frame charges the whole canvas in RGBA
/// however small its own rectangle is, and the scan
/// stops as soon as the running total passes the cap
/// instead of walking a hostile file to its end. A
/// frame rectangle reaching past the canvas, a
/// truncated block, an unknown block introducer and
/// a GIF with no frame at all stand outside: the
/// loader's decode of each either fails whole or
/// hands the paint an empty animation, and the
/// caller's fallback is the honest paint for both.
fn gif_frames_within_bound(bytes: &[u8]) -> bool {
    // Header and logical screen descriptor.
    if bytes.len() < 13 || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return false;
    }
    let canvas_width = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    let canvas_height = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    if !crate::photo_editor::dimensions_within_decode_bound(canvas_width, canvas_height) {
        return false;
    }
    let frame_bytes = u64::from(canvas_width) * u64::from(canvas_height) * 4;
    let mut cursor = 13usize;
    // The global colour table, when the packed field
    // claims one: three bytes per entry.
    let packed = bytes[10];
    if packed & 0x80 != 0 && !gif_skip(bytes, &mut cursor, 3usize << ((packed & 0x07) + 1)) {
        return false;
    }
    let mut frames = 0u64;
    loop {
        let Some(&introducer) = bytes.get(cursor) else {
            return false;
        };
        cursor += 1;
        match introducer {
            // Trailer: the animation ends here, and it
            // must have carried at least one frame.
            0x3b => return frames > 0,
            // Extension: a label byte, then sub-blocks.
            0x21 => {
                if !gif_skip(bytes, &mut cursor, 1) || !gif_skip_sub_blocks(bytes, &mut cursor) {
                    return false;
                }
            }
            // Image descriptor: left, top, width, height
            // and a packed field, the local colour table
            // when claimed, the LZW minimum code size,
            // then the compressed data as sub-blocks.
            0x2c => {
                let Some(descriptor) = bytes.get(cursor..cursor + 9) else {
                    return false;
                };
                let left = u32::from(u16::from_le_bytes([descriptor[0], descriptor[1]]));
                let top = u32::from(u16::from_le_bytes([descriptor[2], descriptor[3]]));
                let width = u32::from(u16::from_le_bytes([descriptor[4], descriptor[5]]));
                let height = u32::from(u16::from_le_bytes([descriptor[6], descriptor[7]]));
                let frame_packed = descriptor[8];
                if width == 0
                    || height == 0
                    || left + width > canvas_width
                    || top + height > canvas_height
                {
                    return false;
                }
                cursor += 9;
                if frame_packed & 0x80 != 0
                    && !gif_skip(bytes, &mut cursor, 3usize << ((frame_packed & 0x07) + 1))
                {
                    return false;
                }
                if !gif_skip(bytes, &mut cursor, 1) || !gif_skip_sub_blocks(bytes, &mut cursor) {
                    return false;
                }
                frames += 1;
                if frames.saturating_mul(frame_bytes) > MAX_ANIMATED_FRAME_BYTES {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

/// One 24-bit little-endian WebP header field.
fn webp_u24(bytes: &[u8]) -> u32 {
    u32::from(bytes[0]) | u32::from(bytes[1]) << 8 | u32::from(bytes[2]) << 16
}

/// The next RIFF chunk inside `end`: its FourCC and
/// payload, with `cursor` advanced past the payload
/// and its even-alignment pad. A payload ending
/// exactly at `end` needs no pad byte in hand; a
/// header or payload running past `end` answers
/// `None`.
fn webp_chunk<'a>(
    bytes: &'a [u8],
    cursor: &mut usize,
    end: usize,
) -> Option<(&'a [u8], &'a [u8])> {
    let header = bytes.get(*cursor..cursor.checked_add(8)?)?;
    let len = usize::try_from(u32::from_le_bytes([
        header[4], header[5], header[6], header[7],
    ]))
    .ok()?;
    let payload_start = cursor.checked_add(8)?;
    let payload_end = payload_start.checked_add(len)?;
    if payload_end > end {
        return None;
    }
    *cursor = if payload_end < end {
        payload_end.checked_add(len % 2)?
    } else {
        payload_end
    };
    if *cursor > end {
        return None;
    }
    Some((&header[0..4], &bytes[payload_start..payload_end]))
}

/// Whether a WebP's decoded frames together stand
/// inside [`MAX_ANIMATED_FRAME_BYTES`], read from
/// the RIFF chunk structure alone. The decoder
/// composites every `ANMF` frame onto the full
/// `VP8X` canvas, so each frame charges the whole
/// canvas in RGBA however small its own rectangle
/// is, and the scan stops as soon as the running
/// total passes the cap instead of walking a hostile
/// file to its end. A still WebP, simple or extended,
/// is the one frame the header bound already caps.
/// An animated file with no `ANIM` or no frame, a
/// frame rectangle reaching past the canvas, a
/// truncated chunk and a frame carrying no image
/// sub-chunk stand outside: the loader's decode of
/// each either fails whole or hands the paint an
/// empty animation, and the caller's fallback is the
/// honest paint for both.
fn webp_frames_within_bound(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let riff_len = usize::try_from(u32::from_le_bytes([
        bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
    .unwrap_or(usize::MAX);
    let Some(end) = 8usize.checked_add(riff_len) else {
        return false;
    };
    if end < 12 || end > bytes.len() {
        return false;
    }
    let mut cursor = 12usize;
    let mut canvas: Option<(u32, u32)> = None;
    let mut animated = false;
    let mut seen_anim = false;
    let mut still_image = false;
    let mut frames = 0u64;
    let mut first = true;
    while cursor < end {
        let Some((fourcc, payload)) = webp_chunk(bytes, &mut cursor, end) else {
            return false;
        };
        match fourcc {
            b"VP8X" => {
                if !first || canvas.is_some() || payload.len() != 10 {
                    return false;
                }
                animated = payload[0] & 0x02 != 0;
                let width = webp_u24(&payload[4..7]) + 1;
                let height = webp_u24(&payload[7..10]) + 1;
                if !crate::photo_editor::dimensions_within_decode_bound(width, height) {
                    return false;
                }
                canvas = Some((width, height));
            }
            b"ANIM" => {
                if !animated || seen_anim || frames > 0 || payload.len() != 6 {
                    return false;
                }
                seen_anim = true;
            }
            b"ANMF" => {
                let Some((canvas_width, canvas_height)) = canvas else {
                    return false;
                };
                if !animated || !seen_anim || payload.len() < 16 {
                    return false;
                }
                let left = webp_u24(&payload[0..3]) * 2;
                let top = webp_u24(&payload[3..6]) * 2;
                let width = webp_u24(&payload[6..9]) + 1;
                let height = webp_u24(&payload[9..12]) + 1;
                if left + width > canvas_width || top + height > canvas_height {
                    return false;
                }
                frames += 1;
                let frame_bytes = u64::from(canvas_width) * u64::from(canvas_height) * 4;
                if frames.saturating_mul(frame_bytes) > MAX_ANIMATED_FRAME_BYTES {
                    return false;
                }
                let mut sub_cursor = 16usize;
                let mut image = false;
                while sub_cursor < payload.len() {
                    let Some((sub_fourcc, _)) =
                        webp_chunk(payload, &mut sub_cursor, payload.len())
                    else {
                        return false;
                    };
                    match sub_fourcc {
                        b"VP8 " | b"VP8L" => image = true,
                        b"ALPH" => {}
                        _ => return false,
                    }
                }
                if !image {
                    return false;
                }
            }
            b"VP8 " | b"VP8L" => {
                if animated || still_image {
                    return false;
                }
                still_image = true;
            }
            b"ALPH" => {
                if animated {
                    return false;
                }
            }
            // Colour profile, metadata and any chunk a
            // later revision adds carry no frame.
            _ => {}
        }
        first = false;
    }
    if animated {
        frames > 0
    } else {
        still_image
    }
}

/// Whether a WebP is an animation whose frames
/// together stand inside [`MAX_ANIMATED_FRAME_BYTES`]:
/// the extended header's animation flag, which an
/// animated file carries in its first chunk, over the
/// frame scan a still WebP also passes. The display
/// cap exemption reads this, so a still WebP over the
/// cap still re-encodes and only an animation the
/// loader may decode whole keeps its frames.
fn webp_animated_within_bound(bytes: &[u8]) -> bool {
    bytes.len() > 20
        && &bytes[12..16] == b"VP8X"
        && bytes[20] & 0x02 != 0
        && webp_frames_within_bound(bytes)
}

/// Whether an image file may be handed to GPUI's
/// asset loader by path: the same bound the byte
/// sources stand under. The encoded size is read
/// from the file metadata first, before any header
/// read, so a small canvas padded past
/// [`MAX_ENCODED_IMAGE_BYTES`] never reaches the
/// loader's whole-file read whatever its format; a
/// GIF's or animated WebP's frames are then scanned
/// whole, which the size cap already bounds. A file
/// no decoder header claims, and one whose metadata
/// cannot be read, stand outside, the byte rule
/// carried to paths.
fn image_file_within_decode_bound(path: &Path) -> bool {
    if !std::fs::metadata(path).is_ok_and(|meta| meta.len() <= MAX_ENCODED_IMAGE_BYTES) {
        return false;
    }
    let Ok(reader) = image::ImageReader::open(path) else {
        return false;
    };
    let Ok(reader) = reader.with_guessed_format() else {
        return false;
    };
    let format = reader.format();
    let Ok(dimensions) = reader.into_dimensions() else {
        return false;
    };
    if !crate::photo_editor::dimensions_within_decode_bound(dimensions.0, dimensions.1) {
        return false;
    }
    if !matches!(format, Some(image::ImageFormat::Gif | image::ImageFormat::WebP)) {
        return true;
    }
    std::fs::read(path).is_ok_and(|bytes| match format {
        Some(image::ImageFormat::Gif) => gif_frames_within_bound(&bytes),
        _ => webp_frames_within_bound(&bytes),
    })
}

/// The egui byte fingerprint (FNV-1a seeded with the
/// length), so identical bytes never downscale twice.
fn byte_fingerprint(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64 ^ (bytes.len() as u64);
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Media bytes re-encoded under the standing
/// display-photo cap, or `None` when the original
/// paints as it stands: already inside the cap, a
/// GIF or an animated WebP whose frames stand inside
/// the animated bound (capping would flatten the
/// animation the tile plays to one PNG frame), or
/// bytes no decoder claims (the asset loader's own
/// failure paint stands). The egui `decode_photo`
/// rule carried to the source seam: GPUI decodes
/// what it is handed, so the cap lands on the handed
/// bytes. JPEG re-encodes as JPEG, everything else
/// as PNG so alpha survives.
#[must_use]
pub fn capped_media_bytes(bytes: &[u8], format: ImageFormat) -> Option<(ImageFormat, Vec<u8>)> {
    if matches!(format, ImageFormat::Gif) || bytes.len() as u64 > MAX_ENCODED_IMAGE_BYTES {
        // A GIF keeps its animation; bytes past the
        // encoded cap are refused by the caller's
        // decode-bound gate outright, and neither the
        // fingerprint walk nor the decoder starts on
        // the padding here.
        return None;
    }
    let cap = display_photo_cap();
    let dimensions = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if dimensions.0.max(dimensions.1) <= cap
        || !crate::photo_editor::dimensions_within_decode_bound(dimensions.0, dimensions.1)
    {
        // Inside the display cap the original paints;
        // past the decode bound nothing here may hand
        // the original on either, and the caller's
        // decode-bound gate refuses it outright.
        return None;
    }
    if matches!(format, ImageFormat::Webp) && webp_animated_within_bound(bytes) {
        // An animated WebP inside the frame bound
        // keeps its animation at any canvas size, the
        // GIF rule: the bound, not the display cap, is
        // what sizes the loader's whole decode. Past
        // the bound the exemption lapses and the
        // caller's decode-bound gate refuses the
        // original outright, so no unbounded animation
        // is handed on from here either. A still WebP
        // carries no animation to flatten and
        // re-encodes below.
        return None;
    }
    let key = (byte_fingerprint(bytes), cap);
    let cached = CAPPED.with(|cache| {
        let mut cache = cache.borrow_mut();
        let index = cache.iter().position(|(candidate, _, _)| *candidate == key)?;
        let entry = cache.remove(index);
        let hit = (entry.1, entry.2.clone());
        cache.push(entry);
        Some(hit)
    });
    if let Some(hit) = cached {
        return Some(hit);
    }
    let decoded = crate::photo_editor::decode_pasted_image(bytes).ok()?;
    let resized = decoded.resize(cap, cap, image::imageops::FilterType::Triangle);
    let mut out: Vec<u8> = Vec::new();
    let encoded = if matches!(format, ImageFormat::Jpeg) {
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
        encoder.encode_image(&resized).ok()?;
        (ImageFormat::Jpeg, out)
    } else {
        resized.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
        (ImageFormat::Png, out)
    };
    CAPPED.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.push((key, encoded.0, encoded.1.clone()));
        trim_capped(&mut cache, MAX_CAPPED, MAX_CAPPED_BYTES);
    });
    Some(encoded)
}

/// Stamps a source as used now, registering it under
/// `class` when the registry does not know it yet (a
/// repaint after eviction, or a stored source whose
/// construction predates its first paint). Render
/// sources are the video stage's own eviction domain
/// and custom loaders cache nothing here, so both pass
/// through untouched.
pub fn touch(source: &ImageSource, class: ImageClass) {
    let (key, held) = match source {
        ImageSource::Image(image) => (
            Key::Bytes(image.id),
            Held::Bytes { format: image.format, weak: Arc::downgrade(image) },
        ),
        ImageSource::Resource(resource) => {
            (Key::Resource(gpui::hash(resource)), Held::Resource(resource.clone()))
        }
        ImageSource::Render(_) | ImageSource::Custom(_) => return,
    };
    REGISTRY.with(|registry| registry.borrow_mut().touch(key, class, held));
}

/// Live registry entries under `class`, for tests that
/// paint through a helper and assert the class held.
#[cfg(test)]
pub(crate) fn registered_count(class: ImageClass) -> usize {
    REGISTRY.with(|registry| registry.borrow().count(class))
}

/// A file-path image source registered under `class`:
/// the sticker and GIF pickers and the staged-attachment
/// previews, whose paths decode through the same asset
/// cache as the byte sources. `None` when the file
/// stands past the encoded-size cap or the decode
/// bound, an oversize header or a GIF or animated
/// WebP whose frames together pass the animated cap,
/// or no decoder reads it, so the caller paints its
/// fallback tile, the path never reaches GPUI's
/// unbounded loader, and the file itself stays listed,
/// staged and sendable exactly as before. Callers
/// build these once per scan or stage, never per
/// paint, so the header read and frame scan never
/// land on a frame.
#[must_use]
pub fn resource_source(path: PathBuf, class: ImageClass) -> Option<ImageSource> {
    if !image_file_within_decode_bound(&path) {
        return None;
    }
    let source = ImageSource::from(path);
    touch(&source, class);
    Some(source)
}

/// Executes one eviction against the asset cache and
/// the sprite atlases, in the order the module docs
/// derive from the crate source.
fn evict(entry: Entry, window: &mut Window, cx: &mut App) {
    let (source, render) = match entry.held {
        Held::Bytes { format, weak } => {
            let image = weak.upgrade().unwrap_or_else(|| {
                Arc::new(Image {
                    format,
                    bytes: Vec::new(),
                    id: match entry.key {
                        Key::Bytes(id) => id,
                        Key::Resource(_) => 0,
                    },
                })
            });
            let render = image.clone().get_render_image(window, cx);
            (ImageSource::Image(image), render)
        }
        Held::Resource(resource) => {
            let render =
                window.get_asset::<ImgResourceLoader>(&resource, cx).and_then(|result| result.ok());
            (ImageSource::Resource(resource), render)
        }
    };
    source.remove_asset(cx);
    if let Some(render) = render {
        cx.drop_image(render, Some(window));
    }
}

/// Runs the evictions the caps now require. The shell
/// calls this at the top of its render, window in hand
/// and before the new tree builds, so nothing evicted
/// here is painting in the frame that follows unless it
/// scrolled back after a full frame away, where it
/// re-decodes like the egui cache. Returns how many
/// entries evicted.
pub fn drain_evictions(window: &mut Window, cx: &mut App) -> usize {
    let evicted = REGISTRY.with(|registry| registry.borrow_mut().drain());
    let count = evicted.len();
    for entry in evicted {
        evict(entry, window, cx);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(id: u64) -> Held {
        Held::Bytes {
            format: ImageFormat::Png,
            weak: Arc::downgrade(&Arc::new(Image {
                format: ImageFormat::Png,
                bytes: Vec::new(),
                id,
            })),
        }
    }

    fn touch_id(registry: &mut Registry, id: u64, class: ImageClass) {
        registry.touch(Key::Bytes(id), class, held(id));
    }

    #[test]
    fn media_cap_downscales_over_cap_and_leaves_the_rest() {
        let mut png: Vec<u8> = Vec::new();
        image::DynamicImage::new_rgb8(600, 20)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        set_display_photo_cap(512);
        let (format, capped) =
            capped_media_bytes(&png, ImageFormat::Png).expect("over the cap re-encodes");
        assert_eq!(format, ImageFormat::Png);
        let dimensions = image::ImageReader::new(std::io::Cursor::new(&capped))
            .with_guessed_format()
            .unwrap()
            .into_dimensions()
            .unwrap();
        assert!(dimensions.0.max(dimensions.1) <= 512, "capped: {dimensions:?}");
        // The second paint answers from the cache, byte
        // for byte.
        assert_eq!(capped_media_bytes(&png, ImageFormat::Png).unwrap().1, capped);
        // An animated WebP over the cap keeps its
        // frames inside the animated bound, the GIF
        // exemption: no one-frame PNG flatten.
        assert!(capped_media_bytes(&webp_bytes(600, 20, 2), ImageFormat::Webp).is_none());
        // A size the page never offers settles nothing.
        set_display_photo_cap(777);
        assert_eq!(display_photo_cap(), 512);
        set_display_photo_cap(1024);
        // Inside the cap, and GIF at any size, paint the
        // original bytes.
        assert!(capped_media_bytes(&png, ImageFormat::Png).is_none());
        assert!(capped_media_bytes(&png, ImageFormat::Gif).is_none());
    }

    #[test]
    fn decode_bound_and_capped_byte_budget_hold() {
        // A small PNG stands inside the decode bound;
        // a side past it and unreadable bytes stand
        // outside, so neither reaches GPUI's loader.
        let mut png: Vec<u8> = Vec::new();
        image::DynamicImage::new_rgb8(8, 8)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert!(image_bytes_within_decode_bound(&png));
        // A small canvas padded with trailing bytes
        // stands inside at exactly the encoded cap and
        // outside one byte past it: the dimensions
        // never bound the encoded size, so the cap
        // refuses the padding before any caller copy.
        let mut padded = png.clone();
        padded.resize(MAX_ENCODED_IMAGE_BYTES as usize, 0);
        assert!(image_bytes_within_decode_bound(&padded));
        padded.push(0);
        assert!(!image_bytes_within_decode_bound(&padded));
        assert!(capped_media_bytes(&padded, ImageFormat::Png).is_none());
        let mut wide: Vec<u8> = Vec::new();
        image::DynamicImage::new_rgb8(8193, 1)
            .write_to(&mut std::io::Cursor::new(&mut wide), image::ImageFormat::Png)
            .unwrap();
        assert!(!image_bytes_within_decode_bound(&wide));
        assert!(!image_bytes_within_decode_bound(b"not an image"));
        // The capped cache evicts oldest first until
        // both budgets stand, and an entry past the
        // byte budget alone is not kept.
        let entry = |id: u64, len: usize| ((id, 512), ImageFormat::Png, vec![0u8; len]);
        let mut cache = vec![entry(1, 40), entry(2, 40), entry(3, 40)];
        trim_capped(&mut cache, 32, 100);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache[0].0, (2, 512));
        trim_capped(&mut cache, 1, 100);
        assert_eq!(cache.len(), 1);
        let mut oversize = vec![entry(4, 101)];
        trim_capped(&mut oversize, 32, 100);
        assert!(oversize.is_empty());
    }

    /// One hand-built GIF: a two-entry global colour
    /// table and `frames` full-canvas frames, each a
    /// graphic control extension and a minimal image
    /// descriptor. The bound scan reads structure only,
    /// so the compressed payload stays a stub block.
    fn gif_bytes(width: u16, height: u16, frames: usize) -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend(width.to_le_bytes());
        bytes.extend(height.to_le_bytes());
        bytes.extend([0x80, 0, 0]);
        bytes.extend([0, 0, 0, 255, 255, 255]);
        for _ in 0..frames {
            bytes.extend([0x21, 0xf9, 4, 0, 10, 0, 0, 0]);
            bytes.push(0x2c);
            bytes.extend(0u16.to_le_bytes());
            bytes.extend(0u16.to_le_bytes());
            bytes.extend(width.to_le_bytes());
            bytes.extend(height.to_le_bytes());
            bytes.extend([0, 2, 2, 0x44, 0x01, 0]);
        }
        bytes.push(0x3b);
        bytes
    }

    #[test]
    fn gif_frames_together_stand_inside_the_animated_cap() {
        // A 512 px square frame decodes to 1 MiB of
        // RGBA, so the 96 MiB cap holds 96 frames and
        // refuses the 97th however small each frame is
        // encoded; an ordinary 480x270 animation keeps
        // far more frames than it carries.
        assert!(image_bytes_within_decode_bound(&gif_bytes(512, 512, 96)));
        assert!(!image_bytes_within_decode_bound(&gif_bytes(512, 512, 97)));
        assert!(gif_frames_within_bound(&gif_bytes(480, 270, 180)));
        assert!(gif_frames_within_bound(&gif_bytes(2, 2, 3)));
        // No frame, a truncated tail and an unknown
        // block stand outside, never a partial pass.
        assert!(!gif_frames_within_bound(&gif_bytes(2, 2, 0)));
        let mut truncated = gif_bytes(2, 2, 1);
        truncated.truncate(truncated.len() - 3);
        assert!(!gif_frames_within_bound(&truncated));
        let mut unknown = gif_bytes(2, 2, 1);
        unknown.insert(unknown.len() - 1, 0);
        assert!(!gif_frames_within_bound(&unknown));
        // A frame rectangle reaching past the canvas
        // stands outside: the descriptor width sits at
        // byte 32 of the hand-built layout.
        let mut past_canvas = gif_bytes(4, 4, 1);
        past_canvas[32] = 5;
        assert!(!gif_frames_within_bound(&past_canvas));
        // A canvas past the per-frame decode bound
        // stands outside on its first frame.
        assert!(!gif_frames_within_bound(&gif_bytes(8193, 1, 1)));
    }

    /// One hand-built animated WebP: an extended header
    /// claiming the animation, the animation chunk and
    /// `frames` full-canvas frame chunks, each carrying
    /// a stub lossless sub-chunk. The bound scan reads
    /// structure only, so the compressed payload stays
    /// a stub.
    fn webp_bytes(width: u32, height: u32, frames: usize) -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, fourcc: &[u8; 4], payload: &[u8]) {
            out.extend(fourcc);
            out.extend(u32::try_from(payload.len()).unwrap().to_le_bytes());
            out.extend(payload);
            if payload.len() % 2 == 1 {
                out.push(0);
            }
        }
        fn u24(value: u32) -> [u8; 3] {
            [
                u8::try_from(value & 0xff).unwrap(),
                u8::try_from((value >> 8) & 0xff).unwrap(),
                u8::try_from((value >> 16) & 0xff).unwrap(),
            ]
        }
        let mut chunks = Vec::new();
        let mut vp8x = vec![0x02, 0, 0, 0];
        vp8x.extend(u24(width - 1));
        vp8x.extend(u24(height - 1));
        chunk(&mut chunks, b"VP8X", &vp8x);
        chunk(&mut chunks, b"ANIM", &[0; 6]);
        for _ in 0..frames {
            let mut frame = Vec::new();
            frame.extend(u24(0));
            frame.extend(u24(0));
            frame.extend(u24(width - 1));
            frame.extend(u24(height - 1));
            frame.extend(u24(100));
            frame.push(0);
            chunk(&mut frame, b"VP8L", &[0x2f, 0, 0, 0, 0]);
            chunk(&mut chunks, b"ANMF", &frame);
        }
        let mut bytes = b"RIFF".to_vec();
        bytes.extend(u32::try_from(chunks.len() + 4).unwrap().to_le_bytes());
        bytes.extend(b"WEBP");
        bytes.extend(chunks);
        bytes
    }

    #[test]
    fn webp_frames_together_stand_inside_the_animated_cap() {
        // The GIF arithmetic on the WebP canvas: a
        // 512 px square frame decodes to 1 MiB of RGBA,
        // so the 96 MiB cap holds 96 frames and refuses
        // the 97th however small each frame is encoded;
        // an ordinary 480x270 animation keeps far more
        // frames than it carries.
        assert!(webp_frames_within_bound(&webp_bytes(512, 512, 96)));
        assert!(!webp_frames_within_bound(&webp_bytes(512, 512, 97)));
        assert!(webp_frames_within_bound(&webp_bytes(480, 270, 180)));
        assert!(webp_frames_within_bound(&webp_bytes(2, 2, 3)));
        // No frame and a truncated tail stand outside,
        // never a partial pass.
        assert!(!webp_frames_within_bound(&webp_bytes(2, 2, 0)));
        let mut truncated = webp_bytes(2, 2, 1);
        truncated.truncate(truncated.len() - 3);
        assert!(!webp_frames_within_bound(&truncated));
        // A frame rectangle reaching past the canvas
        // stands outside: the frame width field sits at
        // byte 58 of the hand-built layout.
        let mut past_canvas = webp_bytes(4, 4, 1);
        past_canvas[58] = 4;
        assert!(!webp_frames_within_bound(&past_canvas));
        // A canvas past the per-frame decode bound
        // stands outside on its first frame.
        assert!(!webp_frames_within_bound(&webp_bytes(8193, 1, 1)));
        // A still WebP is the one frame the header
        // bound caps: clearing the animation flag and
        // dropping the frame chunks leaves the extended
        // header over a stub lossless chunk inside.
        let mut still = webp_bytes(2, 2, 0);
        still[20] = 0;
        still.truncate(30);
        let mut chunks = still[12..].to_vec();
        chunks.extend(b"VP8L");
        chunks.extend(5u32.to_le_bytes());
        chunks.extend([0x2f, 0, 0, 0, 0, 0]);
        still.truncate(12);
        still.extend(&chunks);
        let riff_len = u32::try_from(still.len() - 8).unwrap();
        still[4..8].copy_from_slice(&riff_len.to_le_bytes());
        assert!(webp_frames_within_bound(&still));
        // The display-cap exemption is the animation
        // flag over that bound: an animation inside it
        // stands exempt, one past it and the still file
        // above do not, so the still re-encodes under
        // the cap and the past-bound original meets
        // the caller's gate.
        assert!(webp_animated_within_bound(&webp_bytes(512, 512, 96)));
        assert!(!webp_animated_within_bound(&webp_bytes(512, 512, 97)));
        assert!(!webp_animated_within_bound(&webp_bytes(2, 2, 0)));
        assert!(!webp_animated_within_bound(&still));
    }

    #[test]
    fn a_file_past_the_bound_never_reaches_the_loader_by_path() {
        let root =
            std::env::temp_dir().join(format!("whatnext-gpui-asset-bound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let inside = root.join("inside.gif");
        std::fs::write(&inside, gif_bytes(512, 512, 96)).unwrap();
        let past = root.join("past.gif");
        std::fs::write(&past, gif_bytes(512, 512, 97)).unwrap();
        assert!(matches!(
            resource_source(inside, ImageClass::Media),
            Some(ImageSource::Resource(_))
        ));
        // Past the cap, and a file that is not there at
        // all, build no source, so the caller paints
        // its fallback tile and neither path reaches
        // the loader.
        assert!(
            resource_source(past, ImageClass::Media).is_none(),
            "a GIF past the animated cap builds no source"
        );
        assert!(
            resource_source(root.join("missing.gif"), ImageClass::Media).is_none(),
            "a missing file builds no source"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resource_source_bounds_the_local_file_header() {
        // A sticker or staged file inside the decode
        // bound builds and registers its source; a side
        // past the bound, unreadable bytes and a missing
        // file build none, so none of them reaches
        // GPUI's loader and only the sound file counts
        // in the registry.
        let dir =
            std::env::temp_dir().join(format!("whatnext-gpui-resource-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let png_bytes = |width: u32, height: u32| {
            let mut png: Vec<u8> = Vec::new();
            image::DynamicImage::new_rgb8(width, height)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            png
        };
        let sound = dir.join("sound.png");
        std::fs::write(&sound, png_bytes(8, 8)).unwrap();
        let wide = dir.join("wide.png");
        std::fs::write(&wide, png_bytes(8193, 1)).unwrap();
        let garbage = dir.join("garbage.png");
        std::fs::write(&garbage, b"not an image").unwrap();
        // A small canvas padded past the encoded cap,
        // sparse so the test writes no padding: the
        // header stands inside the decode bound, so
        // only the size cap can refuse it, and it must,
        // before the loader reads the file whole. The
        // same file at exactly the cap builds.
        let padded = dir.join("padded.png");
        std::fs::write(&padded, png_bytes(8, 8)).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&padded)
            .unwrap()
            .set_len(MAX_ENCODED_IMAGE_BYTES + 1)
            .unwrap();
        let at_cap = dir.join("at-cap.png");
        std::fs::write(&at_cap, png_bytes(8, 8)).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&at_cap)
            .unwrap()
            .set_len(MAX_ENCODED_IMAGE_BYTES)
            .unwrap();
        let before = registered_count(ImageClass::Sticker);
        let sound_source = resource_source(sound, ImageClass::Sticker);
        let wide_source = resource_source(wide, ImageClass::Sticker);
        let garbage_source = resource_source(garbage, ImageClass::Sticker);
        let missing_source = resource_source(dir.join("missing.png"), ImageClass::Sticker);
        let padded_source = resource_source(padded, ImageClass::Sticker);
        let at_cap_source = resource_source(at_cap, ImageClass::Sticker);
        let registered = registered_count(ImageClass::Sticker) - before;
        let _ = std::fs::remove_dir_all(&dir);
        assert!(sound_source.is_some(), "inside the bound builds a source");
        assert!(wide_source.is_none(), "a side past the bound builds none");
        assert!(garbage_source.is_none(), "unreadable bytes build none");
        assert!(missing_source.is_none(), "a missing file builds none");
        assert!(padded_source.is_none(), "padding past the encoded cap builds none");
        assert!(at_cap_source.is_some(), "exactly the encoded cap builds a source");
        assert_eq!(registered, 2, "only the sound files register");
    }

    #[test]
    fn caps_are_the_egui_texture_caps() {
        // A percent the page never offers settles
        // nothing, the display-photo cap rule.
        set_cache_scale(0);
        set_cache_scale(u32::MAX);
        assert_eq!(MAX_MEDIA_IMAGES, 128);
        assert_eq!(MAX_AVATAR_IMAGES, 256);
        assert_eq!(MAX_STICKER_IMAGES, 256);
    }

    #[test]
    fn distinct_images_past_the_cap_evict_down_to_it() {
        // The production caps: 400 distinct avatars and
        // 200 distinct media in one session settle at
        // 256 and 128 live entries, the rest evicted.
        let mut registry = Registry::new();
        for id in 0..400 {
            touch_id(&mut registry, id, ImageClass::Avatar);
        }
        for id in 1000..1200 {
            touch_id(&mut registry, id, ImageClass::Media);
        }
        // The frame that painted them all evicts nothing
        // under itself; the next drain enforces the caps.
        assert!(registry.drain().is_empty());
        let evicted = registry.drain();
        assert_eq!(registry.count(ImageClass::Avatar), MAX_AVATAR_IMAGES);
        assert_eq!(registry.count(ImageClass::Media), MAX_MEDIA_IMAGES);
        assert_eq!(evicted.len(), 144 + 72);
        registry.evicted = u64::MAX;
        touch_id(&mut registry, 9999, ImageClass::Avatar);
        assert_eq!(registry.drain().len(), 1);
        assert_eq!(registry.evicted, u64::MAX);
    }

    #[test]
    fn a_recently_touched_image_survives_the_eviction() {
        // Real LRU, not insertion order: re-touching the
        // oldest entry before the drain makes the second
        // oldest the eviction instead.
        let mut registry = Registry::with_caps([3, 3, 3]);
        for id in 0..4 {
            touch_id(&mut registry, id, ImageClass::Avatar);
        }
        assert!(registry.drain().is_empty());
        touch_id(&mut registry, 0, ImageClass::Avatar);
        let evicted = registry.drain();
        assert_eq!(evicted.len(), 1);
        assert_eq!(evicted[0].key, Key::Bytes(1));
        assert!(registry.entries.iter().any(|entry| entry.key == Key::Bytes(0)));
        assert_eq!(registry.count(ImageClass::Avatar), 3);
    }

    #[test]
    fn an_image_painted_last_frame_is_never_evicted() {
        // More distinct media than the cap in one frame:
        // the excess rides one frame of grace and only
        // evicts once a frame passes without painting it.
        let mut registry = Registry::with_caps([2, 2, 2]);
        for id in 0..5 {
            touch_id(&mut registry, id, ImageClass::Media);
        }
        assert!(registry.drain().is_empty());
        // Still painting three of them next frame.
        for id in 2..5 {
            touch_id(&mut registry, id, ImageClass::Media);
        }
        let evicted = registry.drain();
        assert_eq!(evicted.len(), 2);
        assert_eq!(registry.count(ImageClass::Media), 3);
        // A frame painting none of them settles the cap.
        assert_eq!(registry.drain().len(), 1);
        assert_eq!(registry.count(ImageClass::Media), 2);
    }

    #[test]
    fn the_same_bytes_under_two_classes_keep_the_stricter_cap() {
        let mut registry = Registry::with_caps([3, 1, 3]);
        touch_id(&mut registry, 7, ImageClass::Avatar);
        touch_id(&mut registry, 7, ImageClass::Media);
        assert_eq!(registry.entries.len(), 1);
        assert_eq!(registry.count(ImageClass::Media), 1);
        // An avatar repaint does not loosen it back.
        touch_id(&mut registry, 7, ImageClass::Avatar);
        assert_eq!(registry.count(ImageClass::Media), 1);
    }

    #[test]
    fn painted_stickers_settle_at_the_sticker_cap_not_media() {
        // 300 stickers registered and repainted under
        // Sticker (the picker scan, then the paint touch)
        // settle at the 256 sticker cap and never count
        // as media, whose 128 cap used to swallow them.
        let mut registry = Registry::new();
        for id in 0..300 {
            touch_id(&mut registry, id, ImageClass::Sticker);
            touch_id(&mut registry, id, ImageClass::Sticker);
        }
        assert!(registry.drain().is_empty());
        let evicted = registry.drain();
        assert_eq!(registry.count(ImageClass::Sticker), MAX_STICKER_IMAGES);
        assert_eq!(registry.count(ImageClass::Media), 0);
        assert_eq!(evicted.len(), 44);
    }

    #[test]
    fn an_evicted_image_repainting_registers_again() {
        let mut registry = Registry::with_caps([1, 1, 1]);
        touch_id(&mut registry, 1, ImageClass::Avatar);
        touch_id(&mut registry, 2, ImageClass::Avatar);
        assert!(registry.drain().is_empty());
        assert_eq!(registry.drain().len(), 1);
        touch_id(&mut registry, 1, ImageClass::Avatar);
        assert_eq!(registry.count(ImageClass::Avatar), 2);
        let evicted = registry.drain();
        assert_eq!(evicted.len(), 1);
        assert_eq!(evicted[0].key, Key::Bytes(2));
    }
}
