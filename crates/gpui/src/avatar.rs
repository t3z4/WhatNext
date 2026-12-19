//! The one avatar facade every GPUI surface paints through:
//! a profile photo when the model carries one, otherwise the
//! native WhatsApp default form for the identity kind. No
//! surface draws its own default disc any more: the chat
//! list, channels, the conversation header and group
//! sender column, the connect account switcher, and the
//! media contact and forward pickers all paint through
//! this facade, so a photo-less identity wears the same
//! silhouette form on every seat.
//!
//! The default forms are the settled egui construction
//! (`crates/ui-kit/src/widgets/avatars.rs`), which records the
//! owner's native evidence, not an invention:
//!
//! * a person known to have no picture paints the person
//!   silhouette in the identity's tint pair, named or a
//!   bare number alike: the frozen native chat list shows
//!   the silhouette, never an initial letter;
//! * a group paints the group silhouette glyph on its
//!   circle in its tint pair, a channel the channel glyph
//!   in the neutral pair, and a community the communities
//!   glyph on a rounded square, the one special shape;
//! * the signed-in account paints the silhouette in the
//!   neutral gray pair, with no hue;
//! * Meta AI paints its official avatar form, the WDS
//!   flower in its measured gradient
//!   ([`crate::icons::element_meta_ai`]) filling the white
//!   disc its profile picture carries, never the neutral
//!   gray disc, driven by the model's `meta_ai` flag the way the egui
//!   row and header read `chat.meta_ai`: the live adapter
//!   sets it from the bot address alone and the demo
//!   dataset carries one labelled fixture, so the kind is
//!   never guessed from a display name. The shell rail
//!   stop is the shell lane's; it paints the same flower
//!   through [`crate::icons::element_meta_ai`].
//!
//! The tint pairs live in [`crate::theme`]. Which slot an
//! identity lands in is UNVERIFIED against native (the egui
//! table says the same): the model now carries
//! `avatar_seed` (derived from the JID by the live adapter,
//! the egui derivation, since the wire carries no seed), and
//! callers whose row has it pass it to [`seeded`]. A row
//! that carries the wire identity instead of a chat record
//! (a status author, a community member, a call participant)
//! derives the same seed through [`seed_for_identity`], so
//! one identity wears one tint on every seat instead of the
//! chat list tint beside a name-derived tint elsewhere.
//! [`seed_for`] stays only for surfaces whose row type has
//! neither a seed nor a wire identity yet.
//!
//! Photo states follow the egui three-state rule
//! (`AvatarPhoto` in ui-kit): a photo source paints the
//! photo (cover-cropped into the disc), a fetch still in
//! flight paints the plain tile disc with no mark standing
//! in, and only an identity known to have no picture, or a
//! photo that failed to decode, paints the default form.
//! [`seeded_state`] carries that rule whole; the older
//! `Option` seats read `None` as known-absent, which is
//! honest only where no fetch stands behind the row.
//! The drawer seats are the bytes seat (the identity
//! hero) and the name seat (member, request and add
//! rows), so both carry the state too:
//! [`seeded_bytes_state`] and [`element_state`]. The
//! group sender seat is a bytes seat as well, stamped
//! from the sender record's fetch facts, so a sender
//! whose picture is still loading paints the plain disc
//! instead of their silhouette standing in.

use std::sync::Arc;

use gpui::{
    canvas, div, img, point, prelude::*, px, AnyElement, Image, ImageFormat, ImageSource,
    ObjectFit, PathBuilder,
};

use crate::icons::{self, Icon};
use crate::model::PhotoBytes;
use crate::theme::{AvatarPair, Color, Theme};

/// Which native default form an identity wears without a
/// photo. The kind is the caller's fact (chat kind, own
/// account, channel), never guessed from the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvatarKind {
    /// A one-to-one contact: the person silhouette in
    /// the tint pair, whatever the display name.
    Person,
    /// A group chat: the group silhouette glyph on the
    /// circle, in the tint pair.
    Group,
    /// A channel: the channel glyph in the neutral pair.
    Channel,
    /// A community: the communities glyph on a rounded
    /// square, the one non-disc shape native uses.
    Community,
    /// The signed-in account: silhouette, neutral pair.
    Own,
    /// Meta AI: the official avatar form, the gradient
    /// flower filling its white disc.
    MetaAi,
}

impl AvatarKind {
    /// The kind a chat row or header paints, from the
    /// chat's own facts in the egui dispatch order
    /// (`paint_chat_avatar_photo_as`): the Meta AI flag
    /// first, then group, then channel, then the own
    /// account's neutral form, then the direct person
    /// form. A delivered photo still wins over every
    /// default form in [`seeded`], the flower included.
    #[must_use]
    pub fn for_chat(chat: &crate::model::Chat) -> Self {
        if chat.meta_ai {
            Self::MetaAi
        } else if chat.is_group() {
            Self::Group
        } else if chat.is_channel() {
            Self::Channel
        } else if chat.own {
            Self::Own
        } else {
            Self::Person
        }
    }

    /// The corner radius at `size`: a disc for every kind
    /// except the community rounded square (egui corner is
    /// 22 percent of the tile width).
    fn radius(self, size: f32) -> f32 {
        // A stray size rests empty instead of a
        // negative or non-finite corner radius.
        let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
        match self {
            Self::Community => (size * 0.22).round(),
            _ => size / 2.0,
        }
    }
}

/// A stable tint slot seed for an identity name: FNV-1a over
/// the name normalized, trimmed,
/// the push-name marker stripped and lowercased, so the same
/// identity keeps its hue on every surface whether a seat
/// carries the marker or the plain name, and whatever case
/// a non-ASCII name arrives in. The native assignment rule
/// is UNVERIFIED (see the module note); this only guarantees
/// stability, not the native slot.
#[must_use]
pub fn seed_for(name: &str) -> u8 {
    let name = name.trim();
    let name = name.strip_prefix('~').map_or(name, str::trim_start);
    let mut hash: u32 = 0x811c_9dc5;
    for ch in name.chars() {
        for lower in ch.to_lowercase() {
            let mut buf = [0u8; 4];
            for byte in lower.encode_utf8(&mut buf).bytes() {
                hash ^= u32::from(byte);
                hash = hash.wrapping_mul(0x0100_0193);
            }
        }
    }
    (hash % 251) as u8
}

/// The tint seed for one wire identity: FNV-1a 64 over the
/// JID, modulo 251, the egui `jid_id(jid) % 251` derivation
/// the live adapter stamps on every chat row. Seats that
/// know the identity but no chat record derive through here
/// so their tint is the chat list tint for that identity,
/// never a second name-derived hue. Whether native assigns
/// the same slot stays UNVERIFIED (see the module note).
#[must_use]
pub fn seed_for_identity(identity: &str) -> u8 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in identity.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash % 251) as u8
}

/// Paints one avatar at `size` points: the photo when
/// `photo` carries a source, else the native default form
/// for `kind`, tinted by the name's stable seed. The element
/// is decorative (no id, role or label): the row that owns
/// it names the identity, the same split the icon facade
/// uses.
#[must_use]
pub fn element(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    photo: Option<&ImageSource>,
    size: f32,
) -> AnyElement {
    element_state(theme, name, kind, photo.into(), size)
}

/// [`element`] with the picture state whole, for the
/// name-only seats (the drawer's member, request and
/// add rows): a fetch in flight paints the plain tile
/// disc, never the silhouette standing in,
/// the egui `paint_person_avatar_state` member rule.
#[must_use]
pub fn element_state(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    photo: AvatarPhoto<'_>,
    size: f32,
) -> AnyElement {
    seeded_state(theme, name, kind, photo, size, seed_for(name))
}

/// What an identity's profile picture is doing right now,
/// the egui `AvatarPhoto` three states every avatar
/// surface must tell apart. `Photo` paints the picture.
/// `Loading` paints the plain tile disc: the fetch is in
/// flight and whether a picture exists is not known yet,
/// so no silhouette or glyph may stand in for
/// it. `Absent` paints the native default form: the
/// identity is known to have no picture, and only then
/// is the default honest.
#[derive(Clone, Copy)]
pub enum AvatarPhoto<'a> {
    /// Encoded photo bytes landed and sniffed as an image.
    Photo(&'a ImageSource),
    /// The picture fetch is still in flight.
    Loading,
    /// Known to have no picture.
    Absent,
}

impl<'a> From<Option<&'a ImageSource>> for AvatarPhoto<'a> {
    fn from(photo: Option<&'a ImageSource>) -> Self {
        photo.map_or(Self::Absent, Self::Photo)
    }
}

/// The picture state whole from a surface row's facts,
/// the [`avatar_photo_state`] dispatch for rows that
/// carry a sniffed source instead of bytes: a landed
/// source wins over a stale loading flag, no source
/// with the fetch in flight is loading, and no source
/// with no fetch standing is known-absent. A row that
/// drops the loading fact paints the silhouette while
/// the chat list paints the loading disc for the same
/// identity, so a surface whose roster chat can stand
/// mid-fetch carries both facts and reads them here.
#[must_use]
pub fn avatar_photo_source_state(
    photo: Option<&ImageSource>,
    photo_loading: bool,
) -> AvatarPhoto<'_> {
    match photo {
        Some(source) => AvatarPhoto::Photo(source),
        None if photo_loading => AvatarPhoto::Loading,
        None => AvatarPhoto::Absent,
    }
}

/// [`element`] with an explicit identity seed, for callers
/// whose model already carries the backend `avatar_seed`.
/// `None` reads as known-absent; a caller whose fetch may
/// still be in flight owes [`seeded_state`] instead.
#[must_use]
pub fn seeded(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    photo: Option<&ImageSource>,
    size: f32,
    seed: u8,
) -> AnyElement {
    seeded_state(theme, name, kind, photo.into(), size, seed)
}

/// [`seeded`] with the picture state whole, the egui
/// `paint_chat_avatar_state` dispatch: while the picture
/// loads, every kind (contact, group, channel, community,
/// Meta AI, own account) paints the plain tile disc in
/// the kind's shape; the default forms, the Meta AI
/// flower included, are only for a chat known to have
/// no picture.
#[must_use]
pub fn seeded_state(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    photo: AvatarPhoto<'_>,
    size: f32,
    seed: u8,
) -> AnyElement {
    seeded_state_mark(theme, name, kind, photo, size, seed, None)
}

fn seeded_state_mark(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    photo: AvatarPhoto<'_>,
    size: f32,
    seed: u8,
    mark: Option<()>,
) -> AnyElement {
    let size = if size.is_finite() && size > 0.0 { size.min(16_384.0) } else { theme.layout.avatar_list };
    match paint_of(photo) {
        Paint::Photo(source) => {
            crate::asset_cache::touch(source, crate::asset_cache::ImageClass::Avatar);
            let radius = kind.radius(size);
            let fallback_name = name.to_owned();
            img(source.clone())
                .w(px(size))
                .h(px(size))
                .flex_none()
                .rounded(px(radius))
                .object_fit(ObjectFit::Cover)
                .with_loading(move || loading_disc(theme, kind, size).into_any_element())
                .with_fallback(move || {
                    default_mark_at(theme, &fallback_name, kind, size, seed, mark)
                        .into_any_element()
                })
                .into_any_element()
        }
        Paint::Loading => loading_disc(theme, kind, size).into_any_element(),
        Paint::Default => default_mark_at(theme, name, kind, size, seed, mark).into_any_element(),
    }
}

/// Which of the three paints a picture state resolves to,
/// kept pure so the dispatch is testable without a window:
/// loading never resolves to the default form, whatever
/// the kind, and absent never resolves to the tile disc.
#[derive(Clone, Copy)]
enum Paint<'a> {
    Photo(&'a ImageSource),
    Loading,
    Default,
}

fn paint_of(photo: AvatarPhoto<'_>) -> Paint<'_> {
    match photo {
        AvatarPhoto::Photo(source) => Paint::Photo(source),
        AvatarPhoto::Loading => Paint::Loading,
        AvatarPhoto::Absent => Paint::Default,
    }
}

/// The loading disc: the plain tile tone in the kind's
/// shape, no mark standing in, the egui
/// `paint_loading_disc` (its fill is the same tile tone).
/// Native shows no skeleton here and neither does this.
fn loading_disc(theme: Theme, kind: AvatarKind, size: f32) -> gpui::Div {
    let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
    div().size(px(size)).flex_none().rounded(px(kind.radius(size))).bg(theme.colors.bg_tile.gpui())
}

/// An [`ImageSource`] for encoded profile photo bytes, the
/// shape the backend delivers (`AvatarBytes`, JPEG as
/// served; the generated test fixture is PNG). The format
/// is sniffed from the magic bytes, never assumed from
/// the caller;
/// bytes no known format claims return `None` and the
/// caller paints the default form, the same honesty a
/// failed decode gets from the facade's fallback. Bytes
/// past the encoded-size cap, whose header stands past
/// the egui decode bound, or whose GIF or animated
/// WebP frames together stand past the animated frame
/// cap, return `None` too: GPUI's loader takes no
/// limits, so the bound the egui `decode_photo` set on
/// its decoder lands here, before the bytes are copied
/// and handed on, and a hostile profile picture,
/// however small its canvas, cannot ask it for an
/// unbounded bitmap or an unbounded copy.
#[must_use]
pub fn photo_source(bytes: &[u8]) -> Option<ImageSource> {
    source_with_class(bytes, crate::asset_cache::ImageClass::Avatar)
}

/// [`photo_source`] for media bytes (message photos,
/// posters, product and wallpaper images): the same
/// sniffing, registered under the media cap of the
/// asset-cache bound instead of the avatar cap, and
/// re-encoded under the Advanced media quality cap
/// when the bytes stand over it (the egui display
/// photo rule; avatars keep their served size).
#[must_use]
pub fn media_source(bytes: &[u8]) -> Option<ImageSource> {
    let format = sniff_format(bytes)?;
    // The decode bound stands before the display cap:
    // a GIF or an animated WebP inside the frame bound
    // keeps its animation under that cap and a photo
    // past the bound fails the capped re-encode, and
    // neither may fall back to handing GPUI the
    // original bytes unbounded.
    if !crate::asset_cache::image_bytes_within_decode_bound(bytes) {
        return None;
    }
    let source = match crate::asset_cache::capped_media_bytes(bytes, format) {
        Some((capped_format, capped)) => {
            ImageSource::Image(Arc::new(Image::from_bytes(capped_format, capped)))
        }
        None => ImageSource::Image(Arc::new(Image::from_bytes(format, bytes.to_vec()))),
    };
    crate::asset_cache::touch(&source, crate::asset_cache::ImageClass::Media);
    Some(source)
}

/// The encoded format the magic bytes claim, or
/// `None` for bytes no known format claims.
fn sniff_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(ImageFormat::Png)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else if bytes.starts_with(b"GIF8") {
        Some(ImageFormat::Gif)
    } else {
        None
    }
}

fn source_with_class(bytes: &[u8], class: crate::asset_cache::ImageClass) -> Option<ImageSource> {
    let format = sniff_format(bytes)?;
    if !crate::asset_cache::image_bytes_within_decode_bound(bytes) {
        return None;
    }
    let source = ImageSource::Image(Arc::new(Image::from_bytes(format, bytes.to_vec())));
    crate::asset_cache::touch(&source, class);
    Some(source)
}

/// [`seeded`] for a row whose photo is encoded bytes, the
/// model shape (`Chat.photo`): sniff, then paint through
/// the one facade. `None` reads as known-absent; a caller
/// whose fetch may still be in flight owes
/// [`seeded_bytes_state`] instead.
#[must_use]
pub fn seeded_bytes(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    photo: Option<&[u8]>,
    size: f32,
    seed: u8,
) -> AnyElement {
    let paint = photo.map_or(BytesPaint::Default, BytesPaint::Photo);
    seeded_bytes_paint(theme, name, kind, paint, size, seed)
}

/// [`AvatarPhoto`] in the model shape, for the bytes
/// seat the drawer's identity hero reads (`Chat.photo`):
/// `Loading` paints the plain tile disc, `Absent` the
/// default form, and bytes no format claims the default
/// form too, the failed-decode honesty of the old seat.
/// The photo rides owned behind the model's shared
/// [`PhotoBytes`], so cloning the state (props into the
/// virtual root's chrome, say) is a refcount, never a
/// copy of the picture, whatever record the bytes came
/// from; paint borrows the state and copies nothing.
#[derive(Clone, PartialEq)]
pub enum AvatarPhotoBytes {
    /// Encoded photo bytes landed; sniffed before paint.
    Photo(PhotoBytes),
    /// The picture fetch is still in flight.
    Loading,
    /// Known to have no picture.
    Absent,
}

impl std::fmt::Debug for AvatarPhotoBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Photo(bytes) => f.debug_tuple("Photo").field(&bytes.len()).finish(),
            Self::Loading => f.write_str("Loading"),
            Self::Absent => f.write_str("Absent"),
        }
    }
}

impl From<Option<PhotoBytes>> for AvatarPhotoBytes {
    fn from(photo: Option<PhotoBytes>) -> Self {
        photo.map_or(Self::Absent, Self::Photo)
    }
}

impl From<Option<&PhotoBytes>> for AvatarPhotoBytes {
    fn from(photo: Option<&PhotoBytes>) -> Self {
        photo.map_or(Self::Absent, |bytes| Self::Photo(bytes.clone()))
    }
}

/// The picture state whole from the model facts, the egui
/// `avatar_state` dispatch every seat shares: landed bytes
/// win over a stale loading flag and ride out as a shared
/// clone, never a byte copy; no bytes with the fetch in
/// flight is loading; no bytes with no fetch standing is
/// known-absent. The `From` impls above seed a photo alone
/// and read `None` as absent, so a seat that knows the
/// loading fact goes through here instead.
#[must_use]
pub fn avatar_photo_state(photo: Option<&PhotoBytes>, photo_loading: bool) -> AvatarPhotoBytes {
    match photo {
        Some(bytes) => AvatarPhotoBytes::Photo(bytes.clone()),
        None if photo_loading => AvatarPhotoBytes::Loading,
        None => AvatarPhotoBytes::Absent,
    }
}

/// [`seeded_bytes`] with the picture state whole: while
/// the picture loads, the hero paints the plain tile
/// disc in the kind's shape, the egui profile header's
/// `paint_chat_avatar_state` dispatch. The state is
/// borrowed for paint, so no byte copy stands between
/// the caller's shared photo and the sniff.
#[must_use]
pub fn seeded_bytes_state(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    photo: &AvatarPhotoBytes,
    size: f32,
    seed: u8,
) -> AnyElement {
    seeded_bytes_paint(theme, name, kind, bytes_paint_of(photo), size, seed)
}

fn seeded_bytes_paint(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    paint: BytesPaint<'_>,
    size: f32,
    seed: u8,
) -> AnyElement {
    seeded_bytes_paint_mark(theme, name, kind, paint, size, seed, None)
}

/// [`seeded_bytes`] for the large own-account hero disc
/// on the mobile settings root. The frozen landing
/// frame stands a different default form there than
/// the small seats: a head disc near 42.5 pt over a
/// shoulder dome near 83 pt wide and 58 pt tall whose
/// centre stands near 48 pt below the disc centre, the
/// dome clipped by the disc edge, where the small
/// seats span half the disc centred and the person
/// glyph rests its flat shoulder line inside the disc.
/// A photo paints whole as everywhere; only the
/// photo-less form takes the hero measure, so no small
/// seat moves.
#[must_use]
pub fn seeded_bytes_hero(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    photo: Option<&[u8]>,
    size: f32,
    seed: u8,
) -> AnyElement {
    let paint = photo.map_or(BytesPaint::Default, BytesPaint::Photo);
    seeded_bytes_paint_mark(
        theme,
        name,
        kind,
        paint,
        size,
        seed,
        Some(()),
    )
}

/// Hero silhouette geometry at disc `size`, read off
/// the frozen landing frame at the 128 pt disc: head
/// diameter, head left and head top, then shoulder
/// width, height, left and top, all as shares of the
/// disc. The dome centre stands 48 pt under the disc
/// centre at that measure, so the disc clips its
/// lower arc the way the frame stands it.
fn hero_silhouette_geometry(size: f32) -> (f32, f32, f32, f32, f32, f32, f32) {
    let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
    (
        size * 42.5 / 128.0,
        size * 42.75 / 128.0,
        size * 31.5 / 128.0,
        size * 83.0 / 128.0,
        size * 58.0 / 128.0,
        size * 22.5 / 128.0,
        size * 82.5 / 128.0,
    )
}

/// The hero default form whole: the head disc and the
/// shoulder dome in the pair's glyph tone, painted as
/// sampled ellipse paths with the dome points projected
/// onto the disc edge, so the disc clips the dome the
/// way the frame stands it. A rounded div cannot stand
/// this form: its pill arc rests flatter than the dome
/// and the rectangular overflow clip leaves the dome
/// corners square at the disc foot.
fn hero_silhouette(size: f32, pair: AvatarPair) -> AnyElement {
    let (head_d, head_left, head_top, sh_w, sh_h, sh_left, sh_top) =
        hero_silhouette_geometry(size);
    let color = pair.glyph;
    canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            let origin = bounds.origin;
            let disc_c = size / 2.0;
            let ellipse = |cx: f32, cy: f32, rx: f32, ry: f32, clip: bool| {
                let mut builder = PathBuilder::fill();
                for step in 0..=64 {
                    let angle = std::f32::consts::TAU * step as f32 / 64.0;
                    let (mut x, mut y) = (cx + rx * angle.cos(), cy + ry * angle.sin());
                    if clip {
                        let (dx, dy) = (x - disc_c, y - disc_c);
                        let dist = dx.hypot(dy);
                        if dist > disc_c {
                            x = disc_c + dx * disc_c / dist;
                            y = disc_c + dy * disc_c / dist;
                        }
                    }
                    let at = point(origin.x + px(x), origin.y + px(y));
                    if step == 0 {
                        builder.move_to(at);
                    } else {
                        builder.line_to(at);
                    }
                }
                builder.close();
                builder.build().ok()
            };
            if let Some(path) = ellipse(
                sh_left + sh_w / 2.0,
                sh_top + sh_h / 2.0,
                sh_w / 2.0,
                sh_h / 2.0,
                true,
            ) {
                window.paint_path(path, color.gpui());
            }
            if let Some(path) = ellipse(
                head_left + head_d / 2.0,
                head_top + head_d / 2.0,
                head_d / 2.0,
                head_d / 2.0,
                false,
            ) {
                window.paint_path(path, color.gpui());
            }
        },
    )
    .size(px(size))
    .flex_none()
    .into_any_element()
}

fn seeded_bytes_paint_mark(
    theme: Theme,
    name: &str,
    kind: AvatarKind,
    paint: BytesPaint<'_>,
    size: f32,
    seed: u8,
    mark: Option<()>,
) -> AnyElement {
    match paint {
        BytesPaint::Photo(bytes) => {
            let source = photo_source(bytes);
            seeded_state_mark(theme, name, kind, source.as_ref().into(), size, seed, mark)
        }
        BytesPaint::Loading => {
            seeded_state_mark(theme, name, kind, AvatarPhoto::Loading, size, seed, mark)
        }
        BytesPaint::Default => {
            seeded_state_mark(theme, name, kind, AvatarPhoto::Absent, size, seed, mark)
        }
    }
}

/// Which paint a bytes-seat state resolves to, pure
/// like [`paint_of`] so the dispatch tests windowless.
#[derive(Clone, Copy)]
enum BytesPaint<'a> {
    Photo(&'a [u8]),
    Loading,
    Default,
}

fn bytes_paint_of(photo: &AvatarPhotoBytes) -> BytesPaint<'_> {
    match photo {
        AvatarPhotoBytes::Photo(bytes) => BytesPaint::Photo(bytes),
        AvatarPhotoBytes::Loading => BytesPaint::Loading,
        AvatarPhotoBytes::Absent => BytesPaint::Default,
    }
}

/// The community composite geometry at seat `size`: the
/// community square's side (the standalone tile's 1.9
/// radii), the group circle's diameter (0.54 of the side,
/// inscribed at the square's bottom right) and the
/// circle's left and top offset inside the seat, ring
/// excluded. The egui composite measures the circle at
/// 0.68 of the side, but that measure pairs with its
/// glyph offset up and left; under the owner's 12 Dec
/// 2026 rule the communities glyph stands exactly in
/// the square's center, and a 0.68 circle inscribed at
/// the bottom right swallows that center whole (the
/// 2a1bdbdf capture shows the square reading as an
/// empty dark tile, a glyph sliver left of the ring).
/// At 0.54 the square, the bottom-right circle and its
/// surface ring keep the native anatomy while the
/// centered glyph's center and heads clear the ring.
#[must_use]
pub fn composite_geometry(size: f32) -> (f32, f32, f32) {
    // A stray size rests empty instead of painting a
    // negative or non-finite composite.
    let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
    let side = size * 0.95;
    let circle = side * 0.54;
    let offset = (size - side) / 2.0 + side - circle;
    (side, circle, offset)
}

/// The composite square's photo-less glyph seat: its size
/// (0.64 of the side) and its left and top origin inside
/// the square. The glyph stands centered in the square
/// exactly, origin `(side - glyph) / 2` on both axes,
/// whatever the group circle overlaps: the egui
/// composite offsets it up and left to clear the circle,
/// and the owner overrode that offset on 12 Dec 2026
/// (the glyph stays in the middle, overlap or not). The
/// 0.64 share is what makes that centered glyph read:
/// at the old 0.46 the ink sat inside the circle's
/// footprint and the square painted near-empty, while
/// at 0.64 the trio's heads and left figure stand clear
/// of the 0.54 circle's ring in the pair's glyph tone,
/// the same contrast the standalone tile paints.
#[must_use]
pub fn composite_glyph_geometry(side: f32) -> (f32, f32) {
    let side = if side.is_finite() { side.clamp(0.0, 16_384.0) } else { 0.0 };
    let glyph = side * 0.64;
    ((side - glyph) / 2.0, glyph)
}

/// The chat list parent-line avatar: the community's own
/// avatar as a large rounded square behind, the group's own
/// avatar as a smaller circle overlapping it at the bottom
/// right with a ring in the row's surface, the native
/// construction the egui composite paints. The square's
/// photo-less communities glyph stands centered in the
/// square at 0.64 of the side, the group circle
/// overlapping only its bottom right (the owner
/// override recorded on [`composite_glyph_geometry`]);
/// the circle's glyph spans the group proportion of its
/// diameter. A delivered photo paints as itself in
/// either element. `None` reads as known-absent for
/// either element; a caller whose fetch
/// may still be in flight owes
/// [`community_composite_state`] instead.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn community_composite(
    theme: Theme,
    community_name: &str,
    community_photo: Option<&PhotoBytes>,
    community_seed: u8,
    group_name: &str,
    group_photo: Option<&PhotoBytes>,
    group_seed: u8,
    size: f32,
    surface: Color,
) -> gpui::Div {
    community_composite_state(
        theme,
        community_name,
        &community_photo.into(),
        community_seed,
        group_name,
        &group_photo.into(),
        group_seed,
        size,
        surface,
    )
}

/// [`community_composite`] with both picture states whole,
/// the egui `paint_community_composite_state` dispatch: a
/// loading community picture paints the plain loading
/// square and a loading group picture the plain loading
/// circle, each in its element's shape; the glyph forms
/// are only for elements known to have no picture, and
/// bytes no format claims paint the glyph form too, the
/// failed-decode honesty of the other seats.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn community_composite_state(
    theme: Theme,
    community_name: &str,
    community_photo: &AvatarPhotoBytes,
    community_seed: u8,
    group_name: &str,
    group_photo: &AvatarPhotoBytes,
    group_seed: u8,
    size: f32,
    surface: Color,
) -> gpui::Div {
    // A stray seat size rests empty instead of painting
    // a negative or non-finite composite seat.
    let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
    let (side, circle, offset) = composite_geometry(size);
    let square = match bytes_paint_of(community_photo) {
        BytesPaint::Photo(bytes) => match photo_source(bytes) {
            Some(source) => seeded(
                theme,
                community_name,
                AvatarKind::Community,
                Some(&source),
                side,
                community_seed,
            ),
            None => composite_square_default(theme, side, community_seed),
        },
        BytesPaint::Loading => loading_disc(theme, AvatarKind::Community, side).into_any_element(),
        BytesPaint::Default => composite_square_default(theme, side, community_seed),
    };
    let group = match bytes_paint_of(group_photo) {
        BytesPaint::Photo(bytes) => match photo_source(bytes) {
            Some(source) => {
                seeded(theme, group_name, AvatarKind::Group, Some(&source), circle, group_seed)
            }
            None => composite_circle_default(theme, circle, group_seed),
        },
        BytesPaint::Loading => loading_disc(theme, AvatarKind::Group, circle).into_any_element(),
        BytesPaint::Default => composite_circle_default(theme, circle, group_seed),
    };
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(
            div()
                .absolute()
                .left(px((size - side) / 2.0))
                .top(px((size - side) / 2.0))
                .child(square),
        )
        .child(
            div()
                .absolute()
                .left(px(offset - 2.0))
                .top(px(offset - 2.0))
                .size(px(circle + 4.0))
                .rounded_full()
                .bg(surface.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(group),
        )
}

/// The composite square's photo-less form: the
/// communities glyph (the standalone tile's mark, not
/// the group glyph the circle carries) centered in the
/// square in the community seed's tint pair, the
/// construction [`community_composite`] records.
fn composite_square_default(theme: Theme, side: f32, seed: u8) -> AnyElement {
    let side = if side.is_finite() { side.clamp(0.0, 16_384.0) } else { 0.0 };
    let pair = pair_for(theme, AvatarKind::Community, seed);
    let (glyph_origin, glyph_size) = composite_glyph_geometry(side);
    div()
        .size(px(side))
        .flex_none()
        .rounded(px(AvatarKind::Community.radius(side)))
        .bg(pair.disc.gpui())
        .relative()
        .child(div().absolute().left(px(glyph_origin)).top(px(glyph_origin)).child(glyph(
            Icon::Communities,
            glyph_size,
            pair,
        )))
        .into_any_element()
}

/// The composite circle's photo-less form: the group
/// glyph at the group proportion of the diameter in the
/// group seed's tint pair.
fn composite_circle_default(theme: Theme, circle: f32, seed: u8) -> AnyElement {
    // A stray circle measure rests finite instead of
    // painting an unbounded disc and glyph.
    let circle = if circle.is_finite() { circle.clamp(0.0, 16_384.0) } else { 0.0 };
    let pair = pair_for(theme, AvatarKind::Group, seed);
    div()
        .size(px(circle))
        .flex_none()
        .rounded_full()
        .bg(pair.disc.gpui())
        .flex()
        .items_center()
        .justify_center()
        .child(glyph(Icon::Group, circle * default_glyph_ratio(AvatarKind::Group), pair))
        .into_any_element()
}

/// The default glyph's box as a share of the disc (or
/// the community tile), measured on the frozen native
/// chat list and communities frames: the person
/// silhouette and the channel mark span half the disc,
/// the group and communities silhouettes a little over
/// half, and the Meta AI flower fills its white disc
/// the way the official avatar picture does. The glyph
/// ink inside its box is narrower than the box (the
/// group ink spans the box whole, the person ink about
/// two thirds of it), so these shares land the ink at
/// the native register instead of the oversized marks
/// the earlier 0.67 and 0.72 shares painted.
fn default_glyph_ratio(kind: AvatarKind) -> f32 {
    match kind {
        AvatarKind::Person | AvatarKind::Channel | AvatarKind::Own => 0.50,
        AvatarKind::Group | AvatarKind::Community => 0.54,
        AvatarKind::MetaAi => 0.72,
    }
}

/// The photo-less form: the kind's mark on its disc (or
/// the community rounded square), at
/// [`default_glyph_ratio`]. A person paints the
/// silhouette whatever the name, a group the group
/// silhouette on its circle, and Meta AI the official
/// flower on its white disc. Only an identity known to
/// have no picture reaches this form; a delivered photo
/// and a fetch in flight paint through [`seeded_state`]
/// before it.
/// The default mark at an explicit glyph measure:
/// `mark` carries the hero disc form, `None` the
/// standing small-seat register whole.
fn default_mark_at(
    theme: Theme,
    _name: &str,
    kind: AvatarKind,
    size: f32,
    seed: u8,
    mark: Option<()>,
) -> gpui::Div {
    let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
    let pair = pair_for(theme, kind, seed);
    let hero = mark.is_some() && matches!(kind, AvatarKind::Person | AvatarKind::Own);
    let disc = div()
        .size(px(size))
        .flex_none()
        .rounded(px(kind.radius(size)))
        .bg(pair.disc.gpui())
        .flex()
        .items_center()
        .justify_center()
        .text_color(pair.glyph.gpui())
        .when(hero, |disc| disc.relative().overflow_hidden());
    if hero {
        return disc.child(hero_silhouette(size, pair));
    }
    let glyph_size = size * default_glyph_ratio(kind);
    let mark_el = match kind {
        AvatarKind::Person | AvatarKind::Own => glyph(Icon::Person, glyph_size, pair),
        AvatarKind::Group => glyph(Icon::Group, glyph_size, pair),
        AvatarKind::Channel => glyph(Icon::Channel, glyph_size, pair),
        AvatarKind::Community => glyph(Icon::Communities, glyph_size, pair),
        AvatarKind::MetaAi => icons::element_meta_ai(glyph_size),
    };
    disc.child(mark_el)
}

/// One filled vector glyph in the pair's glyph tone: the
/// silhouette and group marks are filled shapes in native,
/// never outline icons. Every seat here centers the mark
/// in a disc or tile, so it paints through
/// [`icons::element_centered_ink`]: the ink center lands
/// on the disc center, the egui `draw_centered_ink`
/// split, instead of the design grid alone reading the
/// Communities, person and group marks high. Layout
/// icons elsewhere keep grid placement.
fn glyph(icon: Icon, size: f32, pair: AvatarPair) -> AnyElement {
    icons::element_centered_ink(icon, size, pair.glyph, true)
}

/// The tint pair a kind paints in: identity hues for
/// person, group and community; the neutral own-account
/// pair for channel and the own account; and for Meta
/// AI the white disc its official avatar picture
/// carries, identical in both schemes, the gradient
/// flower laid over it. The glyph tone stands unused
/// for Meta AI, whose flower paints its own ramp.
fn pair_for(theme: Theme, kind: AvatarKind, seed: u8) -> AvatarPair {
    match kind {
        AvatarKind::Person | AvatarKind::Group | AvatarKind::Community => theme.avatar_pair(seed),
        AvatarKind::Channel | AvatarKind::Own => theme.own_avatar_pair(),
        AvatarKind::MetaAi => AvatarPair {
            disc: Color::opaque(0xff_ffff),
            glyph: Color::opaque(0xff_ffff),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Scheme;

    #[test]
    fn composite_geometry_inscribes_the_group_circle() {
        // The 49 pt list seat: square 46.55, circle 25.137
        // ending flush with the square's bottom right edge.
        let (side, circle, offset) = composite_geometry(49.0);
        assert!((side - 46.55).abs() < 0.001);
        assert!((circle - side * 0.54).abs() < 0.001);
        assert!((offset + circle - ((49.0 - side) / 2.0 + side)).abs() < 0.001);
        assert!(offset > 0.0 && offset + circle < 49.0);
        assert_eq!(composite_geometry(f32::NAN), (0.0, 0.0, 0.0));
        assert_eq!(composite_glyph_geometry(-1.0), (0.0, 0.0));
    }

    #[test]
    fn composite_glyph_stands_centered_in_the_square() {
        // Owner rule, 12 Dec 2026: the community glyph
        // stays in the middle of its square no matter
        // what the group circle overlaps. Origin plus
        // half the glyph size is half the side, both
        // axes, at the list seat and off it.
        for size in [49.0_f32, 40.0, 64.0] {
            let (side, _, _) = composite_geometry(size);
            let (origin, glyph) = composite_glyph_geometry(side);
            assert!((glyph - side * 0.64).abs() < 0.001);
            assert!((origin + glyph / 2.0 - side / 2.0).abs() < 0.001);
            assert!((origin - (side - glyph) / 2.0).abs() < 0.001);
        }
    }

    #[test]
    fn composite_overlay_leaves_the_centered_glyph_readable() {
        // The 2a1bdbdf capture: the Weekend Hikers square
        // read as an empty dark tile because the 0.68
        // circle and its ring covered the centered glyph
        // whole. The overlay now leaves the glyph's
        // center outside the ring and its top clear of
        // the ring's top edge, at the list seat and off
        // it, while the glyph stays exactly centered.
        for size in [49.0_f32, 40.0, 64.0] {
            let (side, circle, offset) = composite_geometry(size);
            let (origin, glyph) = composite_glyph_geometry(side);
            // Square-local centers: the glyph's is the
            // square's, the circle's sits bottom right.
            let square_left = (size - side) / 2.0;
            let glyph_center = square_left + origin + glyph / 2.0;
            let circle_center = offset + circle / 2.0;
            let ring_radius = circle / 2.0 + 2.0;
            let center_gap = (circle_center - glyph_center) * std::f32::consts::SQRT_2;
            assert!(center_gap > ring_radius, "size {size}: gap {center_gap} ring {ring_radius}");
            // The glyph box top stands above the ring's
            // top edge by a readable band, not a sliver.
            let glyph_top = square_left + origin;
            let ring_top = offset - 2.0;
            assert!(ring_top - glyph_top > side * 0.2, "size {size}");
        }
    }

    #[test]
    fn default_glyph_ratios_keep_the_native_register() {
        // The frozen native frames: silhouette marks at
        // about half the disc, never the oversized 0.67
        // and 0.72 shares, and the Meta AI flower
        // filling its white disc. The group stays a
        // circle and the community the one rounded
        // square at every seat.
        assert_eq!(default_glyph_ratio(AvatarKind::Person), 0.50);
        assert_eq!(default_glyph_ratio(AvatarKind::Own), 0.50);
        assert_eq!(default_glyph_ratio(AvatarKind::Channel), 0.50);
        assert_eq!(default_glyph_ratio(AvatarKind::Group), 0.54);
        assert_eq!(default_glyph_ratio(AvatarKind::Community), 0.54);
        assert_eq!(default_glyph_ratio(AvatarKind::MetaAi), 0.72);
        for kind in [
            AvatarKind::Person,
            AvatarKind::Group,
            AvatarKind::Channel,
            AvatarKind::Own,
            AvatarKind::MetaAi,
        ] {
            assert_eq!(kind.radius(49.0), 24.5);
        }
        assert_eq!(AvatarKind::Community.radius(49.0), 11.0);
        // The hero disc alone stands the landing
        // frame's full default form at 128 pt: head
        // 42.5 pt over the 83 by 58 pt shoulder dome,
        // the dome centre 47.5 pt under the disc centre
        // so the disc clips its lower arc.
        let (head_d, head_left, head_top, sh_w, sh_h, sh_left, sh_top) =
            hero_silhouette_geometry(128.0);
        assert!((head_d - 42.5).abs() < 0.01);
        assert!((head_left + head_d / 2.0 - 64.0).abs() < 0.01);
        assert!((head_top - 31.5).abs() < 0.01);
        assert!((sh_w - 83.0).abs() < 0.01);
        assert!((sh_h - 58.0).abs() < 0.01);
        assert!((sh_left + sh_w / 2.0 - 64.0).abs() < 0.01);
        assert!((sh_top + sh_h / 2.0 - 111.5).abs() < 0.01);
        assert_eq!(hero_silhouette_geometry(f32::NAN).0, 0.0);
    }

    #[test]
    fn seed_is_stable_per_identity() {
        // The wire identity derivation is the egui
        // `jid_id(jid) % 251` whole, pinned on fixture
        // addresses so a seat deriving from the JID lands
        // on the chat row tint for that identity.
        assert_eq!(seed_for_identity("10000000001@s.whatsapp.net"), 121);
        assert_eq!(seed_for_identity("10000000002@s.whatsapp.net"), 234);
        assert_eq!(seed_for_identity("120363000000000000@g.us"), 128);
        assert_eq!(seed_for("Emma Wilson"), seed_for(" emma wilson "));
        assert_ne!(seed_for("Emma"), seed_for("Ben"));
        // The push-name marker is not part of the identity:
        // a seat carrying it and a seat carrying the plain
        // name paint the same silhouette, so they keep the
        // same hue too, for a named sender and a bare
        // number alike.
        assert_eq!(seed_for("~Ben"), seed_for("Ben"));
        assert_eq!(seed_for(" ~ ben "), seed_for("Ben"));
        assert_eq!(seed_for("~+1 555-010-2030"), seed_for("+1 555-010-2030"));
        // Case folding is Unicode, not ASCII only: a name
        // whose first letter is non-ASCII keeps its hue
        // across case variants.
        assert_eq!(seed_for("\u{00c9}lodie"), seed_for("\u{00e9}lodie"));
    }

    #[test]
    fn photo_source_sniffs_the_encoded_format() {
        // The fixture PNG claims a source; unknown,
        // empty or header-truncated bytes claim none, so
        // the default form paints instead of a broken img
        // or an unbounded decode.
        assert!(photo_source(crate::model::DEMO_PHOTO_PNG).is_some());
        assert!(photo_source(&[0xff, 0xd8, 0xff, 0xe0, 0, 0]).is_none());
        assert!(photo_source(b"RIFF\x00\x00\x00\x00WEBP").is_none());
        assert!(photo_source(b"not an image").is_none());
        assert!(photo_source(&[]).is_none());
        // A header past the decode side bound claims no
        // source on either seat, avatar or media: the
        // capped re-encode failing must not fall back
        // to the original bytes.
        let mut wide: Vec<u8> = Vec::new();
        image::DynamicImage::new_rgb8(8193, 1)
            .write_to(&mut std::io::Cursor::new(&mut wide), image::ImageFormat::Png)
            .unwrap();
        assert!(photo_source(&wide).is_none());
        assert!(media_source(&wide).is_none());
        assert!(media_source(crate::model::DEMO_PHOTO_PNG).is_some());
        // The labelled demo media thumbnails claim a
        // media source whole: the sniffed JPEG format
        // and the 600x400 canvas stand inside every
        // decode bound, so the demo tiles paint pixels
        // instead of falling back to the placeholder.
        assert!(media_source(crate::model::DEMO_MEDIA_PHOTO_JPEG).is_some());
        assert!(media_source(crate::model::DEMO_MEDIA_VIDEO_POSTER_JPEG).is_some());
        // A small canvas padded past the encoded cap
        // claims no source on either seat either: the
        // refusal lands before the copy into the
        // source, so the padding is never duplicated
        // per paint. The cap value itself is asserted
        // at the bound in the asset cache tests; here
        // one byte past the same 32 MiB stands.
        let mut padded = crate::model::DEMO_PHOTO_PNG.to_vec();
        padded.resize(32 * 1024 * 1024 + 1, 0);
        assert!(photo_source(&padded).is_none());
        assert!(media_source(&padded).is_none());
    }

    #[test]
    fn for_chat_reads_the_flag_before_the_group_kind() {
        let model = crate::model::DemoModel::demo();
        let kind_of = |id: u32| AvatarKind::for_chat(model.chat(crate::model::ChatId(id)).unwrap());
        // The labelled demo Meta AI fixture, a demo group
        // and a direct chat, in the egui dispatch order.
        assert_eq!(kind_of(8), AvatarKind::MetaAi);
        assert_eq!(kind_of(2), AvatarKind::Group);
        assert_eq!(kind_of(1), AvatarKind::Person);
        // The rest of the egui dispatch: a channel wears
        // the channel glyph and the self chat the neutral
        // own form, never a person silhouette in a tint pair.
        let mut channel = model.chat(crate::model::ChatId(1)).unwrap().clone();
        channel.kind = crate::model::ChatKind::Channel;
        assert_eq!(AvatarKind::for_chat(&channel), AvatarKind::Channel);
        let mut own = model.chat(crate::model::ChatId(1)).unwrap().clone();
        own.own = true;
        assert_eq!(AvatarKind::for_chat(&own), AvatarKind::Own);
    }

    #[test]
    fn loading_never_paints_the_default_form() {
        // The egui three-state rule: a fetch in flight
        // paints the plain tile disc for every kind, the
        // default silhouette and glyph forms
        // only for an identity known to have no picture,
        // and a landed photo paints itself. The older
        // Option seat keeps reading None as known-absent.
        let source = photo_source(crate::model::DEMO_PHOTO_PNG).unwrap();
        for kind in [
            AvatarKind::Person,
            AvatarKind::Group,
            AvatarKind::Channel,
            AvatarKind::Community,
            AvatarKind::Own,
            AvatarKind::MetaAi,
        ] {
            assert!(matches!(paint_of(AvatarPhoto::Loading), Paint::Loading));
            assert!(matches!(paint_of(AvatarPhoto::Absent), Paint::Default));
            assert!(matches!(paint_of(AvatarPhoto::Photo(&source)), Paint::Photo(_)));
            // The loading disc keeps the kind's shape: the
            // community rounded square, a disc for the rest,
            // the group and Meta AI circles included.
            let want = if kind == AvatarKind::Community { 11.0 } else { 24.5 };
            assert_eq!(kind.radius(49.0), want);
        }
        assert!(matches!(paint_of(AvatarPhoto::from(None::<&ImageSource>)), Paint::Default));
        assert!(matches!(paint_of(AvatarPhoto::from(Some(&source))), Paint::Photo(_)));
        // The source-seat dispatch whole: a landed
        // source wins over a stale loading flag, no
        // source mid-fetch loads, and no source with no
        // fetch standing is the known-absent default.
        assert!(matches!(
            paint_of(avatar_photo_source_state(Some(&source), true)),
            Paint::Photo(_)
        ));
        assert!(matches!(paint_of(avatar_photo_source_state(None, true)), Paint::Loading));
        assert!(matches!(paint_of(avatar_photo_source_state(None, false)), Paint::Default));
    }

    #[test]
    fn drawer_seats_carry_the_loading_state_whole() {
        // The hero reads photo bytes, member rows a name
        // alone; both seats tell a fetch in flight from
        // a picture known absent, the egui dispatch.
        let bytes: PhotoBytes = std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG);
        assert!(matches!(bytes_paint_of(&AvatarPhotoBytes::Loading), BytesPaint::Loading));
        assert!(matches!(bytes_paint_of(&AvatarPhotoBytes::Absent), BytesPaint::Default));
        let state = AvatarPhotoBytes::Photo(bytes.clone());
        assert!(matches!(
            bytes_paint_of(&state),
            BytesPaint::Photo(got) if std::ptr::eq(got, &bytes[..])
        ));
        // Cloning the owned state shares the one
        // allocation: a refcount, never a byte copy.
        let cloned = state.clone();
        assert!(matches!(
            &cloned,
            AvatarPhotoBytes::Photo(got) if std::sync::Arc::ptr_eq(got, &bytes)
        ));
        // The model Option seat keeps reading None as
        // known-absent and Some as the photo, sharing
        // the same allocation either way it arrives.
        assert!(matches!(
            bytes_paint_of(&AvatarPhotoBytes::from(None::<&PhotoBytes>)),
            BytesPaint::Default
        ));
        assert!(matches!(
            &AvatarPhotoBytes::from(Some(&bytes)),
            AvatarPhotoBytes::Photo(got) if std::sync::Arc::ptr_eq(got, &bytes)
        ));
        assert!(matches!(
            &AvatarPhotoBytes::from(Some(bytes.clone())),
            AvatarPhotoBytes::Photo(got) if std::sync::Arc::ptr_eq(got, &bytes)
        ));
        // Unclaimed bytes paint the default form, never
        // a broken image or the loading disc.
        assert!(photo_source(b"not an image").is_none());
    }

    #[test]
    fn kinds_pick_their_native_pair_and_shape() {
        let dark = Theme::for_scheme(Scheme::Dark);
        let light = Theme::for_scheme(Scheme::Light);
        // Own and channel share the neutral pair in both
        // schemes; Meta AI paints the white disc of its
        // official avatar in both, never the neutral
        // gray; a person keeps the hue slot across
        // schemes while the register changes.
        for kind in [AvatarKind::Own, AvatarKind::Channel] {
            assert_eq!(pair_for(dark, kind, 3), dark.own_avatar_pair());
            assert_eq!(pair_for(light, kind, 3), light.own_avatar_pair());
        }
        for theme in [dark, light] {
            assert_eq!(pair_for(theme, AvatarKind::MetaAi, 3).disc, Color::opaque(0xff_ffff));
            assert_ne!(pair_for(theme, AvatarKind::MetaAi, 3), theme.own_avatar_pair());
        }
        assert_ne!(pair_for(dark, AvatarKind::Person, 3), pair_for(light, AvatarKind::Person, 3));
        assert_eq!(AvatarKind::Person.radius(49.0), 24.5);
        assert_eq!(AvatarKind::Community.radius(49.0), 11.0);
    }
}
