//! Media surfaces for the GPUI rewrite: the media gallery
//! (global and per chat), the photo and video viewer overlay,
//! the attach picker with its staged tray, the emoji, sticker
//! and GIF picker, the camera capture dialog, and the
//! location, contact, poll and event pickers the attach menu
//! opens.
//!
//! Discipline, following `primitives` and `info_dock`: pure
//! state structs the caller entity owns ([`GalleryState`],
//! [`ViewerState`], [`PickerState`], the drafts), and stateless
//! render helpers that build a fresh element tree from that
//! state plus caller-resolved items each frame. One
//! [`MediaAction`] per tap goes back through a plain function
//! pointer wired with `Context::listener`, so ownership stays
//! in one place. Text entry itself belongs to the composer
//! text field: form rows here paint the caller's value and ask
//! for focus with [`MediaAction::FocusField`], they never edit.
//!
//! Images follow the GPUI-CE docs: `img(source)` starts loading
//! at first layout and draws nothing until the pixels land, so
//! every tile sets an explicit size plus a `with_loading` and
//! `with_fallback` placeholder, `ObjectFit::Cover` for grid
//! tiles and `ObjectFit::Contain` in the viewer. Galleries
//! scope their decoded thumbnails with
//! `image_cache(retain_all(id))`, one cache id per gallery, so
//! closing the gallery drops its cache instead of growing the
//! app-wide one. A string source is read as a URL when it
//! parses as one and as an asset path otherwise; callers with
//! local files pass a `PathBuf` source so a drive path is never
//! mistaken for a scheme.
//!
//! Anatomy and wording port the settled egui surfaces, not new
//! inventions: the gallery grid is three square columns at
//! drawer width with a 4 pt gap, tabs carry the accent
//! underline, the item menu offers Forward, Star, Download,
//! Show in chat and Delete gated exactly like the egui gallery
//! (view-once is never forwarded or downloaded and its content
//! is never painted, channels carry no forward or star), the
//! viewer header carries the same gating plus the egui
//! overflow sheet (message info on my own media outside
//! a channel, delete for me), the attach rows are Photo
//! & video, Document, Camera, Audio,
//! Location, Contact, Create poll and Create event, and the
//! empty states keep the native wording. The GIF tab lists
//! only GIFs already on this device: there is no GIPHY or any
//! other remote GIF provider, by owner ruling.
//!
//! No fake final data: every list is caller-supplied and an
//! empty list renders its empty state, never invented media,
//! contacts, places or stickers. Glyphs stand in for the WDS
//! SVG icons until the asset pipeline lands, the same stand-in
//! the other surfaces use. Light and dark paint through the
//! same code from [`Theme`] tokens; no raw colors live here.

use std::collections::BTreeSet;

use gpui::{
    div, image_cache, img, prelude::*, px, retain_all, uniform_list, AnyElement, Context, Div,
    FontWeight, ImageSource, KeyDownEvent, MouseButton, ObjectFit, Role, SharedString, Stateful,
    StyledImage, Toggled,
};

use crate::a11y;
use crate::i18n::{self, Locale};
use crate::icons::{self, Icon};
use crate::model::{civil_from_wall_minutes, ChatId, Message, MessageKind, StatusId};
use crate::primitives::{contains_lowercased, surface, NavKey, CONTEXT_PAD_Y, CONTEXT_ROW_H};
use crate::theme::{Color, Theme, ON_SCRIM};

// ----------------------------------------------------------------
// Geometry
// ----------------------------------------------------------------

/// Gallery grid gap, the egui gallery's 4 pt.
pub const GRID_GAP: f32 = 4.0;
/// Narrowest a gallery cell may shrink before a column drops.
pub const GRID_MIN_CELL: f32 = 120.0;
/// Gallery tab strip height (egui gallery tabs).
pub const TAB_H: f32 = 34.0;
/// Item menu width (egui gallery context menu).
pub const ITEM_MENU_W: f32 = 220.0;
/// Picker panel width: emoji, sticker and GIF grids size off it.
pub const PICKER_W: f32 = 380.0;
/// Emoji grid columns at picker width.
pub const EMOJI_COLS: usize = 8;
/// Sticker grid columns at picker width.
pub const STICKER_COLS: usize = 4;
/// GIF grid columns at picker width.
pub const GIF_COLS: usize = 2;
/// Most options a poll may carry, the native cap.
pub const POLL_MAX_OPTIONS: usize = 12;
/// Map zoom bounds for the location picker.
pub const MAP_ZOOM_MIN: u8 = 3;
/// Map zoom bounds for the location picker.
pub const MAP_ZOOM_MAX: u8 = 19;

/// Columns for a gallery content width: three at drawer width,
/// more as a global gallery widens, never fewer than three so
/// the per-chat anatomy stays the native one.
#[must_use]
pub fn grid_columns(content_width: f32) -> usize {
    if !content_width.is_finite() {
        return 3;
    }
    let cols = ((content_width + GRID_GAP) / (GRID_MIN_CELL + GRID_GAP)).floor();
    (cols as usize).clamp(3, 6)
}

/// Square cell edge for a content width and column count.
#[must_use]
pub fn grid_cell(content_width: f32, columns: usize) -> f32 {
    // A stray non-finite width rests at the cell floor
    // instead of painting an unbounded tile.
    if !content_width.is_finite() {
        return 48.0;
    }
    let columns = columns.max(1) as f32;
    ((content_width - GRID_GAP * (columns - 1.0)) / columns).clamp(48.0, 16_384.0)
}

/// Columns and cell edge for a gallery panel: the grid
/// stands inside the panel's side inset on both edges,
/// so the row measure is the panel width less both
/// insets, the egui gallery sizing off the width its
/// layout leaves it. Sizing off the full panel width
/// painted the row one inset pair wider than the panel
/// and cut the last column at the panel edge.
#[must_use]
pub fn grid_geometry(panel_width: f32, inset: f32) -> (usize, f32) {
    // Stray measures rest finite instead of
    // collapsing the gallery grid to its floor.
    let panel_width =
        if panel_width.is_finite() { panel_width.clamp(0.0, 16_384.0) } else { 0.0 };
    let inset = if inset.is_finite() { inset.clamp(0.0, 16_384.0) } else { 0.0 };
    let content_width = (panel_width - inset * 2.0).max(0.0);
    let columns = grid_columns(content_width);
    (columns, grid_cell(content_width, columns))
}

// ----------------------------------------------------------------
// Media items
// ----------------------------------------------------------------

/// One media message, gallery-side. The caller maps backend
/// messages onto this; ids stay stable across frames so
/// selection, menus and the viewer can key on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MediaId(pub u64);

/// What one gallery item is. Document and link payloads ride
/// the variant because only their rows read them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaKind {
    /// A photo.
    Photo,
    /// A video with its duration in whole seconds.
    Video {
        /// Duration in seconds, for the cell label and seek bar.
        duration_secs: u32,
    },
    /// A GIF already on this device. Never fetched from a
    /// remote provider.
    Gif {
        /// Duration in seconds; zero for a still loop label.
        duration_secs: u32,
    },
    /// A sticker.
    Sticker,
    /// A carousel template message: media in the core
    /// gallery set, painted as its placeholder cell and
    /// located in the stream on tap, the egui cell whole.
    Carousel,
    /// A document row.
    Document {
        /// File name as shared.
        name: String,
        /// Size in bytes when the wire stated one,
        /// formatted at render; `None` paints no size
        /// rather than an invented zero.
        size_bytes: Option<u64>,
        /// Page count when the document carries one.
        page_count: Option<u32>,
    },
    /// A shared link row.
    Link {
        /// The URL as shared; opened through the system opener.
        url: String,
        /// Preview title, empty when no preview resolved.
        title: String,
    },
}

impl MediaKind {
    /// Short kind label for accessibility and tile captions.
    #[must_use]
    pub fn label(&self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Photo => "message.photo",
                Self::Video { .. } => "message.video",
                Self::Gif { .. } => "message.gif",
                Self::Sticker => "stickers.sticker",
                Self::Carousel => "message.carousel",
                Self::Document { .. } => "message.document",
                Self::Link { .. } => "event.link",
            },
            locale,
        )
    }

    /// Whether the viewer overlay can open this kind. Documents
    /// download and links open externally, like the egui
    /// gallery; they never enter the viewer.
    #[must_use]
    pub const fn viewable(&self) -> bool {
        matches!(self, Self::Photo | Self::Video { .. } | Self::Gif { .. } | Self::Sticker)
    }

    /// Duration for the seek bar, when the kind has one.
    #[must_use]
    pub const fn duration_secs(&self) -> Option<u32> {
        match self {
            Self::Video { duration_secs } | Self::Gif { duration_secs } => Some(*duration_secs),
            _ => None,
        }
    }

    /// Whether the viewer stage plays a moving picture
    /// for this kind: a video, or a GIF looping under
    /// the same player. The frame, the transport and
    /// the failure line all read this, so a GIF never
    /// stands on its poster while its player runs.
    #[must_use]
    pub const fn has_playback(&self) -> bool {
        matches!(self, Self::Video { .. } | Self::Gif { .. })
    }

    /// The gallery kind one port message stands as, or
    /// `None` when it stands on no tab. A GIF rides the
    /// wire as a video with gif playback, and files as
    /// a GIF here, so it counts and paints on the
    /// Photos tab with its badge instead of borrowing
    /// the Videos tab's play disc and duration chip;
    /// a text or voice message carrying a link stands
    /// as its link row, the carried link the caller
    /// extracted. The shell gallery and the proof
    /// shots map through this one rule, so the shot
    /// can never file a message the gallery would not.
    #[must_use]
    pub fn from_message(message: &Message, link: Option<&MediaLink>) -> Option<Self> {
        match message.kind {
            MessageKind::Image => Some(Self::Photo),
            // A sticker stands on the media tab under
            // its own kind and label, the core gallery
            // set whole, never as a photo.
            MessageKind::Sticker => Some(Self::Sticker),
            // A carousel stands on the media tab under
            // its own kind, the core gallery set whole:
            // its cell is the blocks placeholder and its
            // tap locates the message, never a viewer.
            MessageKind::Carousel => Some(Self::Carousel),
            MessageKind::Video if message.gif_playback => {
                Some(Self::Gif { duration_secs: message.video_secs })
            }
            MessageKind::Video => Some(Self::Video { duration_secs: message.video_secs }),
            MessageKind::Document => Some(Self::Document {
                // The file name rides its own field; the
                // body is the caption. The size and page
                // count land through
                // `MediaItem::apply_message_media`.
                name: message.document_name.clone().unwrap_or_default(),
                size_bytes: None,
                page_count: None,
            }),
            MessageKind::Text
            | MessageKind::Voice
            | MessageKind::Audio
            | MessageKind::Location
            | MessageKind::Contact
            | MessageKind::Unsupported
            | MessageKind::Poll
            | MessageKind::Event
            | MessageKind::Order
            | MessageKind::Product
            | MessageKind::Buttons
            | MessageKind::ListMsg
            | MessageKind::Unavailable
            | MessageKind::Notice
            | MessageKind::System => {
                link.map(|link| Self::Link { url: link.url.clone(), title: link.title.clone() })
            }
        }
    }
}

/// Where one item's pixels stand. The caller resolves this
/// from the download and decode pipeline; the tile paints the
/// honest state instead of pretending content exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoadState {
    /// Pixels resolved; paint the thumbnail or full image.
    #[default]
    Ready,
    /// Fetch or decode in flight.
    Loading,
    /// The load failed; the tile says so and offers a retry
    /// through the item menu's Download row.
    Failed,
    /// Not downloaded yet; the tile offers the download.
    NotDownloaded,
}

/// A link one gallery item carries beside its own kind:
/// a photo or document whose caption states a URL stands
/// on the Links tab too, the core gallery rule, without
/// becoming a second item for the same message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaLink {
    /// The URL as shared; opened through the system opener.
    pub url: String,
    /// Preview title, empty when no preview resolved.
    pub title: String,
}

/// One gallery item, caller-resolved. `thumb` and `full` are
/// GPUI image sources (a `PathBuf` for local files, an
/// `Arc<Image>` for encoded bytes, a URL string only for
/// genuinely remote media). View-once items must arrive with
/// both sources `None`: their content is never painted here.
#[derive(Clone)]
pub struct MediaItem {
    /// Stable id, the backend message id.
    pub id: MediaId,
    /// Owning chat, for the global gallery's scope filter and
    /// Show in chat. `None` only for items with no chat, which
    /// the global gallery still lists.
    pub chat: Option<ChatId>,
    /// Chat name line, shown in the global gallery only.
    pub chat_name: String,
    /// Sender line ("You" for own media, caller-resolved).
    pub sender: String,
    /// Date label beside the sender, caller-formatted.
    pub date_label: String,
    /// Caption text; empty hides the caption line.
    pub caption: String,
    /// What the item is.
    pub kind: MediaKind,
    /// A link the message carries beside its kind (a
    /// caption URL, an attached preview); the Links tab
    /// and Copy link read it. A pure link item carries
    /// the same pair in its kind instead.
    pub link: Option<MediaLink>,
    /// Thumbnail source for grid tiles and the viewer strip.
    pub thumb: Option<ImageSource>,
    /// Full-size source for the viewer; falls back to `thumb`.
    pub full: Option<ImageSource>,
    /// Pixel state for the tile and viewer placeholders.
    pub load: LoadState,
    /// Download progress in `0.0..=1.0` while downloading.
    pub progress: Option<f32>,
    /// Starred in its chat.
    pub starred: bool,
    /// View-once: placeholder tile, no forward, no download.
    pub view_once: bool,
    /// Sent by me; drives the Delete row outside channels.
    pub mine: bool,
    /// The item's own chat is a channel. The global
    /// gallery mixes chats, so this standing rides the
    /// item itself: a channel post standing in the
    /// global gallery keeps the channel gating (no
    /// forward, no star, delete only for mine) instead
    /// of borrowing the scope's, the egui gallery menu
    /// rule read against the message's own chat.
    pub in_channel: bool,
}

// `ImageSource` has no `Debug`; report only whether a source
// is present so the item keeps a usable `Debug` for callers.
impl std::fmt::Debug for MediaItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaItem")
            .field("id", &self.id)
            .field("chat", &self.chat)
            .field("chat_name", &self.chat_name)
            .field("sender", &self.sender)
            .field("date_label", &self.date_label)
            .field("caption", &self.caption)
            .field("kind", &self.kind)
            .field("link", &self.link)
            .field("thumb", &self.thumb.as_ref().map(|_| "<image>"))
            .field("full", &self.full.as_ref().map(|_| "<image>"))
            .field("load", &self.load)
            .field("progress", &self.progress)
            .field("starred", &self.starred)
            .field("view_once", &self.view_once)
            .field("mine", &self.mine)
            .field("in_channel", &self.in_channel)
            .finish()
    }
}

impl MediaItem {
    /// A ready photo with no caption; set the rest as needed.
    #[must_use]
    pub fn photo(id: u64, sender: impl Into<String>, date_label: impl Into<String>) -> Self {
        Self {
            id: MediaId(id),
            chat: None,
            chat_name: String::new(),
            sender: sender.into(),
            date_label: date_label.into(),
            caption: String::new(),
            kind: MediaKind::Photo,
            link: None,
            thumb: None,
            full: None,
            load: LoadState::Ready,
            progress: None,
            starred: false,
            view_once: false,
            mine: false,
            in_channel: false,
        }
    }

    /// The source the viewer paints, full size when resolved.
    #[must_use]
    pub fn viewer_source(&self) -> Option<&ImageSource> {
        if self.view_once {
            return None;
        }
        self.full.as_ref().or(self.thumb.as_ref())
    }

    /// The source a grid tile or viewer-strip cell paints:
    /// the thumbnail when one resolved, else the full image
    /// cover-cropped into the cell. A caller that resolved
    /// only full-size pixels (the model thumbnail path
    /// below) must not leave the tile a placeholder while
    /// the viewer paints the same item.
    #[must_use]
    pub fn tile_source(&self) -> Option<&ImageSource> {
        if self.view_once {
            return None;
        }
        self.thumb.as_ref().or(self.full.as_ref())
    }

    /// Resolve this item's pixels from encoded photo bytes,
    /// the model shape (`photo_thumbnail` on the wire, the
    /// shared `PhotoBytes` in the port model): the format is
    /// sniffed from the magic bytes through the one shared
    /// sniffer, never assumed from the caller. Sniffed bytes
    /// stand as both thumbnail and full source (the tile
    /// cover-crops, the viewer contains) and the item is
    /// [`LoadState::Ready`]; bytes no known format claims
    /// clear both sources and read [`LoadState::Failed`],
    /// so the tile says so instead of painting a broken
    /// image; `None` clears both and reads
    /// [`LoadState::NotDownloaded`]. View-once items never
    /// store a source here, whatever bytes arrive: their
    /// content is never painted on this surface.
    pub fn set_photo_bytes(&mut self, bytes: Option<&[u8]>) {
        self.progress = None;
        if self.view_once {
            self.thumb = None;
            self.full = None;
            return;
        }
        match bytes {
            Some(bytes) => match crate::avatar::media_source(bytes) {
                Some(source) => {
                    self.thumb = Some(source.clone());
                    self.full = Some(source);
                    self.load = LoadState::Ready;
                }
                None => {
                    self.thumb = None;
                    self.full = None;
                    self.load = LoadState::Failed;
                }
            },
            None => {
                self.thumb = None;
                self.full = None;
                self.load = LoadState::NotDownloaded;
            }
        }
    }

    /// [`set_photo_bytes`](Self::set_photo_bytes) as a
    /// builder, for the caller mapping model messages into
    /// gallery items in one expression.
    #[must_use]
    pub fn with_photo_bytes(mut self, bytes: Option<&[u8]>) -> Self {
        self.set_photo_bytes(bytes);
        self
    }

    /// Take this item's pixels and view-once flag from
    /// the port message it was mapped from: the same
    /// `media_bytes` the conversation tile and the
    /// drawer gallery paint, thumbnail first and full
    /// pixels once the fetch upgraded them. Only the
    /// image kinds resolve pixels here; a document's
    /// preview bytes stay on the message, because its
    /// gallery row paints no tile and must not read as
    /// a failed photo load, but its size and page count
    /// travel here: the row's size line reads them, the
    /// egui Docs row's meta, and the message is the one
    /// place the wire stated them. A size of zero or an
    /// absent page count states nothing, so a fact the
    /// caller already resolved stands. View-once items
    /// store no source, whatever the message carries.
    pub fn apply_message_media(&mut self, message: &Message) {
        self.view_once = message.view_once;
        if let MediaKind::Document { size_bytes, page_count, .. } = &mut self.kind {
            if message.document_size_bytes > 0 {
                *size_bytes = Some(message.document_size_bytes);
            }
            if message.document_page_count.is_some() {
                *page_count = message.document_page_count;
            }
        }
        if self.kind == MediaKind::Carousel {
            // The cell is its blocks placeholder, never
            // card content, the egui gallery cell whole,
            // so no card bytes stand on the item.
            self.set_photo_bytes(None);
        } else if matches!(
            self.kind,
            MediaKind::Photo | MediaKind::Video { .. } | MediaKind::Sticker | MediaKind::Gif { .. }
        ) {
            self.set_photo_bytes(message.paintable_media_bytes().map(|bytes| &bytes[..]));
        } else if self.view_once {
            self.thumb = None;
            self.full = None;
        }
    }

    /// Whether this item answers a gallery search query. The
    /// caller lowercases nothing; matching is case-insensitive
    /// over caption, sender, chat, file name and link text.
    /// A view-once item answers only on the lines its tile
    /// and row paint, sender, chat and a document name: its
    /// caption and carried link stay sealed here as they do
    /// on the tile, in the viewer and through
    /// [`link_payload`](Self::link_payload), so a search
    /// word can never probe content the gallery must not
    /// surface, the core rule that view-once content stays
    /// out of the gallery links.
    #[must_use]
    pub fn matches_query(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        // The same haystacks in the same order, held in
        // a fixed array: collecting them into a vector
        // allocated once per gallery item per search.
        let (kind_first, kind_second) = match &self.kind {
            MediaKind::Document { name, .. } => (Some(name.as_str()), None),
            MediaKind::Link { url, title } if !self.view_once => {
                (Some(url.as_str()), Some(title.as_str()))
            }
            _ => (None, None),
        };
        let link = if self.view_once { None } else { self.link.as_ref() };
        let haystacks = [
            Some(self.sender.as_str()),
            Some(self.chat_name.as_str()),
            (!self.view_once).then_some(self.caption.as_str()),
            kind_first,
            kind_second,
            link.map(|link| link.url.as_str()),
            link.map(|link| link.title.as_str()),
        ];
        haystacks.into_iter().flatten().any(|text| contains_lowercased(text, &query))
    }

    /// The link this item carries, from its kind or beside
    /// it; view-once content surfaces no link.
    #[must_use]
    pub fn link_payload(&self) -> Option<(&str, &str)> {
        if self.view_once {
            return None;
        }
        match &self.kind {
            MediaKind::Link { url, title } => Some((url, title)),
            _ => self.link.as_ref().map(|link| (link.url.as_str(), link.title.as_str())),
        }
    }
}

/// Where opening one gallery item lands. Viewable kinds
/// enter the viewer; documents download and links open
/// through the system opener, the egui gallery's paths;
/// view-once media is never painted here, so opening it
/// locates the message in its chat instead. A link whose
/// sender-stated URL the external allowlist refuses
/// locates its message too: the preview URL rides the
/// wire unchecked, and only the allowlist decides what
/// may reach the system opener, the egui gallery rule
/// its link rows open through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenRoute {
    /// Open the viewer overlay on the item.
    Viewer,
    /// Download the document through the port.
    Download,
    /// Open the link through the system opener.
    OpenLink(String),
    /// Locate the message in its chat (view-once, or a
    /// link the external allowlist refuses to open).
    LocateInChat,
}

/// The open route for one link URL: the system opener
/// only for a target the external allowlist admits
/// (http, https, tel, mailto, no whitespace or control
/// characters), the message itself for anything else a
/// sender stated.
fn link_route(url: &str) -> OpenRoute {
    if crate::platform::external_target_allowed(url) {
        OpenRoute::OpenLink(url.to_owned())
    } else {
        OpenRoute::LocateInChat
    }
}

/// The open route for one item, by kind and view-once flag.
#[must_use]
pub fn open_route(item: &MediaItem) -> OpenRoute {
    if item.view_once {
        return OpenRoute::LocateInChat;
    }
    match &item.kind {
        MediaKind::Photo | MediaKind::Video { .. } | MediaKind::Gif { .. } | MediaKind::Sticker => {
            OpenRoute::Viewer
        }
        MediaKind::Document { .. } => OpenRoute::Download,
        // The carousel cell locates its message in the
        // stream, where its cards answer, the egui
        // gallery cell whole.
        MediaKind::Carousel => OpenRoute::LocateInChat,
        MediaKind::Link { url, .. } => link_route(url),
    }
}

/// The open route for an item tapped on one tab: on the
/// Links tab the carried link opens, even when the item
/// itself is a photo or document whose caption stated
/// it, and a carried link the allowlist refuses locates
/// the message rather than falling through to the
/// item's own viewer or download; every other tab
/// follows the kind.
#[must_use]
pub fn open_route_on_tab(item: &MediaItem, tab: GalleryTab) -> OpenRoute {
    if tab == GalleryTab::Links {
        if let Some((url, _)) = item.link_payload() {
            return link_route(url);
        }
    }
    open_route(item)
}

/// Format a duration the way video cells and the seek bar
/// print it: `m:ss`, or `h:mm:ss` past an hour.
#[must_use]
pub fn format_duration(secs: u32) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Format a byte count for document rows, the egui
/// document row's treatment (`doc_size`, the bubble's
/// `human_size` whole): bytes below 1 KiB, whole KiB
/// below 1 MiB, one decimal past it.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// The host part of a URL for link rows without a preview
/// title, scheme and path stripped.
#[must_use]
pub fn link_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The title line one Links row paints: the preview
/// title trimmed, or the URL's host when the preview
/// stated none. The title rides the wire as the
/// sender's client read it off the page, padding and
/// line breaks included, so an untrimmed title paints
/// its padding on the row and a whitespace-only one
/// paints a blank title over its URL; the egui Links
/// rows and the dock gallery both trim before the
/// host fallback, and the full gallery reads the same
/// rule here, on its own link rows and the link a
/// captioned photo or document carries alike.
#[must_use]
pub fn link_row_title<'a>(url: &'a str, title: &'a str) -> &'a str {
    let title = title.trim();
    if title.is_empty() {
        link_host(url)
    } else {
        title
    }
}

/// The meta line one dock Docs row paints under the
/// file name: the stated size, the day and the clock,
/// the egui Docs row's meta whole. A size of zero
/// states nothing, so no invented zero stands where
/// the wire stated none, the full gallery row's rule;
/// today and an unstated day paint no day word, the
/// egui rule, yesterday reads in the caller's locale
/// and an older day label stands as the caller
/// resolved it. The dock row painted the clock alone,
/// so a document from another day read as one from
/// today and its size stood nowhere on the row.
#[must_use]
pub fn document_row_meta(size_bytes: u64, day_label: &str, clock: &str, locale: Locale) -> String {
    let mut parts: Vec<String> = Vec::new();
    if size_bytes > 0 {
        parts.push(format_bytes(size_bytes));
    }
    match day_label {
        "" | "Today" => {}
        "Yesterday" => parts.push(i18n::t("time.yesterday", locale).to_owned()),
        day => parts.push(day.to_owned()),
    }
    parts.push(clock.to_owned());
    parts.join(" \u{b7} ")
}

// ----------------------------------------------------------------
// Gallery state
// ----------------------------------------------------------------

/// Which gallery stands open: every chat's media, or one
/// chat's. The per-chat gallery is the info dock's media page
/// grown to full width; the global one adds the chat line to
/// each item and keeps Show in chat meaningful.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GalleryScope {
    /// Media from all chats.
    #[default]
    Global,
    /// Media from one chat.
    Chat {
        /// The chat whose media stands open.
        chat: ChatId,
        /// Chat name for the header.
        title: String,
    },
}

impl GalleryScope {
    /// Header title for the scope.
    #[must_use]
    pub fn title(&self, locale: Locale) -> &str {
        match self {
            Self::Global => i18n::t("profile.counts_media", locale),
            Self::Chat { title, .. } => title,
        }
    }

    /// Whether an item belongs to this scope.
    #[must_use]
    pub fn contains(&self, item: &MediaItem) -> bool {
        match self {
            Self::Global => true,
            Self::Chat { chat, .. } => item.chat == Some(*chat),
        }
    }

    /// Cache id for this scope's thumbnail cache. One cache
    /// per scope, so closing a gallery drops its thumbnails.
    #[must_use]
    pub const fn cache_id(&self) -> &'static str {
        match self {
            Self::Global => "media-gallery-global",
            Self::Chat { .. } => "media-gallery-chat",
        }
    }
}

/// One gallery tab. Photos and videos split, unlike the dock's
/// combined Media tab, because the full gallery is where a
/// long video list would otherwise bury the photos; documents
/// and links keep their native list rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GalleryTab {
    /// Photos, stickers and GIFs grid.
    #[default]
    Photos,
    /// Videos grid.
    Videos,
    /// Documents list.
    Documents,
    /// Links list.
    Links,
}

impl GalleryTab {
    /// All tabs in display order.
    pub const ALL: [Self; 4] = [Self::Photos, Self::Videos, Self::Documents, Self::Links];

    /// Tab label.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Photos => "gallery.tab_photos",
                Self::Videos => "gallery.tab_videos",
                Self::Documents => "gallery.tab_documents",
                Self::Links => "gallery.tab_links",
            },
            locale,
        )
    }

    /// Whether a kind belongs on this tab.
    #[must_use]
    pub const fn matches(self, kind: &MediaKind) -> bool {
        match self {
            Self::Photos => {
                matches!(
                    kind,
                    MediaKind::Photo | MediaKind::Sticker | MediaKind::Gif { .. } | MediaKind::Carousel
                )
            }
            Self::Videos => matches!(kind, MediaKind::Video { .. }),
            Self::Documents => matches!(kind, MediaKind::Document { .. }),
            Self::Links => matches!(kind, MediaKind::Link { .. }),
        }
    }

    /// Whether an item belongs on this tab. A photo or
    /// document carrying a caption link belongs on Links
    /// beside its own tab, the core counts rule; the
    /// kind-only [`matches`](Self::matches) cannot see it.
    #[must_use]
    pub fn matches_item(self, item: &MediaItem) -> bool {
        match self {
            Self::Links => item.link_payload().is_some(),
            _ => self.matches(&item.kind),
        }
    }

    /// Whether this tab paints the square grid or list rows.
    #[must_use]
    pub const fn is_grid(self) -> bool {
        matches!(self, Self::Photos | Self::Videos)
    }

    /// Empty-state pair (title, caption) for a tab with no
    /// items, scope-aware so the global gallery never claims
    /// "this chat".
    #[must_use]
    pub fn empty(self, global: bool, locale: Locale) -> (&'static str, &'static str) {
        let (title, body) = match (self, global) {
            (Self::Photos, true) => {
                ("gallery.empty_photos_title", "gallery.empty_photos_global_body")
            }
            (Self::Photos, false) => ("gallery.empty_photos_title", "gallery.empty_photos_body"),
            (Self::Videos, true) => {
                ("gallery.empty_videos_title", "gallery.empty_videos_global_body")
            }
            (Self::Videos, false) => ("gallery.empty_videos_title", "gallery.empty_videos_body"),
            (Self::Documents, true) => {
                ("profile.gallery_docs_empty", "gallery.empty_docs_global_body")
            }
            (Self::Documents, false) => {
                ("profile.gallery_docs_empty", "profile.gallery_docs_empty_body")
            }
            (Self::Links, true) => {
                ("profile.gallery_links_empty", "gallery.empty_links_global_body")
            }
            (Self::Links, false) => {
                ("profile.gallery_links_empty", "profile.gallery_links_empty_body")
            }
        };
        (i18n::t(title, locale), i18n::t(body, locale))
    }
}

/// Per-tab counts for the tab strip, computed from the loaded
/// items in scope, before the search query narrows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TabCounts {
    /// Photos, stickers and GIFs.
    pub photos: usize,
    /// Videos.
    pub videos: usize,
    /// Documents.
    pub documents: usize,
    /// Links.
    pub links: usize,
}

impl TabCounts {
    /// The count behind one tab.
    #[must_use]
    pub const fn of(self, tab: GalleryTab) -> usize {
        match tab {
            GalleryTab::Photos => self.photos,
            GalleryTab::Videos => self.videos,
            GalleryTab::Documents => self.documents,
            GalleryTab::Links => self.links,
        }
    }

    /// Every item in scope.
    #[must_use]
    pub const fn total(self) -> usize {
        self.photos
            .saturating_add(self.videos)
            .saturating_add(self.documents)
            .saturating_add(self.links)
    }
}

/// One row of an item's context menu, in native order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemAction {
    /// Open in the viewer, or through the kind's own path.
    Open,
    /// Forward to another chat.
    Forward,
    /// Star or unstar; the label follows the item.
    ToggleStar,
    /// Download the media or document.
    Download,
    /// Copy the link URL, link rows only.
    CopyLink,
    /// Locate the message in its conversation.
    ShowInChat,
    /// Delete, destructive tail.
    Delete,
}

impl ItemAction {
    /// Row label; the star row flips with the item.
    #[must_use]
    pub fn label(self, starred: bool, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Open => "common.open",
                Self::Forward => "gallery.forward",
                Self::ToggleStar => {
                    if starred {
                        "menu.unstar"
                    } else {
                        "menu.star"
                    }
                }
                Self::Download => "menu.save_to_device",
                Self::CopyLink => "profile.copy_link",
                Self::ShowInChat => "profile.gallery_show_in_chat",
                Self::Delete => "common.delete",
            },
            locale,
        )
    }

    /// Whether the row wears the danger ink.
    #[must_use]
    pub const fn danger(self) -> bool {
        matches!(self, Self::Delete)
    }
}

/// Whether one item may be forwarded from the
/// gallery: view-once is never forwarded and channels
/// carry no forward, the egui gallery menu rule. The
/// item menu, the viewer header and the selection
/// forward all read this one gate, so no door
/// forwards what another hides.
#[must_use]
pub const fn forward_eligible(item: &MediaItem) -> bool {
    !item.view_once && !item.in_channel
}

/// Whether one item may be starred from the gallery
/// item menu: channels carry no star. The viewer
/// header paints the star stricter still, never over
/// a view-once stage.
#[must_use]
pub const fn star_eligible(item: &MediaItem) -> bool {
    !item.in_channel
}

/// Whether one item may be downloaded from the
/// gallery: view-once is never downloaded, and a pure
/// link item carries no media bytes to save, the egui
/// gallery rule (its Links rows open the URL and carry
/// no download door; the message menu's download row
/// stands on media kinds alone). A photo or document
/// carrying a caption link keeps its download: the
/// bytes are the item's own kind, not the link's.
#[must_use]
pub const fn download_eligible(item: &MediaItem) -> bool {
    !item.view_once && !matches!(item.kind, MediaKind::Link { .. } | MediaKind::Carousel)
}

/// Whether one item may be deleted from the gallery at
/// all: mine anywhere, anyone's outside channels, the
/// egui gallery menu rule. The item menu, the viewer
/// overflow and the selection delete all read this one
/// gate, so no door deletes what another hides.
#[must_use]
pub const fn delete_eligible(item: &MediaItem) -> bool {
    item.mine || !item.in_channel
}

/// Which menu rows one item offers, the egui gallery's gating:
/// view-once is never forwarded or downloaded, a pure link
/// item carries no download row, channels carry
/// no forward, star or delete-for-me, and Delete shows only
/// when a delete form applies (mine anywhere, anyone's
/// outside channels). The channel standing is the item's
/// own, so a channel post in the global gallery gates
/// exactly as it does in its channel scope.
#[must_use]
pub fn item_menu_rows(item: &MediaItem) -> Vec<ItemAction> {
    let mut rows = vec![ItemAction::Open];
    if forward_eligible(item) {
        rows.push(ItemAction::Forward);
    }
    if star_eligible(item) {
        rows.push(ItemAction::ToggleStar);
    }
    if download_eligible(item) {
        rows.push(ItemAction::Download);
    }
    if item.link_payload().is_some() {
        rows.push(ItemAction::CopyLink);
    }
    rows.push(ItemAction::ShowInChat);
    if delete_eligible(item) {
        rows.push(ItemAction::Delete);
    }
    rows
}

/// One row of the viewer's overflow menu, the egui
/// viewer's sheet under its top bar: message info and
/// delete for me, the remaining real per-message actions
/// the header icons do not already carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewerOverflow {
    /// The message's receipt panel.
    MessageInfo,
    /// Delete the message for me.
    DeleteForMe,
}

impl ViewerOverflow {
    /// Row label, the egui sheet's wording.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::MessageInfo => "menu.message_info",
                Self::DeleteForMe => "menu.delete_for_me",
            },
            locale,
        )
    }
}

/// Which overflow rows the viewer offers one item.
/// Message info reads my own message's receipts, so it
/// stands only on mine outside a channel, the message
/// menu's gate; delete for me follows the item menu's
/// delete rule (mine anywhere, anyone's outside
/// channels). An empty list paints no overflow button
/// at all rather than a sheet with nothing in it.
#[must_use]
pub fn viewer_overflow_rows(item: &MediaItem) -> Vec<ViewerOverflow> {
    let mut rows = Vec::new();
    if item.mine && !item.in_channel {
        rows.push(ViewerOverflow::MessageInfo);
    }
    if delete_eligible(item) {
        rows.push(ViewerOverflow::DeleteForMe);
    }
    rows
}

/// The thumbnail strip reveal one Tab landing latched:
/// the ringed cell by its strip index and item id, and
/// the current item the reveal answered against. The
/// reveal stands while both hold, so a repaint keeps
/// the ringed cell painted; the current item moving
/// under the held ring, the arrows or a jump stepping
/// the stage while the ring stands on its cell, spends
/// the landing, and the window follows the current
/// thumb again instead of revealing the ringed cell
/// past the move. A spent landing never resurrects
/// under the same ring, the current item returning
/// included; the ring moving to another cell, another
/// item swapping under the ringed index, or the ring
/// leaving the strip names a fresh landing.
#[derive(Clone, Copy, PartialEq, Eq)]
struct StripRevealLatch {
    focused_index: usize,
    focused: MediaId,
    current: MediaId,
    spent: bool,
}

/// The strip reveal latch the viewer keeps across
/// frames, the scroll handles' contract: clones share
/// the one latch and equality ignores it, because
/// where the strip window stands is view state, never
/// model identity.
#[derive(Clone, Default)]
pub struct StripReveal {
    latch: std::rc::Rc<std::cell::Cell<Option<StripRevealLatch>>>,
}

impl StripReveal {
    /// The strip window one paint stands: the current
    /// item's window while no ring stands on a standing
    /// cell, which clears the landing so tabbing back
    /// reveals again, the reveal window while the
    /// latched landing holds, and the current item's
    /// window again once the current item moves under
    /// the held ring and spends it, the bordered thumb
    /// back on the strip while its stage stands.
    /// `focused` is the ringed cell's strip index and
    /// item id, `None` while the ring stands elsewhere
    /// in the viewer.
    fn window(
        &self,
        total: usize,
        current_index: usize,
        current: MediaId,
        focused: Option<(usize, MediaId)>,
        capacity: usize,
    ) -> std::ops::Range<usize> {
        let Some((focused_index, focused)) =
            focused.filter(|(index, _)| *index < total)
        else {
            self.latch.set(None);
            return viewer_strip_window(total, current_index, capacity);
        };
        if let Some(latch) = self.latch.get().filter(|latch| {
            latch.focused_index == focused_index && latch.focused == focused
        }) {
            if latch.spent {
                return viewer_strip_window(total, current_index, capacity);
            }
            if latch.current != current {
                self.latch.set(Some(StripRevealLatch { spent: true, ..latch }));
                return viewer_strip_window(total, current_index, capacity);
            }
            return viewer_strip_reveal_window(
                total,
                current_index,
                Some(focused_index),
                capacity,
            );
        }
        self.latch.set(Some(StripRevealLatch {
            focused_index,
            focused,
            current,
            spent: false,
        }));
        viewer_strip_reveal_window(
            total,
            current_index,
            Some(focused_index),
            capacity,
        )
    }
}

impl std::fmt::Debug for StripReveal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripReveal").finish_non_exhaustive()
    }
}

impl PartialEq for StripReveal {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// Viewer overlay state: which item stands open and how it is
/// being watched. Navigation walks the viewable items the
/// caller passes, in gallery order, and stops at both ends.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewerState {
    /// The item on stage.
    pub current: MediaId,
    /// Photo zoom factor, `1.0..=4.0`, 1 is fit: the
    /// egui viewer's scale never drops below fit, so
    /// zooming out at fit leaves the photo fitted
    /// rather than shrinking it inside the stage.
    pub zoom: f32,
    /// Header and footer chrome visible.
    pub chrome: bool,
    /// The header overflow sheet stands open. Stepping
    /// to another item closes it, so its rows never act
    /// on a neighbour of the item they opened over.
    pub overflow_open: bool,
    /// The window is fullscreen, as the shell reads it
    /// from the platform; the shell owns the change and
    /// keeps this in step with the real window.
    pub fullscreen: bool,
    /// The thumbnail strip reveal latch, fresh with
    /// every open so a reopened viewer reveals its
    /// first strip landing whole.
    pub strip_reveal: StripReveal,
}

impl ViewerState {
    /// Open the viewer on one item, paused at the start.
    #[must_use]
    pub fn open(current: MediaId) -> Self {
        Self {
            current,
            zoom: 1.0,
            chrome: true,
            overflow_open: false,
            fullscreen: false,
            strip_reveal: StripReveal::default(),
        }
    }

    /// Position of the current item in a viewable id list.
    #[must_use]
    pub fn position_in(&self, viewable: &[MediaId]) -> Option<usize> {
        viewable.iter().position(|id| *id == self.current)
    }

    /// Step to the previous viewable item; `false` at the start.
    pub fn previous(&mut self, viewable: &[MediaId]) -> bool {
        self.step(viewable, -1)
    }

    /// Step to the next viewable item; `false` at the end.
    pub fn next(&mut self, viewable: &[MediaId]) -> bool {
        self.step(viewable, 1)
    }

    fn step(&mut self, viewable: &[MediaId], delta: isize) -> bool {
        let Some(index) = self.position_in(viewable) else { return false };
        let target = index as isize + delta;
        if target < 0 || target as usize >= viewable.len() {
            return false;
        }
        self.current = viewable[target as usize];
        self.zoom = 1.0;
        self.overflow_open = false;
        true
    }

    /// Whether a previous item exists in the list.
    #[must_use]
    pub fn has_previous(&self, viewable: &[MediaId]) -> bool {
        self.position_in(viewable).is_some_and(|index| index > 0)
    }

    /// Whether a next item exists in the list.
    #[must_use]
    pub fn has_next(&self, viewable: &[MediaId]) -> bool {
        self.position_in(viewable).is_some_and(|index| index + 1 < viewable.len())
    }

    /// Zoom one step in, clamped at four times fit,
    /// the egui viewer's cap.
    pub fn zoom_in(&mut self) {
        // A stray non-finite zoom recovers to fit first,
        // so one bad read never wedges the viewer.
        let zoom = if self.zoom.is_finite() { self.zoom } else { 1.0 };
        self.zoom = (zoom * 1.25).clamp(1.0, 4.0);
    }

    /// Zoom one step out, clamped at fit: the egui
    /// scale floors at 1.0, so this never shrinks the
    /// photo below its fitted size.
    pub fn zoom_out(&mut self) {
        let zoom = if self.zoom.is_finite() { self.zoom } else { 1.0 };
        self.zoom = (zoom / 1.25).clamp(1.0, 4.0);
    }

    /// Keyboard for the overlay: arrows walk, Escape asks
    /// to close. Returns whether the key was consumed;
    /// Escape and Activate return `false` so the caller
    /// closes or toggles the real player through its own
    /// action path.
    pub fn handle_key(&mut self, key: NavKey, viewable: &[MediaId]) -> bool {
        match key {
            NavKey::Left => self.previous(viewable),
            NavKey::Right => self.next(viewable),
            _ => false,
        }
    }
}

/// Gallery state the caller entity owns: scope, tab, search,
/// selection, the open item menu and the viewer. Items stay
/// with the caller and are passed to each call, so the list
/// can be rebuilt per frame without stale copies.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GalleryState {
    /// Global or one chat.
    pub scope: GalleryScope,
    /// Open tab.
    pub tab: GalleryTab,
    /// Search query, edited through the caller's text field.
    pub query: String,
    /// Selection mode: cells toggle instead of opening.
    pub selecting: bool,
    /// Selected item ids in selection mode.
    pub selection: BTreeSet<MediaId>,
    /// The selection delete stands armed: the first tap
    /// on Delete only arms it and the bar names the
    /// confirmation, the conversation selection rule, so
    /// a stray tap never deletes a picked set. Any change
    /// to the pick disarms it.
    pub delete_armed: bool,
    /// Item whose context menu stands open.
    pub menu_for: Option<MediaId>,
    /// Viewer overlay, when open.
    pub viewer: Option<ViewerState>,
    /// Grid row window past the virtualization line; the
    /// chunked rows are uniform, so `uniform_list` owns it.
    pub grid_scroll: crate::r#virtual::ListScroll,
    /// Document and link row window past the line; row
    /// heights vary with their text, so the variable list
    /// owns it.
    pub rows_scroll: crate::r#virtual::VariableScroll,
    /// Standing scroll below the virtualization line,
    /// keyed by the same gallery identity so another
    /// scope, tab or query opens at the top at any count.
    pub standing_scroll: crate::r#virtual::StandingScroll,
}

impl GalleryState {
    /// A global gallery on the photos tab.
    #[must_use]
    pub fn global() -> Self {
        Self::default()
    }

    /// One chat's gallery on the photos tab.
    #[must_use]
    pub fn for_chat(chat: ChatId, title: impl Into<String>) -> Self {
        Self { scope: GalleryScope::Chat { chat, title: title.into() }, ..Self::default() }
    }

    /// Items in scope on the open tab answering the query, in
    /// caller order (newest first, the gallery's order).
    #[must_use]
    pub fn visible<'a>(&self, items: &'a [MediaItem]) -> Vec<&'a MediaItem> {
        items
            .iter()
            .filter(|item| self.scope.contains(item))
            .filter(|item| self.tab.matches_item(item))
            .filter(|item| item.matches_query(&self.query))
            .collect()
    }

    /// Per-tab counts in scope, before the query.
    #[must_use]
    pub fn counts(&self, items: &[MediaItem]) -> TabCounts {
        let mut counts = TabCounts::default();
        for item in items.iter().filter(|item| self.scope.contains(item)) {
            match item.kind {
                MediaKind::Photo | MediaKind::Sticker | MediaKind::Gif { .. } | MediaKind::Carousel => {
                    counts.photos = counts.photos.saturating_add(1)
                }
                MediaKind::Video { .. } => counts.videos = counts.videos.saturating_add(1),
                MediaKind::Document { .. } => counts.documents = counts.documents.saturating_add(1),
                MediaKind::Link { .. } => counts.links = counts.links.saturating_add(1),
            }
            // A carried link counts beside the kind, so
            // the tab strip promises the row the Links
            // tab paints for a captioned photo.
            if !matches!(item.kind, MediaKind::Link { .. }) && item.link_payload().is_some() {
                counts.links = counts.links.saturating_add(1);
            }
        }
        counts
    }

    /// Viewable item ids in scope, gallery order, for viewer
    /// navigation. The tab and query do not narrow the walk:
    /// the viewer walks everything viewable in scope, like the
    /// native viewer opened from one cell.
    #[must_use]
    pub fn viewable_ids(&self, items: &[MediaItem]) -> Vec<MediaId> {
        items
            .iter()
            .filter(|item| self.scope.contains(item))
            .filter(|item| item.kind.viewable() && !item.view_once)
            .map(|item| item.id)
            .collect()
    }

    /// Switch tab; selection and menu close with the switch so
    /// a stale selection never acts on a hidden tab.
    pub fn set_tab(&mut self, tab: GalleryTab) {
        self.tab = tab;
        self.menu_for = None;
        self.clear_selection();
    }

    /// Enter or leave selection mode. Leaving clears.
    pub fn set_selecting(&mut self, selecting: bool) {
        self.selecting = selecting;
        self.delete_armed = false;
        if !selecting {
            self.selection.clear();
        }
    }

    /// Toggle one item in the selection, entering selection
    /// mode when the first item is picked.
    pub fn toggle_select(&mut self, id: MediaId) {
        self.selecting = true;
        self.delete_armed = false;
        if !self.selection.remove(&id) {
            self.selection.insert(id);
        }
    }

    /// Select every currently visible item.
    pub fn select_all_visible(&mut self, items: &[MediaItem]) {
        self.selecting = true;
        self.delete_armed = false;
        self.selection = self.visible(items).iter().map(|item| item.id).collect();
    }

    /// Drop the selection and leave selection mode.
    pub fn clear_selection(&mut self) {
        self.selecting = false;
        self.selection.clear();
        self.delete_armed = false;
    }

    /// Open the viewer on an item when its kind is viewable
    /// and not view-once; `false` when the caller should run
    /// the kind's own path instead (download, system opener,
    /// locate in chat for view-once).
    pub fn open_viewer(&mut self, item: &MediaItem) -> bool {
        if !item.kind.viewable() || item.view_once {
            return false;
        }
        self.menu_for = None;
        self.viewer = Some(ViewerState::open(item.id));
        true
    }

    /// Close the viewer overlay.
    pub fn close_viewer(&mut self) {
        self.viewer = None;
    }

    /// Escape unwinds one layer at a time: the viewer
    /// overflow sheet, the item menu, then the viewer,
    /// then selection. Returns whether a layer closed.
    pub fn escape(&mut self) -> bool {
        if let Some(viewer) = &mut self.viewer {
            if viewer.overflow_open {
                viewer.overflow_open = false;
                return true;
            }
        }
        if self.menu_for.take().is_some() {
            return true;
        }
        if self.viewer.take().is_some() {
            return true;
        }
        if self.selecting {
            self.clear_selection();
            return true;
        }
        false
    }
}

/// What a key press on a focused gallery tile or row asks
/// for. The render helpers map each variant onto the same
/// [`MediaAction`] the pointer paths already emit, so the
/// keyboard menu is the right-click menu, not a second one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryTileKey {
    /// Open (or move) the item menu onto the focused item.
    OpenItemMenu,
    /// Close the open item menu.
    CloseItemMenu,
    /// Close the viewer overlay.
    CloseViewer,
    /// Leave selection mode, clearing the selection.
    ClearSelection,
}

/// Whether a keystroke is the platform item-menu key: the
/// Menu (context menu) key, or Shift+F10 where the keyboard
/// has no Menu key. Control, Alt and platform chords never
/// count, so an application shortcut cannot open the menu by
/// accident; Shift alone is the F10 chord itself and is
/// harmless beside the Menu key.
#[must_use]
pub fn is_item_menu_key(key: &str, shift: bool, control: bool, alt: bool, platform: bool) -> bool {
    if control || alt || platform {
        return false;
    }
    match key {
        // GPUI names the Menu key after the platform event;
        // accept both spellings its backends report.
        "menu" | "contextmenu" => true,
        "f10" => shift,
        _ => false,
    }
}

/// Keyboard for one focused gallery tile or row. The menu
/// key opens the item menu on the focused item unless the
/// viewer covers the gallery. Escape unwinds the same
/// layers in the same order as [`GalleryState::escape`]:
/// menu, then viewer, then selection. A focused tile needs
/// its own Escape because the shell root handler only runs
/// while the shell itself holds focus.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn gallery_tile_key(
    key: &str,
    shift: bool,
    control: bool,
    alt: bool,
    platform: bool,
    menu_open: bool,
    viewer_open: bool,
    selecting: bool,
) -> Option<GalleryTileKey> {
    if key == "escape" && !control && !alt && !platform {
        if menu_open {
            return Some(GalleryTileKey::CloseItemMenu);
        }
        if viewer_open {
            return Some(GalleryTileKey::CloseViewer);
        }
        if selecting {
            return Some(GalleryTileKey::ClearSelection);
        }
        return None;
    }
    if !viewer_open && is_item_menu_key(key, shift, control, alt, platform) {
        return Some(GalleryTileKey::OpenItemMenu);
    }
    None
}

// ----------------------------------------------------------------
// Attach picker state
// ----------------------------------------------------------------

/// One attach menu row, in the egui menu's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttachKind {
    /// Photo & video file picker.
    PhotoVideo,
    /// Document file picker.
    Document,
    /// Camera capture.
    Camera,
    /// Audio file picker.
    Audio,
    /// Location picker.
    Location,
    /// Contact picker.
    Contact,
    /// Poll creation.
    Poll,
    /// Event creation.
    Event,
}

impl AttachKind {
    /// All rows in menu order.
    pub const ALL: [Self; 8] = [
        Self::PhotoVideo,
        Self::Document,
        Self::Camera,
        Self::Audio,
        Self::Location,
        Self::Contact,
        Self::Poll,
        Self::Event,
    ];

    /// Row label, the egui attach strings.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::PhotoVideo => "attach.photo_video",
                Self::Document => "attach.document",
                Self::Camera => "attach.camera",
                Self::Audio => "attach.audio",
                Self::Location => "attach.location",
                Self::Contact => "attach.contact",
                Self::Poll => "attach.poll",
                Self::Event => "attach.event",
            },
            locale,
        )
    }

    /// The vector icon the attach row paints, the native
    /// attach vocabulary.
    #[must_use]
    pub const fn icon(self) -> Icon {
        match self {
            Self::PhotoVideo => Icon::Image,
            Self::Document => Icon::Document,
            Self::Camera => Icon::PhotoCamera,
            Self::Audio => Icon::Headphones,
            Self::Location => Icon::LocationOn,
            Self::Contact => Icon::Person,
            Self::Poll => Icon::Poll,
            Self::Event => Icon::CalendarMonth,
        }
    }

    /// Rows a channel disables: location, contact and
    /// event posts have no channel command behind them,
    /// the egui attach menu's channel rule. Media,
    /// documents, camera, audio and polls stay.
    pub const CHANNEL_DISABLED: [Self; 3] = [Self::Location, Self::Contact, Self::Event];

    /// Whether picking this row opens a picker in this module
    /// rather than a platform file or camera dialog.
    #[must_use]
    pub const fn opens_picker(self) -> bool {
        matches!(self, Self::Location | Self::Contact | Self::Poll | Self::Event)
    }
}

/// Attach menu state: open plus the keyboard highlight.
/// Disabled rows (no camera, a channel without polls) are
/// caller-supplied per render and skipped by navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AttachState {
    /// Whether the menu stands open.
    pub open: bool,
    /// Highlighted row index into [`AttachKind::ALL`].
    pub highlighted: Option<usize>,
}

impl AttachState {
    /// Open with the first enabled row highlighted.
    pub fn open_first(&mut self, disabled: &[AttachKind]) {
        self.open = true;
        self.highlighted = AttachKind::ALL.iter().position(|kind| !disabled.contains(kind));
    }

    /// Close and drop the highlight.
    pub fn close(&mut self) {
        self.open = false;
        self.highlighted = None;
    }

    /// Keyboard for the menu trap, the modal rule the
    /// popovers share: Down and Tab cycle forward, Up
    /// and Shift+Tab cycle back, Home and End land on
    /// the first and last enabled rows, and no key
    /// walks the surface behind the menu. Activate
    /// returns the picked kind and closes; Escape
    /// closes with no pick.
    pub fn handle_key(&mut self, key: NavKey, disabled: &[AttachKind]) -> Option<AttachKind> {
        if !self.open {
            return None;
        }
        match key {
            NavKey::Down | NavKey::Tab => self.step(disabled, 1),
            NavKey::Up | NavKey::BackTab => self.step(disabled, -1),
            NavKey::Home => {
                self.highlighted =
                    AttachKind::ALL.iter().position(|kind| !disabled.contains(kind));
            }
            NavKey::End => {
                self.highlighted =
                    AttachKind::ALL.iter().rposition(|kind| !disabled.contains(kind));
            }
            NavKey::Activate => {
                let picked = self
                    .highlighted
                    .and_then(|index| AttachKind::ALL.get(index).copied())
                    .filter(|kind| !disabled.contains(kind));
                if picked.is_some() {
                    self.close();
                }
                return picked;
            }
            NavKey::Escape => self.close(),
            _ => {}
        }
        None
    }

    fn step(&mut self, disabled: &[AttachKind], delta: isize) {
        let len = AttachKind::ALL.len() as isize;
        let mut index = self.highlighted.map_or(if delta > 0 { -1 } else { len }, |i| i as isize);
        for _ in 0..AttachKind::ALL.len() {
            index = (index + delta).rem_euclid(len);
            if !disabled.contains(&AttachKind::ALL[index as usize]) {
                self.highlighted = Some(index as usize);
                return;
            }
        }
        self.highlighted = None;
    }
}

/// What one staged attachment is, for its tray tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StagedKind {
    /// A photo.
    Photo,
    /// A video.
    Video,
    /// A GIF; never offered the photo editor, it would flatten.
    Gif,
    /// A document.
    Document,
    /// An audio file.
    Audio,
}

impl StagedKind {
    /// Tile label.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Photo => "message.photo",
                Self::Video => "message.video",
                Self::Gif => "message.gif",
                Self::Document => "message.document",
                Self::Audio => "attach.audio",
            },
            locale,
        )
    }
}

/// One file staged for sending, caller-resolved from the file
/// picker, paste or drop. Bytes stay with the caller.
#[derive(Clone)]
pub struct StagedItem {
    /// Stable staging id.
    pub id: u64,
    /// File name, shared so the tray paint clones it
    /// cheaply into its tile, inline bytes or a
    /// refcount, with no heap copy per repaint.
    pub name: SharedString,
    /// What it is.
    pub kind: StagedKind,
    /// Thumbnail for photo, video and GIF tiles.
    pub thumb: Option<ImageSource>,
    /// Size label, caller-formatted and shared the
    /// same way as the name.
    pub size_label: SharedString,
    /// View-once armed for this item.
    pub view_once: bool,
    /// Send in HD quality: off sends standard quality,
    /// capped at 1600 px. Only an editable photo reads
    /// it; a GIF is never capped. The tray chip and the
    /// editor chip flip the same choice, the egui stage
    /// rule.
    pub hd: bool,
}

impl std::fmt::Debug for StagedItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StagedItem")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("thumb", &self.thumb.as_ref().map(|_| "<image>"))
            .field("size_label", &self.size_label)
            .field("view_once", &self.view_once)
            .field("hd", &self.hd)
            .finish()
    }
}

/// Whether a staged item offers the photo editor: a
/// staged photo that is not a GIF. The tray kind already
/// separates GIFs from photos, so the photo kind alone
/// decides; a file that fails to decode is refused at
/// open with an honest notice, the egui rule.
#[must_use]
pub fn staged_photo_editable(item: &StagedItem) -> bool {
    item.kind == StagedKind::Photo
}

/// One keyboard focus stop the staged tray paints, in
/// painted order: the shell registry walks these while
/// the tray stands and Enter and Space dispatch
/// `action`, the same action the control's click fires.
/// Every tray control is a stop, not mouse-only paint:
/// the tile controls, then the caption field, the
/// view-once toggle when it stands, and Send, the egui
/// tray's focusable tile, badge, caption field,
/// view-once toggle and send disc.
#[derive(Debug, Clone, PartialEq)]
pub struct StagedFocusStop {
    /// Stable stop id, the element's own id key,
    /// interned so the standing tray replays its stops
    /// by sharing the allocation instead of cloning
    /// the string into the registry each frame.
    pub id: std::rc::Rc<str>,
    /// Accessible name for the registry, interned
    /// the same way.
    pub label: std::rc::Rc<str>,
    /// The element id the paint stamps, the stop id
    /// in the shared form gpui owns, built once when
    /// the stop interns so a repaint clones it
    /// cheaply, inline bytes or a refcount, instead
    /// of materialising it from the borrowed stop id
    /// inside gpui per paint.
    pub element_id: SharedString,
    /// The word the paint and its accessibility node
    /// own, the label in the same shared form, so
    /// the painted child and the accessible name
    /// clone the standing word instead of building
    /// a fresh copy from it per paint.
    pub word: SharedString,
    /// What Enter and Space dispatch.
    pub action: MediaAction,
}

/// One tray word whole: the interned text the
/// registry shares and the shared paint form of
/// it, built once where the word first stands so
/// a stop naming it again, a moved tile, a
/// partial tail gaining its row, a repaint,
/// clones both forms cheaply instead of
/// interning or converting the word again.
#[derive(Clone)]
struct StagedWord {
    text: std::rc::Rc<str>,
    shared: SharedString,
}

impl StagedWord {
    fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            shared: text.into(),
        }
    }
}

/// The hasher the wider tray caches answer their
/// keys with: every key is a control, a locale
/// seat or a staging id, small integers and tuples
/// of them standing inside this thread alone, so
/// the key folds by one rotate, xor and multiply
/// per integer instead of the standard hasher's
/// keyed rounds over the same few bytes, and a
/// final xor shift and multiply mix stands behind
/// the fold, so staging ids standing a whole
/// bucket cycle apart, or sharing their low bits
/// any other structured way, scatter over the
/// buckets instead of gathering onto the one
/// bucket their shared low bits named. A crafted
/// set of keys sharing one mixed bucket still
/// probes that bucket's sequence in the map, the
/// bound the cache already stands under. The
/// narrow caches stand under no hasher at all:
/// their slots answer a read direct.
#[derive(Default)]
struct StagedKeyHasher(u64);

impl StagedKeyHasher {
    fn add(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl std::hash::Hasher for StagedKeyHasher {
    fn finish(&self) -> u64 {
        // The murmur final mix: every output bit
        // answers on every folded bit, so a key
        // pattern sharing its low bits alone no
        // longer names one bucket whole.
        let mut hash = self.0;
        hash ^= hash >> 33;
        hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
        hash ^= hash >> 33;
        hash = hash.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        hash ^ (hash >> 33)
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while let Some((chunk, tail)) = rest.split_first_chunk::<8>() {
            self.add(u64::from_le_bytes(*chunk));
            rest = tail;
        }
        if let Some((chunk, tail)) = rest.split_first_chunk::<4>() {
            self.add(u64::from(u32::from_le_bytes(*chunk)));
            rest = tail;
        }
        if let Some((chunk, tail)) = rest.split_first_chunk::<2>() {
            self.add(u64::from(u16::from_le_bytes(*chunk)));
            rest = tail;
        }
        if let Some((&byte, _)) = rest.split_first() {
            self.add(u64::from(byte));
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.add(u64::from(value));
    }

    fn write_u16(&mut self, value: u16) {
        self.add(u64::from(value));
    }

    fn write_u32(&mut self, value: u32) {
        self.add(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.add(value);
    }

    fn write_usize(&mut self, value: usize) {
        self.add(value as u64);
    }
}

/// One bounded least-recent cache the tray words and
/// drift stops stand in: the slots linked least to
/// most recent, beside a hash map from each key to
/// its slot where the bound stands wide. A narrow
/// cache, eight entries at most, carries no map
/// and hashes nothing: a read answers off its
/// standing slots direct, at most eight integer
/// keys standing in the one slot row, so no bucket
/// sequence, crafted or structured, stands between
/// a count and its word and no map allocation
/// stands beside the slots. A wide cache answers
/// off its map as before. Either way a hit stands
/// most recent by relinking its slot alone, and a
/// miss past the bound evicts the head slot alone,
/// neither reading a stamp nor walking a row past
/// the narrow bound. An evicted slot stands again
/// for the next miss, so the slots stand at the
/// bound beside the one a miss evicts from.
struct StagedLru<K, V> {
    /// Each standing key's slot.
    map: std::collections::HashMap<K, usize, std::hash::BuildHasherDefault<StagedKeyHasher>>,
    /// The slots, an evicted one standing empty for
    /// the next miss to take.
    slots: Vec<Option<StagedLruEntry<K, V>>>,
    /// The empty slots a miss may take.
    free: Vec<usize>,
    /// The least recent slot, the one a miss past
    /// the bound evicts.
    head: Option<usize>,
    /// The most recent slot, the one a hit or a miss
    /// stands its entry in.
    tail: Option<usize>,
    /// The most entries that stand at once.
    bound: usize,
    /// The entries standing now, beside the map
    /// where a narrow cache carries none.
    entries: usize,
}

/// One standing cache entry, linked to the entries
/// beside it in recency.
struct StagedLruEntry<K, V> {
    key: K,
    value: V,
    prev: Option<usize>,
    next: Option<usize>,
}

impl<K: Clone + Eq + std::hash::Hash, V: Clone> StagedLru<K, V> {
    fn new(bound: usize) -> Self {
        Self {
            map: std::collections::HashMap::default(),
            slots: Vec::new(),
            free: Vec::new(),
            head: None,
            tail: None,
            bound,
            entries: 0,
        }
    }

    /// The entries standing now.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries
    }

    /// The slot `key` stands in, if it stands: a
    /// narrow cache reads its standing slots direct
    /// and a wide cache answers off its map.
    fn slot_of(&self, key: &K) -> Option<usize> {
        if self.bound <= 8 {
            self.slots.iter().position(|slot| {
                matches!(slot, Some(entry) if &entry.key == key)
            })
        } else {
            self.map.get(key).copied()
        }
    }

    /// The value `key` names, standing most recent
    /// behind the read.
    fn get(&mut self, key: &K) -> Option<V> {
        let slot = self.slot_of(key)?;
        let value = self.slots[slot].as_ref().expect("the slot stands").value.clone();
        self.touch(slot);
        Some(value)
    }

    /// Stand `value` under `key` most recent,
    /// replacing the value the key already named
    /// where it stood, and evict the least recent
    /// entry alone past the bound.
    fn insert(&mut self, key: K, value: V) {
        if let Some(slot) = self.slot_of(&key) {
            self.slots[slot].as_mut().expect("the slot stands").value = value;
            self.touch(slot);
            return;
        }
        let entry = StagedLruEntry {
            key: key.clone(),
            value,
            prev: self.tail,
            next: None,
        };
        let slot = match self.free.pop() {
            Some(slot) => {
                self.slots[slot] = Some(entry);
                slot
            }
            None => {
                self.slots.push(Some(entry));
                self.slots.len() - 1
            }
        };
        if let Some(tail) = self.tail {
            self.slots[tail].as_mut().expect("the tail stands").next = Some(slot);
        } else {
            self.head = Some(slot);
        }
        self.tail = Some(slot);
        if self.bound > 8 {
            self.map.insert(key, slot);
        }
        self.entries += 1;
        while self.entries > self.bound {
            self.evict_head();
        }
    }

    /// Stand `slot` most recent, relinking it alone
    /// behind the tail.
    fn touch(&mut self, slot: usize) {
        if self.tail == Some(slot) {
            return;
        }
        self.unlink(slot);
        let entry = self.slots[slot].as_mut().expect("the slot stands");
        entry.prev = self.tail;
        entry.next = None;
        if let Some(tail) = self.tail {
            self.slots[tail].as_mut().expect("the tail stands").next = Some(slot);
        } else {
            self.head = Some(slot);
        }
        self.tail = Some(slot);
    }

    /// Take `slot` out of the recency link, its
    /// neighbours standing beside each other.
    fn unlink(&mut self, slot: usize) {
        let (prev, next) = {
            let entry = self.slots[slot].as_ref().expect("the slot stands");
            (entry.prev, entry.next)
        };
        if let Some(prev) = prev {
            self.slots[prev].as_mut().expect("the neighbour stands").next = next;
        } else {
            self.head = next;
        }
        if let Some(next) = next {
            self.slots[next].as_mut().expect("the neighbour stands").prev = prev;
        } else {
            self.tail = prev;
        }
    }

    /// Evict the least recent entry alone, its slot
    /// standing empty for the next miss.
    fn evict_head(&mut self) {
        let head = self.head.expect("an entry stands past the bound");
        self.unlink(head);
        let entry = self.slots[head].take().expect("the head stands");
        if self.bound > 8 {
            self.map.remove(&entry.key);
        }
        self.entries -= 1;
        self.free.push(head);
    }
}

/// One tray stop whole from the id and label
/// words that already stand shared, so no paint
/// or rebuild converts either word again while
/// the stop stands.
fn staged_stop(id: StagedWord, label: StagedWord, action: MediaAction) -> StagedFocusStop {
    StagedFocusStop {
        element_id: id.shared,
        word: label.shared,
        id: id.text,
        label: label.text,
        action,
    }
}

thread_local! {
    /// The literal tail ids, interned once per
    /// thread: a partial tail gaining the caption,
    /// the view-once toggle or Send, its standing
    /// tail naming none of them, shares the
    /// literal id word whole instead of interning
    /// a fresh copy of a word that never moves.
    static STAGED_LITERAL_IDS: (StagedWord, StagedWord, StagedWord) = (
        StagedWord {
            text: std::rc::Rc::from("media-staged-caption"),
            shared: SharedString::from("media-staged-caption"),
        },
        StagedWord {
            text: std::rc::Rc::from("media-staged-view-once"),
            shared: SharedString::from("media-staged-view-once"),
        },
        StagedWord {
            text: std::rc::Rc::from("media-staged-send"),
            shared: SharedString::from("media-staged-send"),
        },
    );
}

/// The shared literal caption id word.
fn staged_caption_id() -> StagedWord {
    STAGED_LITERAL_IDS.with(|ids| ids.0.clone())
}

/// The shared literal view-once id word.
fn staged_view_once_id() -> StagedWord {
    STAGED_LITERAL_IDS.with(|ids| ids.1.clone())
}

/// The shared literal Send id word.
fn staged_send_id() -> StagedWord {
    STAGED_LITERAL_IDS.with(|ids| ids.2.clone())
}

/// The shared literal view-once element id, for the
/// paint fallback a stop set built from the same
/// items cannot reach.
fn staged_view_once_element_id() -> SharedString {
    STAGED_LITERAL_IDS.with(|ids| ids.1.shared.clone())
}

/// The shared literal Send element id, the disabled
/// control's own while a send stands.
fn staged_send_element_id() -> SharedString {
    STAGED_LITERAL_IDS.with(|ids| ids.2.shared.clone())
}

/// The tray words in one locale, shared whole:
/// the tile labels and the caption and view-once
/// words the stops name, beside the words no
/// stop names, the HD hint its chip description
/// owns, the view-once row's short painted word
/// beside the toggle's long accessible name, and
/// the sending word the disabled Send control
/// paints while a send stands and its stop
/// leaves the registry. A moved tile, a partial
/// tail gaining its row and a repaint all clone
/// the standing word, inline bytes or a
/// refcount, so none of them interns, converts
/// or builds a locale word again.
struct StagedLocaleWords {
    edit: StagedWord,
    remove: StagedWord,
    hd: StagedWord,
    caption: StagedWord,
    view_once: StagedWord,
    send_base: StagedWord,
    hd_hint: SharedString,
    view_once_short: SharedString,
    sending: SharedString,
}

/// The cache slot one locale stands in: every
/// shipped locale keeps its own words, so a
/// locale move evicts nothing and moving back
/// replays the words whole.
fn staged_locale_slot(locale: Locale) -> usize {
    match locale {
        Locale::En => 0,
        Locale::Id => 1,
    }
}

thread_local! {
    /// The standing locale words beside the stop
    /// cache, one entry per shipped locale, each
    /// built once the first time its locale
    /// stands.
    static STAGED_LOCALE_WORDS: std::cell::RefCell<
        [Option<std::rc::Rc<StagedLocaleWords>>; 2],
    > = const { std::cell::RefCell::new([None, None]) };

    /// The standing Send words per locale: the
    /// plain word a standing stop named, beside
    /// the album words in their bounded cache by
    /// count. A partial tail gaining Send, and a
    /// count moving back to a standing count, share
    /// the word whole instead of formatting it
    /// again, an album standing between two single
    /// trays evicting neither and another album
    /// count evicting only the least recent album
    /// word past the bound, a hit answering off the
    /// cache's eight slots direct, hashing no count
    /// and carrying no map, and a miss evicting its
    /// head alone, neither reading a stamp nor
    /// probing a bucket. A plain gain no standing
    /// tail named shares the locale words' own
    /// base word, so
    /// the first gain builds nothing.
    static STAGED_SEND_WORDS: std::cell::RefCell<
        [(Option<StagedWord>, StagedLru<usize, StagedWord>); 2],
    > = std::cell::RefCell::new([
        (None, StagedLru::new(8)),
        (None, StagedLru::new(8)),
    ]);

    /// The tile id words already interned, by
    /// control and staging id, in their bounded
    /// cache, so a hit answers off the map and
    /// stands most recent by relinking its slot
    /// alone: a tile that moved, left and staged
    /// again, or stands behind a moved leg shares
    /// its id word whole instead of formatting it
    /// fresh. Past its bound the cache evicts the
    /// least recent id alone off its head, reading
    /// no stamp and scanning no entry, so a long
    /// session staging file after file holds no
    /// more than the bound however many ids stood
    /// and the ids still standing keep sharing
    /// whole instead of formatting again behind a
    /// whole clear.
    static STAGED_TILE_IDS: std::cell::RefCell<StagedLru<(u8, u64), StagedWord>> =
        std::cell::RefCell::new(StagedLru::new(96));

    /// The caption values the paint last owned, in
    /// the shared form, in their bounded row of
    /// eight fixed seats: a repaint while the
    /// caption stands clones it for the
    /// accessibility value and the painted child
    /// alike instead of copying the caller string
    /// into both per paint, and a caption standing
    /// again behind a tray shape move or another
    /// caption shares its allocation whole while it
    /// stands in the row. A paint answers off the
    /// one mask byte its length residue names, on
    /// the most recent seat direct where it stands
    /// among that mask's seats and then on those
    /// seats alone, reading no seat and no caption
    /// bytes where no standing length shares the
    /// caption's length residue, answering a
    /// same-length seat off the head and tail
    /// sample words standing beside it before any
    /// standing allocation reads, and hashing
    /// nothing on any paint, and captions of one
    /// length stand in seats of their own, so no
    /// shared length evicts the earlier caption
    /// behind the later one's insert.
    static STAGED_CAPTION_VALUES: std::cell::RefCell<StagedCaptionValues> =
        const { std::cell::RefCell::new(StagedCaptionValues::new()) };
}

/// The standing locale words for `locale`,
/// shared whole, built once per locale.
fn staged_locale_words(locale: Locale) -> std::rc::Rc<StagedLocaleWords> {
    STAGED_LOCALE_WORDS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let slot = &mut slots[staged_locale_slot(locale)];
        match slot {
            Some(words) => words.clone(),
            None => {
                let words = std::rc::Rc::new(StagedLocaleWords {
                    edit: StagedWord::new(i18n::t("composer.edit_photo", locale)),
                    remove: StagedWord::new(i18n::t("common.remove", locale)),
                    hd: StagedWord::new(i18n::t("editor.hd", locale)),
                    caption: StagedWord::new(i18n::t("attach.caption_hint", locale)),
                    view_once: StagedWord::new(i18n::t("attach.view_once", locale)),
                    send_base: StagedWord::new(&staged_send_label(1, false, locale)),
                    hd_hint: i18n::t("editor.hd_hint", locale).into(),
                    view_once_short: i18n::t("view_once.label", locale).into(),
                    sending: staged_send_label(1, true, locale).into(),
                });
                *slot = Some(words.clone());
                words
            }
        }
    })
}

/// The standing Send word for `count` in
/// `locale`, shared whole while the count
/// stands in its cache.
fn staged_send_word(count: usize, locale: Locale) -> StagedWord {
    staged_send_word_with(count, locale, None)
}

/// The standing Send word beside the locale
/// words the caller already holds, so a tail
/// rebuild naming the plain word reads the base
/// word off those standing words direct instead
/// of reaching for the locale slot again: the
/// plain word the locale words already own on a
/// first gain no standing tail named, and an
/// album word standing again behind another
/// album count while its count stands in the
/// bounded cache, a hit answering off its eight
/// slots direct with no hash and no map and a
/// miss past the bound evicting the head alone
/// with no stamp read.
fn staged_send_word_with(
    count: usize,
    locale: Locale,
    words: Option<&StagedLocaleWords>,
) -> StagedWord {
    if count <= 1 {
        let remembered = STAGED_SEND_WORDS.with(|slots| {
            slots.borrow()[staged_locale_slot(locale)].0.clone()
        });
        return remembered.unwrap_or_else(|| match words {
            Some(words) => words.send_base.clone(),
            None => staged_locale_words(locale).send_base.clone(),
        });
    }
    STAGED_SEND_WORDS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let (_, album) = &mut slots[staged_locale_slot(locale)];
        if let Some(word) = album.get(&count) {
            return word;
        }
        let word = StagedWord::new(&staged_send_label(count, false, locale));
        album.insert(count, word.clone());
        word
    })
}

/// Remember the Send word a standing stop
/// already names, so a tail gaining Send after
/// the stop left shares that allocation whole,
/// an album word standing in its cache beside
/// the album counts already there, most recent
/// behind the remembering.
fn staged_remember_send_word(count: usize, locale: Locale, stop: &StagedFocusStop) {
    let word = StagedWord {
        text: stop.label.clone(),
        shared: stop.word.clone(),
    };
    STAGED_SEND_WORDS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let slot = &mut slots[staged_locale_slot(locale)];
        if count <= 1 {
            slot.0 = Some(word);
        } else {
            slot.1.insert(count, word);
        }
    });
}

/// Whether the standing Send word is the word
/// `count` names beside the plain `base` word
/// the caller already holds, read off the word
/// itself with no formatting and no reach for
/// the locale slot again: the plain word for
/// one file, the word, a space and the count's
/// own digits for an album.
fn staged_send_word_matches(word: &str, count: usize, base: &str) -> bool {
    if count == 1 {
        return word == base;
    }
    let Some(digits) = word
        .strip_prefix(base)
        .and_then(|rest| rest.strip_prefix(' '))
    else {
        return false;
    };
    !digits.starts_with('0') && digits.parse::<usize>() == Ok(count)
}

/// The tile id word for one control of the tile
/// staging `id` names, shared whole while it
/// stands in the bounded cache: control 0 the
/// edit surface, 1 the remove badge, 2 the HD
/// chip, each under its standing prefix. A hit
/// answers off the map and a miss past the bound
/// evicts the head alone, neither scanning the
/// standing entries nor reading a stamp.
fn staged_tile_id(control: u8, prefix: &str, id: u64) -> StagedWord {
    STAGED_TILE_IDS.with(|standing| {
        let mut cache = standing.borrow_mut();
        if let Some(word) = cache.get(&(control, id)) {
            return word;
        }
        let word = StagedWord::new(&format!("{prefix}{id}"));
        cache.insert((control, id), word.clone());
        word
    })
}

/// The bounded caption row: eight fixed seats,
/// each caption standing in a seat of its own
/// whatever length another caption shares with
/// it, its length and its head and tail sample
/// words standing beside the seat in the row
/// itself and its seat named in the mask its
/// length residue carries, one mask byte per
/// residue with one bit per seat. A read answers
/// off that one mask byte alone where no standing
/// seat shares the caption's length residue,
/// reading no seat and no standing bytes at all,
/// and past the mask on the most recent seat
/// direct first where it stands among the mask's
/// seats, so the caption the paint keeps naming
/// answers off that one seat alone, then on the
/// mask's other seats alone, only a seat of the
/// same length and the same head and tail sample
/// reading its standing bytes against the
/// caption, that compare answering at the first
/// byte that differs, and a caption standing
/// inside its two samples whole, sixteen bytes
/// at most, answering off the samples and its
/// length alone with no standing allocation
/// reading at all. Nothing hashes on any
/// paint and no seat ever moves: the seats stand
/// linked least to most recent beside the row, a
/// hit behind the most recent seat standing most
/// recent by relinking its seat alone, where the
/// row once rewrote every rank behind the hit,
/// and a miss past the bound replaces the head
/// seat direct in its own place and relinks it
/// most recent, where the row once scanned the
/// ranks for that seat, stepped every rank down
/// and rebuilt its length mask over the standing
/// lengths, the miss now clearing and setting
/// one mask bit each beside the seat it takes.
/// A caption standing again behind up to seven
/// others still shares whole, captions whose
/// lengths share a residue stand in seats of
/// their own beside each other, and the eviction
/// order stands exact least recent first, a hit
/// standing most recent behind it.
struct StagedCaptionValues {
    entries: [Option<SharedString>; 8],
    lengths: [u32; 8],
    /// The first and last eight bytes of each
    /// seat's caption, padded where it stands
    /// shorter, standing in the row itself so a
    /// same-length seat whose head or tail moves
    /// answers apart with no standing allocation
    /// reading, and a caption of sixteen bytes at
    /// most stands whole inside the two words.
    heads: [u64; 8],
    tails: [u64; 8],
    residue_seats: [u8; 64],
    prev: [u8; 8],
    next: [u8; 8],
    head: u8,
    tail: u8,
    len: usize,
}

/// The seat link naming no seat.
const STAGED_CAPTION_NO_SEAT: u8 = 8;

impl StagedCaptionValues {
    const fn new() -> Self {
        Self {
            entries: [None, None, None, None, None, None, None, None],
            lengths: [0; 8],
            heads: [0; 8],
            tails: [0; 8],
            residue_seats: [0; 64],
            prev: [STAGED_CAPTION_NO_SEAT; 8],
            next: [STAGED_CAPTION_NO_SEAT; 8],
            head: STAGED_CAPTION_NO_SEAT,
            tail: STAGED_CAPTION_NO_SEAT,
            len: 0,
        }
    }

    fn value(&mut self, caption: &str) -> SharedString {
        // The seats whose length shares the
        // caption's length residue, off the one
        // mask byte that residue names: the most
        // recent seat direct first where it stands
        // among them, then the mask's other seats,
        // at most one seat naming the caption, so
        // the order past the direct seat settles
        // nothing.
        let sample = staged_caption_sample(caption.as_bytes());
        let mut seats = self.residue_seats[caption.len() & 63];
        if seats != 0 {
            if seats & (1u8 << self.tail) != 0 {
                seats &= !(1u8 << self.tail);
                if let Some(value) = self.seat_value(self.tail as usize, caption, sample) {
                    return value.clone();
                }
            }
            while seats != 0 {
                let at = seats.trailing_zeros() as usize;
                seats &= seats - 1;
                if let Some(value) = self.seat_value(at, caption, sample) {
                    let value = value.clone();
                    self.stand_most_recent(at);
                    return value;
                }
            }
        }
        let value = SharedString::from(caption);
        let length = u32::try_from(caption.len()).unwrap_or(u32::MAX);
        let at = if self.len < self.entries.len() {
            let at = self.len;
            self.prev[at] = self.tail;
            self.next[at] = STAGED_CAPTION_NO_SEAT;
            if self.tail == STAGED_CAPTION_NO_SEAT {
                self.head = at as u8;
            } else {
                self.next[self.tail as usize] = at as u8;
            }
            self.tail = at as u8;
            self.len += 1;
            at
        } else {
            // The least recent seat, replaced direct
            // in its own place: its mask bit leaves
            // the residue its length named and the
            // seat relinks most recent behind the
            // tail.
            let at = self.head as usize;
            self.residue_seats[(self.lengths[at] & 63) as usize] &= !(1u8 << at);
            self.stand_most_recent(at);
            at
        };
        self.entries[at] = Some(value.clone());
        self.lengths[at] = length;
        self.heads[at] = sample.0;
        self.tails[at] = sample.1;
        self.residue_seats[(length & 63) as usize] |= 1u8 << at;
        value
    }

    /// The value the seat at `at` names where it
    /// stands for `caption` whole, its length and
    /// its head and tail sample words answering
    /// before its standing bytes read, a caption
    /// inside its samples whole answering there,
    /// and a longer caption reading its bytes
    /// only where the samples stand the same,
    /// that compare answering at the first byte
    /// that differs.
    fn seat_value(
        &self,
        at: usize,
        caption: &str,
        sample: (u64, u64),
    ) -> Option<&SharedString> {
        if self.lengths[at] as usize != caption.len()
            || self.heads[at] != sample.0
            || self.tails[at] != sample.1
        {
            return None;
        }
        let value = self.entries[at].as_ref().expect("the seat stands");
        (caption.len() <= 16 || &**value == caption).then_some(value)
    }

    /// Stand the seat at `at` most recent behind a
    /// hit or a miss past the bound, relinking it
    /// alone behind the tail, no seat, length or
    /// mask byte moving beside its own links.
    fn stand_most_recent(&mut self, at: usize) {
        if at as u8 == self.tail {
            return;
        }
        let prev = self.prev[at];
        let next = self.next[at];
        if prev == STAGED_CAPTION_NO_SEAT {
            self.head = next;
        } else {
            self.next[prev as usize] = next;
        }
        // The seat stands behind the tail's place
        // in the link, so a next seat always stands
        // where it does not stand most recent.
        self.prev[next as usize] = prev;
        self.prev[at] = self.tail;
        self.next[at] = STAGED_CAPTION_NO_SEAT;
        self.next[self.tail as usize] = at as u8;
        self.tail = at as u8;
    }
}

/// The head and tail sample words one caption
/// stands beside its seat by: its first and
/// last eight bytes, each padded with zeroes
/// where the caption stands shorter, read off
/// the caption's ends alone however long it
/// stands. The two words and the length name a
/// caption of sixteen bytes at most whole, the
/// samples overlapping or padding behind every
/// byte it carries, and name a longer caption
/// at its ends alone, its middle answering on
/// the standing bytes where the samples stand
/// the same.
fn staged_caption_sample(bytes: &[u8]) -> (u64, u64) {
    fn word(bytes: &[u8]) -> u64 {
        let mut padded = [0u8; 8];
        padded[..bytes.len()].copy_from_slice(bytes);
        u64::from_le_bytes(padded)
    }
    let head = word(&bytes[..bytes.len().min(8)]);
    let tail = word(&bytes[bytes.len().saturating_sub(8)..]);
    (head, tail)
}

/// The caption value in the shared form, shared
/// whole while the caption stands in its bounded
/// row, a caption inside the shared string inline
/// bound riding in each clone's own buffer with
/// no allocation to share: the paint clones it
/// for the
/// accessibility value and the painted child
/// instead of copying the caller string into
/// either per paint, and a caption standing
/// again behind another caption or a tray shape
/// move shares its allocation whole. The row
/// answers off the mask byte its length residue
/// names, on its most recent seat direct and
/// then on that mask's seats alone beside its
/// eight fixed seats, their head and tail
/// sample words answering before any standing
/// allocation reads, and hashes nothing, so no
/// paint reads the caption's bytes whole for a
/// hash, no hit or eviction rotates a seat or
/// rewrites a rank, and captions of one length
/// stand beside each other instead of evicting
/// each other in turn.
fn staged_caption_value(caption: &str) -> SharedString {
    STAGED_CAPTION_VALUES.with(|standing| standing.borrow_mut().value(caption))
}

thread_local! {
    /// The drift stops the paint built where its
    /// stops drifted from its tiles, a stop set
    /// built from the same items cannot reach
    /// that leg: each tile control's stop stands
    /// shared whole by locale, control and staging
    /// id in its bounded cache, so a drifted
    /// control builds its stop, its HD label
    /// included, once where it first stands and
    /// every paint behind it shares the stop whole
    /// instead of building it per control per
    /// paint. Past its bound the least recent
    /// drift stop alone leaves off the cache's
    /// head, reading no stamp and scanning no
    /// entry.
    static STAGED_DRIFT_TILE_STOPS: std::cell::RefCell<
        StagedLru<(usize, u8, u64), std::rc::Rc<StagedFocusStop>>,
    > = std::cell::RefCell::new(StagedLru::new(96));

    /// The drift tail stops the paint built where
    /// a direct tail slot did not stand, per
    /// locale: the caption and view-once stops
    /// stand shared whole in their slots and the
    /// Send stops in their bounded cache by count,
    /// so a missing slot builds its stop once where
    /// it first stands and every paint behind it
    /// shares the stop whole. Past the Send bound
    /// the least recent Send stop alone leaves off
    /// the cache's head.
    static STAGED_DRIFT_TAIL_STOPS: std::cell::RefCell<
        [(
            Option<std::rc::Rc<StagedFocusStop>>,
            Option<std::rc::Rc<StagedFocusStop>>,
            StagedLru<usize, std::rc::Rc<StagedFocusStop>>,
        ); 2],
    > = std::cell::RefCell::new([
        (None, None, StagedLru::new(8)),
        (None, None, StagedLru::new(8)),
    ]);
}

/// The drift stop for one tile control, shared
/// whole while it stands in its bounded cache:
/// the id word shares from the standing tile ids
/// and the label word shares the standing locale
/// word the control names, the edit, remove and
/// HD words standing whole beside the stops
/// already, so no drifted control builds its
/// stop, or a second copy of its label, per
/// paint or where it first stands, the fallback
/// word answering only a control no locale word
/// names. A hit answers off the map with no
/// scan and a miss past the bound evicts the
/// head alone, reading no stamp and scanning no
/// entry.
fn staged_drift_tile_stop(
    control: u8,
    prefix: &str,
    id: u64,
    locale: Locale,
    action: MediaAction,
    fallback: &dyn Fn() -> &'static str,
) -> std::rc::Rc<StagedFocusStop> {
    STAGED_DRIFT_TILE_STOPS.with(|standing| {
        let mut cache = standing.borrow_mut();
        let key = (staged_locale_slot(locale), control, id);
        if let Some(stop) = cache.get(&key) {
            return stop;
        }
        let words = staged_locale_words(locale);
        let label = match control {
            0 => words.edit.clone(),
            1 => words.remove.clone(),
            2 => words.hd.clone(),
            _ => StagedWord::new(fallback()),
        };
        let stop = std::rc::Rc::new(staged_stop(
            staged_tile_id(control, prefix, id),
            label,
            action,
        ));
        cache.insert(key, stop.clone());
        stop
    })
}

/// The drift caption stop in `locale`, shared
/// whole: built once from the literal id and the
/// standing locale word where it first stands.
fn staged_drift_caption_stop(locale: Locale) -> std::rc::Rc<StagedFocusStop> {
    STAGED_DRIFT_TAIL_STOPS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let slot = &mut slots[staged_locale_slot(locale)].0;
        match slot {
            Some(stop) => stop.clone(),
            None => {
                let stop = std::rc::Rc::new(staged_stop(
                    staged_caption_id(),
                    staged_locale_words(locale).caption.clone(),
                    MediaAction::FocusField(FieldId::Caption),
                ));
                *slot = Some(stop.clone());
                stop
            }
        }
    })
}

/// The drift view-once stop in `locale`, shared
/// whole the caption stop's way.
fn staged_drift_view_once_stop(locale: Locale) -> std::rc::Rc<StagedFocusStop> {
    STAGED_DRIFT_TAIL_STOPS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let slot = &mut slots[staged_locale_slot(locale)].1;
        match slot {
            Some(stop) => stop.clone(),
            None => {
                let stop = std::rc::Rc::new(staged_stop(
                    staged_view_once_id(),
                    staged_locale_words(locale).view_once.clone(),
                    MediaAction::ToggleStagedViewOnce,
                ));
                *slot = Some(stop.clone());
                stop
            }
        }
    })
}

/// The drift Send stop for `count` in `locale`,
/// shared whole while its count stands in its
/// bounded cache: a hit answers off its eight
/// slots direct, hashing no count, and stands
/// most recent by relinking its slot alone, and
/// a miss past the bound evicts the head alone,
/// reading no stamp.
fn staged_drift_send_stop(
    count: usize,
    locale: Locale,
) -> std::rc::Rc<StagedFocusStop> {
    STAGED_DRIFT_TAIL_STOPS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let (_, _, cache) = &mut slots[staged_locale_slot(locale)];
        if let Some(stop) = cache.get(&count) {
            return stop;
        }
        let stop = std::rc::Rc::new(staged_stop(
            staged_send_id(),
            staged_send_word(count, locale),
            MediaAction::SendStaged,
        ));
        cache.insert(count, stop.clone());
        stop
    })
}

/// The Send control's word for `count` staged files:
/// the egui send disc's word, the count riding it for
/// an album, and the sending word while a send stands.
#[must_use]
pub fn staged_send_label(count: usize, sending: bool, locale: Locale) -> String {
    if sending {
        i18n::t("attach.sending", locale).to_owned()
    } else if count == 1 {
        i18n::t("common.send", locale).to_owned()
    } else {
        format!("{} {count}", i18n::t("common.send", locale))
    }
}

/// The tray's focus stops in painted order, per tile:
/// the edit surface of an editable photo, its remove
/// badge, then its HD chip, a tile that offers no
/// editor still offering its badge; then the caption
/// field, the view-once toggle when a single photo or
/// video stands, and Send. While a send stands Send
/// rests disabled and leaves the stops, the editor's
/// disabled-button rule, so Enter and Space can never
/// dispatch a second send behind the first. The tile
/// ids name the staging id, never the row index, so
/// removing a tile cannot move another tile's ring.
/// The standing tray replays the one interned stop
/// list its key names, so a repaint, the shell
/// registry walk and an activation resolve share the
/// stop buffer and its id and label allocations
/// instead of building them fresh from the staged
/// items each frame; a replay clones the one
/// refcount alone.
#[must_use]
pub fn staged_focus_stops(
    items: &[StagedItem],
    locale: Locale,
    sending: bool,
) -> std::rc::Rc<[StagedFocusStop]> {
    staged_focus_stops_by(
        || items.iter().map(|item| (item.id, item.kind)),
        items.len(),
        locale,
        sending,
    )
}

/// How many leading tiles the tray direct key
/// names whole, the first tile and the three
/// later tiles behind it: a move on any of
/// them settles a standing shape apart before
/// any shapes walk stands, and a move past
/// them still answers in that walk.
const STAGED_DIRECT_TILES: usize = 4;

/// How many standing tray shapes the bounded
/// row seats whole, oldest to recent: a shape
/// standing again behind up to fifteen newer
/// shapes replays its buffer whole, and a
/// shape behind sixteen newer shapes rebuilds
/// once, the oldest shape alone leaving past
/// the bound.
const STAGED_SHAPE_SEATS: usize = 16;

/// One standing tray shape whole: its interned
/// stops beside the direct key the caller names
/// before any shapes walk, the locale its
/// labels read, the tile count its stops name,
/// whether a send stood over it, the leading
/// tile legs the peeked keys name, each tile
/// staging id and whether its kind is a photo
/// for the first four tiles, and whether the
/// view-once toggle stands offered for the
/// first of them, so a shape a moved count,
/// sending, leading tile, leading photo or
/// view-once leg already settles answers apart
/// with no shapes walk over the keys and no
/// stop reading. One u64 fingerprint of those
/// direct legs stands beside them, mixed where
/// the shape stands, so the row read compares
/// one word a seat and the full legs answer
/// only behind a fingerprint match, a collision
/// settling by the legs themselves. No kind
/// stands whole in the key, so a kind move no
/// stop reads, a document standing where a
/// video stood, an
/// audio file where a GIF stood, on the first
/// tile or a later one alike, still replays
/// the standing buffer whole. The stops
/// themselves carry every other leg the hit
/// walk reads, the tiles past the fourth
/// among them. No clone stands on the shape
/// whole: the row read answers off its stops
/// alone, so a candidate never copies its
/// direct key fields out of the row.
struct StagedShape {
    fingerprint: u64,
    locale: Locale,
    stops: std::rc::Rc<[StagedFocusStop]>,
    tiles: usize,
    sending: bool,
    tile_ids: [Option<u64>; STAGED_DIRECT_TILES],
    tile_photo: [bool; STAGED_DIRECT_TILES],
    view_once: bool,
}

/// One standing shape whole off its stops and
/// the leading keys its walk named, the direct
/// key legs settling beside the stops in the
/// one place every build and resolve stands
/// them.
fn staged_shape(
    locale: Locale,
    stops: std::rc::Rc<[StagedFocusStop]>,
    tiles: usize,
    sending: bool,
    head: [Option<(u64, StagedKind)>; STAGED_DIRECT_TILES],
) -> StagedShape {
    let tile_ids = head.map(|key| key.map(|(id, _)| id));
    let tile_photo = head.map(|key| matches!(key, Some((_, StagedKind::Photo))));
    let view_once = view_once_offered_for(tiles, head[0].map(|(_, kind)| kind));
    StagedShape {
        fingerprint: staged_shape_fingerprint(
            locale, tiles, sending, &tile_ids, &tile_photo, view_once,
        ),
        locale,
        stops,
        tiles,
        sending,
        tile_ids,
        tile_photo,
        view_once,
    }
}

/// The one word the row read names a direct key
/// by: the locale, the tile count, the sending
/// leg, the four leading tile ids with their
/// empty tags, the four leading photo legs and
/// the view-once leg folded in that order, the
/// same legs the direct key names and no kind
/// whole among them, so equal legs mix the same
/// word whole and a kind move no stop reads
/// leaves the word standing. The word only
/// narrows the row read: the full legs answer
/// behind a match, so a collision settles by
/// the legs themselves and no shape a moved leg
/// settles apart ever stands candidate.
fn staged_shape_fingerprint(
    locale: Locale,
    tiles: usize,
    sending: bool,
    tile_ids: &[Option<u64>; STAGED_DIRECT_TILES],
    tile_photo: &[bool; STAGED_DIRECT_TILES],
    view_once: bool,
) -> u64 {
    use std::hash::Hasher as _;
    let mut hasher = StagedKeyHasher::default();
    hasher.add(staged_locale_slot(locale) as u64);
    hasher.add(tiles as u64);
    hasher.add(u64::from(sending));
    for (id, photo) in tile_ids.iter().zip(tile_photo) {
        match id {
            Some(id) => {
                hasher.add(1);
                hasher.add(*id);
            }
            None => hasher.add(0),
        }
        hasher.add(u64::from(*photo));
    }
    hasher.add(u64::from(view_once));
    hasher.finish()
}

/// The keys walk a resolve or build stands on:
/// the peeked leading keys chained ahead of
/// the walk they were peeked from where no
/// shapes walk consumed that walk, so the peek
/// reads no key twice, or a fresh walk where
/// the shapes walk stood and missed beside it.
/// The peeked answers stand as their own state
/// ahead of the fused rest, and an empty answer
/// among them latches the walk empty behind it
/// however the walk behind it would answer a
/// later read. No list collects and no box
/// stands beside either leg.
enum StagedKeysWalk<I> {
    Peeked {
        head: [Option<(u64, StagedKind)>; STAGED_DIRECT_TILES],
        at: usize,
        rest: std::iter::Fuse<I>,
    },
    Fresh(I),
}

impl<I> Iterator for StagedKeysWalk<I>
where
    I: Iterator<Item = (u64, StagedKind)>,
{
    type Item = (u64, StagedKind);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Peeked { head, at, rest } => {
                if *at < head.len() {
                    match head[*at].take() {
                        Some(key) => {
                            *at += 1;
                            Some(key)
                        }
                        None => None,
                    }
                } else {
                    rest.next()
                }
            }
            Self::Fresh(walk) => walk.next(),
        }
    }
}

/// The tray stops from the staging keys alone, for a
/// caller whose items stand inside a wider entry:
/// the shell registry walk, the re-park and the
/// activation resolve read each entry's id and kind
/// in place instead of cloning every staged item
/// (name, thumbnail and size label included) into a
/// list the stops never read. The keys walk once,
/// hit or miss: the standing stops already name
/// every leg a tray stop reads, each tile id and
/// whether its kind is a photo in painted order,
/// then the caption, the view-once answer the count
/// and first kind give, and Send while no send
/// stands, so the cache holds the direct key the
/// caller already names, the locale, the tile
/// count, the sending leg, the leading tile
/// and photo legs the peeked keys name for the
/// first four tiles and the view-once leg the
/// first of them names, beside the stops alone
/// and no key list collects. A kind move
/// no stop reads, a document standing where a video
/// stood behind the first tile or an audio file
/// where a GIF stood alone, replays the standing
/// buffer whole, its stops unchanged. A moved leg
/// seeds the build from the standing prefix the
/// walk already matched, sharing its interned ids
/// whole, and builds the moved tile and the tail
/// from the same walk, their words shared from
/// the standing tail the stops name at their end
/// and the standing locale words, so a miss pays
/// no pass over the standing stops and no second
/// walk over the keys while one shape stands. A
/// bounded row of sixteen standing shapes stands
/// beside the last, so a tray shape standing
/// again behind another shape or a locale
/// move, an album behind a single, a settled
/// Send behind a sending tray, and a shape
/// standing again behind up to fifteen newer
/// shapes alike, replays its buffer whole
/// instead of rebuilding it, only a shape
/// behind sixteen newer shapes rebuilding once.
/// The row read compares one fingerprint word
/// a seat, the tray naming now mixed once a
/// call and each standing shape mixed where it
/// stood, the full direct legs answering only
/// behind a fingerprint match so a collision
/// settles by the legs themselves, and reads
/// the leading tile and photo legs once
/// against the recent seat alone behind the
/// scan beside its locale compare a seat. The
/// row read clones the candidate stops
/// the direct key leaves standing alone,
/// compacted in seat order with no direct
/// key field copied beside them and their
/// seats standing in one mask beside them,
/// the seed and recent candidate reads
/// answering off that mask's bits alone with
/// no scan over the compacted entries behind
/// the row read, and the seed shape's stops
/// only where the seed stands outside those
/// candidates, a seed
/// naming a candidate answering off that
/// candidate entry itself and leaving it by
/// move where a rebuild still names it, so
/// widening the row pays no snapshot clone
/// a seat on a repaint and no candidate
/// shape clones whole.
/// The seed a rebuild resolves against is
/// the recent shape in the locale, unless a
/// candidate stands while that recent shape's
/// leading tile or photo legs already drift
/// from the tray naming now: the candidate's
/// direct key names those legs whole, so its
/// first four tiles stand matched ahead of
/// the resolve walk where the recent shape
/// settles apart inside them, and seeding
/// from the most recent candidate shares
/// that prefix and its tail whole instead of
/// rebuilding every tile behind an unrelated
/// recent tray. Where the shapes walk stands
/// and misses, it leaves the candidate it
/// left standing deepest beside the miss, the
/// most recent of them where depths tie, and
/// the seed depth answers that same walk
/// beside them, off the candidate alive bit
/// where the seed names a candidate and off
/// its stops as one lane more where it stands
/// outside them, so the depth the standing
/// seed matched stands proven beside it with
/// no walk again to name it and no seed lane
/// compare a tile where the seed candidate
/// compare already stands. A deepest
/// candidate matched past the fourth tile
/// and at least as deep as that standing
/// seed takes the seed over the recent shape
/// and over a more recent candidate alike,
/// its prefix standing proven deeper than
/// the direct key names for any of them and
/// no shallower than the seed it leaves. A
/// candidate matched past the fourth yet
/// shallower than the standing seed, five
/// tiles against a recent shape matching
/// six among them, leaves that seed
/// standing, and where no candidate matched
/// past the fourth the recent shape keeps
/// the seed while its leading legs stand,
/// its prefix standing at least as deep as
/// the candidate direct key names.
/// The direct key answers first, off the
/// peeked leading keys alone: a shape whose
/// locale, tile count, sending leg, leading
/// tile id, leading photo
/// leg or view-once leg moves from the tray
/// standing now cannot name it whole, so it
/// leaves the shapes walk before that walk
/// stands, and where no shape's direct key
/// stands, or the one standing shape is the
/// recent shape the resolve walk answers
/// whole, no shapes walk stands at all and a
/// count, sending, leading tile or view-once
/// move pays the resolve walk alone instead of
/// both walks over the keys, the peeked keys
/// chaining into that walk so it reads no key
/// twice. The shapes the direct
/// key leaves standing answer in the one walk
/// over the keys with no walk again for each
/// standing shape, a miss there paying that
/// walk beside the resolve walk alone, the
/// matched prefix and standing words sharing
/// into a rebuild only where no standing shape
/// names the tray.
#[must_use]
pub fn staged_focus_stops_by<I>(
    keys: impl Fn() -> I,
    count: usize,
    locale: Locale,
    sending: bool,
) -> std::rc::Rc<[StagedFocusStop]>
where
    I: Iterator<Item = (u64, StagedKind)>,
{
    if count == 0 {
        return Vec::new().into();
    }
    // The peeked leading keys, chained back
    // into whichever walk stands behind them
    // below so no key reads twice: their ids
    // and photo legs, and the view-once leg the
    // first of them names, stand beside the
    // locale, tile count and sending leg in the
    // direct key each standing shape answers
    // by. An empty answer ends the peek where
    // it stands, the fused walk behind it
    // latching empty the same way.
    let mut peeked = keys().fuse();
    let mut head = [None; STAGED_DIRECT_TILES];
    for slot in &mut head {
        *slot = peeked.next();
        if slot.is_none() {
            break;
        }
    }
    let tile_ids = head.map(|key| key.map(|(id, _)| id));
    let tile_photo = head.map(|key| matches!(key, Some((_, StagedKind::Photo))));
    let view_once = view_once_offered_for(count, head[0].map(|(_, kind)| kind));
    // The tray naming now mixed once a call, so
    // the row read below compares one word a
    // seat and the full direct legs answer only
    // behind a fingerprint match.
    let fingerprint =
        staged_shape_fingerprint(locale, count, sending, &tile_ids, &tile_photo, view_once);
    let mut peeked = Some(peeked);
    // The shapes whose direct key stands for the
    // tray naming now, read off the row under
    // the one borrow beside the seed shape a
    // rebuild resolves against: a shape the
    // locale, the tile count, the sending leg,
    // a leading
    // tile id, a leading photo leg or the
    // view-once leg already settles cannot name
    // the tray whole, whatever its tiles past
    // the fourth read, so it stands in no walk.
    // No kind itself stands in a leg whole, so a
    // kind move no stop reads leaves the shape
    // standing candidate whole. Only a
    // candidate shape's stops clone out of the
    // row, one refcount compacted in seat order
    // beside its seat with no direct key field
    // copied, their seats standing in one mask
    // beside them so the seed and recent
    // candidate reads answer off its bits with
    // no scan over the compacted entries, and
    // the seed shape's stops clone only where
    // the seed stands outside the candidates,
    // so a repaint clones no seat the direct
    // key settled apart, no shape whole and no
    // seed stops twice, and allocates no list
    // to read them.
    // The seed is the recent shape in the
    // locale while its leading tile and photo
    // legs stand for the tray naming now, and
    // the most recent candidate where those
    // legs drift from the recent shape while a
    // candidate names them whole, so the
    // resolve walk seeds from the deeper
    // standing prefix the row read can name.
    // A shapes walk miss below can still hand
    // the seed to the candidate it left
    // standing deepest past the fourth tile
    // and no shallower than this seed, whose
    // own matched depth that walk measures
    // beside the candidates in the same pass.
    let (
        mut retained,
        candidate_count,
        mut seed_stops,
        seed_candidate,
        recent_candidate,
    ) = STAGED_STOP_CACHE.with(|row| {
        let row = row.borrow();
        let mut retained: [Option<std::rc::Rc<[StagedFocusStop]>>; STAGED_SHAPE_SEATS] = [
            None, None, None, None, None, None, None, None, None, None, None, None, None, None,
            None, None,
        ];
        let mut candidate_count = 0usize;
        let mut candidate_mask = 0u16;
        let mut recent_at = None;
        for (seat, standing) in row.iter().enumerate() {
            let Some(shape) = standing else {
                continue;
            };
            if shape.locale == locale {
                recent_at = Some(seat);
            }
            if shape.fingerprint == fingerprint
                && shape.locale == locale
                && shape.tiles == count
                && shape.sending == sending
                && shape.tile_ids == tile_ids
                && shape.tile_photo == tile_photo
                && shape.view_once == view_once
            {
                retained[candidate_count] = Some(shape.stops.clone());
                candidate_count += 1;
                candidate_mask |= 1u16 << seat;
            }
        }
        // The recent seat alone answers its
        // leading tile and photo legs once behind
        // the scan, instead of every seat standing
        // in the locale answering them in turn
        // for a seat only the last of them keeps.
        let recent_head_stands = recent_at.is_some_and(|seat| {
            let shape = row[seat].as_ref().expect("the recent seat stands");
            shape.tile_ids == tile_ids && shape.tile_photo == tile_photo
        });
        // The most recent candidate stands at
        // the mask's highest set bit, and a seed
        // seat naming a candidate stands at the
        // count of candidate bits below it, the
        // compacted entries standing in seat
        // order beside the mask, so neither the
        // seed nor the recent candidate read
        // scans those entries behind the row
        // read.
        let candidate_at = (candidate_mask != 0).then(|| {
            (u16::BITS - 1 - candidate_mask.leading_zeros()) as usize
        });
        let seed_at = match candidate_at {
            Some(seat) if !recent_head_stands => Some(seat),
            _ => recent_at,
        };
        let seed_candidate = seed_at.and_then(|seat| {
            (candidate_mask & (1u16 << seat) != 0).then(|| {
                (candidate_mask & ((1u32 << seat) - 1) as u16).count_ones()
                    as usize
            })
        });
        let seed_stops = match (seed_at, seed_candidate) {
            (Some(seat), None) => Some(
                row[seat]
                    .as_ref()
                    .expect("the seed seat stands")
                    .stops
                    .clone(),
            ),
            _ => None,
        };
        let recent_candidate = recent_at
            .is_some_and(|seat| candidate_mask & (1u16 << seat) != 0);
        (
            retained,
            candidate_count,
            seed_stops,
            seed_candidate,
            recent_candidate,
        )
    });
    // The standing shapes answer whole before any
    // build only where a shape past the recent
    // one could name the tray: where no direct
    // key stands, a count, sending, leading
    // tile or view-once move among them, and
    // where the one candidate is the recent
    // shape the resolve walk answers hit and
    // miss whole, no shapes walk stands and the
    // keys walk the resolve leg alone, the
    // peeked leading keys chaining into that
    // walk. Past
    // that the candidate shapes answer in the one
    // walk over the keys, each beside the others
    // instead of the keys walking again for each
    // standing shape, the recent shape first
    // where more than one stands whole, so a
    // shape standing again replays its buffer and
    // builds nothing and a miss pays that one
    // walk beside the resolve walk alone.
    if candidate_count > 1 || (candidate_count == 1 && !recent_candidate) {
        // A seed naming a candidate passes that
        // candidate index instead of its stops as
        // a lane more, the seed stops standing
        // empty there beside it, so the walk
        // derives the seed depth off the
        // candidate alive bit and pays no seed
        // lane compare a tile beside the
        // candidate compare it already pays.
        let (matched, deepest, seed_depth) = staged_shapes_match(
            &retained[..candidate_count],
            seed_stops.as_ref(),
            seed_candidate,
            StagedKeysWalk::Peeked {
                head,
                at: 0,
                rest: peeked.take().expect("the peeked walk stands"),
            },
            count,
            sending,
        );
        if let Some(at) = matched {
            let stops = retained[at]
                .take()
                .expect("the matched candidate stands");
            // The candidate direct key already
            // names this tray whole, so the shape
            // standing again beside its stops
            // reads off the tray naming now with
            // no field copied out of the row.
            staged_remember_shape(staged_shape(
                locale,
                stops.clone(),
                count,
                sending,
                head,
            ));
            return stops;
        }
        // The miss names the candidate the walk
        // left standing deepest beside the depth
        // the standing seed matched in that same
        // pass, and one matched past the fourth
        // tile and at least as deep as the seed
        // seeds the rebuild over the recent
        // shape and over a more recent candidate
        // alike: the resolve walk copies its
        // proven prefix and shares its tail
        // whole, where the seed the row read
        // named stands proven only as deep as
        // the walk measured it. A deepest
        // candidate settling at the fifth tile,
        // or matched past it yet shallower than
        // the standing seed, leaves that seed
        // standing whole.
        if let Some((depth, at)) = deepest {
            if depth > STAGED_DIRECT_TILES && depth >= seed_depth {
                if let Some(stops) = retained[at].take() {
                    seed_stops = Some(stops);
                }
            }
        }
        if seed_stops.is_none() {
            if let Some(at) = seed_candidate {
                if let Some(stops) = retained[at].take() {
                    seed_stops = Some(stops);
                }
            }
        }
    } else if seed_stops.is_none() {
        if let Some(at) = seed_candidate {
            if let Some(stops) = retained[at].take() {
                seed_stops = Some(stops);
            }
        }
    }
    // Where the shapes walk stood and missed, it
    // consumed the peeked walk whole and the
    // resolve leg walks the keys fresh beside
    // it; where no shapes walk stood, the peeked
    // leading keys chain into the resolve or
    // build walk and the keys walk that leg
    // alone.
    let walk = match peeked {
        Some(rest) => StagedKeysWalk::Peeked { head, at: 0, rest },
        None => StagedKeysWalk::Fresh(keys()),
    };
    let shape = match &seed_stops {
        Some(stops) => resolve_staged_stops(stops, walk, count, locale, sending),
        None => build_staged_focus_stops(walk, locale, sending),
    };
    let stops = shape.stops.clone();
    staged_remember_shape(shape);
    stops
}

/// Which candidate shape, if any, is the shape
/// the borrowed keys name whole, the recent
/// shape first where more than one stands
/// whole, beside the candidate the walk left
/// standing deepest, the tiles it matched and
/// the tiles the standing seed matched: the
/// keys walk once with every candidate
/// shape answering beside the others at the
/// one painted seat the walk stands at, a
/// shape leaving the walk where its stops
/// drift from the tile the keys name, and the
/// tail the count, first kind and sending leg
/// give settling each shape still standing at
/// the walk's end with no stop left over. A
/// miss walks the keys no second time for the
/// next standing shape, a walk no shape
/// survives answers at the tile that settled
/// it, and the deepest candidate stands
/// beside either miss, the most recent of
/// them where depths tie, the candidates
/// standing compacted in seat order under
/// one alive mask so a candidate the walk
/// settled leaves that mask and no later
/// tile visits it beside the standing
/// candidates, the deepest candidate reading
/// off the mask's highest set bit beside the
/// tile that left it standing with no
/// deepest compare a candidate tile, so a
/// rebuild seeds
/// from its proven prefix with no walk again
/// to name it. Where the standing seed names
/// a candidate, its depth derives off that
/// candidate alive bit beside the candidate
/// compare the walk already pays, at the
/// tile count while the bit stands after a
/// tile and one short of it at the tile that
/// settles the candidate, with no seed lane
/// compare a tile. Where the seed stands
/// outside the candidates, its stops answer
/// the same walk as one lane more, a tile
/// matching in painted order standing its
/// depth one deeper and the first tile
/// drifting from it settling that depth where
/// it stands, so either way the seed a
/// candidate would leave stands measured in
/// the same pass and no candidate shallower
/// than it takes the seed over a deeper
/// standing prefix.
fn staged_shapes_match(
    retained: &[Option<std::rc::Rc<[StagedFocusStop]>>],
    seed_stops: Option<&std::rc::Rc<[StagedFocusStop]>>,
    seed_candidate: Option<usize>,
    keys: impl Iterator<Item = (u64, StagedKind)>,
    count: usize,
    sending: bool,
) -> (Option<usize>, Option<(usize, usize)>, usize) {
    // The candidates stand compacted in seat
    // order ahead of the walk under one alive
    // mask, one bit a candidate entry, so each
    // tile answers the standing candidates
    // alone, a settled candidate leaving the
    // mask and standing in no later tile, and
    // the seat order the entries keep naming
    // the recent order the tie and tail reads
    // answer by.
    let mut alive_mask = ((1u32 << retained.len()) - 1) as u16;
    let mut pos = 0usize;
    let mut seen = 0usize;
    let mut first_kind = None;
    let mut deepest: Option<(usize, usize)> = None;
    let mut seed_pos = 0usize;
    let mut seed_depth = 0usize;
    let mut seed_alive = seed_candidate.is_none() && seed_stops.is_some();
    let mut seed_candidate_bit = seed_candidate.map(|at| 1u16 << at);
    for (id, kind) in keys {
        if seen == 0 {
            first_kind = Some(kind);
        }
        seen += 1;
        let width = if kind == StagedKind::Photo { 3 } else { 1 };
        let mut standing_mask = alive_mask;
        while standing_mask != 0 {
            let at = standing_mask.trailing_zeros() as usize;
            standing_mask &= standing_mask - 1;
            let standing = retained[at]
                .as_ref()
                .expect("the alive candidate stands");
            let stands = match standing.get(pos..pos + width) {
                Some([edit, remove, hd]) if kind == StagedKind::Photo => {
                    edit.action == MediaAction::EditStaged(id)
                        && remove.action == MediaAction::RemoveStaged(id)
                        && hd.action == MediaAction::ToggleStagedHd(id)
                }
                Some([remove]) => remove.action == MediaAction::RemoveStaged(id),
                _ => false,
            };
            if !stands {
                alive_mask &= !(1u16 << at);
            }
        }
        // Every candidate still standing matched
        // this tile whole, deeper than any depth
        // an earlier tile left standing, so the
        // deepest candidate stands at the mask's
        // highest set bit beside this tile, the
        // most recent of them where depths tie,
        // with no deepest compare a candidate
        // tile, and a tile settling every
        // candidate leaves the deepest standing
        // as the earlier tile named it.
        if alive_mask != 0 {
            deepest = Some((
                seen,
                (u16::BITS - 1 - alive_mask.leading_zeros()) as usize,
            ));
        }
        // A seed naming a candidate derives its
        // depth off that candidate alive bit
        // beside the candidate compare the walk
        // already paid this tile, with no seed
        // lane compare a tile: the depth stands
        // at the tile count while the bit stands
        // after a tile and one short of it at
        // the tile that settles the candidate,
        // standing frozen there behind later
        // tiles, so the early empty-mask return
        // and the short-walk return below name
        // that same depth the seed lane named.
        if let Some(bit) = seed_candidate_bit {
            if alive_mask & bit != 0 {
                seed_depth = seen;
            } else {
                seed_depth = seen - 1;
                seed_candidate_bit = None;
            }
        }
        if seed_alive {
            let standing = seed_stops.expect("the seed lane stands");
            seed_alive = match standing.get(seed_pos..seed_pos + width) {
                Some([edit, remove, hd]) if kind == StagedKind::Photo => {
                    edit.action == MediaAction::EditStaged(id)
                        && remove.action == MediaAction::RemoveStaged(id)
                        && hd.action == MediaAction::ToggleStagedHd(id)
                }
                Some([remove]) => remove.action == MediaAction::RemoveStaged(id),
                _ => false,
            };
            if seed_alive {
                seed_depth = seen;
                seed_pos += width;
            }
        }
        if alive_mask == 0 {
            return (None, deepest, seed_depth);
        }
        pos += width;
    }
    if seen != count {
        return (None, deepest, seed_depth);
    }
    for at in (0..retained.len()).rev() {
        if alive_mask & (1u16 << at) == 0 {
            continue;
        }
        let standing = retained[at]
            .as_ref()
            .expect("the alive candidate stands");
        if staged_tail_matches(&standing[pos..], seen, first_kind, sending) {
            return (Some(at), deepest, seed_depth);
        }
    }
    (None, deepest, seed_depth)
}

/// Stand `shape` as the recent shape in the
/// bounded row, an older standing of the same
/// buffer leaving its seat and the oldest shape
/// alone leaving past the row's bound, the
/// sixteen seats standing in the row itself
/// with no list allocation beside them and
/// the seats behind a leaving shape closing
/// over it in place.
fn staged_remember_shape(shape: StagedShape) {
    STAGED_STOP_CACHE.with(|row| {
        let mut row = row.borrow_mut();
        while let Some(at) = row.iter().position(|standing| {
            matches!(
                standing,
                Some(standing)
                    if std::rc::Rc::ptr_eq(&standing.stops, &shape.stops)
            )
        }) {
            for seat in at..row.len() - 1 {
                let standing = row[seat + 1].take();
                row[seat] = standing;
            }
            let last = row.len() - 1;
            row[last] = None;
        }
        if row[row.len() - 1].is_some() {
            for seat in 0..row.len() - 1 {
                let standing = row[seat + 1].take();
                row[seat] = standing;
            }
            let last = row.len() - 1;
            row[last] = None;
        }
        let at = row
            .iter()
            .position(Option::is_none)
            .expect("a seat stands past the bound");
        row[at] = Some(shape);
    });
}

/// The standing tail stops a rebuild shares
/// whole, read direct off the end of the
/// standing stops where the tail already names
/// them in painted order, the caption, the
/// view-once toggle and Send, each when it
/// stands: no tile stop answers a tail action,
/// so the last three stops settle the tail with
/// no pass over the tiles before them.
struct StagedStandingTail {
    caption: Option<StagedFocusStop>,
    view_once: Option<StagedFocusStop>,
    send: Option<StagedFocusStop>,
}

/// Read the standing tail direct off the end of
/// the standing stops, at most the three stops
/// the tail names.
fn staged_standing_tail(standing: &[StagedFocusStop]) -> StagedStandingTail {
    let mut end = standing.len();
    let mut take = |action: MediaAction| {
        if end > 0 && standing[end - 1].action == action {
            end -= 1;
            Some(standing[end].clone())
        } else {
            None
        }
    };
    let send = take(MediaAction::SendStaged);
    let view_once = take(MediaAction::ToggleStagedViewOnce);
    let caption = take(MediaAction::FocusField(FieldId::Caption));
    StagedStandingTail {
        caption,
        view_once,
        send,
    }
}

/// The tail stops a slice standing where the
/// tail paints names direct, in painted order:
/// the caption, then the view-once toggle and
/// Send, each when it stands, with no stop left
/// over. A slice naming anything else answers
/// nothing, so a caller whose stops drifted
/// from the tiles it paints shares each drift
/// tail stop whole from the standing words
/// instead of scanning for it wherever it stands.
fn staged_tail_direct(
    tail: &[StagedFocusStop],
) -> Option<(
    Option<&StagedFocusStop>,
    Option<&StagedFocusStop>,
    Option<&StagedFocusStop>,
)> {
    let mut standing = tail.iter();
    let caption = match standing.next() {
        Some(stop) if stop.action == MediaAction::FocusField(FieldId::Caption) => Some(stop),
        _ => return None,
    };
    let mut view_once = None;
    let mut send = None;
    for stop in standing {
        match &stop.action {
            MediaAction::ToggleStagedViewOnce if view_once.is_none() && send.is_none() => {
                view_once = Some(stop);
            }
            MediaAction::SendStaged if send.is_none() => {
                send = Some(stop);
            }
            _ => return None,
        }
    }
    Some((caption, view_once, send))
}

/// Which direct tail slots stand for the tray the
/// paint names now, in painted order: the caption
/// while its label is the locale word, the
/// view-once toggle while it stands offered for
/// the count and first kind and its label is the
/// locale word, and Send while no send stands and
/// its label names the count standing now. A slot
/// that does not stand, a toggle the tray no longer
/// offers, a Send behind a standing send or a Send
/// word another count named among them, registers
/// nothing from the direct tail: the paint builds
/// the missing slot direct instead and drops the
/// slot the tray no longer names. An empty tray
/// stands no slot at all.
fn staged_direct_tail_stands(
    direct: Option<(
        Option<&StagedFocusStop>,
        Option<&StagedFocusStop>,
        Option<&StagedFocusStop>,
    )>,
    count: usize,
    first_kind: Option<StagedKind>,
    sending: bool,
    locale: Locale,
) -> [bool; 3] {
    if count == 0 {
        return [false; 3];
    }
    let Some((caption, view_once, send)) = direct else {
        return [false; 3];
    };
    let words = staged_locale_words(locale);
    [
        caption.is_some_and(|stop| stop.label == words.caption.text),
        view_once_offered_for(count, first_kind)
            && view_once.is_some_and(|stop| stop.label == words.view_once.text),
        !sending
            && send.is_some_and(|stop| {
                staged_send_word_matches(&stop.label, count, &words.send_base.text)
            }),
    ]
}

/// Resolve the stops the borrowed keys name against
/// the standing stops in one walk over the keys: a
/// tile whose stops stand in painted order, a photo
/// tile answering its edit, remove and HD actions
/// and any other tile its remove alone, matches in
/// place and allocates nothing, and the first moved
/// tile seeds the build from the matched standing
/// prefix, its interned ids shared whole, with the
/// moved tile, every tile behind it and the tail
/// built from the same walk, their id and label
/// words shared from the standing tile ids, the
/// standing locale words and the standing tail
/// the stops name at their end, no pass over the
/// standing stops paying for any of it. A walk
/// matching every tile replays the standing buffer
/// when the tail, the caption, the view-once
/// toggle while a single photo or video stands,
/// and Send while no send stands, matches with no
/// stop left over and the keys naming `count`
/// tiles; a moved tail alone, a send landing over
/// the standing tray among them, seeds the tile
/// prefix the same way and rebuilds the tail. The
/// locale words stand fetched once where the
/// first moved tile or the rebuilt tail first
/// names them and stand beside every tile and
/// tail word behind it, so an album rebuild
/// reaches for the locale slot once instead of
/// once a tile, and a walk replaying the
/// standing buffer whole reaches for it nowhere.
fn resolve_staged_stops(
    standing: &std::rc::Rc<[StagedFocusStop]>,
    keys: impl Iterator<Item = (u64, StagedKind)>,
    count: usize,
    locale: Locale,
    sending: bool,
) -> StagedShape {
    let mut pos = 0usize;
    let mut seen = 0usize;
    let mut head = [None; STAGED_DIRECT_TILES];
    let mut built: Option<Vec<StagedFocusStop>> = None;
    let mut words: Option<std::rc::Rc<StagedLocaleWords>> = None;
    for (id, kind) in keys {
        if seen < head.len() {
            head[seen] = Some((id, kind));
        }
        seen += 1;
        if built.is_none() {
            let width = if kind == StagedKind::Photo { 3 } else { 1 };
            let matches = match standing.get(pos..pos + width) {
                Some([edit, remove, hd]) if kind == StagedKind::Photo => {
                    edit.action == MediaAction::EditStaged(id)
                        && remove.action == MediaAction::RemoveStaged(id)
                        && hd.action == MediaAction::ToggleStagedHd(id)
                }
                Some([remove]) => remove.action == MediaAction::RemoveStaged(id),
                _ => false,
            };
            if matches {
                pos += width;
                continue;
            }
        }
        // The first moved tile seeds the build from
        // the matched prefix; the moved tile and
        // the tiles behind it share their standing
        // id and label words whole, the locale
        // words standing fetched once beside them.
        let stops = built.get_or_insert_with(|| standing[..pos].to_vec());
        let words = words.get_or_insert_with(|| staged_locale_words(locale));
        push_staged_tile(stops, id, kind, &**words);
    }
    let first_kind = head[0].map(|(_, kind)| kind);
    if seen == 0 {
        return staged_shape(locale, Vec::new().into(), 0, sending, head);
    }
    let mut stops = match built {
        Some(stops) => stops,
        None if seen == count
            && staged_tail_matches(&standing[pos..], seen, first_kind, sending) =>
        {
            return staged_shape(locale, standing.clone(), seen, sending, head);
        }
        None => standing[..pos].to_vec(),
    };
    // The rebuilt tail shares the standing tail
    // stops read direct off the end of the
    // standing stops, where the tail already
    // names them, beside the locale words the
    // moved tiles already fetched where they
    // stood.
    let tail = staged_standing_tail(standing);
    let words = words.get_or_insert_with(|| staged_locale_words(locale));
    push_staged_tail(
        &mut stops,
        seen,
        first_kind,
        locale,
        sending,
        Some(&tail),
        &**words,
    );
    staged_shape(locale, stops.into(), seen, sending, head)
}

/// Whether the standing tail is the tail the walk
/// would build, read off the stops in painted
/// order: the caption, the view-once toggle while a
/// single photo or video stands, and Send while no
/// send stands, with no stop left over.
fn staged_tail_matches(
    tail: &[StagedFocusStop],
    seen: usize,
    first_kind: Option<StagedKind>,
    sending: bool,
) -> bool {
    let mut standing = tail.iter();
    let mut next_is = |action: MediaAction| {
        matches!(standing.next(), Some(stop) if stop.action == action)
    };
    if !next_is(MediaAction::FocusField(FieldId::Caption)) {
        return false;
    }
    if view_once_offered_for(seen, first_kind) && !next_is(MediaAction::ToggleStagedViewOnce) {
        return false;
    }
    if !sending && !next_is(MediaAction::SendStaged) {
        return false;
    }
    standing.next().is_none()
}

thread_local! {
    /// The standing staged trays' shapes in a
    /// bounded row of sixteen fixed seats, oldest to
    /// recent: the direct key each shape stands
    /// by, the locale, tile count, sending leg,
    /// the leading tile and photo legs for the
    /// first four tiles and the view-once leg,
    /// beside its interned stops, so a frame
    /// that repaints the standing tray, and a tray
    /// shape standing again behind another shape,
    /// a locale move or up to fifteen newer shapes,
    /// replays its buffer
    /// instead of deriving every tile id and label
    /// again, and a shape a moved count, sending,
    /// leading tile or view-once leg settles
    /// answers apart before any shapes walk. The
    /// stops themselves carry every other leg
    /// the hit walk reads, so no
    /// key list stands beside them and no list
    /// allocation stands beside the seats. The
    /// row bounds it; past the bound the oldest
    /// shape alone leaves and a moved leg rebuilds
    /// once, sharing its matched prefix and
    /// standing words whole.
    static STAGED_STOP_CACHE: std::cell::RefCell<
        [Option<StagedShape>; STAGED_SHAPE_SEATS],
    > = const {
        std::cell::RefCell::new([
            None, None, None, None, None, None, None, None, None, None, None, None, None, None,
            None, None,
        ])
    };
}

/// Build the tray stops whole, with no standing
/// stops to resolve against, straight from the
/// borrowed keys: the tile id and label words
/// share from their standing caches across every
/// tile that names them, so an album pays one
/// edit, one remove and one HD label however many
/// tiles stand, the locale words standing fetched
/// once where the first tile names them and
/// beside the tail behind it, and no key list
/// collects for the build to read back.
fn build_staged_focus_stops(
    keys: impl Iterator<Item = (u64, StagedKind)>,
    locale: Locale,
    sending: bool,
) -> StagedShape {
    let mut stops = Vec::new();
    let mut seen = 0usize;
    let mut head = [None; STAGED_DIRECT_TILES];
    let mut words: Option<std::rc::Rc<StagedLocaleWords>> = None;
    for (id, kind) in keys {
        if seen < head.len() {
            head[seen] = Some((id, kind));
        }
        seen += 1;
        let words = words.get_or_insert_with(|| staged_locale_words(locale));
        push_staged_tile(&mut stops, id, kind, &**words);
    }
    if seen > 0 {
        let words = words.get_or_insert_with(|| staged_locale_words(locale));
        push_staged_tail(
            &mut stops,
            seen,
            head[0].map(|(_, kind)| kind),
            locale,
            sending,
            None,
            &**words,
        );
    }
    staged_shape(locale, stops.into(), seen, sending, head)
}

/// Push one tile's stops in painted order, the edit
/// surface and HD chip of an editable photo around
/// its remove badge, each id word shared from the
/// standing tile ids and each label word from the
/// standing locale words, so a moved or regained
/// tile formats and interns neither again.
fn push_staged_tile(
    stops: &mut Vec<StagedFocusStop>,
    id: u64,
    kind: StagedKind,
    words: &StagedLocaleWords,
) {
    // The editor and HD stops read the kind alone,
    // the `staged_photo_editable` rule on it, and
    // the label words stand beside the caller
    // whole, fetched once for the build.
    let editable = kind == StagedKind::Photo;
    if editable {
        stops.push(staged_stop(
            staged_tile_id(0, "staged-edit-", id),
            words.edit.clone(),
            MediaAction::EditStaged(id),
        ));
    }
    stops.push(staged_stop(
        staged_tile_id(1, "staged-remove-", id),
        words.remove.clone(),
        MediaAction::RemoveStaged(id),
    ));
    if editable {
        stops.push(staged_stop(
            staged_tile_id(2, "staged-hd-", id),
            words.hd.clone(),
            MediaAction::ToggleStagedHd(id),
        ));
    }
}

/// Push the tail stops in painted order: the
/// caption field, the view-once toggle when a
/// single photo or video stands, and Send while no
/// send stands. A tail rebuilt over the standing
/// tail shares each standing stop whole where its
/// word stands the same, the caption and view-once
/// words in the standing locale and the Send word
/// while the count it names stands, so the moved
/// tail interns no pair the standing tray already
/// names; a partial tail gaining the view-once
/// toggle or Send shares the literal id whole and
/// the standing locale or Send word whole where
/// its cache already names it, a plain Send
/// word no standing tail named sharing the
/// locale words' base word whole on the gain
/// that first names it and an album word
/// building once on its first gain and sharing
/// whole behind another album count while it
/// stands in its row, and a Send word the
/// count moved shares from that cache under
/// the shared id.
fn push_staged_tail(
    stops: &mut Vec<StagedFocusStop>,
    seen: usize,
    first_kind: Option<StagedKind>,
    locale: Locale,
    sending: bool,
    standing: Option<&StagedStandingTail>,
    words: &StagedLocaleWords,
) {
    match standing.and_then(|tail| tail.caption.as_ref()) {
        Some(stop) if stop.label == words.caption.text => {
            stops.push(stop.clone());
        }
        _ => stops.push(staged_stop(
            staged_caption_id(),
            words.caption.clone(),
            MediaAction::FocusField(FieldId::Caption),
        )),
    }
    if view_once_offered_for(seen, first_kind) {
        // The egui toggle's own accessible name, the
        // long wording; the short label is only the
        // painted row text. A partial tail gaining
        // the toggle shares the literal id and the
        // standing locale word whole.
        match standing.and_then(|tail| tail.view_once.as_ref()) {
            Some(stop) if stop.label == words.view_once.text => {
                stops.push(stop.clone());
            }
            _ => stops.push(staged_stop(
                staged_view_once_id(),
                words.view_once.clone(),
                MediaAction::ToggleStagedViewOnce,
            )),
        }
    }
    if !sending {
        let standing_send = standing.and_then(|tail| tail.send.as_ref());
        match standing_send {
            // The count the standing word names
            // stands: the stop shares whole, paint
            // forms included, and its word stands
            // remembered for a tail gaining Send
            // after this stop leaves.
            Some(stop)
                if staged_send_word_matches(&stop.label, seen, &words.send_base.text) =>
            {
                staged_remember_send_word(seen, locale, stop);
                stops.push(stop.clone());
            }
            // A partial tail gaining Send shares the
            // literal id and the standing Send word
            // the same way the view-once toggle
            // does, and a count the standing word
            // moved shares its word from the cache
            // under the shared id.
            _ => stops.push(staged_stop(
                standing_send
                    .map(|stop| StagedWord {
                        text: stop.id.clone(),
                        shared: stop.element_id.clone(),
                    })
                    .unwrap_or_else(staged_send_id),
                staged_send_word_with(seen, locale, Some(words)),
                MediaAction::SendStaged,
            )),
        }
    }
}

/// The standing tail stops in painted order, the
/// caption, the view-once toggle and Send, each
/// when it stands, found wherever they stand:
/// the tests read a rebuilt tail through it, the
/// paint naming its tail direct behind the tiles
/// or building it direct where the stops drifted,
/// with no scan either way.
#[cfg(test)]
fn staged_tail_stops(
    stops: &[StagedFocusStop],
) -> (
    Option<&StagedFocusStop>,
    Option<&StagedFocusStop>,
    Option<&StagedFocusStop>,
) {
    let mut caption = None;
    let mut view_once = None;
    let mut send = None;
    for stop in stops {
        match &stop.action {
            MediaAction::FocusField(FieldId::Caption) => caption = Some(stop),
            MediaAction::ToggleStagedViewOnce => view_once = Some(stop),
            MediaAction::SendStaged => send = Some(stop),
            _ => {}
        }
        if caption.is_some() && view_once.is_some() && send.is_some() {
            break;
        }
    }
    (caption, view_once, send)
}

/// The action Enter and Space dispatch on the tray stop
/// `id`, when that stop stands: the same action its
/// click fires. A disabled Sending control and an
/// unknown id answer nothing, so a key press behind a
/// standing send or a closed tray dispatches no send.
#[must_use]
pub fn staged_stop_action(
    items: &[StagedItem],
    locale: Locale,
    sending: bool,
    id: &str,
) -> Option<MediaAction> {
    staged_focus_stops(items, locale, sending)
        .iter()
        .find(|stop| &*stop.id == id)
        .map(|stop| stop.action.clone())
}

/// The tray stop action from the staging keys alone,
/// the activation resolve's form of
/// [`staged_focus_stops_by`]: no staged item clones
/// into a list for one key press.
#[must_use]
pub fn staged_stop_action_by<I>(
    keys: impl Fn() -> I,
    count: usize,
    locale: Locale,
    sending: bool,
    id: &str,
) -> Option<MediaAction>
where
    I: Iterator<Item = (u64, StagedKind)>,
{
    staged_focus_stops_by(keys, count, locale, sending)
        .iter()
        .find(|stop| &*stop.id == id)
        .map(|stop| stop.action.clone())
}

thread_local! {
    /// Stops the tray under construction painted, in
    /// order, while a probe collects them, beside
    /// the one-id index the other focus collections
    /// carry: a registration answers its one-id rule
    /// on the lengths and end samples beside the
    /// seats while the tray stands short, hashing
    /// nothing and carrying no table, off its id's
    /// hash in the lazily built inline table past
    /// that, and off
    /// the map past its line however long the tray
    /// stands, allocating no hash set under the
    /// line, cloning no id refcount into the index,
    /// and a hash hit reading the one standing id
    /// its seat names.
    /// Rendering is single-threaded per window; the
    /// collector stands only for the one render
    /// call. An admitted stop clones whole into the
    /// painted list beside the index, and both leave
    /// whole when the render returns.
    static STAGED_FOCUS_STOPS: std::cell::RefCell<
        Option<(Vec<StagedFocusStop>, crate::primitives::FocusIdIndex)>,
    > = const { std::cell::RefCell::new(None) };
}

/// Run one tray render collecting the focus stops it
/// paints, in painted order, deduplicated by id, so a
/// test can lock the painted order against
/// [`staged_focus_stops`] instead of a hand-built list.
pub fn collect_staged_focus_stops<R>(render: impl FnOnce() -> R) -> (R, Vec<StagedFocusStop>) {
    STAGED_FOCUS_STOPS.with(|cell| {
        *cell.borrow_mut() = Some((Vec::new(), crate::primitives::FocusIdIndex::new()))
    });
    let rendered = render();
    let stops = STAGED_FOCUS_STOPS.with(|cell| {
        cell.borrow_mut()
            .take()
            .map(|(painted, _)| painted)
            .unwrap_or_default()
    });
    (rendered, stops)
}

/// Record one painted tray stop under the collector,
/// when one stands: the paint calls this where the
/// control paints, so the collected order is the
/// painted order, never the registry list re-read.
/// A tile hands its standing stop whole, the one the
/// paint already resolved for its element id; the
/// caption, view-once and Send rows hand theirs
/// direct the same way, a row whose stop does not
/// stand (Send while a send stands) recording
/// nothing. A second registration under one id
/// keeps the first, answered off the one-id index
/// on its standing lengths and end samples while
/// the tray stands short and by hash past that,
/// with no table or
/// hash set allocating under a short tray and no
/// id refcount cloning into the index, and a blank
/// id never registers at all,
/// the registry rule the index carries whole: no
/// painted tray stop names one, its ids standing
/// literal or staged, so the qualification moves
/// no stop the tray paints.
fn register_staged_stop(stop: &StagedFocusStop) {
    STAGED_FOCUS_STOPS.with(|cell| {
        if let Some((painted, index)) = cell.borrow_mut().as_mut() {
            if index.admits_at(&stop.id, painted.len(), |seat| &*painted[seat].id) {
                painted.push(stop.clone());
            }
        }
    });
}

/// One keyboard focus stop on a modal picker, the
/// camera dialog, the emoji picker popover or the
/// gallery panel and its item menu and viewer: the
/// painted control's stable id, its accessible name,
/// and the action Enter and Space dispatch, the same
/// action its click fires. The shell collects these
/// while the surface paints and registers them in its
/// trapping group, dialog for a modal and the viewer,
/// menu for a popover and the gallery item menu, so
/// Tab cycles inside the standing surface, the
/// channels sheet pattern. The gallery menu, viewer
/// and viewer overflow stops collect apart from the
/// panel around them and park below, so the shell
/// traps Tab on the layer standing over the gallery
/// instead of walking the cells behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusStop {
    /// Stable control id, the element id it paints with,
    /// interned so a harvest replay registers the stop
    /// by sharing the allocation instead of cloning the
    /// string into the standing collection each frame.
    pub id: std::rc::Rc<str>,
    /// Accessible name, the control's own label,
    /// interned the same way.
    pub label: std::rc::Rc<str>,
    /// The click action, dispatched whole on activation.
    pub action: MediaAction,
}

thread_local! {
    static FOCUS_COLLECT: std::cell::RefCell<
        Option<(Option<String>, Vec<FocusStop>, crate::primitives::FocusIdIndex)>,
    > =
        const { std::cell::RefCell::new(None) };
    static GALLERY_MENU_FOCUS_STOPS: std::cell::RefCell<Vec<FocusStop>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static GALLERY_VIEWER_FOCUS_STOPS: std::cell::RefCell<Vec<FocusStop>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static GALLERY_VIEWER_OVERFLOW_FOCUS_STOPS: std::cell::RefCell<Vec<FocusStop>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Park the gallery item menu stops the last gallery
/// render painted, so the shell can trap Tab on the
/// menu standing over its panel. A render painting no
/// menu parks none, so no stale stop stands for a
/// menu already gone.
fn store_gallery_menu_focus_stops(stops: Vec<FocusStop>) {
    GALLERY_MENU_FOCUS_STOPS.with(|slot| *slot.borrow_mut() = stops);
}

/// Take the gallery item menu stops the last gallery
/// render parked, draining them so a later frame that
/// paints no menu reads none instead of the last
/// menu's rows.
pub fn take_gallery_menu_focus_stops() -> Vec<FocusStop> {
    GALLERY_MENU_FOCUS_STOPS.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

/// Park the gallery viewer stops the last gallery
/// render painted, the item menu rule for the viewer
/// standing over its panel.
fn store_gallery_viewer_focus_stops(stops: Vec<FocusStop>) {
    GALLERY_VIEWER_FOCUS_STOPS.with(|slot| *slot.borrow_mut() = stops);
}

/// Take the gallery viewer stops the last gallery
/// render parked, draining them the item menu way.
pub fn take_gallery_viewer_focus_stops() -> Vec<FocusStop> {
    GALLERY_VIEWER_FOCUS_STOPS.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

/// Park the viewer overflow sheet stops the last
/// viewer render painted, apart from the viewer stops
/// around them, so the shell traps Tab on the sheet
/// while it stands over the viewer and on the viewer
/// controls once it closes.
fn store_gallery_viewer_overflow_focus_stops(stops: Vec<FocusStop>) {
    GALLERY_VIEWER_OVERFLOW_FOCUS_STOPS.with(|slot| *slot.borrow_mut() = stops);
}

/// Take the viewer overflow stops the last viewer
/// render parked, draining them the item menu way.
pub fn take_gallery_viewer_overflow_focus_stops() -> Vec<FocusStop> {
    GALLERY_VIEWER_OVERFLOW_FOCUS_STOPS.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

/// Paint `render` while collecting the focus stops its
/// controls register, in painted order, with
/// `focused_stop` naming the shell's standing ring so
/// the focused control paints its ring. Outside a
/// collection registration is a no-op and no ring
/// paints, so the attach menu and screenshot paints
/// that stand outside the shell registry stay exact.
/// A nested collection (the gallery item menu or
/// viewer inside the panel render, the overflow sheet
/// inside the viewer) carries the ring in through
/// [`collecting_focused_stop`] and restores the outer
/// collection whole.
pub fn collect_focus_stops<R>(
    focused_stop: Option<&str>,
    render: impl FnOnce() -> R,
) -> (R, Vec<FocusStop>) {
    let previous = FOCUS_COLLECT.with(|slot| {
        slot.replace(Some((
            focused_stop.map(str::to_owned),
            Vec::new(),
            crate::primitives::FocusIdIndex::new(),
        )))
    });
    let painted = render();
    let stops = FOCUS_COLLECT.with(|slot| {
        let collected = slot.replace(previous);
        collected.map(|(_, stops, _)| stops).unwrap_or_default()
    });
    (painted, stops)
}

/// Register one painted control as a focus stop and
/// answer whether the shell ring stands on it, so the
/// caller paints the ring in the same breath. A second
/// registration under one id keeps the first, the
/// settings registry rule: one id, one stop, painted
/// order preserved.
fn register_focus_stop(id: &str, label: &str, action: MediaAction) -> bool {
    FOCUS_COLLECT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some((focused, stops, index)) = slot.as_mut() else {
            return false;
        };
        if index.admits_at(id, stops.len(), |seat| &*stops[seat].id) {
            // Intern only once the stop stands admitted,
            // so an overlay paint collecting nothing and
            // a duplicate id allocate nothing, and a
            // blank label shares the id allocation.
            let id: std::rc::Rc<str> = id.into();
            let label: std::rc::Rc<str> =
                if label.trim().is_empty() { id.clone() } else { label.into() };
            stops.push(FocusStop { id, label, action });
        }
        focused.as_deref() == Some(id)
    })
}

/// Register one stop whose id and label already stand
/// interned, a harvest replay's shape: the standing
/// collection shares the harvested allocations, so a
/// repaint clones no string however long the strip or
/// gallery list stands. A blank label names its id,
/// sharing that allocation, the registry rule whole.
fn register_interned_stop(
    id: std::rc::Rc<str>,
    label: std::rc::Rc<str>,
    action: MediaAction,
) -> bool {
    FOCUS_COLLECT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some((focused, stops, index)) = slot.as_mut() else {
            return false;
        };
        if index.admits_at(&id, stops.len(), |seat| &*stops[seat].id) {
            let label = if label.trim().is_empty() { id.clone() } else { label };
            stops.push(FocusStop { id: id.clone(), label, action });
        }
        focused.as_deref() == Some(&*id)
    })
}

/// Whether a focus collection stands open, so a modal
/// or popover body reveals its Tab landing only for
/// the shell registry, never for a screenshot paint.
fn focus_collection_active() -> bool {
    FOCUS_COLLECT.with(|slot| slot.borrow().is_some())
}

/// The shell ring the standing collection paints, for
/// a scroll body to reveal the row or cell it stands
/// on. `None` outside a collection or with no ring.
fn collecting_focused_stop() -> Option<String> {
    FOCUS_COLLECT.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|(focused, _, _)| focused.clone())
    })
}

/// The identity of the stop the shell ring stands
/// on in the standing collection, hashed whole over
/// its id, its name and its action, so the reveal
/// latch names the piece by the stop inside it: a
/// piece swapped under the same index (a query
/// reordering the rows, a post landing above the
/// ring) and another stop inside the same piece (a
/// reaction pill, a confirm button, a dialpad key)
/// each queue their reveal again. Zero while no
/// ring stands in the collection or its stop has
/// not registered yet, the index alone naming the
/// landing then.
fn collecting_focused_name() -> u64 {
    FOCUS_COLLECT.with(|slot| {
        let slot = slot.borrow();
        let Some((focused, stops, _)) = slot.as_ref() else {
            return 0;
        };
        let Some(focused) = focused.as_deref() else {
            return 0;
        };
        stops
            .iter()
            .find(|stop| &*stop.id == focused)
            .map_or(0, |stop| {
                crate::r#virtual::key_hash(&(
                    &*stop.id,
                    &*stop.label,
                    format!("{:?}", stop.action),
                ))
            })
    })
}

/// Build one virtualized gallery item inside a
/// ring-only collection naming the captured shell
/// ring, so the focused cell or row paints its ring
/// in the window paint. The stops it registers drop:
/// the standing collection already harvested every
/// item in painted order before the list closure was
/// built, off-screen items included.
fn collect_closure_ring<R>(focused_stop: Option<&str>, build: impl FnOnce() -> R) -> R {
    collect_focus_stops(focused_stop, build).0
}

/// The gallery cell label, the tile aria name whole:
/// the kind word, with the sender named past it when
/// the item carries one.
fn gallery_cell_label(item: &MediaItem, locale: Locale) -> String {
    if item.sender.is_empty() {
        item.kind.label(locale).to_string()
    } else {
        i18n::tf(
            "gallery.kind_from",
            locale,
            &[("kind", item.kind.label(locale)), ("sender", &item.sender)],
        )
    }
}

/// Register one gallery grid cell as a focus stop and
/// answer whether the ring stands on it. The action
/// is the tap action whole: open the item, or toggle
/// the pick while selecting. The standing paint and
/// the virtual harvest register through here, so a
/// cell stop reads the same at any count.
fn register_gallery_cell_stop(
    index: usize,
    item: &MediaItem,
    locale: Locale,
    selecting: bool,
) -> bool {
    let action = if selecting {
        MediaAction::ToggleSelect(item.id)
    } else {
        MediaAction::OpenItem(item.id)
    };
    register_focus_stop(
        &format!("media-cell-{index}"),
        &gallery_cell_label(item, locale),
        action,
    )
}

/// One gallery row's icon, title and subtitle, the
/// row paint and its focus stop reading the one
/// derivation so the announced name never drifts
/// from the painted title.
fn gallery_row_heading(
    state: &GalleryState,
    item: &MediaItem,
    locale: Locale,
) -> (Icon, String, String) {
    match &item.kind {
        _ if state.tab == GalleryTab::Links && item.link_payload().is_some() => {
            let (url, title) = item.link_payload().expect("checked above");
            (Icon::Link, link_row_title(url, title).to_string(), url.to_string())
        }
        MediaKind::Document { name, size_bytes, page_count } => {
            let mut parts: Vec<String> = Vec::new();
            if let Some(size) = size_bytes {
                parts.push(format_bytes(*size));
            }
            if let Some(pages) = page_count {
                parts.push(i18n::plural(
                    "message.page_one",
                    "message.pages",
                    u64::from(*pages),
                    locale,
                ));
            }
            let shown = if name.is_empty() {
                i18n::t("message.document", locale).to_string()
            } else {
                name.clone()
            };
            (Icon::Document, shown, parts.join(" \u{b7} "))
        }
        MediaKind::Link { url, title } => {
            (Icon::Link, link_row_title(url, title).to_string(), url.clone())
        }
        kind => (Icon::Image, kind.label(locale).to_string(), item.caption.clone()),
    }
}

/// Register one gallery document or link row as a
/// focus stop and answer whether the ring stands on
/// it, the cell stop's row twin. The trailing menu
/// control registers no stop of its own: the Menu
/// key and Shift+F10 on the row stop open the same
/// item menu its tap opens.
fn register_gallery_row_stop(
    index: usize,
    state: &GalleryState,
    item: &MediaItem,
    locale: Locale,
) -> bool {
    let (_, title, _) = gallery_row_heading(state, item, locale);
    let action = if state.selecting {
        MediaAction::ToggleSelect(item.id)
    } else {
        MediaAction::OpenItem(item.id)
    };
    register_focus_stop(&format!("media-row-{index}"), &title, action)
}

/// Register one gallery tab as a focus stop and
/// answer whether the ring stands on it, ahead of
/// the item stops in painted order. The label is
/// the painted tab text whole, count included, and
/// the action is the tap action: select the tab.
fn register_gallery_tab_stop(
    index: usize,
    tab: GalleryTab,
    count: usize,
    locale: Locale,
) -> bool {
    register_focus_stop(
        &format!("media-gallery-tab-{index}"),
        &format!("{} ({})", tab.label(locale), count),
        MediaAction::SelectTab(tab),
    )
}

/// Register one gallery item menu row as a focus stop
/// and answer whether the ring stands on it. The
/// action is the row pick whole, the same action its
/// click fires, and the label is the row's own words.
fn register_item_menu_stop(
    index: usize,
    item: &MediaItem,
    action: ItemAction,
    locale: Locale,
) -> bool {
    register_focus_stop(
        &format!("media-item-menu-row-{index}"),
        action.label(item.starred, locale),
        MediaAction::Item { id: item.id, action },
    )
}

/// Register one viewer overflow sheet row as a focus
/// stop and answer whether the ring stands on it, the
/// item menu row's viewer twin.
fn register_viewer_overflow_stop(
    index: usize,
    item: &MediaItem,
    action: ViewerOverflow,
    locale: Locale,
) -> bool {
    register_focus_stop(
        &format!("media-viewer-overflow-row-{index}"),
        action.label(locale),
        MediaAction::ViewerOverflow { id: item.id, action },
    )
}

/// Register one viewer thumbnail strip cell as a
/// focus stop and answer whether the ring stands on
/// it. The index is the item's place in the whole
/// strip, not in the painted window, so the ring
/// stays on the item it jumped to when the window
/// moves; the label is the gallery cell label whole.
fn register_viewer_strip_stop(index: usize, entry: &MediaItem, locale: Locale) -> bool {
    register_focus_stop(
        &format!("media-viewer-strip-{index}"),
        &gallery_cell_label(entry, locale),
        MediaAction::ViewerJump(entry.id),
    )
}

/// Register every viewer thumbnail strip cell as a
/// focus stop in strip order, the cells outside the
/// painted window included, so Tab walks the whole
/// strip the arrows step and a landing outside the
/// window reveals it through
/// [`viewer_strip_reveal_window`]. Registration is
/// data only, no off-window cell element builds, and
/// the harvest cache replays the standing strip's
/// stops so a repaint derives no label again: the
/// key answers through its identity and cheap legs
/// first in one walk (see
/// [`gallery_strip_harvest_matches`]), the owned key
/// builds only on a miss, and the replay registers
/// the whole strip in one registry borrow. Outside
/// a collection nothing registers, so a screenshot
/// paint derives no off-window label either.
fn register_viewer_strip_stops(strip: &[&MediaItem], locale: Locale) {
    if !focus_collection_active() {
        return;
    }
    let cached = VIEWER_STRIP_HARVEST.with(|slot| {
        let slot = slot.borrow();
        match &*slot {
            Some((key, stops)) if gallery_strip_harvest_matches(key, locale, strip) => {
                Some(stops.clone())
            }
            _ => None,
        }
    });
    let stops = match cached {
        Some(stops) => stops,
        None => {
            // A miss harvests inside nested collections
            // and replays, so the standing collection
            // sees the same sequence either way, the
            // gallery harvest's rule.
            let mut harvested = Vec::with_capacity(strip.len());
            for (index, entry) in strip.iter().enumerate() {
                let (_, item_stops) = collect_focus_stops(None, || {
                    let _ = register_viewer_strip_stop(index, entry, locale);
                });
                harvested.extend(item_stops);
            }
            let stops: std::rc::Rc<[FocusStop]> = harvested.into();
            VIEWER_STRIP_HARVEST.with(|slot| {
                *slot.borrow_mut() =
                    Some((gallery_strip_harvest_key(locale, strip), stops.clone()));
            });
            stops
        }
    };
    replay_viewer_strip_stops(&stops);
}

/// Replay the harvested strip stops into the standing
/// collection in one registry borrow, reserving the
/// strip's room once instead of borrowing and
/// growing per cell. The one registry rule stands
/// whole: a stop id already registered keeps its
/// first stop, and a blank label names its id. A
/// strip stop's jump is rebuilt from the identity it
/// already carries, never cloned.
fn replay_viewer_strip_stops(stops: &[FocusStop]) {
    FOCUS_COLLECT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some((_, standing, index)) = slot.as_mut() else {
            return;
        };
        standing.reserve(stops.len());
        for stop in stops {
            let admits =
                index.admits_at(&stop.id, standing.len(), |seat| &*standing[seat].id);
            if admits {
                let label =
                    if stop.label.trim().is_empty() { stop.id.clone() } else { stop.label.clone() };
                let action = match &stop.action {
                    MediaAction::ViewerJump(id) => MediaAction::ViewerJump(*id),
                    _ => stop.action.clone(),
                };
                standing.push(FocusStop { id: stop.id.clone(), label, action });
            }
        }
    });
}

/// Register the viewer stage itself as a focus stop
/// and answer whether the ring stands on it: the
/// stage click's chrome toggle, named for the way it
/// flips, so hiding the chrome by keyboard lands on
/// the same door that shows it again. The label is
/// the stop's and the stage node's one derivation.
fn register_viewer_stage_stop(chrome: bool, locale: Locale) -> (bool, &'static str) {
    let label = i18n::t(
        if chrome { "viewer.hide_controls" } else { "viewer.show_controls" },
        locale,
    );
    let focused =
        register_focus_stop("media-viewer-stage", label, MediaAction::ViewerToggleChrome);
    (focused, label)
}

/// Register one viewer stage arrow as a focus stop
/// and answer whether the ring stands on it, with
/// its label: the arrow click whole, stepping the
/// strip the way Left and Right already do. An arrow
/// paints only while its step stands, so no stop
/// ever names a step the walk cannot take.
fn register_viewer_arrow_stop(previous: bool, locale: Locale) -> (bool, &'static str) {
    let (id, label, action) = if previous {
        (
            "media-viewer-previous",
            i18n::t("viewer.previous", locale),
            MediaAction::ViewerPrevious,
        )
    } else {
        ("media-viewer-next", i18n::t("viewer.next", locale), MediaAction::ViewerNext)
    };
    (register_focus_stop(id, label, action), label)
}

/// Register the poster play disc as a focus stop and
/// answer whether the ring stands on it, with its
/// label: the disc click whole, fetching or retrying
/// the shown video, named by the transport play
/// toggle's own derivation.
fn register_viewer_play_stop(locale: Locale) -> (bool, String) {
    let label = crate::video_stage::play_label(false, locale);
    let focused =
        register_focus_stop("media-viewer-play-disc", &label, MediaAction::ViewerTogglePlay);
    (focused, label)
}

/// Register one transport control as a viewer focus
/// stop and answer whether the ring stands on it:
/// the bar's painted id and accessible name whole,
/// the gesture its click fires, the seek carrying
/// the standing position the bar registered.
fn register_viewer_transport_stop(
    id: &str,
    label: &str,
    action: crate::video_stage::TransportAction,
) -> bool {
    register_focus_stop(id, label, MediaAction::ViewerTransport(action))
}

/// Register the note line beside the transport as a
/// viewer focus stop and answer whether the ring
/// stands on it: the line's painted id, the note
/// itself as its accessible name, and the claim its
/// click fires, so Enter and Space land on the words
/// without toggling the chrome or stepping the strip
/// behind them. Painted order is the caller's: after
/// the transport it stands under, or alone where a
/// failed GIF states its line instead of a transport.
fn register_viewer_audio_note_stop(note: &str) -> bool {
    register_focus_stop("video-audio-note", note, MediaAction::ViewerAudioNote)
}

/// Register the caption line under the stage as a
/// viewer focus stop and answer whether the ring
/// stands on it: the line's painted id, the caption
/// itself trimmed as its accessible name, and the
/// claim its click fires, so Enter and Space land
/// on the words without toggling the chrome or
/// stepping the strip behind them, the note line's
/// rule. The caller gates a caption with words and
/// the chrome standing, so no stop ever names a
/// blank line or one the hidden chrome unpainted.
fn register_viewer_caption_stop(caption: &str) -> bool {
    register_focus_stop("media-viewer-caption", caption.trim(), MediaAction::ViewerCaption)
}

/// Register the looping GIF's badge as a viewer
/// focus stop and answer whether the ring stands
/// on it, with its label: the badge's painted id,
/// the GIF word it paints as its accessible name,
/// and the claim its click fires, so Enter and
/// Space land on the badge without toggling the
/// chrome behind it, the note line's rule. The
/// badge stands with the chrome hidden beside its
/// stage, so hiding the chrome parks no ring on it.
fn register_viewer_gif_badge_stop(locale: Locale) -> (bool, &'static str) {
    let label = i18n::t("message.gif", locale);
    let focused =
        register_focus_stop("media-viewer-gif-badge", label, MediaAction::ViewerGifBadge);
    (focused, label)
}

/// The gallery harvest cache key: every input a
/// harvested gallery stop reads, one variant per list
/// shape, in painted order. A cell stop reads its
/// position (the order here), the item id and the
/// selecting flag (its action), and the cell label
/// (the kind and the sender under the locale). A row
/// stop reads the same action legs and the row heading
/// title: the Links tab gate, whether a link payload
/// stands and its url and title, the document name,
/// and the kind under the locale. Paint-only legs
/// (thumbnails, captions, dates, load state, sizes,
/// durations) never invalidate. The key stands whole
/// and compares whole, never hashed, so a hit replays
/// exactly the stops the standing items would
/// register. Each shape answers the standing key
/// through a borrowed match, cheap legs first, and
/// builds its owned key only on a miss, inside a
/// collection, so a repaint clones no string and a
/// short list or an overlay paint clones nothing.
#[derive(Debug, Clone, PartialEq)]
enum GalleryHarvestKey {
    Cells {
        locale: Locale,
        selecting: bool,
        items: Vec<GalleryHarvestItem>,
    },
    Rows {
        locale: Locale,
        selecting: bool,
        links_tab: bool,
        items: Vec<GalleryHarvestItem>,
    },
}

/// The viewer strip harvest cache key: every input a
/// strip stop reads, in strip order, the position
/// being the order here: the locale, and per cell the
/// item identity its jump carries, the kind and the
/// sender its label reads. The sender stands interned,
/// one allocation per distinct sender however many
/// cells name it, so a miss clones a standing chat's
/// sender once instead of once per cell and the key
/// walk compares repeated senders against the one hot
/// allocation. The key stands whole and compares
/// whole, the match never hashing a sender, and
/// builds only on a miss
/// inside a collection, so a repaint clones no string.
#[derive(Debug, Clone, PartialEq)]
struct StripHarvestKey {
    locale: Locale,
    items: Vec<StripHarvestItem>,
}

/// One strip cell as its harvest key reads it: the
/// identity and kind scalars and the interned sender,
/// no row legs standing empty beside them.
#[derive(Debug, Clone, PartialEq)]
struct StripHarvestItem {
    id: u64,
    kind: u8,
    sender: std::rc::Rc<str>,
}

/// One gallery item as the harvest cache keys read it.
/// A cell key fills the sender leg and leaves
/// the row legs empty; a row key fills the name and
/// link legs and leaves the sender empty, so each
/// shape clones only the strings its stops read.
#[derive(Debug, Clone, PartialEq)]
struct GalleryHarvestItem {
    id: u64,
    kind: u8,
    sender: String,
    name: String,
    url: String,
    title: String,
    has_payload: bool,
}

/// One harvest cache slot: a shape's key and its
/// stops, one entry bounding it.
type GalleryHarvestSlot = std::thread::LocalKey<
    std::cell::RefCell<Option<(GalleryHarvestKey, std::rc::Rc<[(FocusStop, usize)]>)>>,
>;

thread_local! {
    /// The last gallery list harvest: one list shape's
    /// key and its stops, so a frame that repaints the
    /// standing list (scroll, hover, ring move) replays
    /// the stops instead of deriving every item label
    /// again beside the window paint. One entry bounds
    /// it; another shape or a moved key leg evicts and
    /// rebuilds once.
    static GALLERY_HARVEST: std::cell::RefCell<
        Option<(GalleryHarvestKey, std::rc::Rc<[(FocusStop, usize)]>)>,
    > = const { std::cell::RefCell::new(None) };
    /// The last viewer strip harvest, apart from the
    /// list harvest the viewer paints over, so the two
    /// standing harvests never evict each other frame
    /// after frame. One entry bounds it the same way.
    static VIEWER_STRIP_HARVEST: std::cell::RefCell<
        Option<(StripHarvestKey, std::rc::Rc<[FocusStop]>)>,
    > = const { std::cell::RefCell::new(None) };
}

/// The kind leg a harvest key compares: which kind
/// stands, never its payload, the label reading the
/// discriminant alone on every shape.
fn gallery_kind_tag(kind: &MediaKind) -> u8 {
    match kind {
        MediaKind::Photo => 0,
        MediaKind::Video { .. } => 1,
        MediaKind::Gif { .. } => 2,
        MediaKind::Sticker => 3,
        MediaKind::Document { .. } => 4,
        MediaKind::Link { .. } => 5,
        MediaKind::Carousel => 6,
    }
}

/// The link legs a row heading reads: whether a link
/// payload stands, and the url and title the heading
/// title derives from, the kind's own pair on a link
/// row (whose heading reads it even view-once, when
/// no payload stands) and the payload pair elsewhere.
fn gallery_row_link_legs(item: &MediaItem) -> (bool, &str, &str) {
    let payload = item.link_payload();
    match &item.kind {
        MediaKind::Link { url, title } => (payload.is_some(), url, title),
        _ => match payload {
            Some((url, title)) => (true, url, title),
            None => (false, "", ""),
        },
    }
}

/// The link legs the harvest key stands on: the
/// heading reads the payload pair only on the Links
/// tab and the kind pair only on a link row, so a
/// payload landing on a document row off the Links
/// tab never invalidates the standing stops.
fn gallery_row_key_legs(item: &MediaItem, links_tab: bool) -> (bool, &str, &str) {
    if links_tab || matches!(item.kind, MediaKind::Link { .. }) {
        gallery_row_link_legs(item)
    } else {
        (false, "", "")
    }
}

/// The document name leg a row heading reads, empty
/// on every other kind and under a Links tab payload,
/// whose title stands instead of the name.
fn gallery_row_name(item: &MediaItem, links_tab: bool) -> &str {
    if links_tab && item.link_payload().is_some() {
        return "";
    }
    match &item.kind {
        MediaKind::Document { name, .. } => name,
        _ => "",
    }
}

/// The sender-leg items a cell key stands on: the id
/// and kind scalars and the sender the cell label
/// reads, the row legs empty.
fn gallery_sender_harvest_items(visible: &[&MediaItem]) -> Vec<GalleryHarvestItem> {
    visible
        .iter()
        .map(|item| GalleryHarvestItem {
            id: item.id.0,
            kind: gallery_kind_tag(&item.kind),
            sender: item.sender.clone(),
            name: String::new(),
            url: String::new(),
            title: String::new(),
            has_payload: false,
        })
        .collect()
}

fn gallery_cells_harvest_key(
    locale: Locale,
    selecting: bool,
    visible: &[&MediaItem],
) -> GalleryHarvestKey {
    GalleryHarvestKey::Cells {
        locale,
        selecting,
        items: gallery_sender_harvest_items(visible),
    }
}

fn gallery_strip_harvest_key(locale: Locale, strip: &[&MediaItem]) -> StripHarvestKey {
    let mut senders: std::collections::HashMap<&str, std::rc::Rc<str>> =
        std::collections::HashMap::new();
    StripHarvestKey {
        locale,
        items: strip
            .iter()
            .map(|item| {
                let sender = item.sender.as_str();
                StripHarvestItem {
                    id: item.id.0,
                    kind: gallery_kind_tag(&item.kind),
                    sender: senders
                        .entry(sender)
                        .or_insert_with(|| std::rc::Rc::from(sender))
                        .clone(),
                }
            })
            .collect(),
    }
}

fn gallery_rows_harvest_key(
    locale: Locale,
    selecting: bool,
    links_tab: bool,
    visible: &[&MediaItem],
) -> GalleryHarvestKey {
    GalleryHarvestKey::Rows {
        locale,
        selecting,
        links_tab,
        items: visible
            .iter()
            .map(|item| {
                let (has_payload, url, title) = gallery_row_key_legs(item, links_tab);
                GalleryHarvestItem {
                    id: item.id.0,
                    kind: gallery_kind_tag(&item.kind),
                    sender: String::new(),
                    name: gallery_row_name(item, links_tab).to_owned(),
                    url: url.to_owned(),
                    title: title.to_owned(),
                    has_payload,
                }
            })
            .collect(),
    }
}

/// Whether the sender-leg items a cell key stands on
/// still answer the standing items, cheap
/// legs first, whole list: length, the scalar legs
/// and the sender lengths answer before any sender
/// content compares, so a moved id or kind misses
/// without walking a name. The sender pass then
/// compares whole, never hashed.
fn gallery_sender_harvest_matches(items: &[GalleryHarvestItem], visible: &[&MediaItem]) -> bool {
    items.len() == visible.len()
        && items.iter().zip(visible.iter()).all(|(cached, item)| {
            cached.id == item.id.0
                && cached.kind == gallery_kind_tag(&item.kind)
                && cached.sender.len() == item.sender.len()
        })
        && items
            .iter()
            .zip(visible.iter())
            .all(|(cached, item)| cached.sender == item.sender)
}

fn gallery_cells_harvest_matches(
    key: &GalleryHarvestKey,
    locale: Locale,
    selecting: bool,
    visible: &[&MediaItem],
) -> bool {
    let GalleryHarvestKey::Cells { locale: key_locale, selecting: key_selecting, items } = key
    else {
        return false;
    };
    *key_locale == locale
        && *key_selecting == selecting
        && gallery_sender_harvest_matches(items, visible)
}

/// Whether the strip key still answers the standing
/// strip, identity and cheap legs first in one walk:
/// the locale, the length and the tail cell's identity
/// answer before the walk, so a scope switch or a
/// strip growing or shrinking at its tail misses
/// without comparing a sender, and each cell then
/// answers its identity, kind and sender length
/// before its sender content, so a repaint walks the
/// key once instead of a cheap pass and a sender pass
/// over it. The sender content still compares whole,
/// never hashed: the caller rebuilds the strip and
/// its items each frame, so no snapshot identity
/// stands to answer for a sender renamed under a
/// standing identity, and that rename still misses.
fn gallery_strip_harvest_matches(
    key: &StripHarvestKey,
    locale: Locale,
    strip: &[&MediaItem],
) -> bool {
    if key.locale != locale || key.items.len() != strip.len() {
        return false;
    }
    if let (Some(cached), Some(item)) = (key.items.last(), strip.last()) {
        if cached.id != item.id.0
            || cached.kind != gallery_kind_tag(&item.kind)
            || cached.sender.len() != item.sender.len()
        {
            return false;
        }
    }
    key.items.iter().zip(strip.iter()).all(|(cached, item)| {
        cached.id == item.id.0
            && cached.kind == gallery_kind_tag(&item.kind)
            && cached.sender.len() == item.sender.len()
            && &*cached.sender == item.sender.as_str()
    })
}

fn gallery_rows_harvest_matches(
    key: &GalleryHarvestKey,
    locale: Locale,
    selecting: bool,
    links_tab: bool,
    visible: &[&MediaItem],
) -> bool {
    let GalleryHarvestKey::Rows {
        locale: key_locale,
        selecting: key_selecting,
        links_tab: key_links_tab,
        items,
    } = key
    else {
        return false;
    };
    // Cheap legs first, whole list, the cell match's
    // shape over the row legs: locale, selecting, the
    // Links tab gate, length, the scalar legs and the
    // string lengths before any string content.
    *key_locale == locale
        && *key_selecting == selecting
        && *key_links_tab == links_tab
        && items.len() == visible.len()
        && items.iter().zip(visible.iter()).all(|(cached, item)| {
            let (has_payload, url, title) = gallery_row_key_legs(item, links_tab);
            cached.id == item.id.0
                && cached.kind == gallery_kind_tag(&item.kind)
                && cached.has_payload == has_payload
                && cached.name.len() == gallery_row_name(item, links_tab).len()
                && cached.url.len() == url.len()
                && cached.title.len() == title.len()
        })
        && items.iter().zip(visible.iter()).all(|(cached, item)| {
            let (_, url, title) = gallery_row_key_legs(item, links_tab);
            cached.name == gallery_row_name(item, links_tab)
                && cached.url == url
                && cached.title == title
        })
}

/// Harvest one gallery shape's stops into the
/// standing collection through its cache `slot`,
/// building each of the `items` items through `build`
/// only when the cache key moved. `matches` answers
/// the standing key against the borrowed item legs,
/// cheap legs first, so a repaint builds no owned key
/// and clones no string; `key` builds the owned key
/// only on a miss.
/// A miss harvests inside a nested collection and
/// replays, so the standing collection sees the same
/// sequence either way: the replay registers through
/// the one registry rule, and a stop the chrome
/// already registered keeps its first place exactly
/// as a direct harvest would leave it. Each stop
/// carries its item index, so the caller reveals the
/// item a Tab landing rings however far off-screen it
/// stands.
fn harvest_gallery_stops(
    cache: &'static GalleryHarvestSlot,
    matches: impl Fn(&GalleryHarvestKey) -> bool,
    key: impl FnOnce() -> GalleryHarvestKey,
    items: usize,
    build: impl FnMut(usize),
) -> std::rc::Rc<[(FocusStop, usize)]> {
    let cached = cache.with(|slot| {
        let slot = slot.borrow();
        match &*slot {
            Some((standing, stops)) if matches(standing) => Some(stops.clone()),
            _ => None,
        }
    });
    let stops = match cached {
        Some(stops) => stops,
        None => {
            let mut build = build;
            let mut harvested = Vec::new();
            for index in 0..items {
                let (_, item_stops) = collect_focus_stops(None, || build(index));
                harvested.extend(item_stops.into_iter().map(|stop| (stop, index)));
            }
            let stops: std::rc::Rc<[(FocusStop, usize)]> = harvested.into();
            cache.with(|slot| {
                *slot.borrow_mut() = Some((key(), stops.clone()));
            });
            stops
        }
    };
    for (stop, _) in stops.iter() {
        register_interned_stop(stop.id.clone(), stop.label.clone(), stop.action.clone());
    }
    stops
}

/// Whether the view-once toggle may show: a single staged
/// photo or video, never a document and never an album, the
/// egui staging rule.
#[must_use]
pub fn view_once_offered(items: &[StagedItem]) -> bool {
    view_once_offered_for(items.len(), items.first().map(|item| item.kind))
}

/// The view-once rule on the count and first kind
/// alone, for a caller whose items stand inside a
/// wider entry and who would otherwise clone every
/// staged item to answer it.
#[must_use]
pub fn view_once_offered_for(count: usize, kind: Option<StagedKind>) -> bool {
    count == 1 && matches!(kind, Some(StagedKind::Photo | StagedKind::Video))
}

/// Whether a staged send may carry view-once at all:
/// exactly the offered case, one photo or video. A flag
/// armed while a single photo stood and then joined by
/// more files, or standing on a GIF, document or audio
/// file, must not reach the wire, the egui send gate
/// (`single && kind != Document`, narrowed to the kinds
/// the toggle offers).
#[must_use]
pub fn staged_view_once_sent(items: &[StagedItem]) -> bool {
    view_once_offered(items) && items[0].view_once
}

/// The reorder an Alt+arrow press asks for on the tray
/// stop `stop`: the staged id under the ring and the
/// index it moves to, when the stop names a tile
/// control (edit, remove or HD, whose ids carry the
/// staging id) and the move stays inside the album.
/// Caption, view-once and Send stops reorder nothing,
/// and a tile at the album edge answers `None`, so the
/// press falls through instead of wrapping.
#[must_use]
pub fn staged_reorder_target(
    items: &[StagedItem],
    stop: &str,
    delta: isize,
) -> Option<(u64, usize)> {
    staged_reorder_target_by(items.iter().map(|item| item.id), items.len(), stop, delta)
}

/// The reorder target from the staging ids alone,
/// for a caller whose items stand inside a wider
/// entry: no staged item clones for one Alt+arrow.
#[must_use]
pub fn staged_reorder_target_by(
    mut ids: impl Iterator<Item = u64>,
    count: usize,
    stop: &str,
    delta: isize,
) -> Option<(u64, usize)> {
    let id: u64 = ["staged-edit-", "staged-remove-", "staged-hd-"]
        .iter()
        .find_map(|prefix| stop.strip_prefix(prefix))?
        .parse()
        .ok()?;
    let at = ids.position(|standing| standing == id)?;
    let to = at.checked_add_signed(delta)?;
    (to < count).then_some((id, to))
}

// ----------------------------------------------------------------
// Emoji, sticker and GIF picker state
// ----------------------------------------------------------------

/// One picker tab. The GIF tab is local only: GIFs already on
/// this device, no GIPHY and no remote search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PickerTab {
    /// Emoji grid.
    #[default]
    Emoji,
    /// Sticker packs, favorites and recents.
    Stickers,
    /// Local GIFs.
    Gifs,
}

impl PickerTab {
    /// All tabs in display order.
    pub const ALL: [Self; 3] = [Self::Emoji, Self::Stickers, Self::Gifs];

    /// Tab label.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Emoji => "emoji.tab",
                Self::Stickers => "picker.tab_stickers",
                Self::Gifs => "picker.tab_gifs",
            },
            locale,
        )
    }

    /// Search placeholder per tab.
    #[must_use]
    pub fn search_hint(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Emoji => "emoji.search_hint",
                Self::Stickers => "pickers.search_hint",
                Self::Gifs => "picker.search_gifs",
            },
            locale,
        )
    }
}

/// Emoji categories, the egui picker's set, recents first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EmojiCategory {
    /// Recently used.
    #[default]
    Recent,
    /// Smileys & People.
    SmileysPeople,
    /// Animals & Nature.
    AnimalsNature,
    /// Food & Drink.
    FoodDrink,
    /// Activity.
    Activity,
    /// Travel & Places.
    TravelPlaces,
    /// Objects.
    Objects,
    /// Symbols.
    Symbols,
    /// Flags.
    Flags,
}

impl EmojiCategory {
    /// All categories in display order.
    pub const ALL: [Self; 9] = [
        Self::Recent,
        Self::SmileysPeople,
        Self::AnimalsNature,
        Self::FoodDrink,
        Self::Activity,
        Self::TravelPlaces,
        Self::Objects,
        Self::Symbols,
        Self::Flags,
    ];

    /// Category label, the egui picker strings.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Recent => "emoji.recent",
                Self::SmileysPeople => "emoji.smileys_people",
                Self::AnimalsNature => "emoji.animals",
                Self::FoodDrink => "emoji.food",
                Self::Activity => "emoji.activity",
                Self::TravelPlaces => "emoji.travel",
                Self::Objects => "emoji.objects",
                Self::Symbols => "emoji.symbols",
                Self::Flags => "emoji.flags",
            },
            locale,
        )
    }

    /// Category mark for the selector row, the native
    /// category vocabulary as vector icons: clock, smiley,
    /// paw, food, ball, car, bulb, symbols and flag.
    #[must_use]
    pub const fn icon(self) -> Icon {
        match self {
            Self::Recent => Icon::History,
            Self::SmileysPeople => Icon::Smile,
            Self::AnimalsNature => Icon::Pets,
            Self::FoodDrink => Icon::Fastfood,
            Self::Activity => Icon::SportsSoccer,
            Self::TravelPlaces => Icon::DirectionsCar,
            Self::Objects => Icon::Lightbulb,
            Self::Symbols => Icon::EmojiSymbols,
            Self::Flags => Icon::Flag,
        }
    }
}

/// Skin tone modifier applied to emoji that take one. The
/// caller appends [`SkinTone::modifier`] when inserting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SkinTone {
    /// No modifier, the default yellow.
    #[default]
    Default,
    /// Light.
    Light,
    /// Medium-light.
    MediumLight,
    /// Medium.
    Medium,
    /// Medium-dark.
    MediumDark,
    /// Dark.
    Dark,
}

impl SkinTone {
    /// All tones in selector order.
    pub const ALL: [Self; 6] =
        [Self::Default, Self::Light, Self::MediumLight, Self::Medium, Self::MediumDark, Self::Dark];

    /// The Unicode modifier, empty for the default.
    #[must_use]
    pub const fn modifier(self) -> &'static str {
        match self {
            Self::Default => "",
            Self::Light => "\u{1f3fb}",
            Self::MediumLight => "\u{1f3fc}",
            Self::Medium => "\u{1f3fd}",
            Self::MediumDark => "\u{1f3fe}",
            Self::Dark => "\u{1f3ff}",
        }
    }

    /// Selector label.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Default => "emoji.skin_tone_default",
                Self::Light => "emoji.skin_tone_light",
                Self::MediumLight => "emoji.skin_tone_medium_light",
                Self::Medium => "emoji.skin_tone_medium",
                Self::MediumDark => "emoji.skin_tone_medium_dark",
                Self::Dark => "emoji.skin_tone_dark",
            },
            locale,
        )
    }
}

/// The emoji the egui picker lets take a skin tone.
/// Ineligible emoji and the default tone stand
/// unchanged; an eligible one drops its variation
/// selector and takes the modifier after its base.
const SKIN_TONE_ELIGIBLE: &[&str] = &[
    "\u{270b}",
    "\u{1f44d}",
    "\u{1f44e}",
    "\u{1f44c}",
    "\u{270c}\u{fe0f}",
    "\u{1f91e}",
    "\u{1f91f}",
    "\u{1f918}",
    "\u{1f44f}",
    "\u{1f64c}",
    "\u{1f64f}",
    "\u{1f91d}",
    "\u{1f4aa}",
    "\u{1f44b}",
    "\u{1f919}",
    "\u{1f476}",
    "\u{1f9d1}",
    "\u{1f6b4}",
    "\u{1f9d8}",
];

/// One emoji as the picker shows and inserts it under
/// `tone`, the egui `apply_skin_tone`. The tone row
/// used to repaint its own selector and change nothing
/// the pick inserted.
#[must_use]
pub fn apply_skin_tone(emoji: &str, tone: SkinTone) -> String {
    if tone == SkinTone::Default || !SKIN_TONE_ELIGIBLE.contains(&emoji) {
        return emoji.to_owned();
    }
    let base = emoji.strip_suffix('\u{fe0f}').unwrap_or(emoji);
    format!("{base}{}", tone.modifier())
}

/// The full emoji catalog, the egui picker's table whole:
/// every category in picker order with its lowercase search
/// keywords (English and Indonesian, the egui set). The
/// shell used to offer a standing 24 glyphs all filed under
/// Smileys & People and all marked recent, so seven
/// categories painted their empty state and Recent was
/// invented; this table is the parity source.
const EMOJI_CATALOG: &[(EmojiCategory, &str, &str)] = &[
    (EmojiCategory::SmileysPeople, "😀", "grin happy senyum"),
    (EmojiCategory::SmileysPeople, "😃", "smile happy"),
    (EmojiCategory::SmileysPeople, "😄", "laugh happy smile"),
    (EmojiCategory::SmileysPeople, "😁", "beam grin"),
    (EmojiCategory::SmileysPeople, "😆", "lol laugh haha"),
    (EmojiCategory::SmileysPeople, "😅", "sweat laugh"),
    (EmojiCategory::SmileysPeople, "🤣", "rofl laugh"),
    (EmojiCategory::SmileysPeople, "😂", "joy tears laugh"),
    (EmojiCategory::SmileysPeople, "🙂", "slight smile"),
    (EmojiCategory::SmileysPeople, "😉", "wink"),
    (EmojiCategory::SmileysPeople, "😊", "blush smile"),
    (EmojiCategory::SmileysPeople, "😇", "angel innocent halo"),
    (EmojiCategory::SmileysPeople, "🥰", "love hearts"),
    (EmojiCategory::SmileysPeople, "😍", "heart eyes love"),
    (EmojiCategory::SmileysPeople, "😘", "kiss"),
    (EmojiCategory::SmileysPeople, "😗", "kissing"),
    (EmojiCategory::SmileysPeople, "😎", "cool sunglasses"),
    (EmojiCategory::SmileysPeople, "🤩", "starstruck wow"),
    (EmojiCategory::SmileysPeople, "🥳", "party celebrate"),
    (EmojiCategory::SmileysPeople, "😏", "smirk"),
    (EmojiCategory::SmileysPeople, "😒", "unamused meh"),
    (EmojiCategory::SmileysPeople, "😞", "sad down"),
    (EmojiCategory::SmileysPeople, "😔", "sad sigh"),
    (EmojiCategory::SmileysPeople, "😟", "worried"),
    (EmojiCategory::SmileysPeople, "🙁", "frown sad"),
    (EmojiCategory::SmileysPeople, "😣", "struggle"),
    (EmojiCategory::SmileysPeople, "😖", "confounded"),
    (EmojiCategory::SmileysPeople, "😫", "tired weary"),
    (EmojiCategory::SmileysPeople, "😩", "weary"),
    (EmojiCategory::SmileysPeople, "🥺", "pleading puppy"),
    (EmojiCategory::SmileysPeople, "😢", "cry crying"),
    (EmojiCategory::SmileysPeople, "😭", "sob cry loudly"),
    (EmojiCategory::SmileysPeople, "😤", "triumph huff angry"),
    (EmojiCategory::SmileysPeople, "😠", "angry mad"),
    (EmojiCategory::SmileysPeople, "😡", "rage angry"),
    (EmojiCategory::SmileysPeople, "🤬", "swear cursing"),
    (EmojiCategory::SmileysPeople, "🤯", "mindblown explode"),
    (EmojiCategory::SmileysPeople, "😳", "flushed shy"),
    (EmojiCategory::SmileysPeople, "🥵", "hot heat"),
    (EmojiCategory::SmileysPeople, "🥶", "cold freeze"),
    (EmojiCategory::SmileysPeople, "😱", "scream fear"),
    (EmojiCategory::SmileysPeople, "😨", "fearful"),
    (EmojiCategory::SmileysPeople, "🤗", "hug"),
    (EmojiCategory::SmileysPeople, "🤔", "thinking hmm"),
    (EmojiCategory::SmileysPeople, "🤫", "shh quiet"),
    (EmojiCategory::SmileysPeople, "🤥", "lying pinocchio"),
    (EmojiCategory::SmileysPeople, "😐", "neutral meh"),
    (EmojiCategory::SmileysPeople, "😑", "expressionless"),
    (EmojiCategory::SmileysPeople, "😬", "grimace awkward"),
    (EmojiCategory::SmileysPeople, "🙄", "eyeroll"),
    (EmojiCategory::SmileysPeople, "😴", "sleep zzz"),
    (EmojiCategory::SmileysPeople, "🤤", "drool"),
    (EmojiCategory::SmileysPeople, "😪", "sleepy"),
    (EmojiCategory::SmileysPeople, "😵", "dizzy knock out"),
    (EmojiCategory::SmileysPeople, "🤢", "nauseated sick"),
    (EmojiCategory::SmileysPeople, "🤮", "vomit puke"),
    (EmojiCategory::SmileysPeople, "🤧", "sneeze"),
    (EmojiCategory::SmileysPeople, "😷", "mask sick"),
    (EmojiCategory::SmileysPeople, "🤒", "thermometer sick"),
    (EmojiCategory::SmileysPeople, "🤕", "bandage hurt"),
    (EmojiCategory::SmileysPeople, "🤑", "money face"),
    (EmojiCategory::SmileysPeople, "🤠", "cowboy"),
    (EmojiCategory::SmileysPeople, "🥸", "disguise"),
    (EmojiCategory::SmileysPeople, "👍", "thumbs up like ok bagus"),
    (EmojiCategory::SmileysPeople, "👎", "thumbs down dislike"),
    (EmojiCategory::SmileysPeople, "👌", "ok perfect"),
    (EmojiCategory::SmileysPeople, "✌️", "peace victory"),
    (EmojiCategory::SmileysPeople, "🤞", "fingers crossed luck"),
    (EmojiCategory::SmileysPeople, "🤟", "love you"),
    (EmojiCategory::SmileysPeople, "🤘", "rock horns"),
    (EmojiCategory::SmileysPeople, "👏", "clap applause"),
    (EmojiCategory::SmileysPeople, "🙌", "raise hands hooray"),
    (EmojiCategory::SmileysPeople, "🙏", "pray thanks tolong terima kasih"),
    (EmojiCategory::SmileysPeople, "🤝", "handshake deal"),
    (EmojiCategory::SmileysPeople, "💪", "muscle strong kuat"),
    (EmojiCategory::SmileysPeople, "👀", "eyes look"),
    (EmojiCategory::SmileysPeople, "🧠", "brain smart"),
    (EmojiCategory::SmileysPeople, "👋", "wave hello hai"),
    (EmojiCategory::SmileysPeople, "🤙", "call me"),
    (EmojiCategory::SmileysPeople, "👶", "baby"),
    (EmojiCategory::SmileysPeople, "🧑", "person"),
    (EmojiCategory::AnimalsNature, "🐶", "dog puppy anjing"),
    (EmojiCategory::AnimalsNature, "🐱", "cat kucing"),
    (EmojiCategory::AnimalsNature, "🐭", "mouse tikus"),
    (EmojiCategory::AnimalsNature, "🐹", "hamster"),
    (EmojiCategory::AnimalsNature, "🐰", "rabbit bunny kelinci"),
    (EmojiCategory::AnimalsNature, "🦊", "fox rubah"),
    (EmojiCategory::AnimalsNature, "🐻", "bear beruang"),
    (EmojiCategory::AnimalsNature, "🐼", "panda"),
    (EmojiCategory::AnimalsNature, "🐨", "koala"),
    (EmojiCategory::AnimalsNature, "🐯", "tiger harimau"),
    (EmojiCategory::AnimalsNature, "🦁", "lion singa"),
    (EmojiCategory::AnimalsNature, "🐮", "cow sapi"),
    (EmojiCategory::AnimalsNature, "🐷", "pig babi"),
    (EmojiCategory::AnimalsNature, "🐸", "frog katak"),
    (EmojiCategory::AnimalsNature, "🐵", "monkey monyet"),
    (EmojiCategory::AnimalsNature, "🐔", "chicken ayam"),
    (EmojiCategory::AnimalsNature, "🐧", "penguin"),
    (EmojiCategory::AnimalsNature, "🐦", "bird burung"),
    (EmojiCategory::AnimalsNature, "🦆", "duck bebek"),
    (EmojiCategory::AnimalsNature, "🦅", "eagle elang"),
    (EmojiCategory::AnimalsNature, "🦉", "owl burung hantu"),
    (EmojiCategory::AnimalsNature, "🐴", "horse kuda"),
    (EmojiCategory::AnimalsNature, "🦄", "unicorn"),
    (EmojiCategory::AnimalsNature, "🐝", "bee lebah"),
    (EmojiCategory::AnimalsNature, "🐛", "caterpillar ulat"),
    (EmojiCategory::AnimalsNature, "🦋", "butterfly kupu"),
    (EmojiCategory::AnimalsNature, "🐌", "snail keong"),
    (EmojiCategory::AnimalsNature, "🐞", "ladybug"),
    (EmojiCategory::AnimalsNature, "🐜", "ant semut"),
    (EmojiCategory::AnimalsNature, "🐢", "turtle kura"),
    (EmojiCategory::AnimalsNature, "🐍", "snake ular"),
    (EmojiCategory::AnimalsNature, "🐙", "octopus"),
    (EmojiCategory::AnimalsNature, "🦀", "crab kepiting"),
    (EmojiCategory::AnimalsNature, "🐬", "dolphin lumba"),
    (EmojiCategory::AnimalsNature, "🐟", "fish ikan"),
    (EmojiCategory::AnimalsNature, "🐳", "whale paus"),
    (EmojiCategory::AnimalsNature, "🦈", "shark hiu"),
    (EmojiCategory::FoodDrink, "🍎", "apple apel"),
    (EmojiCategory::FoodDrink, "🍊", "orange jeruk"),
    (EmojiCategory::FoodDrink, "🍋", "lemon"),
    (EmojiCategory::FoodDrink, "🍌", "banana pisang"),
    (EmojiCategory::FoodDrink, "🍉", "watermelon semangka"),
    (EmojiCategory::FoodDrink, "🍇", "grapes anggur"),
    (EmojiCategory::FoodDrink, "🍓", "strawberry"),
    (EmojiCategory::FoodDrink, "🫐", "blueberry"),
    (EmojiCategory::FoodDrink, "🍒", "cherry"),
    (EmojiCategory::FoodDrink, "🍑", "peach persik"),
    (EmojiCategory::FoodDrink, "🥭", "mango mangga"),
    (EmojiCategory::FoodDrink, "🍍", "pineapple nanas"),
    (EmojiCategory::FoodDrink, "🥥", "coconut kelapa"),
    (EmojiCategory::FoodDrink, "🥝", "kiwi"),
    (EmojiCategory::FoodDrink, "🍅", "tomato tomat"),
    (EmojiCategory::FoodDrink, "🥑", "avocado alpukat"),
    (EmojiCategory::FoodDrink, "🌽", "corn jagung"),
    (EmojiCategory::FoodDrink, "🥕", "carrot wortel"),
    (EmojiCategory::FoodDrink, "🍞", "bread roti"),
    (EmojiCategory::FoodDrink, "🥐", "croissant"),
    (EmojiCategory::FoodDrink, "🍳", "egg cooking telur"),
    (EmojiCategory::FoodDrink, "🍚", "rice nasi"),
    (EmojiCategory::FoodDrink, "🍜", "noodles ramen mie"),
    (EmojiCategory::FoodDrink, "🍝", "spaghetti pasta"),
    (EmojiCategory::FoodDrink, "🍣", "sushi"),
    (EmojiCategory::FoodDrink, "🍱", "bento"),
    (EmojiCategory::FoodDrink, "🍛", "curry rice kari"),
    (EmojiCategory::FoodDrink, "🍲", "soup stew sup"),
    (EmojiCategory::FoodDrink, "🥗", "salad"),
    (EmojiCategory::FoodDrink, "🍕", "pizza"),
    (EmojiCategory::FoodDrink, "🍔", "burger"),
    (EmojiCategory::FoodDrink, "🌮", "taco"),
    (EmojiCategory::FoodDrink, "🥙", "kebab wrap"),
    (EmojiCategory::FoodDrink, "🍟", "fries kentang"),
    (EmojiCategory::FoodDrink, "🍗", "chicken ayam"),
    (EmojiCategory::FoodDrink, "🍖", "meat daging"),
    (EmojiCategory::FoodDrink, "🍿", "popcorn"),
    (EmojiCategory::FoodDrink, "🧁", "cupcake"),
    (EmojiCategory::FoodDrink, "🍰", "cake kue"),
    (EmojiCategory::FoodDrink, "🎂", "birthday cake ulang tahun"),
    (EmojiCategory::FoodDrink, "🍪", "cookie"),
    (EmojiCategory::FoodDrink, "🍫", "chocolate coklat"),
    (EmojiCategory::FoodDrink, "🍬", "candy permen"),
    (EmojiCategory::FoodDrink, "🍭", "lollipop"),
    (EmojiCategory::FoodDrink, "🍩", "donut"),
    (EmojiCategory::FoodDrink, "☕", "coffee kopi"),
    (EmojiCategory::FoodDrink, "🍵", "tea teh"),
    (EmojiCategory::FoodDrink, "🧋", "boba bubble tea"),
    (EmojiCategory::FoodDrink, "🥤", "soda drink"),
    (EmojiCategory::FoodDrink, "🍺", "beer bir"),
    (EmojiCategory::FoodDrink, "🍷", "wine"),
    (EmojiCategory::FoodDrink, "🥛", "milk susu"),
    (EmojiCategory::Activity, "⚽", "soccer football bola"),
    (EmojiCategory::Activity, "🏀", "basketball basket"),
    (EmojiCategory::Activity, "🏈", "football amerika"),
    (EmojiCategory::Activity, "⚾", "baseball"),
    (EmojiCategory::Activity, "🎾", "tennis"),
    (EmojiCategory::Activity, "🏐", "volleyball voli"),
    (EmojiCategory::Activity, "🏓", "ping pong tennis meja"),
    (EmojiCategory::Activity, "🏸", "badminton"),
    (EmojiCategory::Activity, "🥊", "boxing tinju"),
    (EmojiCategory::Activity, "🎯", "dart target"),
    (EmojiCategory::Activity, "🎲", "dice dadu"),
    (EmojiCategory::Activity, "🎮", "game controller gaming"),
    (EmojiCategory::Activity, "🕹️", "joystick arcade"),
    (EmojiCategory::Activity, "🎧", "headphones musik"),
    (EmojiCategory::Activity, "🎤", "microphone karaoke mic"),
    (EmojiCategory::Activity, "🎸", "guitar"),
    (EmojiCategory::Activity, "🎹", "piano keyboard"),
    (EmojiCategory::Activity, "🥁", "drum"),
    (EmojiCategory::Activity, "🎺", "trumpet"),
    (EmojiCategory::Activity, "🎻", "violin"),
    (EmojiCategory::Activity, "🎬", "movie film"),
    (EmojiCategory::Activity, "🎨", "art paint lukis"),
    (EmojiCategory::Activity, "🏆", "trophy win juara"),
    (EmojiCategory::Activity, "🥇", "gold medal emas"),
    (EmojiCategory::Activity, "🎉", "party confetti celebrate"),
    (EmojiCategory::Activity, "🎊", "sparkler celebration"),
    (EmojiCategory::Activity, "🎈", "balloon balon"),
    (EmojiCategory::Activity, "🎁", "gift hadiah"),
    (EmojiCategory::Activity, "🏃", "run lari"),
    (EmojiCategory::Activity, "🚴", "bike cycling sepeda"),
    (EmojiCategory::Activity, "🏋️", "gym weights"),
    (EmojiCategory::Activity, "🧘", "yoga meditate"),
    (EmojiCategory::Activity, "🏊", "swim renang"),
    (EmojiCategory::Activity, "🏄", "surf"),
    (EmojiCategory::Activity, "⛰️", "mountain gunung"),
    (EmojiCategory::Activity, "🏕️", "camping tent kemah"),
    (EmojiCategory::TravelPlaces, "🚗", "car mobil"),
    (EmojiCategory::TravelPlaces, "🚕", "taxi"),
    (EmojiCategory::TravelPlaces, "🚌", "bus"),
    (EmojiCategory::TravelPlaces, "🚎", "trolley bus"),
    (EmojiCategory::TravelPlaces, "🏎️", "race car"),
    (EmojiCategory::TravelPlaces, "🚓", "police car"),
    (EmojiCategory::TravelPlaces, "🚑", "ambulance"),
    (EmojiCategory::TravelPlaces, "🚒", "fire truck"),
    (EmojiCategory::TravelPlaces, "🛻", "pickup"),
    (EmojiCategory::TravelPlaces, "🚚", "truck truk"),
    (EmojiCategory::TravelPlaces, "🚛", "articulated lorry"),
    (EmojiCategory::TravelPlaces, "🛵", "scooter"),
    (EmojiCategory::TravelPlaces, "🏍️", "motorcycle motor"),
    (EmojiCategory::TravelPlaces, "🚲", "bicycle sepeda"),
    (EmojiCategory::TravelPlaces, "🛴", "kick scooter"),
    (EmojiCategory::TravelPlaces, "✈️", "airplane pesawat"),
    (EmojiCategory::TravelPlaces, "🚁", "helicopter heli"),
    (EmojiCategory::TravelPlaces, "🚀", "rocket roket"),
    (EmojiCategory::TravelPlaces, "🛰️", "satellite"),
    (EmojiCategory::TravelPlaces, "🚂", "train locomotive kereta"),
    (EmojiCategory::TravelPlaces, "🚆", "train railway"),
    (EmojiCategory::TravelPlaces, "🚇", "metro subway"),
    (EmojiCategory::TravelPlaces, "🚢", "ship kapal"),
    (EmojiCategory::TravelPlaces, "⛵", "sailboat perahu"),
    (EmojiCategory::TravelPlaces, "🛶", "canoe"),
    (EmojiCategory::TravelPlaces, "🏝️", "island pulau"),
    (EmojiCategory::TravelPlaces, "🏖️", "beach pantai"),
    (EmojiCategory::TravelPlaces, "🏔️", "mountain snow gunung"),
    (EmojiCategory::TravelPlaces, "🌋", "volcano gunung api"),
    (EmojiCategory::TravelPlaces, "🗾", "japan map"),
    (EmojiCategory::TravelPlaces, "🏠", "house home rumah"),
    (EmojiCategory::TravelPlaces, "🏢", "office building"),
    (EmojiCategory::TravelPlaces, "🏥", "hospital rumah sakit"),
    (EmojiCategory::TravelPlaces, "🏫", "school sekolah"),
    (EmojiCategory::TravelPlaces, "🕌", "mosque masjid"),
    (EmojiCategory::TravelPlaces, "⛩️", "shrine"),
    (EmojiCategory::TravelPlaces, "🗺️", "map peta"),
    (EmojiCategory::TravelPlaces, "🧭", "compass kompas"),
    (EmojiCategory::Objects, "⌚", "watch jam"),
    (EmojiCategory::Objects, "📱", "phone hp ponsel"),
    (EmojiCategory::Objects, "💻", "laptop computer"),
    (EmojiCategory::Objects, "🖥️", "desktop computer"),
    (EmojiCategory::Objects, "⌨️", "keyboard"),
    (EmojiCategory::Objects, "🖨️", "printer"),
    (EmojiCategory::Objects, "🖱️", "mouse"),
    (EmojiCategory::Objects, "💾", "floppy save"),
    (EmojiCategory::Objects, "💿", "cd disc"),
    (EmojiCategory::Objects, "📷", "camera kamera"),
    (EmojiCategory::Objects, "📹", "video camera"),
    (EmojiCategory::Objects, "📺", "tv television"),
    (EmojiCategory::Objects, "📻", "radio"),
    (EmojiCategory::Objects, "⏰", "alarm clock jam weker"),
    (EmojiCategory::Objects, "⏳", "hourglass sand"),
    (EmojiCategory::Objects, "🔋", "battery baterai"),
    (EmojiCategory::Objects, "💡", "light bulb idea lampu"),
    (EmojiCategory::Objects, "🔌", "plug stopkontak"),
    (EmojiCategory::Objects, "📚", "books buku"),
    (EmojiCategory::Objects, "📖", "open book"),
    (EmojiCategory::Objects, "📝", "note memo tulis"),
    (EmojiCategory::Objects, "✏️", "pencil pensil"),
    (EmojiCategory::Objects, "🖊️", "pen pulpen"),
    (EmojiCategory::Objects, "📁", "folder"),
    (EmojiCategory::Objects, "📅", "calendar kalender"),
    (EmojiCategory::Objects, "📌", "pin pushpin"),
    (EmojiCategory::Objects, "📎", "clip paperclip"),
    (EmojiCategory::Objects, "🔒", "lock kunci"),
    (EmojiCategory::Objects, "🔑", "key kunci"),
    (EmojiCategory::Objects, "🔨", "hammer palu"),
    (EmojiCategory::Objects, "🛠️", "tools"),
    (EmojiCategory::Objects, "🔧", "wrench kunci inggris"),
    (EmojiCategory::Objects, "💊", "pill obat"),
    (EmojiCategory::Objects, "💰", "money bag uang"),
    (EmojiCategory::Objects, "💳", "credit card kartu"),
    (EmojiCategory::Objects, "💎", "gem diamond berlian"),
    (EmojiCategory::Objects, "🛒", "cart shopping belanja"),
    (EmojiCategory::Objects, "🎒", "backpack tas"),
    (EmojiCategory::Objects, "👟", "shoe sneaker sepatu"),
    (EmojiCategory::Objects, "👕", "shirt tshirt baju"),
    (EmojiCategory::Objects, "👗", "dress"),
    (EmojiCategory::Objects, "🧢", "cap topi"),
    (EmojiCategory::Objects, "👓", "glasses kacamata"),
    (EmojiCategory::Objects, "🌂", "umbrella payung"),
    (EmojiCategory::Objects, "🛁", "bath mandi"),
    (EmojiCategory::Objects, "🧴", "lotion"),
    (EmojiCategory::Symbols, "❤️", "red heart love cinta"),
    (EmojiCategory::Symbols, "🧡", "orange heart"),
    (EmojiCategory::Symbols, "💛", "yellow heart"),
    (EmojiCategory::Symbols, "💚", "green heart"),
    (EmojiCategory::Symbols, "💙", "blue heart"),
    (EmojiCategory::Symbols, "💜", "purple heart"),
    (EmojiCategory::Symbols, "🖤", "black heart"),
    (EmojiCategory::Symbols, "🤍", "white heart"),
    (EmojiCategory::Symbols, "💔", "broken heart patah"),
    (EmojiCategory::Symbols, "❣️", "heart exclamation"),
    (EmojiCategory::Symbols, "💯", "hundred perfect score"),
    (EmojiCategory::Symbols, "💥", "boom collision"),
    (EmojiCategory::Symbols, "💫", "dizzy star"),
    (EmojiCategory::Symbols, "✨", "sparkles shine"),
    (EmojiCategory::Symbols, "⭐", "star bintang"),
    (EmojiCategory::Symbols, "🌟", "glowing star"),
    (EmojiCategory::Symbols, "🔥", "fire hot api"),
    (EmojiCategory::Symbols, "🌈", "rainbow pelangi"),
    (EmojiCategory::Symbols, "☀️", "sun matahari"),
    (EmojiCategory::Symbols, "🌤️", "cloud sun"),
    (EmojiCategory::Symbols, "☁️", "cloud awan"),
    (EmojiCategory::Symbols, "🌧️", "rain hujan"),
    (EmojiCategory::Symbols, "⛈️", "storm petir"),
    (EmojiCategory::Symbols, "❄️", "snow salju"),
    (EmojiCategory::Symbols, "🌊", "wave ocean ombak"),
    (EmojiCategory::Symbols, "✅", "check yes benar"),
    (EmojiCategory::Symbols, "❌", "cross no salah"),
    (EmojiCategory::Symbols, "❓", "question tanya"),
    (EmojiCategory::Symbols, "❗", "exclamation seru"),
    (EmojiCategory::Symbols, "⚠️", "warning awas"),
    (EmojiCategory::Symbols, "🚫", "forbidden no"),
    (EmojiCategory::Symbols, "♻️", "recycle"),
    (EmojiCategory::Symbols, "🔔", "bell notif lonceng"),
    (EmojiCategory::Symbols, "🔕", "bell off"),
    (EmojiCategory::Symbols, "🎵", "music note musik"),
    (EmojiCategory::Symbols, "🎶", "music notes"),
    (EmojiCategory::Symbols, "💤", "zzz sleep"),
    (EmojiCategory::Symbols, "💬", "speech chat"),
    (EmojiCategory::Symbols, "👁️‍🗨️", "eye bubble"),
    (EmojiCategory::Symbols, "🕐", "one oclock clock"),
    (EmojiCategory::Flags, "🇮🇩", "indonesia flag bendera"),
    (EmojiCategory::Flags, "🇲🇾", "malaysia flag"),
    (EmojiCategory::Flags, "🇸🇬", "singapore flag"),
    (EmojiCategory::Flags, "🇯🇵", "japan flag jepang"),
    (EmojiCategory::Flags, "🇰🇷", "korea flag"),
    (EmojiCategory::Flags, "🇨🇳", "china flag"),
    (EmojiCategory::Flags, "🇺🇸", "usa flag amerika"),
    (EmojiCategory::Flags, "🇬🇧", "uk flag inggris"),
    (EmojiCategory::Flags, "🇩🇪", "germany flag jerman"),
    (EmojiCategory::Flags, "🇫🇷", "france flag prancis"),
    (EmojiCategory::Flags, "🇳🇱", "netherlands flag belanda"),
    (EmojiCategory::Flags, "🇸🇦", "saudi flag"),
    (EmojiCategory::Flags, "🇹🇷", "turkey flag"),
    (EmojiCategory::Flags, "🇦🇺", "australia flag"),
    (EmojiCategory::Flags, "🇧🇷", "brazil flag"),
    (EmojiCategory::Flags, "🇮🇳", "india flag"),
    (EmojiCategory::Flags, "🏁", "checkered flag finish"),
    (EmojiCategory::Flags, "🚩", "triangular flag merah"),
    (EmojiCategory::Flags, "🎌", "crossed flags"),
];

/// The recent strip holds this many emoji, the egui
/// `RECENT_CAP`.
pub const EMOJI_RECENT_CAP: usize = 24;

/// The recent-emoji file inside the feature-state
/// directory, the egui `RECENT_KEY`: both shells read and
/// write the same `plugin-state/emoji-recents.json`, so a
/// pick in one shell is recent in the other.
pub const EMOJI_RECENTS_FILE: &str = "emoji-recents.json";

/// The most the recent-emoji file may weigh on load:
/// 24 glyphs of JSON stand far inside it, and a
/// hand-edited or corrupt file past it loads empty
/// like an unparseable one instead of asking for an
/// unbounded read and parse before the strip cap
/// ever applies.
const MAX_EMOJI_RECENTS_BYTES: u64 = 64 * 1024;

/// The picker catalog for the standing recents: the
/// recents first in their own order (most recent first,
/// deduped, capped, the egui Recent section), then the
/// whole categorized table with the recent flag set on
/// the glyphs the book holds. A recent glyph outside the
/// table (a skin-toned pick) still stands in Recent
/// under its own glyph as its search name. Readers that
/// paint one category dedupe by glyph, so the recent
/// copy and the catalog copy never paint twice.
#[must_use]
pub fn emoji_catalog(recents: &[String]) -> Vec<EmojiEntry> {
    let mut out = Vec::with_capacity(EMOJI_CATALOG.len() + recents.len().min(EMOJI_RECENT_CAP));
    let mut seen: Vec<&str> = Vec::new();
    for glyph in recents {
        if glyph.is_empty() || seen.contains(&glyph.as_str()) {
            continue;
        }
        if seen.len() == EMOJI_RECENT_CAP {
            break;
        }
        seen.push(glyph.as_str());
        let name = EMOJI_CATALOG
            .iter()
            .find(|(_, catalog_glyph, _)| catalog_glyph == glyph)
            .map_or_else(|| glyph.clone(), |(_, _, keywords)| (*keywords).to_owned());
        out.push(EmojiEntry {
            glyph: glyph.clone(),
            name,
            category: EmojiCategory::Recent,
            recent: true,
        });
    }
    for (category, glyph, keywords) in EMOJI_CATALOG {
        out.push(EmojiEntry {
            glyph: (*glyph).to_owned(),
            name: (*keywords).to_owned(),
            category: *category,
            recent: seen.contains(glyph),
        });
    }
    out
}

/// Pushes `emoji` to the front of the recents, deduped
/// and capped, the egui `push_recent`. Empty glyphs
/// record nothing.
pub fn push_emoji_recent(recents: &mut Vec<String>, emoji: &str) {
    if emoji.is_empty() {
        return;
    }
    recents.retain(|entry| entry != emoji);
    recents.insert(0, emoji.to_owned());
    recents.truncate(EMOJI_RECENT_CAP);
}

/// How many sticker and GIF recents stand kept, the
/// egui picker's `SYNCED_RECENTS_CAP`: the recents
/// section is a strip above the local packs, not a
/// second archive browser, and the mark refresh scans
/// the book once per sticker and per GIF, so the book
/// stands bounded however long the session sends.
pub const MEDIA_RECENT_CAP: usize = 40;

/// Pushes `id` to the front of the sticker or GIF
/// recents, deduped and capped at
/// [`MEDIA_RECENT_CAP`], the same book discipline
/// [`push_emoji_recent`] keeps for glyphs: a send
/// already standing moves to the front whole, and
/// the oldest recent past the cap leaves the book
/// and loses its recent mark at the next refresh.
pub fn push_media_recent(recents: &mut Vec<u64>, id: u64) {
    recents.retain(|entry| *entry != id);
    recents.insert(0, id);
    recents.truncate(MEDIA_RECENT_CAP);
}

/// Loads the recent-emoji list from the feature-state
/// directory (empty on first run, on a missing file and
/// on a file that does not parse, the egui
/// `load_recents`); duplicates and blanks fold out and
/// the cap applies on load too, so a hand-edited or
/// over-long file cannot paint past the strip.
#[must_use]
pub fn load_emoji_recents(dir: &std::path::Path) -> Vec<String> {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(dir.join(EMOJI_RECENTS_FILE)) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    if file.take(MAX_EMOJI_RECENTS_BYTES + 1).read_to_end(&mut bytes).is_err()
        || bytes.len() as u64 > MAX_EMOJI_RECENTS_BYTES
    {
        return Vec::new();
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Vec::new();
    };
    let Ok(stored) = serde_json::from_str::<Vec<String>>(&text) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for glyph in stored {
        if !glyph.is_empty() && !out.contains(&glyph) {
            out.push(glyph);
            if out.len() == EMOJI_RECENT_CAP {
                break;
            }
        }
    }
    out
}

/// Persists the recent-emoji list into the feature-state
/// directory, tolerating a failed write the way the
/// egui `save_recents` does: the in-memory book stands
/// for the session either way. The write is atomic
/// through a sibling temp file, owner-only on Unix, the
/// egui `write_file_atomic` shape, so a torn write never
/// replaces the standing list.
pub fn save_emoji_recents(dir: &std::path::Path, recents: &[String]) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(dir);
    let Ok(text) = serde_json::to_string(recents) else {
        return;
    };
    let path = dir.join(EMOJI_RECENTS_FILE);
    let tmp = path.with_extension("tmp");
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// One emoji the picker offers, from [`emoji_catalog`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiEntry {
    /// The glyph sequence to insert.
    pub glyph: String,
    /// Searchable name.
    pub name: String,
    /// Category the entry files under.
    pub category: EmojiCategory,
    /// Recently used; also shown under Recent.
    pub recent: bool,
}

impl EmojiEntry {
    /// Whether the entry shows for a category and query. A
    /// query searches every category, like the native picker.
    #[must_use]
    pub fn matches(&self, category: EmojiCategory, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if !query.is_empty() {
            // The egui `matches`: the glyph itself, or
            // every query word landing inside some
            // keyword, so "up thumbs" finds the thumbs
            // up and "thumbs cat" finds nothing.
            return self.glyph.contains(&query)
                || query.split_whitespace().all(|word| {
                    self.name.split_whitespace().any(|keyword| keyword.contains(word))
                });
        }
        match category {
            EmojiCategory::Recent => self.recent,
            other => self.category == other,
        }
    }
}

/// One sticker in a pack, favorites or recents.
#[derive(Clone)]
pub struct StickerItem {
    /// Stable sticker id.
    pub id: u64,
    /// Accessibility label and search text.
    pub label: String,
    /// Sticker pixels; `None` paints the labelled tile.
    pub thumb: Option<ImageSource>,
    /// In favorites.
    pub favorite: bool,
    /// Recently sent.
    pub recent: bool,
}

impl std::fmt::Debug for StickerItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickerItem")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("thumb", &self.thumb.as_ref().map(|_| "<image>"))
            .field("favorite", &self.favorite)
            .field("recent", &self.recent)
            .finish()
    }
}

/// One synced sticker tile: a favorite or recent the
/// account sync named by filehash, resolved by the
/// caller against the archived references. `thumb`
/// paints once the by-reference bytes land and decode;
/// until then the labelled wait tile stands and the
/// cell takes no click and no focus stop, the egui
/// synced row rule. `sendable` is the landed-bytes
/// fact alone: a tile whose bytes landed without a
/// decodable thumb still sends, exactly as the egui
/// tile does.
#[derive(Clone)]
pub struct SyncedStickerItem {
    /// The sticker's filehash, its sync identity.
    pub filehash: String,
    /// Sticker pixels once landed; `None` paints the
    /// labelled wait tile.
    pub thumb: Option<ImageSource>,
    /// Whether the bytes have landed, so a pick sends.
    pub sendable: bool,
    /// Whether the by-reference fetch stands in flight.
    pub fetching: bool,
}

impl std::fmt::Debug for SyncedStickerItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncedStickerItem")
            .field("filehash", &self.filehash)
            .field("thumb", &self.thumb.as_ref().map(|_| "<image>"))
            .field("sendable", &self.sendable)
            .field("fetching", &self.fetching)
            .finish()
    }
}

/// One sticker pack on this device.
#[derive(Debug, Clone)]
pub struct StickerPack {
    /// Stable pack id.
    pub id: u64,
    /// Pack name.
    pub name: String,
    /// Stickers in pack order.
    pub stickers: Vec<StickerItem>,
}

/// One open sticker pack dialog: the snapshot a
/// sticker tap resolved, the egui pack view whole.
/// `pack_name` is `None` when no local pack holds the
/// tapped sticker, and no name is invented for it;
/// `stickers` then stands empty and the dialog heads
/// with the tapped sticker itself. `highlight` names
/// the tapped sticker inside its pack, ringed in the
/// accent. `preview` is the tapped sticker's own
/// pixels when they stand decoded. `favorite` reports
/// the standing favorite state and offers no toggle,
/// the egui row whole.
#[derive(Clone, Default)]
pub struct StickerPackView {
    /// The pack's name, when a local pack holds it.
    pub pack_name: Option<String>,
    /// The pack's stickers, in pack order.
    pub stickers: Vec<StickerItem>,
    /// The tapped sticker's id inside the pack.
    pub highlight: Option<u64>,
    /// The tapped sticker's pixels, when decoded.
    pub preview: Option<ImageSource>,
    /// The tapped sticker stands in favorites.
    pub favorite: bool,
    /// The grid scroll, kept across frames.
    pub scroll: crate::r#virtual::StandingScroll,
}

impl std::fmt::Debug for StickerPackView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickerPackView")
            .field("pack_name", &self.pack_name)
            .field("stickers", &self.stickers.len())
            .field("highlight", &self.highlight)
            .field("preview", &self.preview.as_ref().map(|_| "<image>"))
            .field("favorite", &self.favorite)
            .finish()
    }
}

/// One GIF already on this device: sent, received or saved.
/// There is no remote GIF catalogue behind this tab.
#[derive(Clone)]
pub struct GifItem {
    /// Stable GIF id.
    pub id: u64,
    /// Accessibility label and search text.
    pub label: String,
    /// Poster frame; `None` paints the labelled tile.
    pub thumb: Option<ImageSource>,
    /// Duration in seconds for the tile label.
    pub duration_secs: u32,
    /// Recently sent.
    pub recent: bool,
}

impl std::fmt::Debug for GifItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GifItem")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("thumb", &self.thumb.as_ref().map(|_| "<image>"))
            .field("duration_secs", &self.duration_secs)
            .field("recent", &self.recent)
            .finish()
    }
}

/// The index of the pack holding sticker `item_id`,
/// when a pack on this device holds it: the one
/// honest link between a tapped sticker and a local
/// pack, since the wire carries no pack id for a
/// received sticker. `None` opens the favorites and
/// recents seat instead of an invented pack.
#[must_use]
pub fn sticker_pack_index_for_item(packs: &[StickerPack], item_id: u64) -> Option<usize> {
    packs.iter().position(|pack| pack.stickers.iter().any(|sticker| sticker.id == item_id))
}

/// Stable id for one file on this device (a sticker pack
/// file, a local GIF): FNV-1a over the path, so favorites
/// and recents keep naming the same file across rescans
/// and pack reordering. Never zero, so a missing id cannot
/// alias a real file.
#[must_use]
pub fn local_media_id(path: &std::path::Path) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash.max(1)
}

/// The mime one local GIF file sends with, by extension:
/// an animated GIF image, or a looping clip container.
/// `None` for anything else, so the scan never offers a
/// file the looping send cannot carry.
#[must_use]
pub fn gif_mime(path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "gif" => Some("image/gif"),
        "mp4" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        "mov" => Some("video/quicktime"),
        _ => None,
    }
}

/// Picker state the caller owns: tab, category, query, skin
/// tone and the open sticker pack (`None` is favorites and
/// recents, the native first stop).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PickerState {
    /// Open tab.
    pub tab: PickerTab,
    /// Open emoji category.
    pub category: EmojiCategory,
    /// Search query for the open tab.
    pub query: String,
    /// Chosen skin tone.
    pub skin_tone: SkinTone,
    /// Open sticker pack index; `None` for favorites/recents.
    pub pack: Option<usize>,
    /// The popover body scroll, kept across frames so
    /// a Tab landing on an off-screen cell scrolls it
    /// into view.
    pub scroll: crate::r#virtual::StandingScroll,
}

impl PickerState {
    /// Emoji entries visible for the current category/query.
    #[must_use]
    pub fn visible_emoji<'a>(&self, entries: &'a [EmojiEntry]) -> Vec<&'a EmojiEntry> {
        // One cell per glyph: the catalog carries a
        // recent copy ahead of the categorized copy, and
        // Recent plus search would otherwise paint both.
        // First occurrence wins, so Recent keeps the
        // book's most-recent-first order.
        let mut seen: Vec<&str> = Vec::new();
        entries
            .iter()
            .filter(|entry| entry.matches(self.category, &self.query))
            .filter(|entry| {
                if seen.contains(&entry.glyph.as_str()) {
                    false
                } else {
                    seen.push(entry.glyph.as_str());
                    true
                }
            })
            .collect()
    }

    /// Stickers visible for the open pack or favorites, under
    /// the query. Favorites first, then recents, deduplicated
    /// by id so a favorite recent shows once. A standing
    /// query searches every pack on this device, the way
    /// the emoji query crosses categories: the favorites
    /// seat is the resting first stop, not a wall the
    /// search stops at, and a pack's own name answers the
    /// query beside its stickers' labels.
    #[must_use]
    pub fn visible_stickers<'a>(&self, packs: &'a [StickerPack]) -> Vec<&'a StickerItem> {
        let query = self.query.trim().to_lowercase();
        let matches = |pack: &StickerPack, sticker: &StickerItem| {
            query.is_empty()
                || contains_lowercased(&sticker.label, &query)
                || contains_lowercased(&pack.name, &query)
        };
        if query.is_empty() {
            if let Some(pack) = self.pack.and_then(|index| packs.get(index)) {
                return pack.stickers.iter().collect();
            }
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        // Favorites, then recents, then, under a query,
        // every other match in pack order.
        let passes = if query.is_empty() { 2 } else { 3 };
        for pass in 0..passes {
            for pack in packs {
                for sticker in &pack.stickers {
                    let wanted = match pass {
                        0 => sticker.favorite,
                        1 => sticker.recent,
                        _ => true,
                    };
                    if wanted && matches(pack, sticker) && seen.insert(sticker.id) {
                        out.push(sticker);
                    }
                }
            }
        }
        out
    }

    /// Local GIFs answering the query, recents first.
    #[must_use]
    pub fn visible_gifs<'a>(&self, gifs: &'a [GifItem]) -> Vec<&'a GifItem> {
        let query = self.query.trim().to_lowercase();
        let mut out: Vec<&GifItem> = gifs
            .iter()
            .filter(|gif| contains_lowercased(&gif.label, &query))
            .collect();
        out.sort_by_key(|gif| !gif.recent);
        out
    }
}

// ----------------------------------------------------------------
// Location and contact picker state
// ----------------------------------------------------------------

/// Map tile state for the location picker. Tiles are the
/// caller's fetch; a failure keeps the pin working, the egui
/// picker's rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TileState {
    /// Tiles resolved; paint the map image.
    #[default]
    Ready,
    /// Tiles in flight.
    Loading,
    /// Tiles failed; the pin and coordinates still work.
    Failed,
}

/// One place search result, caller-resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceResult {
    /// Place name.
    pub name: String,
    /// Address line under the name.
    pub address: String,
    /// Latitude in decimal degrees.
    pub latitude: f64,
    /// Longitude in decimal degrees.
    pub longitude: f64,
    /// Distance label; empty hides it.
    pub distance_label: String,
}

/// Location picker state: the pin, the place name, search
/// status and map zoom. Coordinates are numbers, never text
/// the renderer parses.
#[derive(Debug, Clone, PartialEq)]
pub struct LocationState {
    /// Place search query.
    pub query: String,
    /// Place name sent with the pin.
    pub name: String,
    /// Pin latitude, once dropped or picked.
    pub latitude: Option<f64>,
    /// Pin longitude, once dropped or picked.
    pub longitude: Option<f64>,
    /// A place search is in flight.
    pub searching: bool,
    /// Search failure line, caller-worded.
    pub error: Option<String>,
    /// Map tile state.
    pub tiles: TileState,
    /// Map zoom level.
    pub zoom: u8,
    /// Picked place index into the caller's results.
    pub selected: Option<usize>,
}

impl Default for LocationState {
    fn default() -> Self {
        Self {
            query: String::new(),
            name: String::new(),
            latitude: None,
            longitude: None,
            searching: false,
            error: None,
            tiles: TileState::default(),
            zoom: 15,
            selected: None,
        }
    }
}

impl LocationState {
    /// A picker with no pin yet, at street zoom.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop the pin. Out-of-range or non-finite coordinates
    /// are rejected and the old pin stands.
    pub fn set_pin(&mut self, latitude: f64, longitude: f64) -> bool {
        if !latitude.is_finite()
            || !longitude.is_finite()
            || !(-90.0..=90.0).contains(&latitude)
            || !(-180.0..=180.0).contains(&longitude)
        {
            return false;
        }
        self.latitude = Some(latitude);
        self.longitude = Some(longitude);
        true
    }

    /// Adopt a picked place as pin and name.
    pub fn pick_place(&mut self, index: usize, place: &PlaceResult) -> bool {
        if !self.set_pin(place.latitude, place.longitude) {
            return false;
        }
        self.selected = Some(index);
        if self.name.trim().is_empty() {
            self.name = place.name.clone();
        }
        true
    }

    /// Zoom one step, clamped to the tile range.
    pub fn zoom_by(&mut self, delta: i16) {
        let zoom = i16::from(self.zoom) + delta;
        self.zoom = zoom.clamp(i16::from(MAP_ZOOM_MIN), i16::from(MAP_ZOOM_MAX)) as u8;
    }

    /// Why sending is blocked, as a catalog key in the
    /// egui picker's wording, or `None` when the pin may
    /// send.
    #[must_use]
    pub fn validation_error(&self) -> Option<&'static str> {
        match (self.latitude, self.longitude) {
            (Some(lat), Some(lon))
                if lat.is_finite()
                    && lon.is_finite()
                    && (-90.0..=90.0).contains(&lat)
                    && (-180.0..=180.0).contains(&lon) =>
            {
                None
            }
            _ => Some("attach.location_needs_numbers"),
        }
    }

    /// Whether Send location may fire.
    #[must_use]
    pub fn can_send(&self) -> bool {
        self.validation_error().is_none()
    }
}

/// One contact the contact picker offers. Only contacts with
/// a phone number belong here; the caller filters.
#[derive(Clone)]
pub struct ContactEntry {
    /// Stable contact id.
    pub id: u64,
    /// Display name.
    pub name: String,
    /// Phone or about line under the name.
    pub subtitle: String,
    /// Avatar source; `None` paints the person
    /// silhouette through the avatar facade.
    pub avatar: Option<ImageSource>,
    /// A profile-photo fetch stands for this contact:
    /// the plain loading disc paints instead of the
    /// silhouette standing in.
    pub avatar_loading: bool,
    /// The roster chat's tint seed, so the silhouette
    /// wears the chat list tint for this person, never
    /// a second name-derived hue.
    pub avatar_seed: u8,
}

impl std::fmt::Debug for ContactEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContactEntry")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("subtitle", &self.subtitle)
            .field("avatar", &self.avatar.as_ref().map(|_| "<image>"))
            .finish()
    }
}

/// Contact picker state: query plus the picked set. Single
/// pick sends on tap in the native flow; multi pick stages
/// behind the footer button.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContactState {
    /// Search query.
    pub query: String,
    /// Picked contact ids.
    pub selected: BTreeSet<u64>,
    /// Stage several contacts behind Send, or send on tap.
    pub multi: bool,
    /// The row list scroll, kept across frames so a
    /// Tab landing on an off-screen row scrolls it
    /// into view.
    pub scroll: crate::r#virtual::StandingScroll,
}

impl ContactState {
    /// Contacts answering the query, caller order.
    #[must_use]
    pub fn visible<'a>(&self, contacts: &'a [ContactEntry]) -> Vec<&'a ContactEntry> {
        let query = self.query.trim().to_lowercase();
        contacts
            .iter()
            .filter(|contact| {
                query.is_empty()
                    || contains_lowercased(&contact.name, &query)
                    || contains_lowercased(&contact.subtitle, &query)
            })
            .collect()
    }

    /// Toggle one contact. In single mode the pick replaces.
    pub fn toggle(&mut self, id: u64) {
        if self.multi {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
        } else {
            self.selected = BTreeSet::from([id]);
        }
    }

    /// Whether the footer Send may fire.
    #[must_use]
    pub fn can_send(&self) -> bool {
        !self.selected.is_empty()
    }
}

/// Most chats one forward may name, the native cap the
/// egui picker enforces with its limit notice.
pub const FORWARD_MAX_TARGETS: usize = 5;

/// One chat the forward picker offers: every chat but
/// the one the message stands in, in chat-list order.
#[derive(Clone)]
pub struct ForwardTarget {
    /// The destination chat.
    pub chat_id: ChatId,
    /// Display title.
    pub name: String,
    /// Which native default form the chat wears without
    /// a photo, the caller's fact from the chat record.
    pub kind: crate::avatar::AvatarKind,
    /// Avatar source; `None` paints the kind's default
    /// form through the avatar facade.
    pub avatar: Option<ImageSource>,
    /// A profile-photo fetch stands for this chat: the
    /// plain loading disc paints in the kind's shape
    /// instead of the default form standing in.
    pub avatar_loading: bool,
    /// The chat record's tint seed, so the default form
    /// wears the chat list tint for this chat.
    pub avatar_seed: u8,
}

impl std::fmt::Debug for ForwardTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForwardTarget")
            .field("chat_id", &self.chat_id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("avatar", &self.avatar.as_ref().map(|_| "<image>"))
            .finish()
    }
}

/// Forward picker state: the messages being forwarded
/// (or the one status update, when the status viewer
/// opened the picker), the search query and the picked
/// destinations in pick order. A row tap toggles the
/// pick; only Send forwards, to every picked chat at
/// once, the native modal's rule.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ForwardState {
    /// Messages to forward, in selection order.
    pub messages: Vec<MediaId>,
    /// The status update to forward, when the picker
    /// stands over one instead of messages.
    pub status: Option<StatusId>,
    /// Search query over destination names.
    pub query: String,
    /// Picked destination chats, in pick order.
    pub picked: Vec<ChatId>,
    /// The row list scroll, kept across frames so a
    /// Tab landing on an off-screen row scrolls it
    /// into view.
    pub scroll: crate::r#virtual::StandingScroll,
}

impl ForwardState {
    /// A fresh picker over these messages: picks and
    /// search from any earlier forward are dropped.
    #[must_use]
    pub fn new(messages: Vec<MediaId>) -> Self {
        Self {
            messages,
            status: None,
            query: String::new(),
            picked: Vec::new(),
            scroll: crate::r#virtual::StandingScroll::new(),
        }
    }

    /// A fresh picker over one status update, the status
    /// viewer's forward row.
    #[must_use]
    pub fn new_status(status: StatusId) -> Self {
        Self {
            messages: Vec::new(),
            status: Some(status),
            query: String::new(),
            picked: Vec::new(),
            scroll: crate::r#virtual::StandingScroll::new(),
        }
    }

    /// Toggle one destination. `false` when the pick
    /// would pass [`FORWARD_MAX_TARGETS`], so the caller
    /// can raise the native limit notice; unpicking
    /// always stands.
    pub fn toggle(&mut self, chat_id: ChatId) -> bool {
        if let Some(position) = self.picked.iter().position(|picked| *picked == chat_id) {
            self.picked.remove(position);
            true
        } else if self.picked.len() >= FORWARD_MAX_TARGETS {
            false
        } else {
            self.picked.push(chat_id);
            true
        }
    }

    /// Destinations answering the query, caller order.
    #[must_use]
    pub fn visible<'a>(&self, targets: &'a [ForwardTarget]) -> Vec<&'a ForwardTarget> {
        let query = self.query.trim().to_lowercase();
        targets
            .iter()
            .filter(|target| contains_lowercased(&target.name, &query))
            .collect()
    }

    /// Whether the send button may fire.
    #[must_use]
    pub fn can_send(&self) -> bool {
        (!self.messages.is_empty() || self.status.is_some()) && !self.picked.is_empty()
    }
}

// ----------------------------------------------------------------
// Poll and event creation drafts
// ----------------------------------------------------------------

/// Poll creation draft. Validation is pure so the Send button
/// and the error line can never disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollDraft {
    /// The question.
    pub question: String,
    /// Option rows, at least two, at most [`POLL_MAX_OPTIONS`].
    pub options: Vec<String>,
    /// Allow multiple answers.
    pub allow_multiple: bool,
}

impl Default for PollDraft {
    fn default() -> Self {
        Self {
            question: String::new(),
            options: vec![String::new(), String::new()],
            allow_multiple: false,
        }
    }
}

impl PollDraft {
    /// Add an option row; `false` at the native cap.
    pub fn add_option(&mut self) -> bool {
        if self.options.len() >= POLL_MAX_OPTIONS {
            return false;
        }
        self.options.push(String::new());
        true
    }

    /// Remove an option row; the last two rows always stand.
    pub fn remove_option(&mut self, index: usize) -> bool {
        if self.options.len() <= 2 || index >= self.options.len() {
            return false;
        }
        self.options.remove(index);
        true
    }

    /// Non-empty options, trimmed, in row order.
    #[must_use]
    pub fn filled_options(&self) -> Vec<&str> {
        self.options
            .iter()
            .map(|option| option.trim())
            .filter(|option| !option.is_empty())
            .collect()
    }

    /// Why sending is blocked, as a catalog key in the
    /// egui wording, or `None`.
    #[must_use]
    pub fn validation_error(&self) -> Option<&'static str> {
        if self.question.trim().is_empty() || self.filled_options().len() < 2 {
            Some("poll.error_needs_question_and_options")
        } else {
            None
        }
    }

    /// Whether Send poll may fire.
    #[must_use]
    pub fn can_send(&self) -> bool {
        self.validation_error().is_none()
    }
}

/// Event creation draft. Dates and times stay text in the
/// native `YYYY-MM-DD` and `HH:MM` shapes the egui form
/// collects; validation parses them here, once.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventDraft {
    /// Event name, required.
    pub name: String,
    /// Description; empty hides it.
    pub description: String,
    /// Start date, `YYYY-MM-DD`.
    pub start_date: String,
    /// Start time, `HH:MM`.
    pub start_time: String,
    /// End date, `YYYY-MM-DD`; empty means same day as start.
    pub end_date: String,
    /// End time, `HH:MM`; empty means no end.
    pub end_time: String,
    /// Location line; empty hides it.
    pub location: String,
    /// Call or meeting link; empty hides it.
    pub link: String,
    /// Allow extra guests.
    pub allow_extra_guests: bool,
}

/// Minutes since a fixed civil epoch for a `YYYY-MM-DD` date
/// plus `HH:MM` time, or `None` when either shape is wrong.
/// Days use the proleptic Gregorian calendar.
#[must_use]
pub fn event_minutes(date: &str, time: &str) -> Option<i64> {
    let mut date_parts = date.trim().split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some()
        || !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || day < 1
    {
        return None;
    }
    // A real calendar day only: 31 February is no date
    // the form may send, the egui parser's rule.
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_len = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        [(month - 1) as usize];
    if day > month_len {
        return None;
    }
    let mut time_parts = time.trim().split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() || !(0..=23).contains(&hour) || !(0..=59).contains(&minute) {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm), so end
    // after start compares across month and year edges.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    // On the model's wall-minute grid: days since the
    // unix epoch, so a form instant and a wire instant
    // name the same wall reading.
    let days = era * 146_097 + doe - 719_468;
    Some(days * 1440 + hour * 60 + minute)
}

impl EventDraft {
    /// A fresh create draft seeded at the next whole
    /// local hour after `now_wall_minutes`, strictly
    /// after it, the egui opening rule: the model grid
    /// already reads local wall time, so rounding on
    /// it keeps half-hour zones on their own hour. The
    /// end date carries the start date and the end
    /// time stands empty, as the egui seed leaves it.
    #[must_use]
    pub fn new_at(now_wall_minutes: i64) -> Self {
        let next_hour = (now_wall_minutes.div_euclid(60) + 1) * 60;
        let (date, start_time) = crate::model::event_form_fields(next_hour);
        Self { start_date: date.clone(), start_time, end_date: date, ..Self::default() }
    }

    /// Why creating is blocked, as the egui catalog key
    /// naming the refusal, or `None`. An empty end time
    /// is no end at all and the end date beside it is
    /// ignored, the egui `validate_event_draft` rule:
    /// the edit seed of an event without an end carries
    /// the start date in the end date field, and that
    /// shape must save as it stands.
    #[must_use]
    pub fn validation_error(&self) -> Option<&'static str> {
        if self.name.trim().is_empty() {
            return Some("event.error_name");
        }
        let Some(start) = event_minutes(&self.start_date, &self.start_time) else {
            return Some("event.error_start");
        };
        if !self.end_time.trim().is_empty() {
            let end_date =
                if self.end_date.trim().is_empty() { &self.start_date } else { &self.end_date };
            // A malformed end reads as the format
            // refusal, only an end at or before the
            // start as the order one, the egui split.
            match event_minutes(end_date, &self.end_time) {
                Some(end) if end > start => {}
                Some(_) => return Some("event.error_end"),
                None => return Some("event.error_start"),
            }
        }
        None
    }

    /// Whether Create event may fire.
    #[must_use]
    pub fn can_create(&self) -> bool {
        self.validation_error().is_none()
    }

    /// The draft an edit submits: moving the start date
    /// alone moves an untouched end date by the same
    /// delta, so the end never lands before the new
    /// start on a date-only edit, the egui
    /// `submit_event_edit` rule. An end date the user
    /// touched, or no end at all, stands as typed.
    #[must_use]
    pub fn for_edit_submit(&self, original_start_date: &str, original_end_date: &str) -> Self {
        let mut draft = self.clone();
        if draft.end_time.trim().is_empty() || draft.end_date.trim() != original_end_date {
            return draft;
        }
        let (Some(original), Some(moved)) = (
            event_minutes(original_start_date, "00:00"),
            event_minutes(&draft.start_date, "00:00"),
        ) else {
            return draft;
        };
        let delta_days = (moved - original) / 1440;
        if delta_days != 0 {
            if let Some(end) = event_minutes(&draft.end_date, "00:00") {
                let (year, month, day) = civil_from_wall_minutes(end + delta_days * 1440);
                draft.end_date = format!("{year:04}-{month:02}-{day:02}");
            }
        }
        draft
    }
}

// ----------------------------------------------------------------
// Actions
// ----------------------------------------------------------------

/// Which search field a clear tap belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchTarget {
    /// Gallery search.
    Gallery,
    /// Emoji, sticker and GIF picker search.
    Picker,
    /// Location place search.
    Location,
    /// Contact search.
    Contact,
    /// Forward destination search.
    Forward,
}

/// Which text field asks for focus. Editing belongs to the
/// caller's text field; these rows only paint and ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldId {
    /// Gallery search.
    GallerySearch,
    /// Picker search.
    PickerSearch,
    /// Staged caption.
    Caption,
    /// Location place search.
    LocationSearch,
    /// Location place name.
    LocationName,
    /// Contact search.
    ContactSearch,
    /// Forward destination search.
    ForwardSearch,
    /// Poll question.
    PollQuestion,
    /// One poll option row.
    PollOption(usize),
    /// Event name.
    EventName,
    /// Event description.
    EventDescription,
    /// Event start date.
    EventStartDate,
    /// Event start time.
    EventStartTime,
    /// Event end date.
    EventEndDate,
    /// Event end time.
    EventEndTime,
    /// Event location.
    EventLocation,
    /// Event link.
    EventLink,
}

/// Everything these surfaces can ask the caller to do. State
/// mutations the caller applies to its own state structs
/// (tab, selection, draft edits) are reported, never applied
/// here, so render stays stateless.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaAction {
    /// Close the gallery.
    CloseGallery,
    /// Switch gallery tab.
    SelectTab(GalleryTab),
    /// A gallery item was tapped outside selection mode.
    OpenItem(MediaId),
    /// A gallery item was tapped in selection mode, or long
    /// pressed into it.
    ToggleSelect(MediaId),
    /// Enter selection mode with nothing picked yet.
    EnterSelection,
    /// Select every visible item.
    SelectAllVisible,
    /// Leave selection mode.
    ClearSelection,
    /// Forward the selection.
    ForwardSelection,
    /// Delete the selection for me. The first tap arms
    /// [`GalleryState::delete_armed`] and deletes
    /// nothing; the armed tap fires, gated per item by
    /// [`delete_eligible`].
    DeleteSelection,
    /// Open an item's context menu.
    OpenItemMenu(MediaId),
    /// Close the item context menu.
    CloseItemMenu,
    /// An item menu row was picked.
    Item {
        /// The item the menu stood on.
        id: MediaId,
        /// The picked row.
        action: ItemAction,
    },
    /// Close the viewer overlay.
    ViewerClose,
    /// Previous viewable item.
    ViewerPrevious,
    /// Next viewable item.
    ViewerNext,
    /// The stage play disc on a video with no player
    /// yet: fetch (or retry) its moving picture.
    ViewerTogglePlay,
    /// One gesture on the real video transport bar
    /// (play or pause, seek, mute), applied to the
    /// caller's player.
    ViewerTransport(crate::video_stage::TransportAction),
    /// The note line beside the transport (a failure
    /// or a sound track that is not playing): the line
    /// paints words and no destination, so activation
    /// claims its stop and changes nothing; the stop
    /// exists so Tab can land on and read the note
    /// without toggling the chrome behind it.
    ViewerAudioNote,
    /// The caption line under the stage: the line
    /// paints words and no destination, so activation
    /// claims its stop and changes nothing; the stop
    /// exists so Tab can land on and read the caption
    /// without toggling the chrome behind it.
    ViewerCaption,
    /// The looping GIF's badge on the stage: the
    /// badge paints its word and no destination, so
    /// activation claims its stop and changes
    /// nothing; the stop exists so Tab can land on
    /// and read the badge without toggling the
    /// chrome behind it.
    ViewerGifBadge,
    /// Zoom the photo one step in.
    ViewerZoomIn,
    /// Zoom the photo one step out.
    ViewerZoomOut,
    /// Reset photo zoom to fit.
    ViewerZoomReset,
    /// Show or hide viewer chrome.
    ViewerToggleChrome,
    /// Toggle fullscreen; the shell owns the window.
    ViewerToggleFullscreen,
    /// Jump the viewer to a strip item.
    ViewerJump(MediaId),
    /// Open or close the viewer's overflow sheet.
    ViewerToggleOverflow,
    /// A viewer overflow row was picked.
    ViewerOverflow {
        /// The item the sheet stood on.
        id: MediaId,
        /// The picked row.
        action: ViewerOverflow,
    },
    /// An attach row was picked.
    Attach(AttachKind),
    /// Close the attach menu.
    CloseAttach,
    /// Remove one staged attachment.
    RemoveStaged(u64),
    /// Open the photo editor on one staged photo. Only a
    /// photo tile offers it; a GIF never does, its
    /// animation would flatten.
    EditStaged(u64),
    /// Flip view-once on the single staged photo or video.
    ToggleStagedViewOnce,
    /// Flip the HD quality choice on one staged photo,
    /// the tray chip the egui stage preview carries.
    ToggleStagedHd(u64),
    /// Move one staged item one place earlier (-1) or
    /// later (+1) in the album, so the send order and
    /// the caption's first file follow the tray order
    /// the user arranged, the native album reorder.
    MoveStaged(u64, isize),
    /// Send the staged attachments with the caption.
    SendStaged,
    /// Switch picker tab.
    SelectPickerTab(PickerTab),
    /// Switch emoji category.
    SelectEmojiCategory(EmojiCategory),
    /// Pick a skin tone.
    SetSkinTone(SkinTone),
    /// Open a sticker pack; `None` is favorites and recents.
    SelectStickerPack(Option<usize>),
    /// Insert an emoji glyph (skin tone already applied by
    /// the caller when the glyph takes one).
    PickEmoji(String),
    /// Send a sticker.
    PickSticker(u64),
    /// Send a synced sticker by its filehash; only a
    /// tile whose bytes landed raises it.
    PickSyncedSticker(String),
    /// Close the sticker pack dialog without sending.
    CloseStickerPack,
    /// Favorite or unfavorite a sticker.
    ToggleStickerFavorite(u64),
    /// Send a local GIF.
    PickGif(u64),
    /// Take the photo from the live camera preview.
    CameraTakePhoto,
    /// Close the camera dialog without staging.
    CameraCancel,
    /// Run the place search.
    LocationSearch,
    /// Pick a place result by index.
    PickPlace(usize),
    /// Zoom the map by steps.
    LocationZoomBy(i16),
    /// Send the pinned location.
    SendLocation,
    /// Close the location picker.
    CloseLocation,
    /// Toggle one contact.
    ToggleContact(u64),
    /// Send the picked contacts.
    SendContacts,
    /// Close the contact picker.
    CloseContacts,
    /// Toggle one forward destination.
    ToggleForwardTarget(ChatId),
    /// Forward to every picked destination.
    SendForward,
    /// Close the forward picker.
    CloseForward,
    /// Add a poll option row.
    PollAddOption,
    /// Remove a poll option row.
    PollRemoveOption(usize),
    /// Flip allow multiple answers.
    PollToggleMultiple,
    /// Send the poll.
    SendPoll,
    /// Close poll creation.
    ClosePoll,
    /// Flip allow extra guests.
    EventToggleExtraGuests,
    /// Create the event.
    CreateEvent,
    /// Close event creation.
    CloseEvent,
    /// A text field asks for focus and editing.
    FocusField(FieldId),
    /// Clear a search field.
    ClearSearch(SearchTarget),
}

/// Callback into the caller entity, one action per tap. A
/// plain function pointer, like `primitives::PickHandler`.
pub type MediaHandler<T> = fn(&mut T, MediaAction, &mut Context<T>);

// ----------------------------------------------------------------
// Props
// ----------------------------------------------------------------

/// Everything one frame of the gallery paints.
#[derive(Clone, Copy)]
pub struct GalleryProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned gallery state.
    pub state: &'a GalleryState,
    /// Caller-resolved items, newest first.
    pub items: &'a [MediaItem],
    /// Panel width the gallery stands in, side padding
    /// included; the grid sizes off what the padding
    /// leaves, like every picker panel here.
    pub width: f32,
    /// Playback facts while the caller's player stands
    /// on the viewer's video item.
    pub playback: Option<&'a crate::status::VideoPlayback>,
    /// Locale for the transport words and the viewer's
    /// fullscreen toggle.
    pub locale: Locale,
}

impl<'a> GalleryProps<'a> {
    /// A gallery at drawer panel width, not a channel.
    #[must_use]
    pub fn new(theme: Theme, state: &'a GalleryState, items: &'a [MediaItem]) -> Self {
        Self { theme, state, items, width: 408.0, playback: None, locale: Locale::default() }
    }
}

/// Everything one frame of the viewer paints. The strip is
/// the viewable items in gallery order; `position` is the
/// current item's index and the strip length.
#[derive(Clone, Copy)]
pub struct ViewerProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned viewer state.
    pub state: &'a ViewerState,
    /// The item on stage.
    pub item: &'a MediaItem,
    /// Viewable items for the thumbnail strip.
    pub strip: &'a [&'a MediaItem],
    /// Stage width the seek bar and photo size off.
    pub width: f32,
    /// Playback facts while the caller's player stands
    /// on this video item; `None` paints the poster
    /// with its play disc, the pre-fetch stage.
    pub playback: Option<&'a crate::status::VideoPlayback>,
    /// Locale for the transport words and the fullscreen
    /// toggle.
    pub locale: Locale,
}

/// Attach menu frame: state plus the rows this chat disables.
#[derive(Debug, Clone, Copy)]
pub struct AttachProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned menu state.
    pub state: &'a AttachState,
    /// Rows visible but not pickable.
    pub disabled: &'a [AttachKind],
    /// Interface locale for the row labels.
    pub locale: Locale,
}

/// Staged tray frame, over the caller's standing
/// entries: each entry names its staged item through
/// `AsRef`, so the shell paints its staged slice
/// whole and a fixture its item slice, and no caller
/// collects a reference list for the paint to read.
#[derive(Debug, Clone, Copy)]
pub struct StagedProps<'a, I> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Interface locale, for the editor entry's label.
    pub locale: Locale,
    /// Staged attachments in send order, borrowed in
    /// place inside the caller's entries.
    pub items: &'a [I],
    /// Caption text, edited by the caller.
    pub caption: &'a str,
    /// A send is in flight; Send rests disabled.
    pub sending: bool,
    /// The caption field holds focus.
    pub caption_focused: bool,
    /// The registry stop under the ring, when one stands
    /// on this tray: that control paints its focus ring.
    pub focused_stop: Option<&'a str>,
}

/// Emoji, sticker and GIF picker frame. Every list is the
/// caller's; empty lists render their empty states.
#[derive(Debug, Clone, Copy)]
pub struct PickerProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned picker state.
    pub state: &'a PickerState,
    /// Emoji entries on offer.
    pub emojis: &'a [EmojiEntry],
    /// Sticker packs on this device.
    pub packs: &'a [StickerPack],
    /// Synced favorite sticker tiles, above the packs.
    pub synced_favorites: &'a [SyncedStickerItem],
    /// Synced recent sticker tiles, above the packs.
    pub synced_recents: &'a [SyncedStickerItem],
    /// GIFs on this device. No remote catalogue exists.
    pub gifs: &'a [GifItem],
    /// Panel width; grids size off it.
    pub width: f32,
    /// The height the panel may take, when the caller
    /// anchors it inside a window: the scroll body
    /// yields under its standard measure so the tabs
    /// never clip past the window top on a short
    /// window. `None` stands at the standard measure.
    pub max_height: Option<f32>,
    /// Interface locale for the tab, search and empty
    /// words.
    pub locale: Locale,
}

impl<'a> PickerProps<'a> {
    /// A picker at the standard panel width.
    #[must_use]
    pub fn new(
        theme: Theme,
        state: &'a PickerState,
        emojis: &'a [EmojiEntry],
        packs: &'a [StickerPack],
        gifs: &'a [GifItem],
    ) -> Self {
        Self {
            theme,
            state,
            emojis,
            packs,
            synced_favorites: &[],
            synced_recents: &[],
            gifs,
            width: PICKER_W,
            max_height: None,
            locale: Locale::default(),
        }
    }
}

/// Location picker frame.
#[derive(Clone, Copy)]
pub struct LocationProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned picker state.
    pub state: &'a LocationState,
    /// Place results for the current query.
    pub places: &'a [PlaceResult],
    /// Map tile image centred on the pin, when resolved.
    pub map: Option<&'a ImageSource>,
    /// Panel width the map sizes off.
    pub width: f32,
    /// Interface locale for the sheet words.
    pub locale: Locale,
}

impl std::fmt::Debug for LocationProps<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocationProps")
            .field("theme", &self.theme)
            .field("state", &self.state)
            .field("places", &self.places)
            .field("map", &self.map.map(|_| "<image>"))
            .field("width", &self.width)
            .finish()
    }
}

/// Contact picker frame.
#[derive(Debug, Clone, Copy)]
pub struct ContactProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned picker state.
    pub state: &'a ContactState,
    /// Contacts with a phone number, caller order.
    pub contacts: &'a [ContactEntry],
    /// Panel width.
    pub width: f32,
    /// Interface locale for the sheet words.
    pub locale: Locale,
}

/// Forward picker frame.
#[derive(Debug, Clone, Copy)]
pub struct ForwardProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned picker state.
    pub state: &'a ForwardState,
    /// Destination chats, caller order.
    pub targets: &'a [ForwardTarget],
    /// Panel width.
    pub width: f32,
    /// Interface locale for the sheet words.
    pub locale: Locale,
}

/// Poll creation frame.
#[derive(Debug, Clone, Copy)]
pub struct PollProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned draft.
    pub draft: &'a PollDraft,
    /// Field holding focus, when one does.
    pub focused: Option<FieldId>,
    /// Panel width.
    pub width: f32,
    /// Interface locale for the sheet words.
    pub locale: Locale,
}

/// Event creation frame; the same form edits one of
/// my own events, title and submit word aside, the
/// egui one-form-two-hosts rule.
#[derive(Debug, Clone, Copy)]
pub struct EventProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Caller-owned draft.
    pub draft: &'a EventDraft,
    /// Field holding focus, when one does.
    pub focused: Option<FieldId>,
    /// Panel width.
    pub width: f32,
    /// Editing a standing event: "Edit event" over
    /// "Save changes" instead of the create pair.
    pub editing: bool,
    /// Locale for the title and submit words.
    pub locale: Locale,
    /// Whether submit may fire: the draft's own
    /// validity, or an edit whose untouched end date
    /// shifts with a moved start date.
    pub can_submit: bool,
}

// ----------------------------------------------------------------
// Render helpers
// ----------------------------------------------------------------

/// A round icon control: hit target, hover wash, one action,
/// painting a WDS vector icon through the facade so the
/// chrome never falls back to tofu. `selected` paints the
/// filled variant (the starred state). The click stops
/// at the disc, never falling through to a clickable
/// parent behind it, the viewer's zoom discs over the
/// stage toggle among them.
#[allow(clippy::too_many_arguments)]
fn icon_button<T: 'static>(
    theme: Theme,
    id: impl Into<String>,
    icon: Icon,
    selected: bool,
    ink: crate::theme::Color,
    label: &'static str,
    action: MediaAction,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let id = id.into();
    let focused = register_focus_stop(&id, label, action.clone());
    let mark = if selected {
        icons::element_selected(icon, icons::SIZE_MENU, ink)
    } else {
        icons::element_resting(icon, icons::SIZE_MENU, ink)
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .size(px(theme.layout.hit_target_min))
        .flex_none()
        .rounded_full()
        .when(focused, |disc| {
            disc.border_2().border_color(theme.colors.focus_ring.gpui())
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .child(mark)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            cx.stop_propagation();
            on_action(this, action.clone(), cx);
        }))
}

/// A pill action button; disabled rests in the search rung
/// and answers no click, so a blocked send looks blocked.
fn pill_button<T: 'static>(
    theme: Theme,
    id: &'static str,
    label: String,
    enabled: bool,
    action: MediaAction,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let focused = enabled && register_focus_stop(id, &label, action.clone());
    let button = div()
        .id(id)
        .when(focused, |pill| pill.border_2().border_color(colors.focus_ring.gpui()))
        .px(px(theme.spacing.s5))
        .py(px(theme.spacing.s2_5))
        .rounded(px(theme.radius.button_medium))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::MEDIUM)
        .child(label);
    if enabled {
        button
            .bg(colors.accent.gpui())
            .text_color(colors.on_accent.gpui())
            .cursor_pointer()
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action.clone(), cx);
            }))
    } else {
        button.bg(colors.bg_search.gpui()).text_color(colors.text_faint.gpui())
    }
}

/// A quiet text button for secondary actions.
fn text_button<T: 'static>(
    theme: Theme,
    id: &'static str,
    label: &'static str,
    action: MediaAction,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let focused = register_focus_stop(id, label, action.clone());
    div()
        .id(id)
        .when(focused, |button| {
            button.border_2().border_color(theme.colors.focus_ring.gpui())
        })
        .px(px(theme.spacing.s3))
        .py(px(theme.spacing.s2))
        .rounded(px(theme.radius.button_medium))
        .text_color(theme.colors.accent.gpui())
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .child(label)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }))
}

/// A search pill: glyph, query or placeholder, clear control
/// while a query stands. Editing is the caller's text field.
#[allow(clippy::too_many_arguments)]
fn search_field<T: 'static>(
    theme: Theme,
    id: &'static str,
    query: &str,
    placeholder: &'static str,
    field: FieldId,
    target: SearchTarget,
    locale: Locale,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let empty = query.is_empty();
    let focused = register_focus_stop(id, placeholder, MediaAction::FocusField(field));
    let clear_id = format!("{id}-clear");
    let clear_focused = !empty
        && register_focus_stop(
            &clear_id,
            i18n::t("search.clear", locale),
            MediaAction::ClearSearch(target),
        );
    let mut row = div()
        .id(id)
        .when(focused, |pill| pill.border_2().border_color(colors.focus_ring.gpui()))
        .h(px(theme.layout.search_pill))
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.small))
        .bg(colors.bg_search.gpui())
        .cursor_pointer()
        .child(icons::element_resting(Icon::Search, icons::SIZE_MENU, colors.text_secondary))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body2))
                .text_color(if empty { colors.text_secondary } else { colors.text_primary }.gpui())
                .child(if empty { placeholder.to_string() } else { query.to_string() }),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, MediaAction::FocusField(field), cx);
        }));
    if !empty {
        row = row.child(
            div()
                .id(clear_id)
                .when(clear_focused, |disc| {
                    disc.border_2().border_color(colors.focus_ring.gpui())
                })
                .size(px(24.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icons::element_resting(Icon::X, icons::SIZE_ROW, colors.text_secondary))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::ClearSearch(target), cx);
                })),
        );
    }
    row
}

/// One labelled form field. The value paints as the caller
/// holds it; a tap asks for focus and the caller's text field
/// edits. Focused fields wear the accent edge.
#[allow(clippy::too_many_arguments)]
fn form_field<T: 'static>(
    theme: Theme,
    id: impl Into<String>,
    label: &'static str,
    value: &str,
    placeholder: &'static str,
    field: FieldId,
    focused: Option<FieldId>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let colors = theme.colors;
    let empty = value.is_empty();
    let id = id.into();
    let ring_focused = register_focus_stop(&id, label, MediaAction::FocusField(field));
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s1_5))
        .child(
            div()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_secondary.gpui())
                .child(label),
        )
        .child(
            div()
                .id(id)
                .min_h(px(theme.layout.search_pill))
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s2_5))
                .flex()
                .items_center()
                .rounded(px(theme.radius.small))
                .bg(colors.bg_search.gpui())
                .border_1()
                .when(ring_focused, |field_box| field_box.border_2())
                .border_color(
                    if ring_focused {
                        colors.focus_ring
                    } else if focused == Some(field) {
                        colors.accent
                    } else {
                        colors.border
                    }
                    .gpui(),
                )
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.body2))
                        .text_color(
                            if empty { colors.text_secondary } else { colors.text_primary }.gpui(),
                        )
                        .child(if empty { placeholder.to_string() } else { value.to_string() }),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::FocusField(field), cx);
                })),
        )
}

/// A toggle row: label left, switch right, whole row tappable.
fn toggle_row<T: 'static>(
    theme: Theme,
    id: &'static str,
    label: &'static str,
    on: bool,
    action: MediaAction,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let focused = register_focus_stop(id, label, action.clone());
    div()
        .id(id)
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .py(px(theme.spacing.s2_5))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .text_size(px(theme.type_scale.body2))
                .text_color(colors.text_primary.gpui())
                .child(label),
        )
        .child(
            div()
                .w(px(40.0))
                .h(px(24.0))
                .flex_none()
                .relative()
                .rounded_full()
                .bg(if on { colors.accent } else { colors.bg_search }.gpui())
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(px(if on { 18.0 } else { 2.0 }))
                        .size(px(20.0))
                        .rounded_full()
                        .bg(colors.popup.gpui())
                        .border_1()
                        .border_color(colors.hairline.gpui()),
                ),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }))
}

/// The native empty state: centred title over its caption,
/// nothing else, centred in the space it is given.
fn empty_state(theme: Theme, icon: Icon, title: String, body: String) -> Div {
    let colors = theme.colors;
    div()
        .flex_1()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s2))
        .px(px(theme.spacing.s6))
        .py(px(theme.spacing.s6))
        .child(
            div()
                .size(px(64.0))
                .rounded_full()
                .bg(colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(icon, icons::SIZE_LARGE, colors.text_secondary)),
        )
        .child(
            div()
                .text_size(px(theme.type_scale.heading))
                .text_color(colors.text_primary.gpui())
                .child(title),
        )
        .child(
            div()
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(colors.text_secondary.gpui())
                .child(body),
        )
}

/// An honest square tile for pixels that are not there:
/// loading, failed, not downloaded, or view-once. Never a
/// fake image.
fn tile_placeholder(theme: Theme, icon: Icon, label: &str, size: f32) -> Div {
    stage_placeholder(theme, icon, label, size, size)
}

/// The rectangular form for the viewer stage: the honest
/// placeholder stands at the full stage measure with a
/// vector mark, so a photo without pixels still centers at
/// stage width instead of shrinking the stage to a square.
fn stage_placeholder(theme: Theme, icon: Icon, label: &str, width: f32, height: f32) -> Div {
    // Stray stage measures rest finite instead of
    // painting the placeholder without bound.
    let width = if width.is_finite() { width.clamp(0.0, 16_384.0) } else { 0.0 };
    let height = if height.is_finite() { height.clamp(0.0, 16_384.0) } else { 0.0 };
    let colors = theme.colors;
    div()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .rounded(px(theme.radius.micro))
        .bg(colors.bg_tile.gpui())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s2))
        .child(icons::element_resting(icon, icons::SIZE_DISPLAY, colors.text_faint))
        .when(!label.is_empty(), |tile| {
            tile.child(
                div()
                    .px(px(theme.spacing.s2))
                    .text_size(px(theme.type_scale.body2))
                    .text_color(colors.text_secondary.gpui())
                    .child(label.to_string()),
            )
        })
}

/// One image at an explicit size with loading and fallback
/// placeholders, so layout never shifts when pixels land.
/// `class` is the asset-cache class the caller registered
/// the source under (media, sticker, or avatar).
/// The caller wraps galleries in `image_cache(retain_all(..))`
/// so these share one scoped cache.
fn sized_image(
    theme: Theme,
    source: &ImageSource,
    class: crate::asset_cache::ImageClass,
    width: f32,
    height: f32,
    fit: ObjectFit,
) -> AnyElement {
    // The paint touch carries the caller's class: a
    // sticker or avatar painted through here must not
    // fall under the stricter media cap.
    crate::asset_cache::touch(source, class);
    // A stray seat size rests finite instead of
    // painting the image without bound.
    let width = if width.is_finite() { width.clamp(0.0, 16_384.0) } else { 0.0 };
    let height = if height.is_finite() { height.clamp(0.0, 16_384.0) } else { 0.0 };
    let loading = theme;
    let fallback = theme;
    img(source.clone())
        .w(px(width))
        .h(px(height))
        .object_fit(fit)
        .with_loading(move || {
            div()
                .w(px(width))
                .h(px(height))
                .bg(loading.colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(
                    Icon::Image,
                    icons::SIZE_MENU,
                    loading.colors.text_secondary,
                ))
                .into_any_element()
        })
        .with_fallback(move || {
            div()
                .w(px(width))
                .h(px(height))
                .bg(fallback.colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(
                    Icon::Block,
                    icons::SIZE_MENU,
                    fallback.colors.text_secondary,
                ))
                .into_any_element()
        })
        .into_any_element()
}

/// Panel header for the pickers: close control, title, and an
/// optional trailing action the caller builds.
fn panel_header<T: 'static>(
    theme: Theme,
    title: &'static str,
    locale: Locale,
    close: MediaAction,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    div()
        .h(px(theme.layout.header))
        .px(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(icon_button(
            theme,
            "media-panel-close",
            Icon::X,
            false,
            theme.colors.text_primary,
            i18n::t("common.close", locale),
            close,
            cx,
            on_action,
        ))
        .child(
            div()
                .flex_1()
                .text_size(px(theme.type_scale.heading))
                .text_color(theme.colors.text_primary.gpui())
                .child(title),
        )
}

/// Error line under a form, danger ink, only while blocked
/// for a reason worth saying before the tap.
fn error_line(theme: Theme, error: Option<&'static str>) -> Div {
    match error {
        Some(error) => div()
            .text_size(px(theme.type_scale.body2))
            .text_color(theme.colors.danger.gpui())
            .child(error),
        None => div(),
    }
}

// ----------------------------------------------------------------
// Gallery render
// ----------------------------------------------------------------

/// Render the gallery: header, search, tabs with counts, then
/// the grid or list for the open tab, with the item menu and
/// viewer overlays on top when open. The caller places it as
/// a panel column (per chat) or the main column (global); it
/// never positions itself. Thumbnails decode through one
/// scoped `image_cache(retain_all(scope.cache_id()))`.
pub fn render_gallery<T: 'static>(
    props: &GalleryProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let state = props.state;
    let visible = state.visible(props.items);
    let counts = state.counts(props.items);
    let mut root = div()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.colors.bg_panel.gpui())
        .text_color(theme.colors.text_primary.gpui())
        .child(gallery_header(props, cx, on_action))
        .child(div().px(px(theme.spacing.s4)).pb(px(theme.spacing.s3)).child(search_field(
            theme,
            "media-gallery-search",
            &state.query,
            i18n::t("gallery.search_hint", props.locale),
            FieldId::GallerySearch,
            SearchTarget::Gallery,
            props.locale,
            cx,
            on_action,
        )))
        .child(gallery_tabs(props, counts, cx, on_action));
    if state.selecting {
        root = root.child(selection_bar(props, cx, on_action));
    }
    let (body, virtualized): (AnyElement, bool) = if visible.is_empty() {
        (gallery_empty(props).into_any_element(), false)
    } else if state.tab.is_grid() {
        gallery_grid(props, &visible, cx, on_action)
    } else {
        gallery_rows(props, &visible, cx, on_action)
    };
    // Record the gallery identity at any count, so a
    // scope, tab or query that virtualized still breaks
    // the standing key: coming back below the line to
    // another list opens at the top, never stale.
    state.standing_scroll.reset_for(gallery_key(state));
    root = root.child(if virtualized {
        // The row window owns the scroll past the line; no
        // outer scroller nests around it.
        div().flex_1().min_h(px(0.0)).flex().flex_col().child(body).into_any_element()
    } else {
        // Below the line the standing paint scrolls here
        // on the keyed handle above.
        div()
            .id("media-gallery-scroll")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(state.standing_scroll.handle())
            .flex()
            .flex_col()
            .child(body)
            .into_any_element()
    });
    let mut stack = div().size_full().relative().child(root);
    // The item menu and the viewer paint over the
    // panel, so their stops collect apart from the
    // panel stops around them and park for the shell's
    // menu and dialog traps, the calls sheet shape. A
    // render painting neither parks none, so no stale
    // stop stands for a layer already gone.
    let mut menu_painted = false;
    if let Some(menu_id) = state.menu_for {
        if let Some(item) = props.items.iter().find(|item| item.id == menu_id) {
            let focused = collecting_focused_stop();
            let (menu, menu_stops) = collect_focus_stops(focused.as_deref(), || {
                item_menu(props, item, cx, on_action)
            });
            store_gallery_menu_focus_stops(menu_stops);
            menu_painted = true;
            stack = stack.child(menu);
        }
    }
    if !menu_painted {
        store_gallery_menu_focus_stops(Vec::new());
    }
    let mut viewer_painted = false;
    if let Some(viewer) = &state.viewer {
        if let Some(item) = props.items.iter().find(|item| item.id == viewer.current) {
            let strip: Vec<&MediaItem> = props
                .items
                .iter()
                .filter(|item| state.scope.contains(item))
                .filter(|item| item.kind.viewable() && !item.view_once)
                .collect();
            let viewer_props = ViewerProps {
                theme,
                state: viewer,
                item,
                strip: &strip,
                width: props.width,
                playback: props.playback,
                locale: props.locale,
            };
            let focused = collecting_focused_stop();
            let (viewer_element, viewer_stops) =
                collect_focus_stops(focused.as_deref(), || {
                    render_viewer(&viewer_props, cx, on_action)
                });
            store_gallery_viewer_focus_stops(viewer_stops);
            viewer_painted = true;
            stack = stack.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .child(viewer_element),
            );
        }
    }
    if !viewer_painted {
        store_gallery_viewer_focus_stops(Vec::new());
        store_gallery_viewer_overflow_focus_stops(Vec::new());
    }
    image_cache(retain_all(state.scope.cache_id())).child(stack).into_any_element()
}

fn gallery_header<T: 'static>(
    props: &GalleryProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let theme = props.theme;
    let state = props.state;
    let subtitle = match &state.scope {
        GalleryScope::Global => i18n::t("gallery.subtitle_global", props.locale).to_string(),
        GalleryScope::Chat { .. } => i18n::t("profile.media", props.locale).to_string(),
    };
    div()
        .h(px(theme.layout.header))
        .px(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(icon_button(
            theme,
            "media-gallery-close",
            Icon::ArrowBack,
            false,
            theme.colors.text_primary,
            i18n::t("common.back", props.locale),
            MediaAction::CloseGallery,
            cx,
            on_action,
        ))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .child(
                    div()
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.heading))
                        .child(state.scope.title(props.locale).to_string()),
                )
                .child(
                    div()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(theme.colors.text_secondary.gpui())
                        .child(subtitle),
                ),
        )
        .when(!state.selecting, |header| {
            header.child(text_button(
                theme,
                "media-gallery-select",
                i18n::t("gallery.select", props.locale),
                MediaAction::EnterSelection,
                cx,
                on_action,
            ))
        })
}

fn gallery_tabs<T: 'static>(
    props: &GalleryProps<'_>,
    counts: TabCounts,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let tabs: Vec<AnyElement> = GalleryTab::ALL
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            let tab = *tab;
            let active = props.state.tab == tab;
            let stop_id = format!("media-gallery-tab-{index}");
            let focused =
                register_gallery_tab_stop(index, tab, counts.of(tab), props.locale);
            div()
                .id(stop_id)
                .role(Role::Button)
                .aria_label(format!("{} ({})", tab.label(props.locale), counts.of(tab)))
                .aria_selected(active)
                .when(focused, |tab| {
                    tab.border_2().border_color(colors.focus_ring.gpui())
                })
                .flex_1()
                .h(px(TAB_H))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(theme.spacing.half))
                .cursor_pointer()
                .hover(|style| style.bg(colors.bg_search.gpui()))
                .child(
                    div()
                        .text_size(px(theme.type_scale.body2))
                        .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                        .text_color(
                            if active { colors.text_primary } else { colors.text_secondary }.gpui(),
                        )
                        .child(format!("{} ({})", tab.label(props.locale), counts.of(tab))),
                )
                .child(
                    div().w_full().h(px(2.0)).bg(if active {
                        colors.accent
                    } else {
                        colors.border
                    }
                    .gpui()),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::SelectTab(tab), cx);
                }))
                .into_any_element()
        })
        .collect();
    div().px(px(theme.spacing.s4)).flex().children(tabs)
}

fn selection_bar<T: 'static>(
    props: &GalleryProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let theme = props.theme;
    let count = props.state.selection.len();
    div()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .bg(theme.colors.chip_active.gpui())
        .child(div().flex_1().text_size(px(theme.type_scale.body2)).child(i18n::tf(
            "conversation.selected_count",
            props.locale,
            &[("count", &count.to_string())],
        )))
        .child(text_button(
            theme,
            "media-selection-all",
            i18n::t("gallery.select_all", props.locale),
            MediaAction::SelectAllVisible,
            cx,
            on_action,
        ))
        .when(count > 0, |bar| {
            bar.child(text_button(
                theme,
                "media-selection-forward",
                i18n::t("gallery.forward", props.locale),
                MediaAction::ForwardSelection,
                cx,
                on_action,
            ))
            .child(text_button(
                theme,
                "media-selection-delete",
                i18n::t(
                    if props.state.delete_armed {
                        "conversation.delete_selected_confirm"
                    } else {
                        "common.delete"
                    },
                    props.locale,
                ),
                MediaAction::DeleteSelection,
                cx,
                on_action,
            ))
        })
        .child(text_button(
            theme,
            "media-selection-clear",
            i18n::t("common.cancel", props.locale),
            MediaAction::ClearSelection,
            cx,
            on_action,
        ))
}

fn gallery_empty(props: &GalleryProps<'_>) -> Div {
    let theme = props.theme;
    let state = props.state;
    if !state.query.trim().is_empty() {
        return empty_state(
            theme,
            Icon::Search,
            i18n::tf("gallery.no_results_for", props.locale, &[("query", state.query.trim())]),
            i18n::t("gallery.try_different_search", props.locale).to_string(),
        );
    }
    let global = matches!(state.scope, GalleryScope::Global);
    let (title, body) = state.tab.empty(global, props.locale);
    let icon = match state.tab {
        GalleryTab::Photos => Icon::Image,
        GalleryTab::Videos => Icon::Play,
        GalleryTab::Documents => Icon::Document,
        GalleryTab::Links => Icon::Link,
    };
    empty_state(theme, icon, title.to_string(), body.to_string())
}

/// The gallery list identity the scroll states key on:
/// scope chat (none for the global gallery), tab and
/// search query.
fn gallery_key(state: &GalleryState) -> (Option<u32>, GalleryTab, &str) {
    let chat = match &state.scope {
        GalleryScope::Global => None,
        GalleryScope::Chat { chat, .. } => Some(chat.0),
    };
    (chat, state.tab, state.query.as_str())
}

fn gallery_grid<T: 'static>(
    props: &GalleryProps<'_>,
    visible: &[&MediaItem],
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> (AnyElement, bool) {
    let theme = props.theme;
    let (columns, cell) = grid_geometry(props.width, theme.spacing.s4);
    if crate::r#virtual::virtualizes(visible.len()) {
        // Another scope, tab or query opens the grid at
        // the top, the rows' keyed contract.
        props.state.grid_scroll.reset_for(gallery_key(props.state));
        // Chunked uniform rows: only the visible window of
        // rows builds its cells, however many thousands of
        // items stand behind it. The snapshot is owned so
        // the processor never borrows the caller's slice.
        let rows = crate::r#virtual::grid_rows(visible.len(), columns);
        // The list closure runs after the shell
        // collection closes, so harvest every cell's
        // stop here in painted order, off-screen cells
        // included, and reveal the grid row a Tab
        // landing rings. Registration is data only, no
        // cell element builds off-screen. The harvest
        // cache replays the standing cells' stops, so a
        // repaint derives no label again.
        if focus_collection_active() {
            let locale = props.locale;
            let selecting = props.state.selecting;
            let stops = harvest_gallery_stops(
                &GALLERY_HARVEST,
                |key| gallery_cells_harvest_matches(key, locale, selecting, visible),
                || gallery_cells_harvest_key(locale, selecting, visible),
                visible.len(),
                |index| {
                    let _ = register_gallery_cell_stop(index, visible[index], locale, selecting);
                },
            );
            let focused = collecting_focused_stop();
            let focused_item = focused.as_deref().and_then(|focused| {
                stops
                    .iter()
                    .find(|(stop, _)| &*stop.id == focused)
                    .map(|(_, index)| *index)
            });
            props
                .state
                .grid_scroll
                .reveal_focused_named(
                    focused_item.map(|index| index / columns.max(1)),
                    rows,
                    collecting_focused_name(),
                );
        }
        let focused_stop = collecting_focused_stop();
        let snapshot: std::rc::Rc<[MediaItem]> =
            visible.iter().map(|item| (*item).clone()).collect::<Vec<_>>().into();
        let state = props.state.clone();
        let locale = props.locale;
        let list = uniform_list(
            "media-gallery-grid",
            rows,
            cx.processor(move |_this, range: std::ops::Range<usize>, _window, cx| {
                range
                    .map(|row_index| {
                        collect_closure_ring(focused_stop.as_deref(), || {
                        let start = row_index * columns;
                        let end = (start + columns).min(snapshot.len());
                        let cells: Vec<AnyElement> = (start..end)
                            .map(|index| {
                                media_cell(
                                    theme,
                                    locale,
                                    &state,
                                    &snapshot[index],
                                    cell,
                                    index,
                                    cx,
                                    on_action,
                                )
                                .into_any_element()
                            })
                            .collect();
                        div()
                            .px(px(theme.spacing.s4))
                            .pb(px(GRID_GAP))
                            .flex()
                            .gap(px(GRID_GAP))
                            .children(cells)
                            .into_any_element()
                        })
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(props.state.grid_scroll.handle())
        .size_full();
        return (
            div().flex_1().min_h(px(0.0)).pt(px(theme.spacing.s3)).child(list).into_any_element(),
            true,
        );
    }
    let rows: Vec<AnyElement> = visible
        .chunks(columns)
        .enumerate()
        .map(|(row_index, chunk)| {
            let cells: Vec<AnyElement> = chunk
                .iter()
                .enumerate()
                .map(|(col_index, item)| {
                    media_cell(
                        theme,
                        props.locale,
                        props.state,
                        item,
                        cell,
                        row_index * columns + col_index,
                        cx,
                        on_action,
                    )
                    .into_any_element()
                })
                .collect();
            div().flex().gap(px(GRID_GAP)).children(cells).into_any_element()
        })
        .collect();
    (
        div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s3))
            .flex()
            .flex_col()
            .gap(px(GRID_GAP))
            .children(rows)
            .into_any_element(),
        false,
    )
}

/// One overlay disc or badge a media tile can carry. The
/// gallery tile, the sticker picker cell and the favorites
/// grid share this vocabulary so a disc keeps one corner and
/// one paint rank on every surface: play rests in the
/// center, duration bottom right, the starred glyph bottom
/// left, progress along the bottom edge, the sticker
/// favorite disc top right and the selection disc top left.
/// No two anchors collide, and selection paints last so its
/// check is never covered by a disc under it. Gallery tiles
/// carry no kebab disc and no favorite disc; the sticker
/// cell carries only the favorite disc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TileDisc {
    /// Video play disc, gallery tile center.
    Play,
    /// Video duration badge, gallery tile bottom right.
    Duration,
    /// Starred glyph, gallery tile bottom left.
    Starred,
    /// Download progress bar, gallery tile bottom edge.
    Progress,
    /// Sticker favorite disc, picker cell top right.
    Favorite,
    /// Selection check disc, gallery tile top left.
    Selection,
}

/// Which corner or edge a [`TileDisc`] anchors to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiscAnchor {
    /// Tile center.
    Center,
    /// Bottom right corner.
    BottomRight,
    /// Bottom left corner.
    BottomLeft,
    /// Along the bottom edge.
    BottomEdge,
    /// Top right corner.
    TopRight,
    /// Top left corner.
    TopLeft,
}

impl TileDisc {
    /// The anchor this disc keeps on every surface.
    #[must_use]
    pub const fn anchor(self) -> DiscAnchor {
        match self {
            Self::Play => DiscAnchor::Center,
            Self::Duration => DiscAnchor::BottomRight,
            Self::Starred => DiscAnchor::BottomLeft,
            Self::Progress => DiscAnchor::BottomEdge,
            Self::Favorite => DiscAnchor::TopRight,
            Self::Selection => DiscAnchor::TopLeft,
        }
    }
}

/// Paint order for tile discs, first painted first. The
/// gallery cell builds its overlays by walking this list,
/// so the order a test locks is the order on screen.
pub const TILE_DISC_PAINT_ORDER: [TileDisc; 6] = [
    TileDisc::Play,
    TileDisc::Duration,
    TileDisc::Starred,
    TileDisc::Progress,
    TileDisc::Favorite,
    TileDisc::Selection,
];

/// Make one gallery tile or row a keyboard stop and wire
/// its keys through [`gallery_tile_key`]: Menu or Shift+F10
/// opens the same item menu a right click or the row menu
/// control opens, Escape unwinds one layer. The caller
/// stamps the role and label; this only adds the tab stop,
/// the announced shortcut and the key handler.
fn with_tile_keyboard<T: 'static>(
    element: Stateful<Div>,
    id: MediaId,
    state: &GalleryState,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let menu_open = state.menu_for.is_some();
    let viewer_open = state.viewer.is_some();
    let selecting = state.selecting;
    element.tab_index(0).aria_keyshortcuts("Shift+F10").on_key_down(cx.listener(
        move |this, event: &KeyDownEvent, _window, cx| {
            let modifiers = event.keystroke.modifiers;
            let action = gallery_tile_key(
                event.keystroke.key.as_str(),
                modifiers.shift,
                modifiers.control,
                modifiers.alt,
                modifiers.platform,
                menu_open,
                viewer_open,
                selecting,
            );
            let action = match action {
                Some(GalleryTileKey::OpenItemMenu) => MediaAction::OpenItemMenu(id),
                Some(GalleryTileKey::CloseItemMenu) => MediaAction::CloseItemMenu,
                Some(GalleryTileKey::CloseViewer) => MediaAction::ViewerClose,
                Some(GalleryTileKey::ClearSelection) => MediaAction::ClearSelection,
                None => return,
            };
            cx.stop_propagation();
            on_action(this, action, cx);
        },
    ))
}

/// [`with_tile_keyboard`] for a row built inside a
/// `gpui::list` closure, which receives no entity context:
/// the weak entity answers the key through the same
/// [`gallery_tile_key`] mapping.
fn with_tile_keyboard_weak<T: 'static>(
    element: Stateful<Div>,
    id: MediaId,
    state: &GalleryState,
    weak: &gpui::WeakEntity<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let menu_open = state.menu_for.is_some();
    let viewer_open = state.viewer.is_some();
    let selecting = state.selecting;
    let weak = weak.clone();
    element.tab_index(0).aria_keyshortcuts("Shift+F10").on_key_down(
        move |event: &KeyDownEvent, _window, app| {
            let modifiers = event.keystroke.modifiers;
            let action = gallery_tile_key(
                event.keystroke.key.as_str(),
                modifiers.shift,
                modifiers.control,
                modifiers.alt,
                modifiers.platform,
                menu_open,
                viewer_open,
                selecting,
            );
            let action = match action {
                Some(GalleryTileKey::OpenItemMenu) => MediaAction::OpenItemMenu(id),
                Some(GalleryTileKey::CloseItemMenu) => MediaAction::CloseItemMenu,
                Some(GalleryTileKey::CloseViewer) => MediaAction::ViewerClose,
                Some(GalleryTileKey::ClearSelection) => MediaAction::ClearSelection,
                None => return,
            };
            let _ = weak.update(app, |this, cx| {
                cx.stop_propagation();
                on_action(this, action, cx);
            });
        },
    )
}

/// One grid cell: cover thumbnail, video play disc and
/// duration, view-once lock with no content, and the
/// selection ring. The tile carries no kebab disc over its
/// corner, the native gallery anatomy the info drawer grid
/// already paints; a tap opens or toggles selection and a
/// right click opens the item context menu, as native
/// does. Document and link rows keep their trailing menu
/// control, the row anatomy.
#[allow(clippy::too_many_arguments)]
fn media_cell<T: 'static>(
    theme: Theme,
    locale: Locale,
    state: &GalleryState,
    item: &MediaItem,
    cell: f32,
    index: usize,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let selected = state.selection.contains(&item.id);
    let content: AnyElement = if matches!(item.kind, MediaKind::Carousel) && !item.view_once {
        // The carousel cell is its blocks placeholder,
        // never card content, the egui gallery cell
        // whole; its tap locates the message.
        tile_placeholder(theme, Icon::Blocks, item.kind.label(locale), cell).into_any_element()
    } else if item.view_once {
        tile_placeholder(theme, Icon::LooksOne, i18n::t("view_once.label", locale), cell)
            .into_any_element()
    } else {
        match (item.load, item.tile_source()) {
            (LoadState::Ready, Some(source)) => sized_image(
                theme,
                source,
                crate::asset_cache::ImageClass::Media,
                cell,
                cell,
                ObjectFit::Cover,
            ),
            (LoadState::Loading, _) => {
                tile_placeholder(theme, Icon::Image, i18n::t("gallery.loading", locale), cell)
                    .into_any_element()
            }
            (LoadState::Failed, _) => tile_placeholder(
                theme,
                Icon::Block,
                i18n::t("gallery.could_not_load", locale),
                cell,
            )
            .into_any_element(),
            (LoadState::NotDownloaded, _) => tile_placeholder(
                theme,
                Icon::Download,
                i18n::t("menu.save_to_device", locale),
                cell,
            )
            .into_any_element(),
            (LoadState::Ready, None) => {
                tile_placeholder(theme, Icon::Image, item.kind.label(locale), cell)
                    .into_any_element()
            }
        }
    };
    let label = gallery_cell_label(item, locale);
    let focused = register_gallery_cell_stop(index, item, locale, state.selecting);
    let mut tile = div()
        .id(("media-cell", index))
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(selected)
        .size(px(cell))
        .flex_none()
        .relative()
        .rounded(px(theme.radius.micro))
        .overflow_hidden()
        .bg(colors.bg_tile.gpui())
        .cursor_pointer()
        .when(selected, |tile| tile.border_2().border_color(colors.accent.gpui()))
        .when(focused, |tile| tile.border_2().border_color(colors.focus_ring.gpui()))
        .child(content);
    for disc in TILE_DISC_PAINT_ORDER {
        tile = match disc {
            TileDisc::Play => match item.kind {
                MediaKind::Video { .. } if !item.view_once => tile.child(
                    div()
                        .absolute()
                        .top(px(cell / 2.0 - 20.0))
                        .left(px(cell / 2.0 - 20.0))
                        .size(px(40.0))
                        .rounded_full()
                        .bg(colors.modal_backdrop.gpui())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::element_selected(Icon::Play, icons::SIZE_MENU, ON_SCRIM)),
                ),
                _ => tile,
            },
            // The bottom-right chip seat: a video states
            // its duration there, a GIF its badge, the
            // conversation tile's GIF word on the same
            // scrim chip, so the two moving kinds never
            // borrow each other's mark.
            TileDisc::Duration => match item.kind {
                MediaKind::Video { .. } | MediaKind::Gif { .. } if !item.view_once => tile.child(
                    div()
                        .absolute()
                        .right(px(theme.spacing.s1_5))
                        .bottom(px(theme.spacing.s1))
                        .px(px(theme.spacing.s1_5))
                        .py(px(theme.spacing.half))
                        .rounded(px(theme.radius.tiny))
                        .bg(colors.modal_backdrop.gpui())
                        .text_color(ON_SCRIM.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .child(match &item.kind {
                            MediaKind::Video { duration_secs } => format_duration(*duration_secs),
                            kind => kind.label(locale).to_string(),
                        }),
                ),
                _ => tile,
            },
            TileDisc::Starred => {
                if item.starred {
                    tile.child(
                        div()
                            .absolute()
                            .left(px(theme.spacing.s1_5))
                            .bottom(px(theme.spacing.s1))
                            .child(icons::element_selected(
                                Icon::Star,
                                icons::SIZE_BADGE,
                                colors.warning,
                            )),
                    )
                } else {
                    tile
                }
            }
            TileDisc::Progress => match item.progress {
                Some(progress) => {
                    let fraction =
                        if progress.is_finite() { progress.clamp(0.0, 1.0) } else { 0.0 };
                    tile.child(
                        div()
                            .absolute()
                            .left(px(0.0))
                            .bottom(px(0.0))
                            .w(px(cell * fraction))
                            .h(px(3.0))
                            .bg(colors.accent.gpui()),
                    )
                }
                None => tile,
            },
            // Gallery tiles carry no favorite disc; that disc
            // belongs to the sticker picker cell.
            TileDisc::Favorite => tile,
            TileDisc::Selection => {
                if state.selecting {
                    tile.child(
                        div()
                            .absolute()
                            .top(px(theme.spacing.s2))
                            .left(px(theme.spacing.s2))
                            .size(px(22.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(if selected { colors.accent } else { colors.popup }.gpui())
                            .border_1()
                            .border_color(colors.hairline.gpui())
                            .when(selected, |disc| {
                                disc.child(icons::element_resting(
                                    Icon::Check,
                                    icons::SIZE_BADGE,
                                    colors.on_accent,
                                ))
                            }),
                    )
                } else {
                    tile
                }
            }
        };
    }
    let id = item.id;
    let selecting = state.selecting;
    let tile = tile
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _event, _window, cx| {
                on_action(this, MediaAction::OpenItemMenu(id), cx);
            }),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            if selecting {
                on_action(this, MediaAction::ToggleSelect(id), cx);
            } else {
                on_action(this, MediaAction::OpenItem(id), cx);
            }
        }));
    with_tile_keyboard(tile, id, state, cx, on_action)
}

/// One tap on a gallery row: the action it fires and
/// whether the tap stops there instead of bubbling to
/// the row under it.
#[derive(Debug, Clone, PartialEq)]
struct GalleryRowTap {
    /// The action the tap fires.
    action: MediaAction,
    /// The tap stops at its control, never reaching
    /// the row's own tap handler.
    stop_propagation: bool,
}

/// Which tap one press on a gallery row stands as. The
/// trailing menu control stands inside the row, so its
/// tap must stop there: bubbling into the row also
/// fired the row's own tap, and asking for a document
/// or link row's menu downloaded the document or
/// opened the link beside the menu (in selection mode
/// it toggled the pick instead), where the egui docs
/// row's context menu never runs the row's download.
/// A tap on the row itself opens the item, or toggles
/// the pick while selecting, and bubbles on.
fn gallery_row_tap(id: MediaId, selecting: bool, on_menu: bool) -> GalleryRowTap {
    if on_menu {
        GalleryRowTap { action: MediaAction::OpenItemMenu(id), stop_propagation: true }
    } else if selecting {
        GalleryRowTap { action: MediaAction::ToggleSelect(id), stop_propagation: false }
    } else {
        GalleryRowTap { action: MediaAction::OpenItem(id), stop_propagation: false }
    }
}

/// Document and link rows: icon disc, title over subtitle,
/// menu control at the trailing edge.
fn gallery_row<T: 'static>(
    theme: Theme,
    locale: Locale,
    state: &GalleryState,
    item: &MediaItem,
    index: usize,
    weak: &gpui::WeakEntity<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let global = matches!(state.scope, GalleryScope::Global);
    let (icon, title, subtitle) = gallery_row_heading(state, item, locale);
    let focused = register_gallery_row_stop(index, state, item, locale);
    let meta = if global && !item.chat_name.is_empty() {
        format!("{} \u{b7} {} \u{b7} {}", item.chat_name, item.sender, item.date_label)
    } else {
        format!("{} \u{b7} {}", item.sender, item.date_label)
    };
    let id = item.id;
    let selecting = state.selecting;
    let selected = state.selection.contains(&item.id);
    let menu_tap = gallery_row_tap(id, selecting, true);
    let row_tap = gallery_row_tap(id, selecting, false);
    let row = div()
        .id(("media-row", index))
        .role(Role::Button)
        .aria_label(title.clone())
        .aria_selected(selected)
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .when(selected, |row| row.bg(colors.chip_active.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .child(
            div()
                .size(px(theme.layout.avatar_header))
                .flex_none()
                .rounded(px(theme.radius.small))
                .bg(colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(icon, icons::SIZE_MENU, colors.text_secondary)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.half))
                .child(
                    div()
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.body2))
                        .child(title),
                )
                .when(!subtitle.is_empty(), |col| {
                    col.child(
                        div()
                            .overflow_hidden()
                            .truncate()
                            .text_size(px(theme.type_scale.caption))
                            .text_color(colors.text_secondary.gpui())
                            .child(subtitle),
                    )
                })
                .child(
                    div()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(colors.text_faint.gpui())
                        .child(meta),
                ),
        )
        .when(item.starred, |row| {
            row.child(icons::element_selected(Icon::Star, icons::SIZE_ROW, colors.warning))
        })
        .child(
            div()
                .id(("media-row-menu", index))
                .size(px(theme.layout.hit_target_min))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|style| style.bg(colors.bg_tile.gpui()))
                .child(icons::element_resting(
                    Icon::MoreVert,
                    icons::SIZE_MENU,
                    colors.text_secondary,
                ))
                .on_click(crate::r#virtual::dispatch(
                    weak,
                    on_action,
                    menu_tap.action,
                    menu_tap.stop_propagation,
                )),
        )
        .on_click(crate::r#virtual::dispatch(
            weak,
            on_action,
            row_tap.action,
            row_tap.stop_propagation,
        ));
    with_tile_keyboard_weak(row, id, state, weak, on_action)
}

fn gallery_rows<T: 'static>(
    props: &GalleryProps<'_>,
    visible: &[&MediaItem],
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> (AnyElement, bool) {
    let theme = props.theme;
    let weak = cx.entity().downgrade();
    if crate::r#virtual::virtualizes(visible.len()) {
        // Harvest every row's stop in painted order
        // before the list closure stands, off-screen
        // rows included, the grid harvest's row twin,
        // cache replay included.
        let mut focused_item = None;
        if focus_collection_active() {
            let locale = props.locale;
            let selecting = props.state.selecting;
            let links_tab = props.state.tab == GalleryTab::Links;
            let state = props.state;
            let stops = harvest_gallery_stops(
                &GALLERY_HARVEST,
                |key| gallery_rows_harvest_matches(key, locale, selecting, links_tab, visible),
                || gallery_rows_harvest_key(locale, selecting, links_tab, visible),
                visible.len(),
                |index| {
                    let _ = register_gallery_row_stop(index, state, visible[index], locale);
                },
            );
            let focused = collecting_focused_stop();
            focused_item = focused.as_deref().and_then(|focused| {
                stops
                    .iter()
                    .find(|(stop, _)| &*stop.id == focused)
                    .map(|(_, index)| *index)
            });
        }
        let focused_stop = collecting_focused_stop();
        // Variable row heights over the flattened items:
        // only the visible window builds, the snapshot owned
        // so the list closure never borrows the caller.
        let items: Vec<crate::r#virtual::RowThunk<T>> = visible
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let item = (*item).clone();
                let state = props.state.clone();
                let locale = props.locale;
                let focused_stop = focused_stop.clone();
                let thunk: crate::r#virtual::RowThunk<T> = std::rc::Rc::new(move |weak| {
                    collect_closure_ring(focused_stop.as_deref(), || {
                        gallery_row(theme, locale, &state, &item, index, weak, on_action)
                            .into_any_element()
                    })
                });
                thunk
            })
            .collect();
        // Keyed by scope, tab and query: another chat,
        // tab or search opens at the top; the visible
        // ids remeasure a same-length swap.
        let revision: Vec<u64> = visible.iter().map(|item| item.id.0).collect();
        let body = crate::r#virtual::paint_items(
            &props.state.rows_scroll,
            items,
            weak,
            true,
            gallery_key(props.state),
            revision,
        );
        // Tab landing on a row reveals it, once per
        // landing, after paint_items syncs the scroll
        // so the reveal answers for the rows about to
        // paint.
        if focus_collection_active() {
            props
            .state
            .rows_scroll
            .reveal_focused_named(focused_item, collecting_focused_name());
        }
        return (
            div().flex_1().min_h(px(0.0)).py(px(theme.spacing.s2)).child(body).into_any_element(),
            true,
        );
    }
    let rows: Vec<AnyElement> = visible
        .iter()
        .enumerate()
        .map(|(index, item)| {
            gallery_row(theme, props.locale, props.state, item, index, &weak, on_action)
                .into_any_element()
        })
        .collect();
    (div().py(px(theme.spacing.s2)).flex().flex_col().children(rows).into_any_element(), false)
}

/// The item context menu, anchored top-right of the gallery
/// until the shell's anchored popover lands. Rows and gating
/// are [`item_menu_rows`]; metrics are the context menu's.
/// Every row registers a focus stop in painted order while
/// the shell collects, so Tab traps inside the menu and the
/// ring paints on the standing row.
fn item_menu<T: 'static>(
    props: &GalleryProps<'_>,
    item: &MediaItem,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let colors = theme.colors;
    let rows: Vec<AnyElement> = item_menu_rows(item)
        .iter()
        .enumerate()
        .map(|(index, action)| {
            let action = *action;
            let id = item.id;
            let label = action.label(item.starred, props.locale);
            let focused = register_item_menu_stop(index, item, action, props.locale);
            a11y::menu_item(label, false)
                .apply(
                    div()
                        .id(format!("media-item-menu-row-{index}"))
                        .when(focused, |row| {
                            row.border_2().border_color(colors.focus_ring.gpui())
                        })
                        .h(px(CONTEXT_ROW_H))
                        .px(px(theme.spacing.s4))
                        .flex()
                        .items_center()
                        .rounded(px(theme.radius.micro))
                        .text_size(px(theme.type_scale.body2))
                        .text_color(
                            if action.danger() {
                                colors.context_menu_danger
                            } else {
                                colors.text_primary
                            }
                            .gpui(),
                        )
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.context_menu_hover().gpui()))
                        .child(label)
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            on_action(this, MediaAction::Item { id, action }, cx);
                        })),
                )
                .into_any_element()
        })
        .collect();
    a11y::menu(i18n::t("gallery.menu", props.locale).to_owned()).apply(
        div()
            .id("media-item-menu")
            .absolute()
            .top(px(theme.layout.header))
            .right(px(theme.spacing.s4))
            .w(px(ITEM_MENU_W))
            .py(px(CONTEXT_PAD_Y))
            .flex()
            .flex_col()
            .bg(colors.context_menu.gpui())
            .border_1()
            .border_color(colors.hairline.gpui())
            .rounded(px(theme.radius.panel))
            .shadow_lg()
            .children(rows),
    )
}

// ----------------------------------------------------------------
// Viewer render
// ----------------------------------------------------------------

/// Render the viewer overlay: scrim, sender header with the
/// item actions, the stage (photo contain with zoom, video
/// poster with play and seek), caption, and the thumbnail
/// strip. Fills its parent; the caller renders it as the top
/// layer and feeds Escape and arrows through [`ViewerState`]
/// and [`GalleryState::escape`]. Its images scope their own
/// `image_cache(retain_all("media-viewer"))`, nested inside
/// the gallery cache when embedded, so closing the viewer
/// drops the full-size decode. The header, stage, arrows,
/// transport or play disc, the note line beside the
/// transport, the looping GIF's badge, the caption
/// line under the stage, zoom and strip controls
/// register focus stops in painted order while the shell
/// collects, every strip cell included however far
/// outside the painted window it stands, so Tab traps
/// inside the viewer and walks the whole strip, the
/// stage doors standing with the chrome hidden too; the
/// overflow sheet collects apart and parks, so the shell
/// traps Tab on the sheet while it stands.
pub fn render_viewer<T: 'static>(
    props: &ViewerProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let state = props.state;
    let item = props.item;
    let viewable: Vec<MediaId> = props.strip.iter().map(|entry| entry.id).collect();
    let position = state.position_in(&viewable).map(|index| index + 1);
    // The viewer owns the whole surface it stands on: full
    // width and height, flexing inside a row parent and
    // allowed to shrink to it, so header, stage and strip
    // center on the real width instead of huddling at the
    // widest child's measure on the left.
    let mut root = div()
        .w(px(props.width))
        .max_w_full()
        .h_full()
        .flex_1()
        .min_w(px(0.0))
        .relative()
        .flex()
        .flex_col()
        .bg(colors.modal_backdrop.gpui())
        .text_color(ON_SCRIM.gpui());
    if state.chrome {
        root = root.child(viewer_header(props, position, cx, on_action));
    }
    root = root.child(viewer_stage(props, &viewable, cx, on_action));
    if state.chrome {
        if !item.caption.trim().is_empty() && !item.view_once {
            // The caption line is a stop after the
            // stage doors in painted order, ahead of
            // the strip it stands above, named by the
            // caption itself, its click claiming the
            // ring instead of falling through. It
            // stands with the chrome, so hiding the
            // chrome unpaints it and parks its ring,
            // the strip's rule. The 2 pt ring seat is
            // reserved from the first paint, its width
            // taken out of the padding and its rest
            // colour transparent, so the line, the
            // stage above it and the strip below it
            // never shift when the ring lands.
            let caption_focused = register_viewer_caption_stop(&item.caption);
            root = root.child(
                a11y::status(item.caption.trim().to_owned()).apply(
                    div()
                        .id("media-viewer-caption")
                        .w_full()
                        .flex_none()
                        .px(px(theme.spacing.s6 - 2.0))
                        .py(px(theme.spacing.s2 - 2.0))
                        .flex()
                        .justify_center()
                        .border_2()
                        .border_color(
                            if caption_focused {
                                theme.colors.focus_ring
                            } else {
                                Color::TRANSPARENT
                            }
                            .gpui(),
                        )
                        .text_size(px(theme.type_scale.body2))
                        .line_height(px(theme.type_scale.leading_body2))
                        .cursor_pointer()
                        .child(item.caption.clone())
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            cx.stop_propagation();
                            on_action(this, MediaAction::ViewerCaption, cx);
                        })),
                ),
            );
        }
        root = root.child(viewer_strip(props, cx, on_action));
        if state.overflow_open {
            // Last child so the sheet paints over the
            // stage it hangs above, anchored under the
            // header's right edge like the egui sheet.
            // Its stops collect apart from the viewer
            // stops around them and park for the shell's
            // sheet trap.
            let focused = collecting_focused_stop();
            let (sheet, sheet_stops) = collect_focus_stops(focused.as_deref(), || {
                viewer_overflow_menu(props, cx, on_action)
            });
            store_gallery_viewer_overflow_focus_stops(if sheet.is_some() {
                sheet_stops
            } else {
                Vec::new()
            });
            if let Some(sheet) = sheet {
                root = root.child(sheet);
            }
        } else {
            store_gallery_viewer_overflow_focus_stops(Vec::new());
        }
    } else {
        store_gallery_viewer_overflow_focus_stops(Vec::new());
    }
    image_cache(retain_all("media-viewer")).child(root).into_any_element()
}

fn viewer_header<T: 'static>(
    props: &ViewerProps<'_>,
    position: Option<usize>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let theme = props.theme;
    let item = props.item;
    let id = item.id;
    let ink = ON_SCRIM;
    div()
        .w_full()
        .flex_none()
        .h(px(theme.layout.header))
        .px(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(icon_button(
            theme,
            "media-viewer-close",
            Icon::X,
            false,
            ink,
            i18n::t("common.close", props.locale),
            MediaAction::ViewerClose,
            cx,
            on_action,
        ))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .child(
                    div()
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.body))
                        .font_weight(FontWeight::MEDIUM)
                        .child(item.sender.clone()),
                )
                .child(div().text_size(px(theme.type_scale.caption)).child(match position {
                    // The standing item left the strip (a
                    // delete settled under the open viewer):
                    // the date alone stands, never a
                    // position zero of the remaining total.
                    Some(position) => i18n::tf(
                        "viewer.position",
                        props.locale,
                        &[
                            ("date", &item.date_label),
                            ("position", &position.to_string()),
                            ("total", &props.strip.len().to_string()),
                        ],
                    ),
                    None => item.date_label.clone(),
                })),
        )
        // Star, download and forward share the egui top
        // bar's gating: a view-once item carries none of
        // them, and a channel carries no star or forward,
        // the item menu's rule. The star's label flips
        // with the item, as the egui bar's does.
        .when(forward_eligible(item), |header| {
            header.child(icon_button(
                theme,
                "media-viewer-star",
                Icon::Star,
                item.starred,
                ink,
                i18n::t(if item.starred { "menu.unstar" } else { "menu.star" }, props.locale),
                MediaAction::Item { id, action: ItemAction::ToggleStar },
                cx,
                on_action,
            ))
        })
        .when(download_eligible(item), |header| {
            header.child(icon_button(
                theme,
                "media-viewer-download",
                Icon::Download,
                false,
                ink,
                i18n::t("menu.save_to_device", props.locale),
                MediaAction::Item { id, action: ItemAction::Download },
                cx,
                on_action,
            ))
        })
        .when(forward_eligible(item), |header| {
            header.child(icon_button(
                theme,
                "media-viewer-forward",
                Icon::Forward,
                false,
                ink,
                i18n::t("gallery.forward", props.locale),
                MediaAction::Item { id, action: ItemAction::Forward },
                cx,
                on_action,
            ))
        })
        .when(!viewer_overflow_rows(item).is_empty(), |header| {
            header.child(icon_button(
                theme,
                "media-viewer-overflow",
                Icon::MoreVert,
                props.state.overflow_open,
                ink,
                i18n::t("conversation.more_options", props.locale),
                MediaAction::ViewerToggleOverflow,
                cx,
                on_action,
            ))
        })
        .child(icon_button(
            theme,
            "media-viewer-fullscreen",
            if props.state.fullscreen { Icon::FullscreenExit } else { Icon::Fullscreen },
            false,
            ink,
            crate::status::s(
                if props.state.fullscreen { "viewer.exit_fullscreen" } else { "viewer.fullscreen" },
                props.locale,
            ),
            MediaAction::ViewerToggleFullscreen,
            cx,
            on_action,
        ))
}

/// The viewer's overflow sheet under the header: the
/// [`viewer_overflow_rows`] in a 208 pt menu at the
/// egui sheet's measure, rows at the context menu's
/// height. `None` when no row applies, so an open flag
/// left standing over an item the rows left paints
/// nothing instead of an empty sheet.
fn viewer_overflow_menu<T: 'static>(
    props: &ViewerProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Option<Stateful<Div>> {
    let theme = props.theme;
    let colors = theme.colors;
    let rows = viewer_overflow_rows(props.item);
    if rows.is_empty() {
        return None;
    }
    let id = props.item.id;
    let cells: Vec<AnyElement> = rows
        .iter()
        .enumerate()
        .map(|(index, action)| {
            let action = *action;
            let label = action.label(props.locale);
            let focused = register_viewer_overflow_stop(index, props.item, action, props.locale);
            a11y::menu_item(label, false)
                .apply(
                    div()
                        .id(format!("media-viewer-overflow-row-{index}"))
                        .when(focused, |row| {
                            row.border_2().border_color(colors.focus_ring.gpui())
                        })
                        .h(px(CONTEXT_ROW_H))
                        .px(px(theme.spacing.s4))
                        .flex()
                        .items_center()
                        .rounded(px(theme.radius.micro))
                        .text_size(px(theme.type_scale.body2))
                        .text_color(colors.text_primary.gpui())
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.context_menu_hover().gpui()))
                        .child(label)
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            cx.stop_propagation();
                            on_action(this, MediaAction::ViewerOverflow { id, action }, cx);
                        })),
                )
                .into_any_element()
        })
        .collect();
    Some(
        a11y::menu(i18n::t("conversation.more_options", props.locale).to_owned()).apply(
            div()
                .id("media-viewer-overflow-menu")
                .absolute()
                .top(px(theme.layout.header + theme.spacing.s1))
                .right(px(theme.spacing.s3))
                .w(px(208.0))
                .py(px(CONTEXT_PAD_Y))
                .flex()
                .flex_col()
                .bg(colors.context_menu.gpui())
                .border_1()
                .border_color(colors.hairline.gpui())
                .rounded(px(theme.radius.panel))
                .shadow_lg()
                .children(cells),
        ),
    )
}

/// The stage measure for a viewer `width` wide: 86 percent
/// of the surface, floored so a narrow window still stages
/// a usable photo, height at the settled 0.72 ratio. The
/// placeholder and the contain image share this measure, so
/// centering holds with or without pixels.
fn viewer_stage_size(width: f32) -> (f32, f32) {
    // A stray non-finite width rests at the
    // floor instead of staging infinite.
    let width = if width.is_finite() { width } else { 0.0 };
    // A huge finite width caps instead of
    // staging an infinite measure.
    let stage_w = (width * 0.86).clamp(240.0, 16_384.0);
    let stage_h = (stage_w * 0.72).max(200.0);
    (stage_w, stage_h)
}

/// What chrome the viewer's video stage wears, the
/// egui `paint_video_stage` branch order: a failure
/// speaks first, a GIF looping under autoplay wears
/// only its badge once a frame presents (nothing while
/// the first frame still decodes), any other standing
/// player takes the transport, and no player yet
/// leaves the poster's play disc as the fetch gesture.
/// View-once and non-video items wear none of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewerVideoChrome {
    Transport,
    GifBadge,
    FailureNote,
    PlayDisc,
    None,
}

fn viewer_video_chrome(
    is_video: bool,
    view_once: bool,
    playback: Option<&crate::status::VideoPlayback>,
) -> ViewerVideoChrome {
    if !is_video || view_once {
        return ViewerVideoChrome::None;
    }
    let Some(playback) = playback else {
        return ViewerVideoChrome::PlayDisc;
    };
    if playback.gif_loop {
        if playback.failed.is_some() {
            return ViewerVideoChrome::FailureNote;
        }
        if playback.frame.is_some() {
            return ViewerVideoChrome::GifBadge;
        }
        return ViewerVideoChrome::None;
    }
    ViewerVideoChrome::Transport
}

fn viewer_stage<T: 'static>(
    props: &ViewerProps<'_>,
    viewable: &[MediaId],
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let theme = props.theme;
    let state = props.state;
    let item = props.item;
    let (stage_w, stage_h) = viewer_stage_size(props.width);
    let media: AnyElement = if let Some(frame) = props
        .playback
        .and_then(|playback| playback.frame.clone())
        .filter(|_| item.kind.has_playback() && !item.view_once)
    {
        sized_image(
            theme,
            &frame,
            crate::asset_cache::ImageClass::Media,
            stage_w,
            stage_h,
            ObjectFit::Contain,
        )
    } else if item.view_once {
        stage_placeholder(
            theme,
            Icon::LooksOne,
            i18n::t("gallery.view_once_opens", props.locale),
            stage_w,
            stage_h,
        )
        .into_any_element()
    } else {
        match (item.load, item.viewer_source()) {
            (LoadState::Ready, Some(source)) => {
                let zoom = if matches!(item.kind, MediaKind::Photo) { state.zoom } else { 1.0 };
                sized_image(
                    theme,
                    source,
                    crate::asset_cache::ImageClass::Media,
                    stage_w * zoom,
                    stage_h * zoom,
                    ObjectFit::Contain,
                )
            }
            (LoadState::Loading, _) => stage_placeholder(
                theme,
                Icon::Image,
                i18n::t("gallery.loading", props.locale),
                stage_w,
                stage_h,
            )
            .into_any_element(),
            (LoadState::Failed, _) => {
                let label = if item.kind.has_playback() {
                    i18n::t("viewer.video_failed", props.locale)
                } else {
                    i18n::t("viewer.photo_failed", props.locale)
                };
                stage_placeholder(theme, Icon::Block, label, stage_w, stage_h).into_any_element()
            }
            (LoadState::NotDownloaded, _) => stage_placeholder(
                theme,
                Icon::Download,
                i18n::t("gallery.download_to_view", props.locale),
                stage_w,
                stage_h,
            )
            .into_any_element(),
            (LoadState::Ready, None) => stage_placeholder(
                theme,
                Icon::Image,
                item.kind.label(props.locale),
                stage_w,
                stage_h,
            )
            .into_any_element(),
        }
    };
    // The stage registers ahead of the doors painted
    // over it, its click's chrome toggle in painted
    // order, and paints the ring on its own edge.
    let (stage_focused, stage_label) = register_viewer_stage_stop(state.chrome, props.locale);
    let mut stage = a11y::button(stage_label).apply(
        div()
            .id("media-viewer-stage")
            .w_full()
            .flex_1()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .when(stage_focused, |stage| {
                stage.border_2().border_color(theme.colors.focus_ring.gpui())
            })
            .cursor_pointer()
            .child(media)
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, MediaAction::ViewerToggleChrome, cx);
            })),
    );
    if state.has_previous(viewable) {
        stage = stage.child(viewer_arrow(theme, true, props.locale, cx, on_action));
    }
    if state.has_next(viewable) {
        stage = stage.child(viewer_arrow(theme, false, props.locale, cx, on_action));
    }
    match viewer_video_chrome(item.kind.has_playback(), item.view_once, props.playback) {
        ViewerVideoChrome::Transport => {
            let playback = props.playback.expect("transport chrome stands on a player");
            // The real transport, inside the stage's
            // bottom edge, the egui bar rule for rule.
            let transport = crate::video_stage::TransportState {
                playing: playback.playing,
                position_secs: playback.position_secs,
                duration_secs: playback.duration_secs,
                muted: playback.muted,
                fullscreen: playback.fullscreen,
            };
            let mut foot = div()
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .flex()
                .flex_col()
                .child(crate::video_stage::render_transport(
                    theme,
                    props.locale,
                    &transport,
                    props.width,
                    cx,
                    move |this, action, cx| {
                        on_action(this, MediaAction::ViewerTransport(action), cx);
                    },
                    &mut |id, label, action| register_viewer_transport_stop(id, label, action),
                ));
            if let Some(note) = playback.failed.as_deref().or(playback.audio_note.as_deref()) {
                // The note line under the transport is
                // a stop after the transport controls
                // in painted order, its click claiming
                // the ring instead of toggling the
                // chrome behind it.
                let note_focused = register_viewer_audio_note_stop(note);
                foot = foot.child(crate::video_stage::render_audio_note(
                    theme,
                    note,
                    note_focused,
                    cx,
                    move |this, cx| {
                        on_action(this, MediaAction::ViewerAudioNote, cx);
                    },
                ));
            }
            stage = stage.child(foot);
        }
        ViewerVideoChrome::GifBadge => {
            // The looping GIF's whole chrome: the badge
            // at the frame's lower-left, the egui seat.
            // No transport, no disc, no toggle. The
            // badge is a stop after the arrows in
            // painted order, named by the word it
            // paints, its click claiming the ring
            // instead of toggling the chrome behind it.
            // The 2 pt ring seat is reserved from the
            // first paint: the badge is an absolute
            // overlay with no padding to take the width
            // out of, so it comes out of the offsets
            // instead and the rest colour stands
            // transparent, the word holding its 10 pt
            // and 8 pt seat and the badge never growing
            // or moving when the ring lands.
            let (badge_focused, badge_label) = register_viewer_gif_badge_stop(props.locale);
            stage = stage.child(
                a11y::status(badge_label).apply(
                    div()
                        .id("media-viewer-gif-badge")
                        .absolute()
                        .left(px(10.0 - 2.0))
                        .bottom(px(8.0 - 2.0))
                        .border_2()
                        .border_color(
                            if badge_focused {
                                theme.colors.focus_ring
                            } else {
                                Color::TRANSPARENT
                            }
                            .gpui(),
                        )
                        .text_size(px(theme.type_scale.caption))
                        .text_color(ON_SCRIM.gpui())
                        .cursor_pointer()
                        .child(badge_label)
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            cx.stop_propagation();
                            on_action(this, MediaAction::ViewerGifBadge, cx);
                        })),
                ),
            );
        }
        ViewerVideoChrome::FailureNote => {
            // A looping GIF that failed speaks its
            // failure and wears nothing else, the egui
            // branch order. The line is the same note
            // stop the transport foot carries, so Tab
            // lands on the words here too.
            if let Some(note) = props.playback.and_then(|playback| playback.failed.as_deref()) {
                let note_focused = register_viewer_audio_note_stop(note);
                stage = stage.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .child(crate::video_stage::render_audio_note(
                            theme,
                            note,
                            note_focused,
                            cx,
                            move |this, cx| {
                                on_action(this, MediaAction::ViewerAudioNote, cx);
                            },
                        )),
                );
            }
        }
        ViewerVideoChrome::PlayDisc => {
            // No player yet: the poster stage's play
            // disc is the fetch (or retry) gesture.
            let (play_focused, play_label) = register_viewer_play_stop(props.locale);
            stage = stage.child(
                a11y::button(play_label).apply(
                    div()
                        .id("media-viewer-play-disc")
                        .absolute()
                        .left(px((props.width - 64.0) / 2.0))
                        .top(px(180.0))
                        .size(px(64.0))
                        .rounded_full()
                        .bg(theme.colors.modal_backdrop.gpui())
                        .when(play_focused, |disc| {
                            disc.border_2().border_color(theme.colors.focus_ring.gpui())
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icons::element_resting(Icon::Play, icons::SIZE_LARGE, ON_SCRIM))
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            cx.stop_propagation();
                            on_action(this, MediaAction::ViewerTogglePlay, cx);
                        })),
                ),
            );
        }
        ViewerVideoChrome::None => {}
    }
    if matches!(item.kind, MediaKind::Photo) && state.chrome {
        stage = stage.child(
            div()
                .absolute()
                .right(px(theme.spacing.s4))
                .bottom(px(theme.spacing.s4))
                .flex()
                .gap(px(theme.spacing.s1))
                .child(icon_button(
                    theme,
                    "media-viewer-zoom-out",
                    Icon::Minus,
                    false,
                    ON_SCRIM,
                    i18n::t("attach.location_zoom_out", props.locale),
                    MediaAction::ViewerZoomOut,
                    cx,
                    on_action,
                ))
                .child(icon_button(
                    theme,
                    "media-viewer-zoom-reset",
                    Icon::FullscreenExit,
                    false,
                    ON_SCRIM,
                    i18n::t("viewer.reset_zoom", props.locale),
                    MediaAction::ViewerZoomReset,
                    cx,
                    on_action,
                ))
                .child(icon_button(
                    theme,
                    "media-viewer-zoom-in",
                    Icon::Plus,
                    false,
                    ON_SCRIM,
                    i18n::t("attach.location_zoom_in", props.locale),
                    MediaAction::ViewerZoomIn,
                    cx,
                    on_action,
                )),
        );
    }
    stage
}

/// One stage arrow disc, stepping the strip the way
/// its click and its focus stop both dispatch. The
/// click stops at the disc, never falling through to
/// the stage's chrome toggle behind it, the play
/// disc's nested-control rule.
fn viewer_arrow<T: 'static>(
    theme: Theme,
    previous: bool,
    locale: Locale,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Stateful<Div> {
    let (focused, label) = register_viewer_arrow_stop(previous, locale);
    let arrow = a11y::button(label).apply(
        div()
            .id(if previous { "media-viewer-previous" } else { "media-viewer-next" })
            .absolute()
            .top(px(180.0))
            .size(px(44.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.colors.modal_backdrop.gpui())
            .when(focused, |disc| {
                disc.border_2().border_color(theme.colors.focus_ring.gpui())
            })
            .cursor_pointer()
            .child(icons::element_resting(
                if previous { Icon::ChevronLeft } else { Icon::ChevronRight },
                icons::SIZE_LARGE,
                ON_SCRIM,
            ))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                cx.stop_propagation();
                on_action(
                    this,
                    if previous { MediaAction::ViewerPrevious } else { MediaAction::ViewerNext },
                    cx,
                );
            })),
    );
    if previous {
        arrow.left(px(theme.spacing.s4))
    } else {
        arrow.right(px(theme.spacing.s4))
    }
}

/// The slice of the thumbnail strip that stands on
/// stage: every thumb while they fit, else a window of
/// `capacity` centred on the current item and clamped
/// to both ends, so the standing thumb is always the
/// bordered one on screen. The strip used to centre the
/// whole row and clip both ends symmetrically, which
/// hid the current thumb entirely once a conversation
/// carried more media than the surface is wide.
fn viewer_strip_window(total: usize, current: usize, capacity: usize) -> std::ops::Range<usize> {
    if total <= capacity || capacity == 0 {
        return 0..total;
    }
    let current = current.min(total - 1);
    let start = current.saturating_sub(capacity / 2).min(total - capacity);
    start..start + capacity
}

/// The strip window a Tab landing reveals: the
/// current item's window while the ring stands
/// elsewhere or on a cell that window already paints,
/// else the window shifted the least that paints the
/// ringed cell, the ringed cell standing at the edge
/// it entered from, the scroll reveal's nearest rule
/// over the window. A ring naming no standing cell
/// reveals nothing, the current window standing
/// whole, and a strip that fits paints whole under
/// every ring.
fn viewer_strip_reveal_window(
    total: usize,
    current: usize,
    focused: Option<usize>,
    capacity: usize,
) -> std::ops::Range<usize> {
    let window = viewer_strip_window(total, current, capacity);
    let Some(focused) = focused.filter(|focused| *focused < total) else {
        return window;
    };
    if window.contains(&focused) {
        window
    } else if focused < window.start {
        // The ringed cell stands left of the window,
        // itself the new left edge; the window keeps
        // its capacity inside the strip because the
        // ringed cell stands before a window start
        // the strip end already clamped.
        focused..focused + capacity
    } else {
        // The ringed cell stands right of the window,
        // itself the new right edge; its index past
        // the window end keeps the start inside the
        // strip the same way.
        focused + 1 - capacity..focused + 1
    }
}

fn viewer_strip<T: 'static>(
    props: &ViewerProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let thumb = 56.0;
    let capacity = if props.width.is_finite() {
        (((props.width - theme.spacing.s4 * 2.0 + GRID_GAP) / (thumb + GRID_GAP)).floor()
            as usize)
            .min(256)
    } else {
        1
    };
    let current_index = props
        .strip
        .iter()
        .position(|entry| entry.id == props.state.current)
        .unwrap_or(0);
    // Every strip cell registers its stop in strip
    // order, the cells outside the painted window
    // included, so Tab walks the whole strip; a
    // landing outside the current item's window
    // reveals its cell through the shifted window
    // below, the ring painting on the cell it names.
    // The reveal latches per landing: it stands while
    // the ring and the current item hold, and the
    // current item moving under the held ring spends
    // it, the window following the current thumb
    // again. Outside a collection a screenshot paint
    // reveals no landing and leaves the latch whole,
    // the standing paint exact.
    register_viewer_strip_stops(props.strip, props.locale);
    let focused_stop = collecting_focused_stop();
    let focused_index = crate::r#virtual::stop_suffix(
        focused_stop.as_deref(),
        &["media-viewer-strip-"],
    )
    .filter(|index| *index < props.strip.len());
    let window = if focus_collection_active() {
        props.state.strip_reveal.window(
            props.strip.len(),
            current_index,
            props.state.current,
            focused_index.map(|index| (index, props.strip[index].id)),
            capacity.max(1),
        )
    } else {
        viewer_strip_window(props.strip.len(), current_index, capacity.max(1))
    };
    let window_start = window.start;
    let cells: Vec<AnyElement> = props.strip[window]
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let index = window_start + index;
            let current = entry.id == props.state.current;
            let stop_id = format!("media-viewer-strip-{index}");
            let focused = focused_stop.as_deref() == Some(stop_id.as_str());
            let content: AnyElement = match entry.tile_source() {
                Some(source) => sized_image(
                    theme,
                    source,
                    crate::asset_cache::ImageClass::Media,
                    thumb,
                    thumb,
                    ObjectFit::Cover,
                ),
                _ => stage_placeholder(theme, Icon::Image, "", thumb, thumb).into_any_element(),
            };
            let id = entry.id;
            div()
                .id(stop_id)
                .role(Role::Button)
                .aria_label(gallery_cell_label(entry, props.locale))
                .size(px(thumb))
                .flex_none()
                .rounded(px(theme.radius.micro))
                .overflow_hidden()
                .cursor_pointer()
                .when(current, |cell| cell.border_2().border_color(colors.accent.gpui()))
                .when(focused, |cell| {
                    cell.border_2().border_color(colors.focus_ring.gpui())
                })
                .child(content)
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::ViewerJump(id), cx);
                }))
                .into_any_element()
        })
        .collect();
    // Centered under the stage like the native strip; a
    // strip wider than the surface clips symmetrically
    // instead of running off the right edge.
    div()
        .w_full()
        .flex_none()
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s3))
        .flex()
        .justify_center()
        .gap(px(GRID_GAP))
        .overflow_hidden()
        .children(cells)
}

// ----------------------------------------------------------------
// Attach and staged render
// ----------------------------------------------------------------

/// Render the attach menu as a floating surface. The caller
/// anchors it above the composer attach button and owns
/// dismissal; rows the chat disables paint faint and answer
/// no click. Returns an empty element while closed.
pub fn render_attach<T: 'static>(
    props: &AttachProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    if !props.state.open {
        return div();
    }
    let rows: Vec<AnyElement> = AttachKind::ALL
        .iter()
        .enumerate()
        .map(|(index, kind)| {
            let kind = *kind;
            let disabled = props.disabled.contains(&kind);
            let highlighted = props.state.highlighted == Some(index);
            let row = div()
                .id(("media-attach-row", index))
                .role(Role::Button)
                .aria_label(kind.label(props.locale))
                .h(px(CONTEXT_ROW_H))
                .px(px(theme.spacing.s4))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .rounded(px(theme.radius.micro))
                .text_size(px(theme.type_scale.body2))
                .text_color(if disabled { colors.text_faint } else { colors.text_primary }.gpui())
                .when(highlighted && !disabled, |row| row.bg(colors.menu_hover().gpui()))
                .child(
                    div()
                        .size(px(theme.layout.hit_target_min))
                        .flex_none()
                        .rounded_full()
                        .bg(colors.bg_tile.gpui())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::element_resting(
                            kind.icon(),
                            icons::SIZE_MENU,
                            if disabled { colors.text_faint } else { colors.accent },
                        )),
                )
                .child(div().flex_1().child(kind.label(props.locale)));
            if disabled {
                row.into_any_element()
            } else {
                row.cursor_pointer()
                    .hover(|style| style.bg(colors.menu_hover().gpui()))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, MediaAction::Attach(kind), cx);
                    }))
                    .into_any_element()
            }
        })
        .collect();
    surface(theme).w(px(260.0)).py(px(theme.layout.menu_pad_y)).flex().flex_col().children(rows)
}

/// Render the staged tray above the composer: thumbnails
/// with remove controls, the caption field, the view-once
/// toggle when it applies, and Send. An empty tray renders
/// nothing; staging itself is the caller's file flow.
pub fn render_staged<T: 'static, I: AsRef<StagedItem>>(
    props: &StagedProps<'_, I>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    if props.items.is_empty() {
        return div().into_any_element();
    }
    let tile = 72.0;
    let stops = staged_focus_stops_by(
        || props.items.iter().map(|entry| (entry.as_ref().id, entry.as_ref().kind)),
        props.items.len(),
        props.locale,
        props.sending,
    );
    // The words no stop names stand beside the stops
    // in the same locale, shared whole per paint.
    let words = staged_locale_words(props.locale);
    // The tile row stands as the iterator the row
    // children read whole over the caller entry
    // slice the props borrow, no reference list or
    // element list collecting between the standing
    // entries and their tiles. The row builds
    // before the caption row below, so the tile
    // stops register in painted order ahead of the
    // caption, view-once and Send stops, the order
    // the collected list painted in. The stop
    // cursor walks the standing stops in the same
    // painted order beside the tiles, so each tile
    // and the tail behind it read their stops
    // direct where they stand, no scan over the
    // standing stops per control or row; the
    // cursor rests at the end marker where the
    // stops drifted from the tiles, and each
    // control and row behind it shares its drift
    // stop whole from the standing words there,
    // with no scan over the standing stops either
    // way.
    let stop_pos = std::cell::Cell::new(0usize);
    let tile_row = div()
        .flex()
        .gap(px(theme.spacing.s3))
        .overflow_hidden()
        .children(props.items.iter().map(|entry| {
            let item = entry.as_ref();
            let content: AnyElement = match &item.thumb {
                Some(source) => sized_image(
                    theme,
                    source,
                    crate::asset_cache::ImageClass::Media,
                    tile,
                    tile,
                    ObjectFit::Cover,
                ),
                None => {
                    tile_placeholder(theme, Icon::Document, item.kind.label(props.locale), tile)
                        .into_any_element()
                }
            };
            let id = item.id;
            let editable = staged_photo_editable(item);
            // The tile stops stand direct at the
            // cursor, in painted order, while they
            // answer this tile's actions; a drift
            // rests the cursor at its end marker and
            // every control behind it builds its
            // stop direct instead of scanning for
            // it.
            let width = if editable { 3 } else { 1 };
            let pos = stop_pos.get();
            let tile_stops: Option<&[StagedFocusStop]> = if pos == usize::MAX {
                None
            } else {
                match stops.get(pos..pos + width) {
                    Some([edit, remove, hd])
                        if editable
                            && edit.action == MediaAction::EditStaged(id)
                            && remove.action == MediaAction::RemoveStaged(id)
                            && hd.action == MediaAction::ToggleStagedHd(id) =>
                    {
                        stop_pos.set(pos + width);
                        Some(&stops[pos..pos + width])
                    }
                    Some([remove])
                        if !editable && remove.action == MediaAction::RemoveStaged(id) =>
                    {
                        stop_pos.set(pos + width);
                        Some(&stops[pos..pos + width])
                    }
                    _ => {
                        stop_pos.set(usize::MAX);
                        None
                    }
                }
            };
            // The tile element id and word are the
            // standing stop's own shared paint forms,
            // read direct off the tile stops at the
            // cursor: a repaint formats no tile id,
            // builds no label copy, scans no standing
            // stops and registers no stop by a fresh
            // string, cloning each standing word
            // cheaply instead. Where the stops
            // drifted from the tiles, a stop set
            // built from these same items cannot
            // reach, the control shares its drift
            // stop whole, built once where it first
            // stood with its id word shared from the
            // standing tile ids and its label the
            // locale word, the HD chip's label
            // included, and registers that stop
            // whole, so the control still paints
            // and collects if the two ever drift,
            // no control builds its stop per paint
            // and no control scans the standing
            // stops for its stop.
            let tile_stop = |index: usize,
                             control: u8,
                             action: MediaAction,
                             prefix: &str,
                             fallback: &dyn Fn() -> &'static str| {
                let direct = tile_stops
                    .and_then(|slice| slice.get(index))
                    .filter(|stop| stop.action == action);
                match direct {
                    Some(stop) => {
                        register_staged_stop(stop);
                        (stop.element_id.clone(), stop.word.clone(), true)
                    }
                    None => {
                        let stop = staged_drift_tile_stop(
                            control,
                            prefix,
                            id,
                            props.locale,
                            action,
                            fallback,
                        );
                        register_staged_stop(&stop);
                        (stop.element_id.clone(), stop.word.clone(), true)
                    }
                }
            };
            // The tile's controls are siblings, never a
            // button inside a button: the edit surface
            // covers the photo, the remove badge and the
            // HD chip stand over it, and each is its own
            // focus stop in that painted order, the egui
            // tray's separately focusable tile and badge.
            let mut tile_div = div()
                .relative()
                .size(px(tile))
                .rounded(px(theme.radius.small))
                .overflow_hidden()
                .bg(colors.bg_tile.gpui())
                .child(content);
            if editable {
                let (stop_id, stop_word, _) = tile_stop(
                    0,
                    0,
                    MediaAction::EditStaged(id),
                    "staged-edit-",
                    &|| i18n::t("composer.edit_photo", props.locale),
                );
                let ring = props.focused_stop == Some(&*stop_id);
                tile_div = tile_div.child(
                    div()
                        .id(stop_id)
                        .role(Role::Button)
                        .aria_label(stop_word)
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .size(px(tile))
                        .rounded(px(theme.radius.small))
                        .cursor_pointer()
                        .when(ring, |surface| surface.border_2().border_color(colors.accent.gpui()))
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            on_action(this, MediaAction::EditStaged(id), cx);
                        })),
                );
            }
            let (remove_id, remove_word, _) = tile_stop(
                if editable { 1 } else { 0 },
                1,
                MediaAction::RemoveStaged(id),
                "staged-remove-",
                &|| i18n::t("common.remove", props.locale),
            );
            let remove_ring = props.focused_stop == Some(&*remove_id);
            tile_div = tile_div.child(
                div()
                    .id(remove_id)
                    .role(Role::Button)
                    .aria_label(remove_word)
                    .absolute()
                    .top(px(theme.spacing.s1))
                    .right(px(theme.spacing.s1))
                    .size(px(22.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(colors.modal_backdrop.gpui())
                    .cursor_pointer()
                    .when(remove_ring, |badge| badge.border_2().border_color(colors.accent.gpui()))
                    .child(icons::element_resting(Icon::X, icons::SIZE_BADGE, ON_SCRIM))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, MediaAction::RemoveStaged(id), cx);
                    })),
            );
            if editable {
                // The HD chip on the staged photo itself,
                // the egui stage preview's top-bar pill at
                // tray scale: on rests on the accent, off
                // on the scrim, and its hint rides the
                // description. A GIF never offers it; only
                // an editable photo is capped.
                let (hd_id, hd_word, hd_stood) = tile_stop(
                    2,
                    2,
                    MediaAction::ToggleStagedHd(id),
                    "staged-hd-",
                    &|| i18n::t("editor.hd", props.locale),
                );
                let hd_ring = props.focused_stop == Some(&*hd_id);
                tile_div = tile_div.child(
                    div()
                        .id(hd_id)
                        .role(Role::Button)
                        .aria_label(hd_word.clone())
                        .aria_description(words.hd_hint.clone())
                        .aria_selected(item.hd)
                        .absolute()
                        .bottom(px(theme.spacing.s1))
                        .right(px(theme.spacing.s1))
                        .w(px(36.0))
                        .h(px(22.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if item.hd { theme.colors.accent } else { theme.colors.modal_backdrop }
                            .gpui())
                        .text_size(px(theme.type_scale.caption))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if item.hd { theme.colors.on_accent } else { ON_SCRIM }.gpui())
                        .cursor_pointer()
                        .when(hd_ring, |chip| chip.border_2().border_color(colors.accent.gpui()))
                        .child(if hd_stood {
                            hd_word
                        } else {
                            i18n::t("editor.hd", props.locale).into()
                        })
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            on_action(this, MediaAction::ToggleStagedHd(id), cx);
                        })),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.s1))
                .child(tile_div)
                .child(
                    div()
                        .w(px(tile))
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(colors.text_secondary.gpui())
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(colors.text_faint.gpui())
                        .child(item.size_label.clone()),
                )
                .into_any_element()
        }));
    // The caption field, the view-once toggle and Send
    // paint below the tiles in that order and register
    // as focus stops in the same order, with the egui
    // wording in the standing locale: the caption is a
    // text input carrying its value and hint, the
    // view-once toggle a selected button under its
    // long description, Send a button that rests
    // disabled, answering no click and leaving the
    // stops, while a send stands.
    // The tail stops stand direct behind the
    // tiles at the stop cursor, where the standing
    // tail already names them, so each row
    // registers and its element id and word clone
    // off its standing stop with no pass over the
    // standing stops, no scan per row or word and
    // no copy built from the standing word; where
    // the stops drifted from the tiles, a stop
    // set built from these same items cannot
    // reach, each row shares its drift tail stop
    // whole, built once from the literal id and
    // the standing locale or Send word, instead
    // of building it per paint or scanning the
    // standing stops for it. The rows
    // stamp their role and accessible name direct,
    // the tile controls' own form, so the
    // accessibility node owns the same shared word
    // the paint owns instead of a string copy of
    // it: the caption a text input carrying its
    // value, its hint speaking as the name alone
    // and never stamped again as a placeholder,
    // the view-once toggle a toggled button under
    // its long name, and Send a plain button, its
    // disabled state answering no click while a
    // send stands.
    let tail_pos = stop_pos.get();
    let direct_tail = if tail_pos == usize::MAX {
        None
    } else {
        staged_tail_direct(&stops[tail_pos..])
    };
    // The direct tail validates slot by slot
    // against the tray standing now, the view-once
    // offer, the sending leg and the Send count
    // among them: a slot that stands registers its
    // standing stop whole, a missing slot builds
    // direct beside the rows that read it, and a
    // slot the tray no longer names, a toggle no
    // longer offered or a Send behind a standing
    // send, registers nothing. A missing slot
    // shares its drift tail stop whole, built
    // once where it first stood, instead of
    // building it per paint. An empty tray
    // builds no tail slot at all.
    let first_kind = props.items.first().map(|entry| entry.as_ref().kind);
    let stands = staged_direct_tail_stands(
        direct_tail,
        props.items.len(),
        first_kind,
        props.sending,
        props.locale,
    );
    let (direct_caption, direct_view_once, direct_send) =
        direct_tail.unwrap_or((None, None, None));
    let built_caption = (!props.items.is_empty() && !stands[0])
        .then(|| staged_drift_caption_stop(props.locale));
    let built_view_once = (view_once_offered_for(props.items.len(), first_kind)
        && !stands[1])
        .then(|| staged_drift_view_once_stop(props.locale));
    let built_send = (!props.items.is_empty() && !props.sending && !stands[2])
        .then(|| staged_drift_send_stop(props.items.len(), props.locale));
    let caption_stop = if stands[0] {
        direct_caption
    } else {
        built_caption.as_deref()
    };
    let view_once_stop = if stands[1] {
        direct_view_once
    } else {
        built_view_once.as_deref()
    };
    let send_stop = if stands[2] {
        direct_send
    } else {
        built_send.as_deref()
    };
    if let Some(stop) = caption_stop {
        register_staged_stop(stop);
    }
    let caption_hint = caption_stop
        .map(|stop| stop.word.clone())
        .unwrap_or_else(|| i18n::t("attach.caption_hint", props.locale).into());
    let caption_id = caption_stop
        .map(|stop| stop.element_id.clone())
        .unwrap_or_else(|| "media-staged-caption".into());
    let caption_empty = props.caption.is_empty();
    // The caption value stands shared whole while
    // it stands, cloned for the accessibility
    // value and the painted child alike instead
    // of copying the caller string into both.
    let caption_value = staged_caption_value(props.caption);
    let caption_ring = props.caption_focused || props.focused_stop == Some("media-staged-caption");
    let caption_field = div()
        .id(caption_id)
        .role(Role::TextInput)
        .aria_label(caption_hint.clone())
        .aria_value(caption_value.clone())
        .min_h(px(theme.layout.search_pill))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2_5))
        .flex()
        .items_center()
        .rounded(px(theme.radius.small))
        .bg(colors.bg_search.gpui())
        .border_1()
        .border_color(if caption_ring { colors.accent } else { colors.border }.gpui())
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .truncate()
                .text_size(px(theme.type_scale.body2))
                .text_color(
                    if caption_empty { colors.text_secondary } else { colors.text_primary }.gpui(),
                )
                .child(if caption_empty {
                    caption_hint
                } else {
                    caption_value
                }),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, MediaAction::FocusField(FieldId::Caption), cx);
        }));
    let mut tray = surface(theme)
        .p(px(theme.layout.popover_padding))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s3))
        .child(tile_row)
        .child(caption_field);
    if view_once_offered_for(
        props.items.len(),
        props.items.first().map(|entry| entry.as_ref().kind),
    ) {
        if let Some(stop) = view_once_stop {
            register_staged_stop(stop);
        }
        let on = props.items[0].as_ref().view_once;
        let ring = props.focused_stop == Some("media-staged-view-once");
        let view_once_word = view_once_stop
            .map(|stop| stop.word.clone())
            .unwrap_or_else(|| i18n::t("attach.view_once", props.locale).into());
        let view_once_id = view_once_stop
            .map(|stop| stop.element_id.clone())
            .unwrap_or_else(staged_view_once_element_id);
        tray = tray.child(
            div()
                .id(view_once_id)
                .role(Role::Button)
                .aria_label(view_once_word)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .py(px(theme.spacing.s2_5))
                .px(px(theme.spacing.s2))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .rounded(px(theme.radius.small))
                .cursor_pointer()
                .when(ring, |row| row.border_1().border_color(colors.accent.gpui()))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(theme.type_scale.body2))
                        .text_color(colors.text_primary.gpui())
                        .child(words.view_once_short.clone()),
                )
                .child(
                    div()
                        .w(px(40.0))
                        .h(px(24.0))
                        .flex_none()
                        .relative()
                        .rounded_full()
                        .bg(if on { colors.accent } else { colors.bg_search }.gpui())
                        .child(
                            div()
                                .absolute()
                                .top(px(2.0))
                                .left(px(if on { 18.0 } else { 2.0 }))
                                .size(px(20.0))
                                .rounded_full()
                                .bg(colors.popup.gpui())
                                .border_1()
                                .border_color(colors.hairline.gpui()),
                        ),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::ToggleStagedViewOnce, cx);
                })),
        );
    }
    if let Some(stop) = send_stop {
        register_staged_stop(stop);
    }
    // The Send word and element id stand on the
    // standing stop the same way, the count already
    // riding the word for an album, so the paint
    // formats no send word of its own; while a send
    // stands no Send stop stands, and the sending
    // word and the literal element id stand in the
    // locale words and the literal ids instead,
    // shared whole per paint the same way.
    let send_label = if props.sending {
        words.sending.clone()
    } else {
        send_stop
            .map(|stop| stop.word.clone())
            .unwrap_or_else(|| staged_send_label(props.items.len(), false, props.locale).into())
    };
    let send_id = send_stop
        .map(|stop| stop.element_id.clone())
        .unwrap_or_else(staged_send_element_id);
    let send_ring = !props.sending && props.focused_stop == Some("media-staged-send");
    let send_button = div()
        .id(send_id)
        .role(Role::Button)
        .aria_label(send_label.clone())
        .px(px(theme.spacing.s5))
        .py(px(theme.spacing.s2_5))
        .rounded(px(theme.radius.button_medium))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::MEDIUM)
        .when(send_ring, |button| button.border_2().border_color(colors.text_primary.gpui()))
        .child(send_label);
    let send_button = if props.sending {
        send_button
            .bg(colors.bg_search.gpui())
            .text_color(colors.text_faint.gpui())
            .cursor(gpui::CursorStyle::OperationNotAllowed)
    } else {
        send_button
            .bg(colors.accent.gpui())
            .text_color(colors.on_accent.gpui())
            .cursor_pointer()
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, MediaAction::SendStaged, cx);
            }))
    };
    tray.child(div().flex().justify_end().child(send_button)).into_any_element()
}

// ----------------------------------------------------------------
// Emoji, sticker and GIF picker render
// ----------------------------------------------------------------

/// Render the picker panel: tabs, search, then the open tab's
/// grid. The caller anchors it above the composer. Sticker
/// and GIF thumbnails scope one `image_cache(retain_all(..))`;
/// the GIF tab is local only and says so in its empty state.
/// Every painted control registers a focus stop in painted
/// order while the shell collects, so Tab traps inside the
/// popover and Enter dispatches the standing stop, the
/// modal pattern; outside a collection no ring paints.
/// The picker scroll body's height: the standard
/// 320 pt, yielding when the caller's available height
/// cannot hold the tab strip, the search field and
/// the body together, never under a usable floor. A
/// stray measure rests at the standard height.
#[must_use]
pub fn picker_scroll_height(max_height: Option<f32>) -> f32 {
    match max_height {
        Some(height) if height.is_finite() => (height - 160.0).clamp(96.0, 320.0),
        _ => 320.0,
    }
}

pub fn render_picker<T: 'static>(
    props: &PickerProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let state = props.state;
    let tabs: Vec<AnyElement> = PickerTab::ALL
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            let tab = *tab;
            let active = state.tab == tab;
            let stop_id = format!("media-picker-tab-{index}");
            let focused = register_focus_stop(
                &stop_id,
                tab.label(props.locale),
                MediaAction::SelectPickerTab(tab),
            );
            div()
                .id(stop_id)
                .role(Role::Button)
                .aria_label(tab.label(props.locale))
                .aria_selected(active)
                .when(focused, |tab| tab.border_2().border_color(colors.focus_ring.gpui()))
                .flex_1()
                .h(px(TAB_H))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(theme.spacing.half))
                .cursor_pointer()
                .child(
                    div()
                        .text_size(px(theme.type_scale.body2))
                        .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                        .text_color(
                            if active { colors.text_primary } else { colors.text_secondary }.gpui(),
                        )
                        .child(tab.label(props.locale)),
                )
                .child(
                    div().w_full().h(px(2.0)).bg(if active {
                        colors.accent
                    } else {
                        colors.border
                    }
                    .gpui()),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::SelectPickerTab(tab), cx);
                }))
                .into_any_element()
        })
        .collect();
    // The search field builds before the body so its
    // stop registers in painted order, tabs then
    // search then the open tab's controls.
    let search = search_field(
        theme,
        "media-picker-search",
        &state.query,
        state.tab.search_hint(props.locale),
        FieldId::PickerSearch,
        SearchTarget::Picker,
        props.locale,
        cx,
        on_action,
    );
    // The body sections are the scroll body's direct
    // children, grid rows included, and the body names
    // the child the Tab ring stands on: landing on a
    // cell below the fold scrolls its row into view.
    let (body, focused_child) = match state.tab {
        PickerTab::Emoji => emoji_body(props, cx, on_action),
        PickerTab::Stickers => sticker_body(props, cx, on_action),
        PickerTab::Gifs => gif_body(props, cx, on_action),
    };
    if focus_collection_active() {
        state
            .scroll
            .reveal_focused_child_named(focused_child, collecting_focused_name());
    }
    let panel = surface(theme)
        .w(px(props.width))
        .flex()
        .flex_col()
        .child(div().px(px(theme.spacing.s4)).pt(px(theme.spacing.s3)).flex().children(tabs))
        .child(div().px(px(theme.spacing.s4)).py(px(theme.spacing.s3)).child(search))
        .child(
            div()
                .id("media-picker-scroll")
                .h(px(picker_scroll_height(props.max_height)))
                .overflow_y_scroll()
                .track_scroll(state.scroll.handle())
                .flex()
                .flex_col()
                .children(body),
        );
    image_cache(retain_all("media-picker")).child(panel).into_any_element()
}

fn emoji_body<T: 'static>(
    props: &PickerProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let colors = theme.colors;
    let state = props.state;
    let categories: Vec<AnyElement> = EmojiCategory::ALL
        .iter()
        .enumerate()
        .map(|(index, category)| {
            let category = *category;
            let active = state.category == category && state.query.trim().is_empty();
            let stop_id = format!("media-emoji-category-{index}");
            let focused = register_focus_stop(
                &stop_id,
                category.label(props.locale),
                MediaAction::SelectEmojiCategory(category),
            );
            div()
                .id(stop_id)
                .role(Role::Button)
                .aria_label(category.label(props.locale))
                .aria_selected(active)
                .size(px(theme.layout.hit_target_min))
                .flex_none()
                .rounded_full()
                .when(focused, |disc| disc.border_2().border_color(colors.focus_ring.gpui()))
                .flex()
                .items_center()
                .justify_center()
                .when(active, |disc| disc.bg(colors.chip_active.gpui()))
                .cursor_pointer()
                .hover(|style| style.bg(colors.bg_search.gpui()))
                .child(icons::element(
                    category.icon(),
                    icons::SIZE_MENU,
                    if active { colors.accent } else { colors.text_secondary },
                    active,
                ))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::SelectEmojiCategory(category), cx);
                }))
                .into_any_element()
        })
        .collect();
    let visible = state.visible_emoji(props.emojis);
    let content: Vec<AnyElement> = if visible.is_empty() {
        let (title, body) = if !state.query.trim().is_empty() {
            (
                i18n::tf("gallery.no_results_for", props.locale, &[("query", state.query.trim())]),
                i18n::t("gallery.try_different_search", props.locale).to_string(),
            )
        } else if state.category == EmojiCategory::Recent {
            (
                i18n::t("picker.no_recent_emoji_title", props.locale).to_string(),
                i18n::t("picker.no_recent_emoji_body", props.locale).to_string(),
            )
        } else {
            (
                i18n::t("picker.no_emoji_title", props.locale).to_string(),
                i18n::t("picker.no_emoji_body", props.locale).to_string(),
            )
        };
        vec![empty_state(theme, Icon::Smile, title, body).into_any_element()]
    } else {
        // A stray pane width rests at an empty cell
        // instead of painting a negative or non-finite grid.
        let cell = if props.width.is_finite() {
            ((props.width - theme.spacing.s4 * 2.0) / EMOJI_COLS as f32).clamp(0.0, 16_384.0)
        } else {
            0.0
        };
        let rows: Vec<AnyElement> = visible
            .chunks(EMOJI_COLS)
            .enumerate()
            .map(|(row_index, chunk)| {
                let cells: Vec<AnyElement> = chunk
                    .iter()
                    .enumerate()
                    .map(|(col_index, entry)| {
                        // The cell paints and inserts the
                        // toned glyph, the egui picker rule.
                        let glyph = apply_skin_tone(&entry.glyph, state.skin_tone);
                        let stop_id = format!(
                            "media-emoji-cell-{}",
                            row_index.saturating_mul(EMOJI_COLS).saturating_add(col_index)
                        );
                        let focused = register_focus_stop(
                            &stop_id,
                            &entry.name,
                            MediaAction::PickEmoji(glyph.clone()),
                        );
                        div()
                            .id(stop_id)
                            .role(Role::Button)
                            .aria_label(entry.name.clone())
                            .size(px(cell))
                            .flex_none()
                            .rounded(px(theme.radius.small))
                            .when(focused, |cell| {
                                cell.border_2().border_color(colors.focus_ring.gpui())
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(theme.type_scale.headline1))
                            .cursor_pointer()
                            .hover(|style| style.bg(colors.bg_search.gpui()))
                            .child(glyph.clone())
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                on_action(this, MediaAction::PickEmoji(glyph.clone()), cx);
                            }))
                            .into_any_element()
                    })
                    .collect();
                div().px(px(theme.spacing.s4)).flex().children(cells).into_any_element()
            })
            .collect();
        rows
    };
    // The tone row paints under the grid, so it
    // builds after the cells and its stops register
    // last, in painted order.
    let tones: Vec<AnyElement> = SkinTone::ALL
        .iter()
        .enumerate()
        .map(|(index, tone)| {
            let tone = *tone;
            let active = state.skin_tone == tone;
            let stop_id = format!("media-skin-tone-{index}");
            let focused = register_focus_stop(
                &stop_id,
                tone.label(props.locale),
                MediaAction::SetSkinTone(tone),
            );
            div()
                .id(stop_id)
                .role(Role::Button)
                .aria_label(tone.label(props.locale))
                .aria_selected(active)
                .size(px(theme.layout.hit_target_min))
                .flex_none()
                .rounded_full()
                .when(focused, |disc| disc.border_2().border_color(colors.focus_ring.gpui()))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(theme.type_scale.body))
                .when(active, |disc| disc.bg(colors.chip_active.gpui()))
                .cursor_pointer()
                .hover(|style| style.bg(colors.bg_search.gpui()))
                .child(format!("\u{270b}{}", tone.modifier()))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::SetSkinTone(tone), cx);
                }))
                .into_any_element()
        })
        .collect();
    let focused = collecting_focused_stop();
    let focused_child = if crate::r#virtual::stop_suffix(
        focused.as_deref(),
        &["media-emoji-category-"],
    )
    .is_some()
    {
        Some(0)
    } else if let Some(index) =
        crate::r#virtual::stop_suffix(focused.as_deref(), &["media-emoji-cell-"])
            .filter(|index| *index < visible.len())
    {
        Some(1 + index / EMOJI_COLS)
    } else if crate::r#virtual::stop_suffix(focused.as_deref(), &["media-skin-tone-"]).is_some() {
        Some(1 + content.len())
    } else {
        None
    };
    let mut sections = vec![
        div()
            .px(px(theme.spacing.s4))
            .pb(px(theme.spacing.s2))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s1))
            .overflow_hidden()
            .children(categories)
            .into_any_element(),
    ];
    sections.extend(content);
    sections.push(
        div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s2))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s1))
            .child(
                div()
                    .flex_1()
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.text_secondary.gpui())
                    .child(i18n::t("emoji.skin_tone", props.locale)),
            )
            .children(tones)
            .into_any_element(),
    );
    (sections, focused_child)
}

fn sticker_body<T: 'static>(
    props: &PickerProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let colors = theme.colors;
    let state = props.state;
    // A standing query searches every pack, so no pack
    // chip stands selected over results it does not own;
    // clearing the query re-seats the open pack. The
    // synced sections carry no names, so they stand
    // aside while searching rather than pretending to
    // be searched, the egui rule.
    let searching = !state.query.trim().is_empty();
    let synced_stand = !searching
        && (!props.synced_favorites.is_empty() || !props.synced_recents.is_empty());
    if props.packs.is_empty() && !synced_stand {
        return (
            vec![empty_state(
                theme,
                Icon::Sticker,
                i18n::t("picker.no_stickers_title", props.locale).to_string(),
                i18n::t("pickers.no_packs_yet", props.locale).to_string(),
            )
            .into_any_element()],
            None,
        );
    }
    // The synced sections sit above the local packs,
    // separate from them: favorites and recents are
    // the account's stickers, the packs below are this
    // device's files, the egui sections whole. Each
    // section shows only when non-empty.
    let cell = if props.width.is_finite() {
        ((props.width - theme.spacing.s4 * 2.0 - GRID_GAP * (STICKER_COLS - 1) as f32)
            / STICKER_COLS as f32)
            .clamp(0.0, 16_384.0)
    } else {
        0.0
    };
    let mut synced_sections: Vec<AnyElement> = Vec::new();
    if synced_stand {
        for (section, label_key, items) in [
            (0usize, "pickers.favorites", props.synced_favorites),
            (1usize, "pickers.recents", props.synced_recents),
        ] {
            if items.is_empty() {
                continue;
            }
            synced_sections.push(
                div()
                    .px(px(theme.spacing.s4))
                    .pb(px(theme.spacing.s2))
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.text_secondary.gpui())
                    .child(i18n::t(label_key, props.locale).to_string())
                    .into_any_element(),
            );
            let row_total = items.len().div_ceil(STICKER_COLS);
            for (row_index, chunk) in items.chunks(STICKER_COLS).enumerate() {
                let cells: Vec<AnyElement> = chunk
                    .iter()
                    .enumerate()
                    .map(|(col_index, item)| {
                        let index =
                            row_index.saturating_mul(STICKER_COLS).saturating_add(col_index);
                        let label = i18n::t("stickers.sticker", props.locale).to_string();
                        let content: AnyElement = match &item.thumb {
                            Some(source) => sized_image(
                                theme,
                                source,
                                crate::asset_cache::ImageClass::Sticker,
                                cell,
                                cell,
                                ObjectFit::Contain,
                            ),
                            None => tile_placeholder(theme, Icon::Sticker, &label, cell)
                                .into_any_element(),
                        };
                        let stop_id = format!("media-synced-sticker-cell-{section}-{index}");
                        // Only a landed tile is a control:
                        // a tile still fetching has nothing
                        // to send yet, so it registers no
                        // stop and takes no click.
                        let focused = item.sendable
                            && register_focus_stop(
                                &stop_id,
                                &label,
                                MediaAction::PickSyncedSticker(item.filehash.clone()),
                            );
                        let filehash = item.filehash.clone();
                        let sendable = item.sendable;
                        div()
                            .id(stop_id)
                            .role(Role::Button)
                            .aria_label(label)
                            .size(px(cell))
                            .flex_none()
                            .rounded(px(theme.radius.small))
                            .when(focused, |cell| {
                                cell.border_2().border_color(colors.focus_ring.gpui())
                            })
                            .overflow_hidden()
                            .when(sendable, |cell| {
                                cell.cursor_pointer()
                                    .hover(|style| style.bg(colors.bg_search.gpui()))
                            })
                            .child(content)
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                if sendable {
                                    on_action(
                                        this,
                                        MediaAction::PickSyncedSticker(filehash.clone()),
                                        cx,
                                    );
                                }
                            }))
                            .into_any_element()
                    })
                    .collect();
                synced_sections.push(
                    div()
                        .px(px(theme.spacing.s4))
                        .when(row_index + 1 < row_total, |row| row.mb(px(GRID_GAP)))
                        .pb(px(theme.spacing.s2))
                        .flex()
                        .gap(px(GRID_GAP))
                        .children(cells)
                        .into_any_element(),
                );
            }
        }
    }
    let synced_children = synced_sections.len();
    let mut pack_row: Vec<AnyElement> = vec![pack_chip(
        theme,
        0,
        None,
        i18n::t("picker.favorites_recents", props.locale).to_string(),
        state.pack.is_none() && !searching,
        None,
        cx,
        on_action,
    )];
    for (index, pack) in props.packs.iter().enumerate() {
        let initial =
            pack.name.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default();
        pack_row.push(pack_chip(
            theme,
            index + 1,
            Some(initial),
            pack.name.clone(),
            state.pack == Some(index) && !searching,
            Some(index),
            cx,
            on_action,
        ));
    }
    let visible = state.visible_stickers(props.packs);
    let content: Vec<AnyElement> = if visible.is_empty() {
        let (title, body) = if !state.query.trim().is_empty() {
            (
                i18n::tf("gallery.no_results_for", props.locale, &[("query", state.query.trim())]),
                i18n::t("gallery.try_different_search", props.locale).to_string(),
            )
        } else if state.pack.is_none() {
            (
                i18n::t("picker.no_favorite_stickers_title", props.locale).to_string(),
                i18n::t("picker.no_favorite_stickers_body", props.locale).to_string(),
            )
        } else {
            (
                i18n::t("picker.no_stickers_title", props.locale).to_string(),
                i18n::t("picker.pack_empty_body", props.locale).to_string(),
            )
        };
        vec![empty_state(theme, Icon::Sticker, title, body).into_any_element()]
    } else {
        let row_total = visible.len().div_ceil(STICKER_COLS);
        let rows: Vec<AnyElement> = visible
            .chunks(STICKER_COLS)
            .enumerate()
            .map(|(row_index, chunk)| {
                let cells: Vec<AnyElement> = chunk
                    .iter()
                    .enumerate()
                    .map(|(col_index, sticker)| {
                        let index = row_index.saturating_mul(STICKER_COLS).saturating_add(col_index);
                        let content: AnyElement = match &sticker.thumb {
                            Some(source) => sized_image(
                                theme,
                                source,
                                crate::asset_cache::ImageClass::Sticker,
                                cell,
                                cell,
                                ObjectFit::Contain,
                            ),
                            None => tile_placeholder(theme, Icon::Sticker, &sticker.label, cell)
                                .into_any_element(),
                        };
                        let id = sticker.id;
                        let stop_id = format!("media-sticker-cell-{index}");
                        let focused = register_focus_stop(
                            &stop_id,
                            &sticker.label,
                            MediaAction::PickSticker(id),
                        );
                        let favorite_label = i18n::t(
                            if sticker.favorite {
                                "profile.remove_favorite"
                            } else {
                                "profile.add_favorite"
                            },
                            props.locale,
                        );
                        let favorite_id = format!("media-sticker-favorite-{index}");
                        let favorite_focused = register_focus_stop(
                            &favorite_id,
                            favorite_label,
                            MediaAction::ToggleStickerFavorite(id),
                        );
                        div()
                            .relative()
                            .size(px(cell))
                            .flex_none()
                            .child(
                                div()
                                    .id(stop_id)
                                    .role(Role::Button)
                                    .aria_label(sticker.label.clone())
                                    .size(px(cell))
                                    .rounded(px(theme.radius.small))
                                    .when(focused, |cell| {
                                        cell.border_2().border_color(colors.focus_ring.gpui())
                                    })
                                    .overflow_hidden()
                                    .cursor_pointer()
                                    .hover(|style| style.bg(colors.bg_search.gpui()))
                                    .child(content)
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        on_action(this, MediaAction::PickSticker(id), cx);
                                    })),
                            )
                            // The favorite disc keeps the top
                            // right anchor and paint rank of
                            // TileDisc::Favorite, the same in
                            // the favorites grid and a pack.
                            .child(
                                div()
                                    .id(favorite_id)
                                    .role(Role::Button)
                                    .aria_label(favorite_label)
                                    .absolute()
                                    .top(px(theme.spacing.s1))
                                    .right(px(theme.spacing.s1))
                                    .size(px(24.0))
                                    .rounded_full()
                                    .when(favorite_focused, |disc| {
                                        disc.border_2().border_color(colors.focus_ring.gpui())
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(icons::element(
                                        Icon::Star,
                                        icons::SIZE_ROW,
                                        if sticker.favorite {
                                            colors.warning
                                        } else {
                                            colors.text_faint
                                        },
                                        sticker.favorite,
                                    ))
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        on_action(this, MediaAction::ToggleStickerFavorite(id), cx);
                                    })),
                            )
                            .into_any_element()
                    })
                    .collect();
                div()
                    .px(px(theme.spacing.s4))
                    .when(row_index + 1 < row_total, |row| row.mb(px(GRID_GAP)))
                    .flex()
                    .gap(px(GRID_GAP))
                    .children(cells)
                    .into_any_element()
            })
            .collect();
        rows
    };
    let pack_name = state.pack.and_then(|index| props.packs.get(index)).map_or_else(
        || i18n::t("picker.favorites_recents", props.locale).to_string(),
        |pack| {
            format!(
                "{} \u{b7} {}",
                pack.name,
                i18n::tf(
                    "stickers.pack_count",
                    props.locale,
                    &[("count", &pack.stickers.len().to_string())],
                )
            )
        },
    );
    let focused = collecting_focused_stop();
    // The synced rows stand ahead of the pack row, so
    // every later child index shifts by their count; a
    // synced cell names its own section and index, and
    // its row is the label plus the rows before it.
    let synced_focused_child = focused.as_deref().and_then(|stop| {
        let rest = stop.strip_prefix("media-synced-sticker-cell-")?;
        let (section, index) = rest.split_once('-')?;
        let section: usize = section.parse().ok()?;
        let index: usize = index.parse().ok()?;
        let mut child = 0usize;
        for (standing, items) in
            [(0usize, props.synced_favorites), (1usize, props.synced_recents)]
        {
            if items.is_empty() || searching {
                continue;
            }
            if standing == section {
                return (index < items.len()).then_some(child + 1 + index / STICKER_COLS);
            }
            child += 1 + items.len().div_ceil(STICKER_COLS);
        }
        None
    });
    let focused_child = if synced_focused_child.is_some() {
        synced_focused_child
    } else if crate::r#virtual::stop_suffix(focused.as_deref(), &["media-sticker-pack-"]).is_some()
    {
        Some(synced_children)
    } else {
        crate::r#virtual::stop_suffix(
            focused.as_deref(),
            &["media-sticker-cell-", "media-sticker-favorite-"],
        )
        .filter(|index| *index < visible.len())
        .map(|index| synced_children + 2 + index / STICKER_COLS)
    };
    let mut sections = synced_sections;
    if !props.packs.is_empty() {
        sections.push(
            div()
                .px(px(theme.spacing.s4))
                .pb(px(theme.spacing.s2))
                .flex()
                .gap(px(theme.spacing.s2))
                .overflow_hidden()
                .children(pack_row)
                .into_any_element(),
        );
        sections.push(
            div()
                .px(px(theme.spacing.s4))
                .pb(px(theme.spacing.s2))
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_secondary.gpui())
                .child(pack_name)
                .into_any_element(),
        );
        sections.extend(content);
    }
    (sections, focused_child)
}

#[allow(clippy::too_many_arguments)]
fn pack_chip<T: 'static>(
    theme: Theme,
    index: usize,
    glyph: Option<String>,
    label: String,
    active: bool,
    pack: Option<usize>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let colors = theme.colors;
    let stop_id = format!("media-sticker-pack-{index}");
    let focused = register_focus_stop(&stop_id, &label, MediaAction::SelectStickerPack(pack));
    div()
        .id(stop_id)
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(active)
        .size(px(40.0))
        .flex_none()
        .rounded(px(theme.radius.small))
        .when(focused, |chip| chip.border_2().border_color(colors.focus_ring.gpui()))
        .flex()
        .items_center()
        .justify_center()
        .text_color(if active { colors.accent } else { colors.text_secondary }.gpui())
        .when(active, |chip| chip.bg(colors.chip_active.gpui()))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(glyph.is_none(), |chip| {
            chip.child(icons::element_resting(
                Icon::Star,
                icons::SIZE_MENU,
                if active { colors.accent } else { colors.text_secondary },
            ))
        })
        .when_some(glyph, |chip, glyph| chip.child(glyph))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, MediaAction::SelectStickerPack(pack), cx);
        }))
        .into_any_element()
}

fn gif_body<T: 'static>(
    props: &PickerProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let colors = theme.colors;
    let visible = props.state.visible_gifs(props.gifs);
    if visible.is_empty() {
        let (title, body) = if !props.state.query.trim().is_empty() {
            (
                i18n::tf(
                    "gallery.no_results_for",
                    props.locale,
                    &[("query", props.state.query.trim())],
                ),
                i18n::t("picker.gif_search_scope", props.locale).to_string(),
            )
        } else {
            (
                i18n::t("picker.gif_empty_title", props.locale).to_string(),
                i18n::t("picker.gif_empty_body", props.locale).to_string(),
            )
        };
        return (vec![empty_state(theme, Icon::Play, title, body).into_any_element()], None);
    }
    // A stray pane width rests at an empty cell
    // instead of painting a negative or non-finite grid.
    let cell_w = if props.width.is_finite() {
        ((props.width - theme.spacing.s4 * 2.0 - GRID_GAP) / GIF_COLS as f32).clamp(0.0, 16_384.0)
    } else {
        0.0
    };
    let cell_h = cell_w * 0.66;
    let row_total = visible.len().div_ceil(GIF_COLS);
    let rows: Vec<AnyElement> = visible
        .chunks(GIF_COLS)
        .enumerate()
        .map(|(row_index, chunk)| {
            let cells: Vec<AnyElement> = chunk
                .iter()
                .enumerate()
                .map(|(col_index, gif)| {
                    let index = row_index.saturating_mul(GIF_COLS).saturating_add(col_index);
                    let content: AnyElement = match &gif.thumb {
                        Some(source) => sized_image(
                            theme,
                            source,
                            crate::asset_cache::ImageClass::Media,
                            cell_w,
                            cell_h,
                            ObjectFit::Cover,
                        ),
                        None => div()
                            .w(px(cell_w))
                            .h(px(cell_h))
                            .bg(colors.bg_tile.gpui())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(colors.text_secondary.gpui())
                            .child(i18n::t("message.gif", props.locale))
                            .into_any_element(),
                    };
                    let id = gif.id;
                    let stop_id = format!("media-gif-cell-{index}");
                    let focused =
                        register_focus_stop(&stop_id, &gif.label, MediaAction::PickGif(id));
                    div()
                        .id(stop_id)
                        .role(Role::Button)
                        .aria_label(gif.label.clone())
                        .relative()
                        .w(px(cell_w))
                        .h(px(cell_h))
                        .flex_none()
                        .rounded(px(theme.radius.small))
                        .when(focused, |cell| {
                            cell.border_2().border_color(colors.focus_ring.gpui())
                        })
                        .overflow_hidden()
                        .bg(colors.bg_tile.gpui())
                        .cursor_pointer()
                        .child(content)
                        .child(
                            div()
                                .absolute()
                                .left(px(theme.spacing.s2))
                                .bottom(px(theme.spacing.s1))
                                .px(px(theme.spacing.s1_5))
                                .py(px(theme.spacing.half))
                                .rounded(px(theme.radius.tiny))
                                .bg(colors.modal_backdrop.gpui())
                                .text_color(ON_SCRIM.gpui())
                                .text_size(px(theme.type_scale.caption))
                                .child(if gif.duration_secs == 0 {
                                    i18n::t("message.gif", props.locale).to_string()
                                } else {
                                    format!(
                                        "{} \u{b7} {}",
                                        i18n::t("message.gif", props.locale),
                                        format_duration(gif.duration_secs)
                                    )
                                }),
                        )
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            on_action(this, MediaAction::PickGif(id), cx);
                        }))
                        .into_any_element()
                })
                .collect();
            div()
                .px(px(theme.spacing.s4))
                .when(row_index + 1 < row_total, |row| row.mb(px(GRID_GAP)))
                .flex()
                .gap(px(GRID_GAP))
                .children(cells)
                .into_any_element()
        })
        .collect();
    let focused = collecting_focused_stop();
    let focused_child = crate::r#virtual::stop_suffix(focused.as_deref(), &["media-gif-cell-"])
        .filter(|index| *index < visible.len())
        .map(|index| index / GIF_COLS);
    (rows, focused_child)
}

// ----------------------------------------------------------------
// Camera capture render
// ----------------------------------------------------------------


/// One frame of the sticker pack dialog, caller-resolved
/// from the tap's snapshot.
#[derive(Clone, Copy)]
pub struct StickerPackProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// The open pack snapshot.
    pub view: &'a StickerPackView,
    /// Panel width; the egui dialog keeps its wider
    /// 400 pt content, clamped narrow by the caller.
    pub width: f32,
    /// Interface locale for the dialog words.
    pub locale: Locale,
}

impl std::fmt::Debug for StickerPackProps<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickerPackProps")
            .field("theme", &self.theme)
            .field("view", &self.view)
            .field("width", &self.width)
            .finish()
    }
}

/// Render the sticker pack dialog, the egui pack view
/// whole: the pack icon and name at the head with its
/// sticker count and the close button, the tapped
/// sticker large above the grid it belongs to, the
/// favorite state when it stands, and the pack grid
/// whose tiles send, the tapped one ringed in the
/// accent, scrolling inside the dialog. A view with no
/// known pack heads with the tapped sticker itself and
/// the plain kind label: no name is invented, and no
/// grid stands behind it. Every painted control
/// registers a focus stop in painted order while the
/// shell collects, so Tab traps inside the modal.
pub fn render_sticker_pack<T: 'static>(
    props: &StickerPackProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let view = props.view;
    let width = if props.width.is_finite() {
        props.width.clamp(0.0, 16_384.0)
    } else {
        400.0
    };
    // Header: the tapped sticker, else the pack's first
    // decoded sticker, as its icon beside the name, the
    // native pack page's head.
    let icon = view.preview.clone().or_else(|| {
        view.stickers.iter().find_map(|sticker| sticker.thumb.clone())
    });
    let title = view
        .pack_name
        .clone()
        .unwrap_or_else(|| i18n::t("stickers.sticker", props.locale).to_string());
    let mut header = div()
        .px(px(theme.spacing.s4))
        .pt(px(theme.spacing.s4))
        .flex()
        .items_start()
        .gap(px(theme.spacing.s2));
    if let Some(source) = &icon {
        header = header.child(sized_image(
            theme,
            source,
            crate::asset_cache::ImageClass::Sticker,
            40.0,
            40.0,
            ObjectFit::Contain,
        ));
    }
    let mut head_text = div().flex_1().flex().flex_col().child(
        div()
            .text_size(px(theme.type_scale.body))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_primary.gpui())
            .child(title),
    );
    if view.pack_name.is_some() {
        head_text = head_text.child(
            div()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_secondary.gpui())
                .child(i18n::tf(
                    "stickers.pack_count",
                    props.locale,
                    &[("count", &view.stickers.len().to_string())],
                )),
        );
    }
    header = header.child(head_text).child(icon_button(
        theme,
        "media-sticker-pack-close",
        Icon::X,
        false,
        colors.text_primary,
        i18n::t("common.close", props.locale),
        MediaAction::CloseStickerPack,
        cx,
        on_action,
    ));
    let mut panel = surface(theme).w(px(width)).flex().flex_col().child(header);
    // The tapped sticker, large, when its pack stands:
    // the sticker the user tapped is the subject, above
    // the grid it belongs to. With no known pack the
    // header icon already is that sticker, so no second
    // large copy stands.
    if let (Some(source), true) = (&view.preview, view.pack_name.is_some()) {
        panel = panel.child(
            div()
                .pt(px(theme.spacing.s3))
                .flex()
                .justify_center()
                .child(sized_image(
                    theme,
                    source,
                    crate::asset_cache::ImageClass::Sticker,
                    120.0,
                    120.0,
                    ObjectFit::Contain,
                )),
        );
    }
    // Favorite state, only when it stands: favorites
    // are set by the phone's sync and the picker's own
    // disc, so the row reports the state and offers no
    // toggle.
    if view.favorite {
        panel = panel.child(
            div()
                .px(px(theme.spacing.s4))
                .pt(px(theme.spacing.s2_5))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(icons::element_selected(
                    Icon::Star,
                    icons::SIZE_BADGE,
                    colors.accent,
                ))
                .child(
                    div()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(colors.text_secondary.gpui())
                        .child(i18n::t("stickers.in_favorites", props.locale)),
                ),
        );
    }
    if !view.stickers.is_empty() {
        // The pack grid: one 52 pt tile per sticker, the
        // tapped one ringed in the accent, a tap sending
        // that sticker through the picker's own send
        // path, scrolling inside the dialog past 320.
        let cols = (((width - theme.spacing.s4 * 2.0 + theme.spacing.s2) / 60.0).floor()
            as usize)
            .clamp(1, 12);
        let rows: Vec<AnyElement> = view
            .stickers
            .chunks(cols)
            .enumerate()
            .map(|(row_index, chunk)| {
                let cells: Vec<AnyElement> = chunk
                    .iter()
                    .enumerate()
                    .map(|(col_index, sticker)| {
                        let index = row_index.saturating_mul(cols).saturating_add(col_index);
                        let content: AnyElement = match &sticker.thumb {
                            Some(source) => sized_image(
                                theme,
                                source,
                                crate::asset_cache::ImageClass::Sticker,
                                52.0,
                                52.0,
                                ObjectFit::Contain,
                            ),
                            None => tile_placeholder(
                                theme,
                                Icon::Sticker,
                                &sticker.label,
                                52.0,
                            )
                            .into_any_element(),
                        };
                        let id = sticker.id;
                        let stop_id = format!("media-sticker-pack-cell-{index}");
                        let focused = register_focus_stop(
                            &stop_id,
                            &sticker.label,
                            MediaAction::PickSticker(id),
                        );
                        let highlighted = view.highlight == Some(id);
                        div()
                            .id(stop_id)
                            .role(Role::Button)
                            .aria_label(sticker.label.clone())
                            .size(px(52.0))
                            .flex_none()
                            .rounded(px(theme.radius.small))
                            .when(highlighted, |cell| {
                                cell.border_2().border_color(colors.accent.gpui())
                            })
                            .when(focused, |cell| {
                                cell.border_2().border_color(colors.focus_ring.gpui())
                            })
                            .overflow_hidden()
                            .cursor_pointer()
                            .hover(|style| style.bg(colors.bg_search.gpui()))
                            .child(content)
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                on_action(this, MediaAction::PickSticker(id), cx);
                            }))
                            .into_any_element()
                    })
                    .collect();
                div()
                    .px(px(theme.spacing.s4))
                    .pb(px(theme.spacing.s2))
                    .flex()
                    .gap(px(theme.spacing.s2))
                    .children(cells)
                    .into_any_element()
            })
            .collect();
        panel = panel.child(
            div()
                .id("media-sticker-pack-scroll")
                .mt(px(theme.spacing.s3))
                .max_h(px(320.0))
                .overflow_y_scroll()
                .track_scroll(view.scroll.handle())
                .flex()
                .flex_col()
                .children(rows),
        );
    }
    image_cache(retain_all("media-sticker-pack"))
        .child(panel.pb(px(theme.spacing.s4)))
        .into_any_element()
}

/// One frame of the camera capture dialog, caller-resolved
/// from the capture session: the latest preview frame, or
/// the honest reason there is none yet.
#[derive(Clone, Copy)]
pub struct CameraProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Latest preview frame; `None` while opening or failed.
    pub preview: Option<&'a ImageSource>,
    /// The camera opened and frames are landing.
    pub ready: bool,
    /// Why no camera could open, or why it stopped.
    pub error: Option<&'a str>,
    /// Panel width; the preview keeps the 4:3 capture shape.
    pub width: f32,
    /// Interface locale for the dialog words.
    pub locale: Locale,
}

impl std::fmt::Debug for CameraProps<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CameraProps")
            .field("preview", &self.preview.map(|_| "<image>"))
            .field("ready", &self.ready)
            .field("error", &self.error)
            .field("width", &self.width)
            .finish()
    }
}

/// Render the attach Camera row's capture dialog: the live
/// preview, Take photo to stage the frame, Cancel to close
/// without staging. Take photo stays disabled until a
/// frame stands, so a frozen or missing preview is never
/// staged as fresh; a camera that cannot open says so and
/// offers nothing to take, the egui dialog's rule.
pub fn render_camera<T: 'static>(
    props: &CameraProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    // A stray pane width rests at the preview floor
    // instead of painting a non-finite stage.
    let preview_w = if props.width.is_finite() {
        (props.width - theme.spacing.s4 * 2.0).clamp(160.0, 16_384.0)
    } else {
        160.0
    };
    let preview_h = preview_w * 0.75;
    let stage: AnyElement = if let Some(error) = props.error {
        div()
            .w(px(preview_w))
            .h(px(preview_h))
            .bg(colors.bg_tile.gpui())
            .flex()
            .items_center()
            .justify_center()
            .px(px(theme.spacing.s6))
            .text_size(px(theme.type_scale.body2))
            .text_color(colors.text_secondary.gpui())
            .child(error.to_owned())
            .into_any_element()
    } else if let Some(source) = props.preview {
        sized_image(
            theme,
            source,
            crate::asset_cache::ImageClass::Media,
            preview_w,
            preview_h,
            ObjectFit::Cover,
        )
    } else {
        div()
            .w(px(preview_w))
            .h(px(preview_h))
            .bg(colors.bg_tile.gpui())
            .flex()
            .items_center()
            .justify_center()
            .gap(px(theme.spacing.s2))
            .text_color(colors.text_secondary.gpui())
            .child(icons::element_resting(
                Icon::PhotoCamera,
                icons::SIZE_LARGE,
                colors.text_secondary,
            ))
            .child(
                div()
                    .text_size(px(theme.type_scale.body2))
                    .child(i18n::t("attach.camera_starting", props.locale)),
            )
            .into_any_element()
    };
    let can_take = props.ready && props.preview.is_some() && props.error.is_none();
    surface(theme)
        .w(px(props.width))
        .flex()
        .flex_col()
        .child(panel_header(
            theme,
            i18n::t("attach.camera_title", props.locale),
            props.locale,
            MediaAction::CameraCancel,
            cx,
            on_action,
        ))
        .child(
            div()
                .px(px(theme.spacing.s4))
                .child(div().rounded(px(theme.radius.small)).overflow_hidden().child(stage)),
        )
        .child(
            div()
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s4))
                .flex()
                .items_center()
                .justify_between()
                .child(text_button(
                    theme,
                    "media-camera-cancel",
                    i18n::t("common.cancel", props.locale),
                    MediaAction::CameraCancel,
                    cx,
                    on_action,
                ))
                .child(pill_button(
                    theme,
                    "media-camera-take",
                    i18n::t("attach.camera_take_photo", props.locale).to_string(),
                    can_take,
                    MediaAction::CameraTakePhoto,
                    cx,
                    on_action,
                )),
        )
        .into_any_element()
}

// ----------------------------------------------------------------
// Location and contact render
// ----------------------------------------------------------------

/// Render the location picker: place search, the map with its
/// pin and zoom controls, place name, coordinates, results,
/// and Send location. Tile failure keeps the pin working and
/// says so, the egui picker's rule. The caller converts map
/// taps to coordinates and applies [`LocationState::set_pin`].
pub fn render_location<T: 'static>(
    props: &LocationProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let state = props.state;
    // A stray pane width rests at an empty map
    // instead of painting a negative or non-finite stage.
    let map_w = if props.width.is_finite() {
        (props.width - theme.spacing.s4 * 2.0).clamp(0.0, 16_384.0)
    } else {
        0.0
    };
    let map_h = map_w * 0.62;
    let map_content: AnyElement = match (state.tiles, props.map) {
        (TileState::Ready, Some(source)) => sized_image(
            theme,
            source,
            crate::asset_cache::ImageClass::Media,
            map_w,
            map_h,
            ObjectFit::Cover,
        ),
        (TileState::Loading, _) => div()
            .w(px(map_w))
            .h(px(map_h))
            .bg(colors.bg_tile.gpui())
            .flex()
            .items_center()
            .justify_center()
            .text_color(colors.text_secondary.gpui())
            .child(i18n::t("attach.location_loading_map", props.locale))
            .into_any_element(),
        (TileState::Failed, _) => div()
            .w(px(map_w))
            .h(px(map_h))
            .bg(colors.bg_tile.gpui())
            .flex()
            .items_center()
            .justify_center()
            .px(px(theme.spacing.s6))
            .text_size(px(theme.type_scale.body2))
            .text_color(colors.text_secondary.gpui())
            .child(i18n::t("attach.location_tiles_failed", props.locale))
            .into_any_element(),
        (TileState::Ready, None) => div()
            .w(px(map_w))
            .h(px(map_h))
            .bg(colors.bg_tile.gpui())
            .flex()
            .items_center()
            .justify_center()
            .text_color(colors.text_secondary.gpui())
            .child(i18n::t("attach.location_map_hint", props.locale))
            .into_any_element(),
    };
    let coordinates = match (state.latitude, state.longitude) {
        (Some(lat), Some(lon)) => format!("{lat:.6}, {lon:.6}"),
        _ => i18n::t("attach.location_no_pin", props.locale).to_string(),
    };
    // Header, search, map and name build before the
    // results so the collected stops stand in painted
    // order.
    let header = panel_header(
        theme,
        i18n::t("attach.location", props.locale),
        props.locale,
        MediaAction::CloseLocation,
        cx,
        on_action,
    );
    let search = div()
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s2))
        .child(div().flex_1().child(search_field(
            theme,
            "media-location-search",
            &state.query,
            i18n::t("attach.location_search_hint", props.locale),
            FieldId::LocationSearch,
            SearchTarget::Location,
            props.locale,
            cx,
            on_action,
        )))
        .child(pill_button(
            theme,
            "media-location-search-run",
            i18n::t("attach.location_search", props.locale).to_string(),
            !state.searching,
            MediaAction::LocationSearch,
            cx,
            on_action,
        ));
    let map = div().px(px(theme.spacing.s4)).pt(px(theme.spacing.s3)).child(
        div()
            .relative()
            .w(px(map_w))
            .h(px(map_h))
            .rounded(px(theme.radius.panel))
            .overflow_hidden()
            .bg(colors.bg_tile.gpui())
            .child(map_content)
            .child(
                div()
                    .absolute()
                    .top(px(map_h / 2.0 - 18.0))
                    .left(px(map_w / 2.0 - 18.0))
                    .size(px(36.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(colors.accent.gpui())
                    .child(icons::element_selected(
                        Icon::LocationOn,
                        icons::SIZE_MENU,
                        colors.on_accent,
                    )),
            )
            .child(
                div()
                    .absolute()
                    .right(px(theme.spacing.s3))
                    .bottom(px(theme.spacing.s3))
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.s1))
                    .child(icon_button(
                        theme,
                        "media-location-zoom-in",
                        Icon::Plus,
                        false,
                        theme.colors.text_primary,
                        i18n::t("attach.location_zoom_in", props.locale),
                        MediaAction::LocationZoomBy(1),
                        cx,
                        on_action,
                    ))
                    .child(icon_button(
                        theme,
                        "media-location-zoom-out",
                        Icon::Minus,
                        false,
                        theme.colors.text_primary,
                        i18n::t("attach.location_zoom_out", props.locale),
                        MediaAction::LocationZoomBy(-1),
                        cx,
                        on_action,
                    )),
            ),
    );
    let name_field = div().px(px(theme.spacing.s4)).pt(px(theme.spacing.s3)).child(form_field(
        theme,
        "media-location-name",
        i18n::t("attach.location_name", props.locale),
        &state.name,
        i18n::t("attach.location_name_hint", props.locale),
        FieldId::LocationName,
        None,
        cx,
        on_action,
    ));
    let results: AnyElement = if state.searching {
        div()
            .py(px(theme.spacing.s4))
            .text_size(px(theme.type_scale.body2))
            .text_color(colors.text_secondary.gpui())
            .child(i18n::t("attach.location_searching", props.locale))
            .into_any_element()
    } else if let Some(error) = &state.error {
        div()
            .py(px(theme.spacing.s4))
            .text_size(px(theme.type_scale.body2))
            .text_color(colors.danger.gpui())
            .child(error.clone())
            .into_any_element()
    } else if props.places.is_empty() {
        if state.query.trim().is_empty() {
            div().into_any_element()
        } else {
            div()
                .py(px(theme.spacing.s4))
                .text_size(px(theme.type_scale.body2))
                .text_color(colors.text_secondary.gpui())
                .child(i18n::t("attach.location_search_empty", props.locale))
                .into_any_element()
        }
    } else {
        let rows: Vec<AnyElement> = props
            .places
            .iter()
            .enumerate()
            .map(|(index, place)| {
                let selected = state.selected == Some(index);
                let row_id = format!("media-place-row-{index}");
                let focused =
                    register_focus_stop(&row_id, &place.name, MediaAction::PickPlace(index));
                div()
                    .id(row_id)
                    .when(focused, |row| {
                        row.border_2().border_color(colors.focus_ring.gpui())
                    })
                    .role(Role::Button)
                    .aria_label(place.name.clone())
                    .aria_selected(selected)
                    .px(px(theme.spacing.s3))
                    .py(px(theme.spacing.s3))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .rounded(px(theme.radius.small))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(colors.chip_active.gpui()))
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .child(
                        div()
                            .size(px(theme.layout.avatar_header))
                            .flex_none()
                            .rounded_full()
                            .bg(colors.bg_tile.gpui())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::element_resting(
                                Icon::LocationOn,
                                icons::SIZE_MENU,
                                colors.accent,
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(theme.spacing.half))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .truncate()
                                    .text_size(px(theme.type_scale.body2))
                                    .child(place.name.clone()),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .truncate()
                                    .text_size(px(theme.type_scale.caption))
                                    .text_color(colors.text_secondary.gpui())
                                    .child(place.address.clone()),
                            ),
                    )
                    .when(!place.distance_label.is_empty(), |row| {
                        row.child(
                            div()
                                .text_size(px(theme.type_scale.caption))
                                .text_color(colors.text_faint.gpui())
                                .child(place.distance_label.clone()),
                        )
                    })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, MediaAction::PickPlace(index), cx);
                    }))
                    .into_any_element()
            })
            .collect();
        div().flex().flex_col().children(rows).into_any_element()
    };
    let panel = surface(theme)
        .w(px(props.width))
        .flex()
        .flex_col()
        .child(header)
        .child(search)
        .child(map)
        .child(
            div()
                .px(px(theme.spacing.s4))
                .pt(px(theme.spacing.s2))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(colors.text_secondary.gpui())
                        .child(coordinates),
                )
                .child(
                    div()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(colors.text_faint.gpui())
                        .child(i18n::tf(
                            "attach.location_zoom",
                            props.locale,
                            &[("zoom", &state.zoom.to_string())],
                        )),
                ),
        )
        .child(name_field)
        .child(div().px(px(theme.spacing.s4)).child(results))
        .child(
            div()
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s4))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.s2))
                .child(error_line(
                    theme,
                    if state.can_send() {
                        None
                    } else {
                        state.validation_error().map(|key| i18n::t(key, props.locale))
                    },
                ))
                .child(div().flex().justify_end().child(pill_button(
                    theme,
                    "media-location-send",
                    i18n::t("attach.location_send", props.locale).to_string(),
                    state.can_send(),
                    MediaAction::SendLocation,
                    cx,
                    on_action,
                ))),
        );
    image_cache(retain_all("media-location")).child(panel).into_any_element()
}

/// Render the contact picker: search, contact rows with
/// selection discs, and the footer Send in multi mode. The
/// empty state is the egui wording; contacts without a phone
/// number never reach this list.
pub fn render_contacts<T: 'static>(
    props: &ContactProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let state = props.state;
    // Header and search build before the rows so the
    // collected stops stand in painted order.
    let header = panel_header(
        theme,
        i18n::t("attach.contact", props.locale),
        props.locale,
        MediaAction::CloseContacts,
        cx,
        on_action,
    );
    let search = div().px(px(theme.spacing.s4)).pb(px(theme.spacing.s3)).child(search_field(
        theme,
        "media-contact-search",
        &state.query,
        i18n::t("attach.contact_search", props.locale),
        FieldId::ContactSearch,
        SearchTarget::Contact,
        props.locale,
        cx,
        on_action,
    ));
    let visible = state.visible(props.contacts);
    let rows_stand = !visible.is_empty();
    let body: Vec<AnyElement> = if visible.is_empty() {
        vec![
        if !state.query.trim().is_empty() {
            empty_state(
                theme,
                Icon::Search,
                i18n::tf("gallery.no_results_for", props.locale, &[("query", state.query.trim())]),
                i18n::t("gallery.try_different_search", props.locale).to_string(),
            )
            .into_any_element()
        } else {
            empty_state(
                theme,
                Icon::Person,
                i18n::t("attach.contact_empty_title", props.locale).to_string(),
                i18n::t("attach.contact_empty", props.locale).to_string(),
            )
            .into_any_element()
        }]
    } else {
        let rows: Vec<AnyElement> = visible
            .iter()
            .enumerate()
            .map(|(index, contact)| {
                let selected = state.selected.contains(&contact.id);
                // The one avatar facade: the photo as
                // itself, otherwise the person silhouette
                // in the identity tint pair, never a
                // manual initial disc.
                let avatar: AnyElement = crate::avatar::seeded_state(
                    theme,
                    &contact.name,
                    crate::avatar::AvatarKind::Person,
                    match &contact.avatar {
                        Some(source) => crate::avatar::AvatarPhoto::Photo(source),
                        None if contact.avatar_loading => crate::avatar::AvatarPhoto::Loading,
                        None => crate::avatar::AvatarPhoto::Absent,
                    },
                    theme.layout.avatar_list,
                    contact.avatar_seed,
                );
                let id = contact.id;
                let row_id = format!("media-contact-row-{index}");
                let focused =
                    register_focus_stop(&row_id, &contact.name, MediaAction::ToggleContact(id));
                div()
                    .id(row_id)
                    .when(focused, |row| {
                        row.border_2().border_color(colors.focus_ring.gpui())
                    })
                    .role(Role::Button)
                    .aria_label(contact.name.clone())
                    .aria_selected(selected)
                    .px(px(theme.spacing.s4))
                    .py(px(theme.spacing.s2_5))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(colors.chip_active.gpui()))
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .child(
                        div()
                            .size(px(theme.layout.avatar_list))
                            .flex_none()
                            .rounded_full()
                            .overflow_hidden()
                            .child(avatar),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(theme.spacing.half))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .truncate()
                                    .text_size(px(theme.type_scale.body))
                                    .child(contact.name.clone()),
                            )
                            .when(!contact.subtitle.is_empty(), |block| {
                                block.child(
                                    div()
                                        .overflow_hidden()
                                        .truncate()
                                        .text_size(px(theme.type_scale.body2))
                                        .text_color(colors.text_secondary.gpui())
                                        .child(contact.subtitle.clone()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .size(px(24.0))
                            .flex_none()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(if selected { colors.accent } else { colors.popup }.gpui())
                            .border_1()
                            .border_color(
                                if selected { colors.accent } else { colors.hairline }.gpui(),
                            )
                            .when(selected, |disc| {
                                disc.child(icons::element_resting(
                                    Icon::Check,
                                    icons::SIZE_BADGE,
                                    colors.on_accent,
                                ))
                            }),
                    )
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, MediaAction::ToggleContact(id), cx);
                    }))
                    .into_any_element()
            })
            .collect();
        rows
    };
    if focus_collection_active() {
        // Tab landing on a contact row reveals it: the
        // rows are the scroll body's direct children,
        // so the carried index is the child to show.
        let focused = collecting_focused_stop();
        let focused_child = rows_stand
            .then(|| crate::r#virtual::stop_suffix(focused.as_deref(), &["media-contact-row-"]))
            .flatten()
            .filter(|index| *index < visible.len());
        state
            .scroll
            .reveal_focused_child_named(focused_child, collecting_focused_name());
    }
    let mut panel = surface(theme)
        .w(px(props.width))
        .flex()
        .flex_col()
        .child(header)
        .child(search)
        .child(
            div()
                .id("media-contact-scroll")
                .h(px(360.0))
                .overflow_y_scroll()
                .track_scroll(state.scroll.handle())
                .when(rows_stand, |scroll| scroll.py(px(theme.spacing.s2)))
                .flex()
                .flex_col()
                .children(body),
        );
    if state.multi {
        let label = if state.selected.is_empty() {
            i18n::t("common.send", props.locale).to_string()
        } else {
            i18n::tf(
                "attach.contact_send_count",
                props.locale,
                &[("count", &state.selected.len().to_string())],
            )
        };
        panel = panel.child(
            div().px(px(theme.spacing.s4)).py(px(theme.spacing.s4)).flex().justify_end().child(
                pill_button(
                    theme,
                    "media-contact-send",
                    label,
                    state.can_send(),
                    MediaAction::SendContacts,
                    cx,
                    on_action,
                ),
            ),
        );
    }
    image_cache(retain_all("media-contacts")).child(panel).into_any_element()
}

/// Render the forward picker: the native "Forward
/// message to" modal anatomy the egui picker ports: a
/// search field, the picked chats as removable chips,
/// the recent chats with the accent check disc on
/// picked rows, and the send button once at least one
/// chat is picked.
pub fn render_forward<T: 'static>(
    props: &ForwardProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let colors = theme.colors;
    let state = props.state;
    // Header and search build before the chips and rows
    // so the collected stops stand in painted order.
    let header = panel_header(
        theme,
        i18n::t("forward.title", props.locale),
        props.locale,
        MediaAction::CloseForward,
        cx,
        on_action,
    );
    let search = div().px(px(theme.spacing.s4)).pb(px(theme.spacing.s3)).child(search_field(
        theme,
        "media-forward-search",
        &state.query,
        i18n::t("forward.search", props.locale),
        FieldId::ForwardSearch,
        SearchTarget::Forward,
        props.locale,
        cx,
        on_action,
    ));
    let visible = state.visible(props.targets);
    let chips: Vec<AnyElement> = state
        .picked
        .iter()
        .filter_map(|picked| props.targets.iter().find(|target| target.chat_id == *picked))
        .enumerate()
        .map(|(index, target)| {
            let chat_id = target.chat_id;
            let chip_id = format!("media-forward-chip-{index}");
            let chip_label = i18n::tf(
                "common.remove_named",
                props.locale,
                &[("name", &target.name)],
            );
            let focused = register_focus_stop(
                &chip_id,
                &chip_label,
                MediaAction::ToggleForwardTarget(chat_id),
            );
            div()
                .id(chip_id)
                .when(focused, |chip| {
                    chip.border_2().border_color(colors.focus_ring.gpui())
                })
                .role(Role::Button)
                .aria_label(chip_label)
                .px(px(theme.spacing.s3))
                .py(px(theme.spacing.s1_5))
                .rounded_full()
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .bg(colors.chip_active.gpui())
                .cursor_pointer()
                .child(
                    div()
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(theme.type_scale.body2))
                        .child(target.name.clone()),
                )
                .child(icons::element_resting(Icon::X, icons::SIZE_BADGE, colors.text_secondary))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, MediaAction::ToggleForwardTarget(chat_id), cx);
                }))
                .into_any_element()
        })
        .collect();
    let rows_stand = !visible.is_empty();
    let caption_stands = rows_stand && state.query.trim().is_empty();
    let body: Vec<AnyElement> = if visible.is_empty() {
        vec![if !state.query.trim().is_empty() {
            empty_state(
                theme,
                Icon::Search,
                i18n::tf("gallery.no_results_for", props.locale, &[("query", state.query.trim())]),
                i18n::t("gallery.try_different_search", props.locale).to_string(),
            )
            .into_any_element()
        } else {
            empty_state(
                theme,
                Icon::Person,
                i18n::t("forward.empty_title", props.locale).to_string(),
                i18n::t("forward.empty_body", props.locale).to_string(),
            )
            .into_any_element()
        }]
    } else {
        let rows: Vec<AnyElement> = visible
            .iter()
            .enumerate()
            .map(|(index, target)| {
                let selected = state.picked.contains(&target.chat_id);
                // The one avatar facade: the photo as
                // itself, otherwise the chat kind's
                // silhouette form, never a manual initial
                // disc.
                let avatar: AnyElement = crate::avatar::seeded_state(
                    theme,
                    &target.name,
                    target.kind,
                    match &target.avatar {
                        Some(source) => crate::avatar::AvatarPhoto::Photo(source),
                        None if target.avatar_loading => crate::avatar::AvatarPhoto::Loading,
                        None => crate::avatar::AvatarPhoto::Absent,
                    },
                    theme.layout.avatar_list,
                    target.avatar_seed,
                );
                let chat_id = target.chat_id;
                let row_id = format!("media-forward-row-{index}");
                let focused = register_focus_stop(
                    &row_id,
                    &target.name,
                    MediaAction::ToggleForwardTarget(chat_id),
                );
                div()
                    .id(row_id)
                    .when(focused, |row| {
                        row.border_2().border_color(colors.focus_ring.gpui())
                    })
                    .role(Role::Button)
                    .aria_label(target.name.clone())
                    .aria_selected(selected)
                    .px(px(theme.spacing.s4))
                    .py(px(theme.spacing.s2_5))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(colors.chip_active.gpui()))
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .child(
                        div()
                            .size(px(theme.layout.avatar_list))
                            .flex_none()
                            .rounded_full()
                            .overflow_hidden()
                            .child(avatar),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .truncate()
                            .text_size(px(theme.type_scale.body))
                            .child(target.name.clone()),
                    )
                    .when(selected, |row| {
                        row.child(
                            div()
                                .size(px(24.0))
                                .flex_none()
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(colors.accent.gpui())
                                .child(icons::element_resting(
                                    Icon::Check,
                                    icons::SIZE_BADGE,
                                    colors.on_accent,
                                )),
                        )
                    })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, MediaAction::ToggleForwardTarget(chat_id), cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let mut list: Vec<AnyElement> = Vec::new();
        if caption_stands {
            list.push(
                div()
                    .px(px(theme.spacing.s4))
                    .py(px(theme.spacing.s2))
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.text_secondary.gpui())
                    .child(i18n::t("forward.recent_chats", props.locale))
                    .into_any_element(),
            );
        }
        list.extend(rows);
        list
    };
    if focus_collection_active() {
        // Tab landing on a destination row reveals it:
        // the caption, while it stands, is the scroll
        // body's first child and the rows follow.
        let focused = collecting_focused_stop();
        let focused_child = rows_stand
            .then(|| crate::r#virtual::stop_suffix(focused.as_deref(), &["media-forward-row-"]))
            .flatten()
            .filter(|index| *index < visible.len())
            .map(|index| index + usize::from(caption_stands));
        state
            .scroll
            .reveal_focused_child_named(focused_child, collecting_focused_name());
    }
    let mut panel = surface(theme)
        .w(px(props.width))
        .flex()
        .flex_col()
        .child(header)
        .child(search);
    if !chips.is_empty() {
        panel = panel.child(
            div()
                .px(px(theme.spacing.s4))
                .pb(px(theme.spacing.s3))
                .flex()
                .flex_wrap()
                .gap(px(theme.spacing.s2))
                .children(chips),
        );
    }
    panel = panel.child(
        div()
            .id("media-forward-scroll")
            .h(px(360.0))
            .overflow_y_scroll()
            .track_scroll(state.scroll.handle())
            .when(rows_stand, |scroll| scroll.py(px(theme.spacing.s2)))
            .flex()
            .flex_col()
            .children(body),
    );
    if state.can_send() {
        panel = panel.child(
            div().px(px(theme.spacing.s4)).py(px(theme.spacing.s4)).flex().justify_end().child(
                pill_button(
                    theme,
                    "media-forward-send",
                    i18n::t("common.send", props.locale).to_string(),
                    true,
                    MediaAction::SendForward,
                    cx,
                    on_action,
                ),
            ),
        );
    }
    image_cache(retain_all("media-forward")).child(panel).into_any_element()
}

// ----------------------------------------------------------------
// Poll and event render
// ----------------------------------------------------------------

/// Render poll creation: question, option rows with remove
/// controls, add option, allow multiple answers, the
/// validation line and Send poll. The button rests disabled
/// until the draft validates.
pub fn render_poll<T: 'static>(
    props: &PollProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let draft = props.draft;
    // Header and question build before the options so
    // the collected stops stand in painted order.
    let header = panel_header(
        theme,
        i18n::t("poll.create_title", props.locale),
        props.locale,
        MediaAction::ClosePoll,
        cx,
        on_action,
    );
    let question = form_field(
        theme,
        "media-poll-question",
        i18n::t("poll.question", props.locale),
        &draft.question,
        i18n::t("poll.ask_question", props.locale),
        FieldId::PollQuestion,
        props.focused,
        cx,
        on_action,
    );
    let options: Vec<AnyElement> = draft
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            div()
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(div().flex_1().child(form_field(
                    theme,
                    format!("media-poll-option-{index}"),
                    i18n::t("poll.option", props.locale),
                    option,
                    i18n::t("poll.option", props.locale),
                    FieldId::PollOption(index),
                    props.focused,
                    cx,
                    on_action,
                )))
                .when(draft.options.len() > 2, |row| {
                    row.child(icon_button(
                        theme,
                        format!("media-poll-remove-{index}"),
                        Icon::X,
                        false,
                        theme.colors.text_primary,
                        i18n::t("poll.remove_option", props.locale),
                        MediaAction::PollRemoveOption(index),
                        cx,
                        on_action,
                    ))
                })
                .into_any_element()
        })
        .collect();
    let mut panel = surface(theme)
        .w(px(props.width))
        .flex()
        .flex_col()
        .child(header)
        .child(
            div()
                .px(px(theme.spacing.s4))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.s3))
                .child(question)
                .children(options),
        );
    if draft.options.len() < POLL_MAX_OPTIONS {
        panel = panel.child(div().px(px(theme.spacing.s4)).pt(px(theme.spacing.s2)).child(
            text_button(
                theme,
                "media-poll-add-option",
                i18n::t("poll.add_option", props.locale),
                MediaAction::PollAddOption,
                cx,
                on_action,
            ),
        ));
    }
    panel
        .child(div().px(px(theme.spacing.s4)).child(toggle_row(
            theme,
            "media-poll-multiple",
            i18n::t("poll.allow_multiple", props.locale),
            draft.allow_multiple,
            MediaAction::PollToggleMultiple,
            cx,
            on_action,
        )))
        .child(
            div()
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s4))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.s2))
                .child(error_line(
                    theme,
                    if draft.can_send() {
                        None
                    } else {
                        draft.validation_error().map(|key| i18n::t(key, props.locale))
                    },
                ))
                .child(div().flex().justify_end().child(pill_button(
                    theme,
                    "media-poll-send",
                    i18n::t("poll.send", props.locale).to_string(),
                    draft.can_send(),
                    MediaAction::SendPoll,
                    cx,
                    on_action,
                ))),
        )
        .text_color(colors.text_primary.gpui())
}

/// Render event creation: name, description, start and end
/// date and time, location, link, allow extra guests, the
/// validation line and Create event.
pub fn render_event<T: 'static>(
    props: &EventProps<'_>,
    cx: &mut Context<T>,
    on_action: MediaHandler<T>,
) -> Div {
    let theme = props.theme;
    let draft = props.draft;
    surface(theme)
        .w(px(props.width))
        .flex()
        .flex_col()
        .child(panel_header(
            theme,
            i18n::t(
                if props.editing { "event.edit_title" } else { "event.create_title" },
                props.locale,
            ),
            props.locale,
            MediaAction::CloseEvent,
            cx,
            on_action,
        ))
        .child(
            div()
                .id("media-event-scroll")
                .max_h(px(520.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(theme.spacing.s4))
                        .flex()
                        .flex_col()
                        .gap(px(theme.spacing.s3))
                        .child(form_field(
                            theme,
                            "media-event-name",
                            i18n::t("event.name", props.locale),
                            &draft.name,
                            i18n::t("event.name", props.locale),
                            FieldId::EventName,
                            props.focused,
                            cx,
                            on_action,
                        ))
                        .child(form_field(
                            theme,
                            "media-event-description",
                            i18n::t("event.description", props.locale),
                            &draft.description,
                            i18n::t("event.description", props.locale),
                            FieldId::EventDescription,
                            props.focused,
                            cx,
                            on_action,
                        ))
                        .child(
                            div()
                                .flex()
                                .gap(px(theme.spacing.s3))
                                .child(div().flex_1().child(form_field(
                                    theme,
                                    "media-event-start-date",
                                    i18n::t("event.pick_date", props.locale),
                                    &draft.start_date,
                                    "YYYY-MM-DD",
                                    FieldId::EventStartDate,
                                    props.focused,
                                    cx,
                                    on_action,
                                )))
                                .child(div().flex_1().child(form_field(
                                    theme,
                                    "media-event-start-time",
                                    i18n::t("event.start_hint", props.locale),
                                    &draft.start_time,
                                    i18n::t("event.start_hint", props.locale),
                                    FieldId::EventStartTime,
                                    props.focused,
                                    cx,
                                    on_action,
                                ))),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(theme.spacing.s3))
                                .child(div().flex_1().child(form_field(
                                    theme,
                                    "media-event-end-date",
                                    i18n::t("event.pick_end_date", props.locale),
                                    &draft.end_date,
                                    "YYYY-MM-DD",
                                    FieldId::EventEndDate,
                                    props.focused,
                                    cx,
                                    on_action,
                                )))
                                .child(div().flex_1().child(form_field(
                                    theme,
                                    "media-event-end-time",
                                    i18n::t("event.end_hint", props.locale),
                                    &draft.end_time,
                                    i18n::t("event.end_hint", props.locale),
                                    FieldId::EventEndTime,
                                    props.focused,
                                    cx,
                                    on_action,
                                ))),
                        )
                        .child(form_field(
                            theme,
                            "media-event-location",
                            i18n::t("event.location", props.locale),
                            &draft.location,
                            i18n::t("event.location", props.locale),
                            FieldId::EventLocation,
                            props.focused,
                            cx,
                            on_action,
                        ))
                        .child(form_field(
                            theme,
                            "media-event-link",
                            i18n::t("event.link", props.locale),
                            &draft.link,
                            i18n::t("event.link", props.locale),
                            FieldId::EventLink,
                            props.focused,
                            cx,
                            on_action,
                        ))
                        .child(toggle_row(
                            theme,
                            "media-event-extra-guests",
                            i18n::t("event.extra_guests", props.locale),
                            draft.allow_extra_guests,
                            MediaAction::EventToggleExtraGuests,
                            cx,
                            on_action,
                        )),
                ),
        )
        .child(
            div()
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s4))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.s2))
                .child(error_line(
                    theme,
                    if props.can_submit {
                        None
                    } else {
                        draft.validation_error().map(|key| i18n::t(key, props.locale))
                    },
                ))
                .child(
                    div().flex().justify_end().child(pill_button(
                        theme,
                        "media-event-create",
                        i18n::t(
                            if props.editing { "event.save" } else { "event.create" },
                            props.locale,
                        )
                        .to_string(),
                        props.can_submit,
                        MediaAction::CreateEvent,
                        cx,
                        on_action,
                    )),
                ),
        )
}

// ----------------------------------------------------------------
// Tests
// ----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painting_stickers_keeps_the_sticker_class() {
        // The picker registers each sticker under Sticker
        // at scan time and paints it through sized_image;
        // the paint touch must carry that class, or the
        // stricter 128 media cap swallows painted
        // stickers. 200 painted stickers (past the media
        // cap, under the 256 sticker cap) stay Sticker
        // and count as no media at all.
        let theme = Theme::dark();
        // Real files: a path source now stands only
        // behind a header inside the decode bound, so
        // invented paths would build no source at all.
        let dir = std::env::temp_dir()
            .join(format!("whatnext-gpui-sticker-class-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut png: Vec<u8> = Vec::new();
        image::DynamicImage::new_rgb8(8, 8)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        for id in 0..200 {
            let path = dir.join(format!("{id}.png"));
            std::fs::write(&path, &png).unwrap();
            let source = crate::asset_cache::resource_source(
                path,
                crate::asset_cache::ImageClass::Sticker,
            )
            .expect("a sound sticker file builds its source");
            let _painted = sized_image(
                theme,
                &source,
                crate::asset_cache::ImageClass::Sticker,
                64.0,
                64.0,
                ObjectFit::Contain,
            );
        }
        let stickers =
            crate::asset_cache::registered_count(crate::asset_cache::ImageClass::Sticker);
        let media = crate::asset_cache::registered_count(crate::asset_cache::ImageClass::Media);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(stickers, 200);
        assert_eq!(media, 0);
    }

    #[test]
    fn picker_labels_resolve_in_both_locales() {
        // The attach menu, emoji sticker gif picker and
        // staged tray paint no source-locale literal: every
        // label vocabulary resolves through the catalog in
        // English and Indonesian, never falling back to the
        // dotted key, and the Indonesian set is a real
        // translation of the English one.
        let mut en = Vec::new();
        let mut id = Vec::new();
        for kind in AttachKind::ALL {
            en.push(kind.label(Locale::En));
            id.push(kind.label(Locale::Id));
        }
        for tab in PickerTab::ALL {
            en.push(tab.label(Locale::En));
            en.push(tab.search_hint(Locale::En));
            id.push(tab.label(Locale::Id));
            id.push(tab.search_hint(Locale::Id));
        }
        for category in EmojiCategory::ALL {
            en.push(category.label(Locale::En));
            id.push(category.label(Locale::Id));
        }
        for tone in SkinTone::ALL {
            en.push(tone.label(Locale::En));
            id.push(tone.label(Locale::Id));
        }
        for kind in [
            StagedKind::Photo,
            StagedKind::Video,
            StagedKind::Gif,
            StagedKind::Document,
            StagedKind::Audio,
        ] {
            en.push(kind.label(Locale::En));
            id.push(kind.label(Locale::Id));
        }
        assert_eq!(en.len(), id.len());
        for label in en.iter().chain(&id) {
            assert!(!label.is_empty(), "empty picker label");
            assert!(
                !label.contains('.') || label.contains(' '),
                "picker label fell back to its catalog key: {label}"
            );
        }
        // Recounted against the catalog: 29 of the 34
        // labels differ, the rest are the cognates both
        // locales share (Audio twice, Emoji, Video, GIF).
        let translated = en.iter().zip(&id).filter(|(en, id)| en != id).count();
        assert_eq!((translated, en.len()), (29, 34));
        assert_eq!(AttachKind::PhotoVideo.label(Locale::Id), "Foto & video");
        assert_eq!(EmojiCategory::Recent.label(Locale::Id), "Terbaru");
        assert_eq!(PickerTab::Stickers.label(Locale::Id), "Stiker");
        assert_eq!(staged_send_label(2, false, Locale::Id), "Kirim 2");
        assert_eq!(staged_send_label(1, true, Locale::Id), "Mengirim…");
    }

    #[test]
    fn forward_picker_caps_at_five_and_filters_by_name() {
        let mut state = ForwardState::new(vec![MediaId(1), MediaId(2)]);
        assert!(!state.can_send());
        for id in 1..=5 {
            assert!(state.toggle(ChatId(id)));
        }
        assert!(state.can_send());
        // The sixth pick refuses; unpicking always stands.
        assert!(!state.toggle(ChatId(6)));
        assert_eq!(state.picked.len(), FORWARD_MAX_TARGETS);
        assert!(state.toggle(ChatId(5)));
        assert!(state.toggle(ChatId(6)));
        let targets = vec![
            ForwardTarget {
                chat_id: ChatId(1),
                name: "Emma".to_owned(),
                kind: crate::avatar::AvatarKind::Person,
                avatar: None,
                avatar_loading: false,
                avatar_seed: crate::avatar::seed_for("Emma"),
            },
            ForwardTarget {
                chat_id: ChatId(2),
                name: "Liam".to_owned(),
                kind: crate::avatar::AvatarKind::Person,
                avatar: None,
                avatar_loading: false,
                avatar_seed: crate::avatar::seed_for("Liam"),
            },
        ];
        state.query = "emm".to_owned();
        let visible = state.visible(&targets);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].name, "Emma");
        // A status picker sends on picks alone, no
        // messages standing behind it.
        let mut status = ForwardState::new_status(StatusId(7));
        assert!(!status.can_send());
        assert!(status.toggle(ChatId(1)));
        assert!(status.can_send());
    }

    fn item(id: u64, kind: MediaKind) -> MediaItem {
        let mut item = MediaItem::photo(id, "Emma", "Today");
        item.kind = kind;
        item
    }

    pub(super) fn sample() -> Vec<MediaItem> {
        let mut photo = item(1, MediaKind::Photo);
        photo.chat = Some(ChatId(1));
        photo.chat_name = "Emma".to_string();
        photo.caption = "hero slice".to_string();
        let mut video = item(2, MediaKind::Video { duration_secs: 65 });
        video.chat = Some(ChatId(1));
        let mut doc = item(
            3,
            MediaKind::Document {
                name: "report.pdf".to_string(),
                size_bytes: Some(2048),
                page_count: Some(4),
            },
        );
        doc.chat = Some(ChatId(2));
        let mut link =
            item(4, MediaKind::Link { url: "https://example/a".to_string(), title: String::new() });
        link.chat = Some(ChatId(2));
        vec![photo, video, doc, link]
    }

    #[test]
    fn viewer_video_chrome_follows_the_egui_branch_order() {
        let playback = |gif_loop: bool, frame: bool, failed: bool| crate::status::VideoPlayback {
            frame: frame.then(|| {
                gpui::ImageSource::Render(std::sync::Arc::new(gpui::RenderImage::new(vec![
                    image::Frame::new(image::RgbaImage::new(1, 1)),
                ])))
            }),
            playing: gif_loop,
            position_secs: 0.0,
            duration_secs: 1.0,
            muted: None,
            fullscreen: false,
            failed: failed.then(|| "failed".to_owned()),
            audio_note: None,
            gif_loop,
        };
        // Looping GIF with a frame: badge only.
        assert_eq!(
            viewer_video_chrome(true, false, Some(&playback(true, true, false))),
            ViewerVideoChrome::GifBadge
        );
        // First frame still decoding: nothing yet.
        assert_eq!(
            viewer_video_chrome(true, false, Some(&playback(true, false, false))),
            ViewerVideoChrome::None
        );
        // Failure speaks before the badge.
        assert_eq!(
            viewer_video_chrome(true, false, Some(&playback(true, true, true))),
            ViewerVideoChrome::FailureNote
        );
        // Autoplay off or a plain video: the transport,
        // failure note riding under it as before.
        assert_eq!(
            viewer_video_chrome(true, false, Some(&playback(false, true, false))),
            ViewerVideoChrome::Transport
        );
        assert_eq!(
            viewer_video_chrome(true, false, Some(&playback(false, false, true))),
            ViewerVideoChrome::Transport
        );
        // No player: the fetch disc. View-once and
        // non-video: sealed, no chrome at all.
        assert_eq!(viewer_video_chrome(true, false, None), ViewerVideoChrome::PlayDisc);
        assert_eq!(
            viewer_video_chrome(true, true, Some(&playback(true, true, false))),
            ViewerVideoChrome::None
        );
        assert_eq!(viewer_video_chrome(false, false, None), ViewerVideoChrome::None);
    }

    #[test]
    fn viewer_overflow_rows_gate_info_and_delete_like_the_menus() {
        let mut mine = item(1, MediaKind::Photo);
        mine.mine = true;
        // Mine outside a channel: both rows, info first,
        // the egui sheet's order.
        assert_eq!(
            viewer_overflow_rows(&mine),
            vec![ViewerOverflow::MessageInfo, ViewerOverflow::DeleteForMe]
        );
        // Mine in a channel: info leaves with the
        // receipts it would read, delete-for-me stays.
        // The standing rides the item, so the same rows
        // answer in the global gallery and the channel
        // scope alike.
        let mut mine_channel = mine.clone();
        mine_channel.in_channel = true;
        assert_eq!(viewer_overflow_rows(&mine_channel), vec![ViewerOverflow::DeleteForMe]);
        // Theirs outside a channel: no info over a
        // received message, delete-for-me stands.
        let theirs = item(2, MediaKind::Photo);
        assert_eq!(viewer_overflow_rows(&theirs), vec![ViewerOverflow::DeleteForMe]);
        // Theirs in a channel: no row applies, so the
        // header paints no overflow button at all.
        let mut theirs_channel = theirs.clone();
        theirs_channel.in_channel = true;
        assert!(viewer_overflow_rows(&theirs_channel).is_empty());
        // The one gate every gallery delete door reads.
        assert!(delete_eligible(&mine_channel));
        assert!(delete_eligible(&theirs));
        assert!(!delete_eligible(&theirs_channel));
        // Stepping closes an open sheet, so its rows
        // never act on the neighbour it opened beside.
        let mut viewer = ViewerState::open(MediaId(1));
        viewer.overflow_open = true;
        assert!(viewer.next(&[MediaId(1), MediaId(2)]));
        assert!(!viewer.overflow_open);
    }

    #[test]
    fn item_gates_read_the_items_own_channel_standing() {
        // A channel post standing in the global gallery
        // keeps the channel gating whole: no forward,
        // no star, download stands, delete only for
        // mine, the egui gallery menu rows.
        let mut theirs = item(1, MediaKind::Photo);
        theirs.in_channel = true;
        assert!(!forward_eligible(&theirs));
        assert!(!star_eligible(&theirs));
        assert!(download_eligible(&theirs));
        assert_eq!(
            item_menu_rows(&theirs),
            vec![ItemAction::Open, ItemAction::Download, ItemAction::ShowInChat]
        );
        let mut mine = theirs.clone();
        mine.mine = true;
        assert_eq!(
            item_menu_rows(&mine),
            vec![
                ItemAction::Open,
                ItemAction::Download,
                ItemAction::ShowInChat,
                ItemAction::Delete
            ]
        );
        // View-once outside a channel: never forwarded
        // or downloaded, the star stands in the menu.
        let mut sealed = item(2, MediaKind::Photo);
        sealed.view_once = true;
        assert!(!forward_eligible(&sealed));
        assert!(star_eligible(&sealed));
        assert!(!download_eligible(&sealed));
        assert_eq!(
            item_menu_rows(&sealed),
            vec![
                ItemAction::Open,
                ItemAction::ToggleStar,
                ItemAction::ShowInChat,
                ItemAction::Delete
            ]
        );
        // Plain media outside a channel carries every
        // row in native order.
        let plain = item(3, MediaKind::Photo);
        assert!(forward_eligible(&plain) && star_eligible(&plain) && download_eligible(&plain));
        assert_eq!(
            item_menu_rows(&plain),
            vec![
                ItemAction::Open,
                ItemAction::Forward,
                ItemAction::ToggleStar,
                ItemAction::Download,
                ItemAction::ShowInChat,
                ItemAction::Delete
            ]
        );
        // A pure link item carries no media bytes: its
        // menu opens, forwards, stars, copies and locates,
        // but never offers a download the backend could
        // only refuse, the egui Links rows' rule. A photo
        // carrying a caption link keeps its download
        // beside Copy link: the bytes are the photo's.
        let link = item(
            4,
            MediaKind::Link { url: "https://example.com".to_string(), title: String::new() },
        );
        assert!(!download_eligible(&link));
        assert_eq!(
            item_menu_rows(&link),
            vec![
                ItemAction::Open,
                ItemAction::Forward,
                ItemAction::ToggleStar,
                ItemAction::CopyLink,
                ItemAction::ShowInChat,
                ItemAction::Delete
            ]
        );
        let mut captioned = item(5, MediaKind::Photo);
        captioned.link =
            Some(MediaLink { url: "https://example.com".to_string(), title: String::new() });
        assert!(download_eligible(&captioned));
        assert!(item_menu_rows(&captioned).contains(&ItemAction::Download));
        assert!(item_menu_rows(&captioned).contains(&ItemAction::CopyLink));
    }

    #[test]
    fn a_carousel_message_stands_on_the_photos_tab() {
        let model = crate::model::DemoModel::demo();
        let message = model
            .messages_for(ChatId(2))
            .into_iter()
            .find(|message| message.kind == MessageKind::Carousel)
            .expect("demo dataset carries a carousel")
            .clone();
        let kind = MediaKind::from_message(&message, None).expect("a carousel stands on a tab");
        assert_eq!(kind, MediaKind::Carousel);
        assert!(GalleryTab::Photos.matches(&kind));
        assert!(!kind.viewable(), "the cards open in chat, not the viewer");
        let mut item = item(message.id.0, kind);
        item.apply_message_media(&message);
        assert!(item.tile_source().is_none(), "the placeholder cell paints no card content");
        assert_eq!(open_route(&item), OpenRoute::LocateInChat);
        assert!(!download_eligible(&item), "no single bytes stand to download");
        let counts = GalleryState::global().counts(std::slice::from_ref(&item));
        assert_eq!(counts.photos, 1);
    }

    #[test]
    fn gallery_filters_by_scope_tab_and_query() {
        let items = sample();
        let mut gallery = GalleryState::for_chat(ChatId(1), "Emma");
        assert_eq!(gallery.visible(&items).len(), 1, "photos tab, one chat");
        assert_eq!(gallery.counts(&items).total(), 2);
        gallery.set_tab(GalleryTab::Videos);
        assert_eq!(gallery.visible(&items)[0].id, MediaId(2));
        let mut global = GalleryState::global();
        assert_eq!(global.counts(&items).total(), 4);
        global.set_tab(GalleryTab::Documents);
        global.query = "REPORT".to_string();
        assert_eq!(global.visible(&items).len(), 1, "query is case-insensitive");
        global.query = "missing".to_string();
        assert!(global.visible(&items).is_empty());
    }

    #[test]
    fn a_gif_message_files_as_a_gif_on_the_photos_tab() {
        // The wire carries a GIF as a video with gif
        // playback; the gallery files it as a GIF, so
        // it counts and paints on Photos with its
        // badge and still plays in the viewer, while a
        // plain video keeps the Videos tab.
        let model = crate::model::DemoModel::demo();
        let mut message = model
            .messages_for(ChatId(1))
            .into_iter()
            .next()
            .expect("demo dataset carries a message")
            .clone();
        message.kind = MessageKind::Video;
        message.video_secs = 4;
        message.gif_playback = true;
        let kind = MediaKind::from_message(&message, None).expect("a GIF stands on a tab");
        assert_eq!(kind, MediaKind::Gif { duration_secs: 4 });
        assert!(kind.has_playback(), "the viewer stage plays it");
        assert!(GalleryTab::Photos.matches(&kind));
        assert!(!GalleryTab::Videos.matches(&kind));
        let gif = item(9, kind);
        let counts = GalleryState::global().counts(std::slice::from_ref(&gif));
        assert_eq!((counts.photos, counts.videos), (1, 0));
        message.gif_playback = false;
        let kind = MediaKind::from_message(&message, None).expect("a video stands on a tab");
        assert_eq!(kind, MediaKind::Video { duration_secs: 4 });
        assert!(GalleryTab::Videos.matches(&kind));
        // A message with no media and no carried link
        // stands on no tab; with one it is its link row.
        message.kind = MessageKind::Text;
        assert_eq!(MediaKind::from_message(&message, None), None);
        let link = MediaLink { url: "https://example.com".to_string(), title: String::new() };
        assert!(matches!(
            MediaKind::from_message(&message, Some(&link)),
            Some(MediaKind::Link { .. })
        ));
    }

    #[test]
    fn a_carousel_message_files_as_media_and_locates() {
        // Core counts and collects a carousel as
        // media; the gallery files it under its own
        // kind on the Photos tab, counts it there,
        // paints its blocks placeholder and locates
        // the message on tap, never a viewer or a
        // download, the egui cell whole.
        let model = crate::model::DemoModel::demo();
        let mut message = model
            .messages_for(ChatId(1))
            .into_iter()
            .next()
            .expect("demo dataset carries a message")
            .clone();
        message.kind = MessageKind::Carousel;
        let kind = MediaKind::from_message(&message, None).expect("a carousel stands on a tab");
        assert_eq!(kind, MediaKind::Carousel);
        assert_eq!(kind.label(Locale::En), "Carousel");
        assert!(!kind.viewable());
        assert!(GalleryTab::Photos.matches(&kind));
        assert!(!GalleryTab::Videos.matches(&kind));
        let carousel = item(9, kind);
        let counts = GalleryState::global().counts(std::slice::from_ref(&carousel));
        assert_eq!((counts.photos, counts.videos, counts.links), (1, 0, 0));
        assert_eq!(open_route(&carousel), OpenRoute::LocateInChat);
        assert!(!download_eligible(&carousel));
    }

    #[test]
    fn selection_and_escape_unwind_one_layer_at_a_time() {
        let items = sample();
        let mut gallery = GalleryState::global();
        gallery.toggle_select(MediaId(1));
        assert!(gallery.selecting);
        gallery.select_all_visible(&items);
        assert_eq!(gallery.selection.len(), 1, "photos tab only");
        // The armed selection delete disarms on any
        // change to the pick, so the confirming tap
        // always names the set it fires on.
        gallery.delete_armed = true;
        gallery.toggle_select(MediaId(2));
        assert!(!gallery.delete_armed, "toggling a pick disarms");
        gallery.delete_armed = true;
        gallery.select_all_visible(&items);
        assert!(!gallery.delete_armed, "select all disarms");
        gallery.delete_armed = true;
        gallery.set_selecting(true);
        assert!(!gallery.delete_armed, "re-entering selection disarms");
        gallery.menu_for = Some(MediaId(1));
        assert!(gallery.escape(), "menu closes first");
        assert!(gallery.selecting, "selection survives the menu");
        assert!(gallery.escape(), "selection closes next");
        assert!(!gallery.escape(), "nothing left to close");
    }

    #[test]
    fn item_menu_key_is_menu_or_shift_f10_only() {
        assert!(is_item_menu_key("menu", false, false, false, false));
        assert!(is_item_menu_key("contextmenu", false, false, false, false));
        assert!(is_item_menu_key("f10", true, false, false, false), "Shift+F10");
        assert!(!is_item_menu_key("f10", false, false, false, false), "plain F10");
        assert!(!is_item_menu_key("f10", true, true, false, false), "Control chord");
        assert!(!is_item_menu_key("menu", false, false, true, false), "Alt chord");
        assert!(!is_item_menu_key("menu", false, false, false, true), "platform chord");
        assert!(!is_item_menu_key("enter", false, false, false, false));
        assert!(!is_item_menu_key("m", false, false, false, false));
    }

    #[test]
    fn tile_key_opens_menu_and_escape_unwinds_like_the_state() {
        // Menu key on a focused tile, nothing else open.
        assert_eq!(
            gallery_tile_key("menu", false, false, false, false, false, false, false),
            Some(GalleryTileKey::OpenItemMenu)
        );
        // A menu already open elsewhere retargets to the
        // focused tile instead of closing.
        assert_eq!(
            gallery_tile_key("f10", true, false, false, false, true, false, true),
            Some(GalleryTileKey::OpenItemMenu)
        );
        // The viewer covers the gallery: no menu under it.
        assert_eq!(gallery_tile_key("menu", false, false, false, false, false, true, false), None);
        // Escape layers match GalleryState::escape order.
        assert_eq!(
            gallery_tile_key("escape", false, false, false, false, true, true, true),
            Some(GalleryTileKey::CloseItemMenu)
        );
        assert_eq!(
            gallery_tile_key("escape", false, false, false, false, false, true, true),
            Some(GalleryTileKey::CloseViewer)
        );
        assert_eq!(
            gallery_tile_key("escape", false, false, false, false, false, false, true),
            Some(GalleryTileKey::ClearSelection)
        );
        assert_eq!(
            gallery_tile_key("escape", false, false, false, false, false, false, false),
            None,
            "nothing to unwind, the shell keeps the key"
        );
        assert_eq!(
            gallery_tile_key("escape", false, true, false, false, true, false, false),
            None,
            "modified Escape is not the unwind key"
        );
        assert_eq!(gallery_tile_key("down", false, false, false, false, false, false, false), None);
    }

    #[test]
    fn tile_discs_keep_one_anchor_and_paint_order() {
        assert_eq!(
            TILE_DISC_PAINT_ORDER,
            [
                TileDisc::Play,
                TileDisc::Duration,
                TileDisc::Starred,
                TileDisc::Progress,
                TileDisc::Favorite,
                TileDisc::Selection,
            ],
            "selection paints last, its check stays uncovered"
        );
        let anchors = [
            (TileDisc::Play, DiscAnchor::Center),
            (TileDisc::Duration, DiscAnchor::BottomRight),
            (TileDisc::Starred, DiscAnchor::BottomLeft),
            (TileDisc::Progress, DiscAnchor::BottomEdge),
            (TileDisc::Favorite, DiscAnchor::TopRight),
            (TileDisc::Selection, DiscAnchor::TopLeft),
        ];
        for (disc, anchor) in anchors {
            assert_eq!(disc.anchor(), anchor, "{disc:?} keeps its corner");
        }
        for (index, (disc, anchor)) in anchors.iter().enumerate() {
            for (other, other_anchor) in &anchors[index + 1..] {
                assert_ne!(anchor, other_anchor, "{disc:?} and {other:?} never collide");
            }
        }
    }

    #[test]
    fn gallery_row_menu_tap_stops_before_the_row_tap() {
        // The menu control stands inside the row: its tap
        // opens the menu and stops, in selection mode as
        // out of it, so it never also downloads the
        // document, opens the link or toggles the pick
        // the row tap stands for.
        for selecting in [false, true] {
            let tap = gallery_row_tap(MediaId(7), selecting, true);
            assert_eq!(tap.action, MediaAction::OpenItemMenu(MediaId(7)));
            assert!(tap.stop_propagation, "the menu tap never reaches the row");
        }
        let open = gallery_row_tap(MediaId(7), false, false);
        assert_eq!(open.action, MediaAction::OpenItem(MediaId(7)));
        assert!(!open.stop_propagation);
        let pick = gallery_row_tap(MediaId(7), true, false);
        assert_eq!(pick.action, MediaAction::ToggleSelect(MediaId(7)));
        assert!(!pick.stop_propagation);
    }

    #[test]
    fn item_menu_gating_matches_the_egui_gallery() {
        let mut photo = item(1, MediaKind::Photo);
        let rows = item_menu_rows(&photo);
        assert!(rows.contains(&ItemAction::Forward));
        assert!(rows.contains(&ItemAction::Delete), "anyone's outside channels");
        photo.view_once = true;
        let rows = item_menu_rows(&photo);
        assert!(!rows.contains(&ItemAction::Forward), "view-once never forwards");
        assert!(!rows.contains(&ItemAction::Download), "view-once never downloads");
        let mut channel = item(2, MediaKind::Photo);
        channel.in_channel = true;
        let rows = item_menu_rows(&channel);
        assert!(!rows.contains(&ItemAction::Forward), "channels carry no forward");
        assert!(!rows.contains(&ItemAction::ToggleStar), "channels carry no star");
        assert!(!rows.contains(&ItemAction::Delete), "not mine in a channel");
    }

    #[test]
    fn viewer_strip_window_keeps_the_current_thumb_on_stage() {
        // Everything fits: the whole strip stands.
        assert_eq!(viewer_strip_window(5, 4, 8), 0..5);
        // A long strip windows around the current item,
        // clamped at both ends, current always inside.
        assert_eq!(viewer_strip_window(40, 0, 8), 0..8);
        assert_eq!(viewer_strip_window(40, 20, 8), 16..24);
        assert_eq!(viewer_strip_window(40, 39, 8), 32..40);
        for current in 0..40 {
            assert!(viewer_strip_window(40, current, 8).contains(&current));
        }
        // Degenerate capacities never hide the strip.
        assert_eq!(viewer_strip_window(3, 1, 0), 0..3);
        assert_eq!(viewer_strip_window(0, 0, 8), 0..0);
    }

    #[test]
    fn viewer_strip_reveal_window_paints_the_ringed_cell() {
        // No ring on the strip, a ring inside the
        // current window and a stale ring past the
        // strip end all keep the current window whole.
        assert_eq!(viewer_strip_reveal_window(40, 20, None, 8), 16..24);
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(16), 8), 16..24);
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(23), 8), 16..24);
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(40), 8), 16..24);
        // A landing outside shifts the window the
        // least that paints it, the ringed cell at the
        // edge it entered from, and walking on slides
        // the window one cell per landing instead of
        // snapping back to the current item.
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(15), 8), 15..23);
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(14), 8), 14..22);
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(24), 8), 17..25);
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(25), 8), 18..26);
        // The far ends reveal whole at capacity, a
        // strip that fits paints whole under every
        // ring, and every ringed cell stands painted.
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(0), 8), 0..8);
        assert_eq!(viewer_strip_reveal_window(40, 20, Some(39), 8), 32..40);
        assert_eq!(viewer_strip_reveal_window(5, 4, Some(0), 8), 0..5);
        assert_eq!(viewer_strip_reveal_window(3, 1, Some(2), 0), 0..3);
        assert_eq!(viewer_strip_reveal_window(0, 0, Some(0), 8), 0..0);
        for current in 0..40 {
            for focused in 0..40 {
                let window = viewer_strip_reveal_window(40, current, Some(focused), 8);
                assert!(window.contains(&focused), "{current} {focused} {window:?}");
                assert_eq!(window.len(), 8);
            }
        }
    }

    #[test]
    fn viewer_strip_reveal_latch_spends_when_the_current_moves() {
        // Item ids stand apart from strip indexes, so
        // the latch answers for the items it names,
        // never the seats alone. A landing far outside
        // the current window reveals its cell, and a
        // repaint under the same ring and current item
        // keeps the reveal whole instead of snapping
        // back to the current thumb.
        let reveal = StripReveal::default();
        let ringed = Some((0, MediaId(100)));
        assert_eq!(reveal.window(40, 20, MediaId(120), ringed, 8), 0..8);
        assert_eq!(reveal.window(40, 20, MediaId(120), ringed, 8), 0..8);
        // The current item moving under the held ring,
        // an arrow step or a jump, spends the landing:
        // the window follows the current thumb again,
        // keeps following it, and the current item
        // returning to the seat the reveal answered
        // against resurrects nothing under the same
        // ring.
        assert_eq!(reveal.window(40, 21, MediaId(121), ringed, 8), 17..25);
        assert_eq!(reveal.window(40, 30, MediaId(130), ringed, 8), 26..34);
        assert_eq!(reveal.window(40, 20, MediaId(120), ringed, 8), 16..24);
        // The ring moving to the next cell names a
        // fresh landing and reveals it the least shift
        // from the current window; the ring leaving the
        // strip clears the landing, so tabbing back to
        // the same cell reveals it again.
        let next = Some((1, MediaId(101)));
        assert_eq!(reveal.window(40, 20, MediaId(120), next, 8), 1..9);
        assert_eq!(reveal.window(40, 20, MediaId(120), None, 8), 16..24);
        assert_eq!(reveal.window(40, 20, MediaId(120), next, 8), 1..9);
        // Another item swapping under the ringed index
        // names a fresh landing even after the current
        // item spent the standing one, and a stale ring
        // past the strip end clears the landing whole.
        assert_eq!(reveal.window(40, 21, MediaId(121), next, 8), 17..25);
        let swapped = Some((1, MediaId(999)));
        assert_eq!(reveal.window(40, 21, MediaId(121), swapped, 8), 1..9);
        assert_eq!(
            reveal.window(40, 21, MediaId(121), Some((40, MediaId(140))), 8),
            17..25
        );
        assert_eq!(reveal.window(40, 21, MediaId(121), swapped, 8), 1..9);
        // A jump onto the ringed cell itself lands the
        // current item inside its own window, the
        // bordered and ringed thumb painted together.
        let jumped = StripReveal::default();
        assert_eq!(jumped.window(40, 20, MediaId(120), ringed, 8), 0..8);
        assert_eq!(jumped.window(40, 0, MediaId(100), ringed, 8), 0..8);
    }

    #[test]
    fn viewer_walks_viewable_items_and_clamps() {
        let items = sample();
        let mut gallery = GalleryState::global();
        assert_eq!(gallery.viewable_ids(&items), vec![MediaId(1), MediaId(2)]);
        assert!(!gallery.open_viewer(&items[2]), "documents never enter the viewer");
        assert!(gallery.open_viewer(&items[0]));
        let viewable = gallery.viewable_ids(&items);
        let viewer = gallery.viewer.as_mut().unwrap();
        assert!(!viewer.previous(&viewable), "stops at the start");
        assert!(viewer.next(&viewable));
        assert!(!viewer.next(&viewable), "stops at the end");
        // Zooming out at fit leaves the photo fitted:
        // the egui scale floors at 1.0 and never shrinks
        // the photo inside the stage.
        viewer.zoom_out();
        assert_eq!(viewer.zoom, 1.0, "zoom out at fit stays fitted");
        viewer.zoom_in();
        assert!(viewer.zoom > 1.0);
        for _ in 0..20 {
            viewer.zoom_in();
        }
        assert_eq!(viewer.zoom, 4.0, "zoom clamps");
        for _ in 0..20 {
            viewer.zoom_out();
        }
        assert_eq!(viewer.zoom, 1.0, "zoom out floors at fit");
    }

    #[test]
    fn attach_keyboard_skips_disabled_rows() {
        let disabled = [AttachKind::Camera, AttachKind::Poll];
        let mut attach = AttachState::default();
        attach.open_first(&disabled);
        assert_eq!(attach.highlighted, Some(0));
        attach.handle_key(NavKey::Down, &disabled);
        attach.handle_key(NavKey::Down, &disabled);
        assert_eq!(AttachKind::ALL[attach.highlighted.unwrap()], AttachKind::Audio);
        assert_eq!(attach.handle_key(NavKey::Activate, &disabled), Some(AttachKind::Audio));
        assert!(!attach.open, "picking closes");
        // Tab cycles the trap like Down, Shift+Tab like
        // Up, wrapping at both ends and skipping the
        // disabled rows; Home and End land on the first
        // and last enabled rows. Enter then dispatches
        // the row Tab landed on, and Escape closes with
        // no pick.
        let mut attach = AttachState::default();
        attach.open_first(&disabled);
        attach.handle_key(NavKey::End, &disabled);
        assert_eq!(AttachKind::ALL[attach.highlighted.unwrap()], AttachKind::Event);
        attach.handle_key(NavKey::Tab, &disabled);
        assert_eq!(
            AttachKind::ALL[attach.highlighted.unwrap()],
            AttachKind::PhotoVideo,
            "Tab wraps inside the trap"
        );
        attach.handle_key(NavKey::BackTab, &disabled);
        assert_eq!(
            AttachKind::ALL[attach.highlighted.unwrap()],
            AttachKind::Event,
            "Shift+Tab wraps back inside the trap"
        );
        attach.handle_key(NavKey::Home, &disabled);
        assert_eq!(AttachKind::ALL[attach.highlighted.unwrap()], AttachKind::PhotoVideo);
        attach.handle_key(NavKey::Tab, &disabled);
        assert_eq!(attach.handle_key(NavKey::Activate, &disabled), Some(AttachKind::Document));
        attach.open_first(&disabled);
        assert_eq!(attach.handle_key(NavKey::Escape, &disabled), None);
        assert!(!attach.open, "Escape closes with no pick");
    }

    #[test]
    fn channel_attach_disables_location_contact_and_event() {
        // The egui channel rule: media, documents,
        // camera, audio and polls stay pickable.
        assert_eq!(
            AttachKind::CHANNEL_DISABLED,
            [AttachKind::Location, AttachKind::Contact, AttachKind::Event]
        );
        let mut attach = AttachState::default();
        attach.open_first(&AttachKind::CHANNEL_DISABLED);
        let mut picked = Vec::new();
        for _ in 0..AttachKind::ALL.len() {
            attach.handle_key(NavKey::Down, &AttachKind::CHANNEL_DISABLED);
            picked.push(AttachKind::ALL[attach.highlighted.unwrap()]);
        }
        assert!(
            picked.iter().all(|kind| !AttachKind::CHANNEL_DISABLED.contains(kind)),
            "keyboard never lands on a channel-disabled row: {picked:?}"
        );
        assert!(picked.contains(&AttachKind::Poll), "polls stay in a channel");
    }

    #[test]
    fn skin_tone_applies_only_to_eligible_emoji() {
        assert_eq!(apply_skin_tone("\u{1f44d}", SkinTone::Medium), "\u{1f44d}\u{1f3fd}");
        assert_eq!(apply_skin_tone("\u{270c}\u{fe0f}", SkinTone::Dark), "\u{270c}\u{1f3ff}");
        assert_eq!(apply_skin_tone("\u{1f600}", SkinTone::Dark), "\u{1f600}");
        // The two person entries the catalog carries past
        // the hand set take the tone too; the selector
        // used to repaint and change nothing for them.
        assert_eq!(apply_skin_tone("\u{1f6b4}", SkinTone::Medium), "\u{1f6b4}\u{1f3fd}");
        assert_eq!(apply_skin_tone("\u{1f9d8}", SkinTone::Dark), "\u{1f9d8}\u{1f3ff}");
        assert_eq!(apply_skin_tone("\u{1f44d}", SkinTone::Default), "\u{1f44d}");
    }

    #[test]
    fn picker_filters_emoji_stickers_and_local_gifs() {
        let emojis = vec![
            EmojiEntry {
                glyph: "\u{1f600}".to_string(),
                name: "grinning face".to_string(),
                category: EmojiCategory::SmileysPeople,
                recent: true,
            },
            EmojiEntry {
                glyph: "\u{2615}".to_string(),
                name: "coffee".to_string(),
                category: EmojiCategory::FoodDrink,
                recent: false,
            },
        ];
        let mut picker = PickerState::default();
        assert_eq!(picker.visible_emoji(&emojis).len(), 1, "recents first");
        picker.query = "coffee".to_string();
        assert_eq!(picker.visible_emoji(&emojis).len(), 1, "query crosses categories");
        picker.query.clear();
        let packs = vec![StickerPack {
            id: 1,
            name: "Pack".to_string(),
            stickers: vec![
                StickerItem {
                    id: 1,
                    label: "wave".to_string(),
                    thumb: None,
                    favorite: true,
                    recent: true,
                },
                StickerItem {
                    id: 2,
                    label: "nod".to_string(),
                    thumb: None,
                    favorite: false,
                    recent: true,
                },
            ],
        }];
        assert_eq!(picker.visible_stickers(&packs).len(), 2, "favorite recent shows once");
        // A query searches past the favorites seat: a
        // sticker neither favorite nor recent still
        // answers, by label and by its pack's name.
        let packs = vec![StickerPack {
            id: 2,
            name: "Cats".to_string(),
            stickers: vec![StickerItem {
                id: 3,
                label: "sleepy".to_string(),
                thumb: None,
                favorite: false,
                recent: false,
            }],
        }];
        picker.query = "sleep".to_string();
        assert_eq!(picker.visible_stickers(&packs).len(), 1, "query crosses packs");
        picker.query = "cats".to_string();
        assert_eq!(picker.visible_stickers(&packs).len(), 1, "pack name answers");
        picker.query.clear();
        assert!(picker.visible_stickers(&packs).is_empty(), "rest stays favorites");
        let gifs = vec![
            GifItem {
                id: 1,
                label: "old".to_string(),
                thumb: None,
                duration_secs: 2,
                recent: false,
            },
            GifItem {
                id: 2,
                label: "new".to_string(),
                thumb: None,
                duration_secs: 3,
                recent: true,
            },
        ];
        assert_eq!(picker.visible_gifs(&gifs)[0].id, 2, "local recents first");
    }

    #[test]
    fn sticker_pack_index_names_the_holding_pack_only() {
        let pack = |id: u64, items: &[u64]| StickerPack {
            id,
            name: format!("Pack {id}"),
            stickers: items
                .iter()
                .map(|item| StickerItem {
                    id: *item,
                    label: format!("sticker {item}"),
                    thumb: None,
                    favorite: false,
                    recent: false,
                })
                .collect(),
        };
        let packs = vec![pack(1, &[10, 11]), pack(2, &[20])];
        assert_eq!(sticker_pack_index_for_item(&packs, 10), Some(0));
        assert_eq!(sticker_pack_index_for_item(&packs, 20), Some(1));
        // A sticker no local pack holds names no pack:
        // the dialog heads with the sticker itself,
        // never an invented pack.
        assert_eq!(sticker_pack_index_for_item(&packs, 99), None);
        assert_eq!(sticker_pack_index_for_item(&[], 10), None);
    }

    #[test]
    fn emoji_catalog_carries_every_category_whole() {
        // The egui table whole: 349 glyphs over the eight
        // categories in picker order, none invented and
        // none filed under Recent without a book entry.
        let catalog = emoji_catalog(&[]);
        assert_eq!(catalog.len(), 349);
        let counts: Vec<usize> = EmojiCategory::ALL
            .iter()
            .map(|category| catalog.iter().filter(|entry| entry.category == *category).count())
            .collect();
        assert_eq!(counts, vec![0, 81, 37, 52, 36, 38, 46, 40, 19]);
        assert!(catalog.iter().all(|entry| !entry.recent && !entry.name.is_empty()));
        let mut picker = PickerState::default();
        assert!(picker.visible_emoji(&catalog).is_empty(), "no book, no recents");
        for category in EmojiCategory::ALL.into_iter().skip(1) {
            picker.category = category;
            assert!(!picker.visible_emoji(&catalog).is_empty(), "{category:?} paints");
        }
        // Search follows the egui keyword rule across
        // categories, Indonesian keywords included.
        picker.query = "up thumbs".to_owned();
        let hits = picker.visible_emoji(&catalog);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].glyph, "\u{1f44d}");
        picker.query = "thumbs cat".to_owned();
        assert!(picker.visible_emoji(&catalog).is_empty(), "every word must land");
        picker.query = "kucing".to_owned();
        assert_eq!(picker.visible_emoji(&catalog)[0].glyph, "\u{1f431}");
        picker.query = "\u{1f431}".to_owned();
        assert_eq!(picker.visible_emoji(&catalog).len(), 1, "the glyph itself matches");
    }

    #[test]
    fn emoji_recents_book_orders_caps_and_persists() {
        let mut recents: Vec<String> = Vec::new();
        push_emoji_recent(&mut recents, "\u{1f600}");
        push_emoji_recent(&mut recents, "\u{1f44d}");
        push_emoji_recent(&mut recents, "\u{1f600}");
        push_emoji_recent(&mut recents, "");
        assert_eq!(recents, vec!["\u{1f600}".to_owned(), "\u{1f44d}".to_owned()]);
        for index in 0..EMOJI_RECENT_CAP + 5 {
            push_emoji_recent(&mut recents, &format!("e{index}"));
        }
        assert_eq!(recents.len(), EMOJI_RECENT_CAP);
        // Recent paints in book order, deduped against the
        // catalog copy, and a skin-toned pick outside the
        // table still stands.
        let book = vec![
            "\u{1f525}".to_owned(),
            "\u{1f44d}\u{1f3fd}".to_owned(),
            "\u{1f600}".to_owned(),
            "\u{1f525}".to_owned(),
        ];
        let catalog = emoji_catalog(&book);
        let picker = PickerState::default();
        let visible: Vec<&str> =
            picker.visible_emoji(&catalog).iter().map(|entry| entry.glyph.as_str()).collect();
        assert_eq!(visible, vec!["\u{1f525}", "\u{1f44d}\u{1f3fd}", "\u{1f600}"]);
        // The shared file round-trips through a temp
        // feature-state directory; a corrupt file and a
        // missing file both load empty, and duplicates,
        // blanks and overflow fold out on load.
        let dir = std::env::temp_dir()
            .join(format!("whatnext-gpui-emoji-recents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load_emoji_recents(&dir).is_empty(), "missing file loads empty");
        save_emoji_recents(&dir, &book);
        assert_eq!(
            load_emoji_recents(&dir),
            vec!["\u{1f525}".to_owned(), "\u{1f44d}\u{1f3fd}".to_owned(), "\u{1f600}".to_owned()]
        );
        std::fs::write(dir.join(EMOJI_RECENTS_FILE), "not json").expect("corrupt fixture");
        assert!(load_emoji_recents(&dir).is_empty(), "corrupt file loads empty");
        // A file past the byte cap loads empty too,
        // however valid its JSON stands: the read and
        // the parse stay bounded before the strip cap.
        let oversize = format!("[\"{}\"]", "x".repeat(MAX_EMOJI_RECENTS_BYTES as usize));
        std::fs::write(dir.join(EMOJI_RECENTS_FILE), oversize).expect("oversize fixture");
        assert!(load_emoji_recents(&dir).is_empty(), "oversize file loads empty");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn media_recents_book_orders_dedupes_and_caps() {
        let mut recents: Vec<u64> = Vec::new();
        push_media_recent(&mut recents, 7);
        push_media_recent(&mut recents, 9);
        push_media_recent(&mut recents, 7);
        assert_eq!(recents, vec![7, 9], "a standing recent moves to the front");
        for id in 100..100 + MEDIA_RECENT_CAP as u64 + 5 {
            push_media_recent(&mut recents, id);
        }
        assert_eq!(recents.len(), MEDIA_RECENT_CAP, "the book stands capped");
        assert_eq!(recents.first(), Some(&(100 + MEDIA_RECENT_CAP as u64 + 4)));
        assert!(!recents.contains(&7), "the oldest recent leaves past the cap");
        assert!(!recents.contains(&9), "the next oldest leaves with it");
    }

    #[test]
    fn location_pin_and_validation() {
        let mut location = LocationState::new();
        assert!(!location.can_send(), "no pin, no send");
        assert!(!location.set_pin(91.0, 0.0), "latitude range");
        assert!(!location.set_pin(f64::NAN, 0.0), "non-finite rejected");
        assert!(location.set_pin(-1.2, 116.8));
        assert!(location.can_send());
        location.zoom_by(100);
        assert_eq!(location.zoom, MAP_ZOOM_MAX);
    }

    #[test]
    fn contact_selection_single_and_multi() {
        let mut contacts = ContactState::default();
        contacts.toggle(1);
        contacts.toggle(2);
        assert_eq!(contacts.selected, BTreeSet::from([2]), "single replaces");
        contacts.multi = true;
        contacts.toggle(1);
        assert_eq!(contacts.selected.len(), 2);
        contacts.toggle(1);
        assert_eq!(contacts.selected.len(), 1, "multi toggles off");
    }

    #[test]
    fn poll_draft_validation_and_option_cap() {
        let mut poll = PollDraft::default();
        assert!(!poll.can_send());
        poll.question = "Ship it?".to_string();
        poll.options = vec!["Yes".to_string(), "  ".to_string()];
        assert!(!poll.can_send(), "one filled option is not a poll");
        poll.options[1] = "No".to_string();
        assert!(poll.can_send());
        while poll.add_option() {}
        assert_eq!(poll.options.len(), POLL_MAX_OPTIONS);
        assert!(!poll.remove_option(POLL_MAX_OPTIONS), "out of range");
    }

    #[test]
    fn event_draft_validation_and_date_math() {
        let mut event = EventDraft::default();
        assert_eq!(event.validation_error(), Some("event.error_name"));
        event.name = "Demo".to_string();
        assert!(event.validation_error().is_some(), "start required");
        event.start_date = "2026-12-31".to_string();
        event.start_time = "23:30".to_string();
        event.end_date = "2027-01-01".to_string();
        event.end_time = "00:30".to_string();
        assert!(event.can_create(), "end after start across the year edge");
        event.end_date.clear();
        assert!(!event.can_create(), "same-day end before start");
        assert_eq!(
            event_minutes("2026-12-10", "09:05"),
            event_minutes("2026-12-10", "08:05").map(|minutes| minutes + 60)
        );
        assert_eq!(event_minutes("2026-13-01", "09:00"), None);
        assert_eq!(event_minutes("2026-12-10", "24:00"), None);
        assert_eq!(event_minutes("2026-02-31", "09:00"), None);
        assert_eq!(event_minutes("999999999999999999-01-01", "09:00"), None);
        assert_eq!(event_minutes("0000-01-01", "09:00"), None);
    }

    #[test]
    fn event_create_seed_opens_on_the_next_whole_hour() {
        // Mid-hour rounds up to the coming hour, on
        // the hour strictly to the next one, and the
        // last hour of a year rolls the date over.
        let at = |date: &str, time: &str| event_minutes(date, time).expect("valid fields");
        let seeded = EventDraft::new_at(at("2026-12-14", "10:20"));
        assert_eq!(seeded.start_date, "2026-12-14");
        assert_eq!(seeded.start_time, "11:00");
        assert_eq!(seeded.end_date, "2026-12-14");
        assert!(seeded.end_time.is_empty() && seeded.name.is_empty());
        let on_hour = EventDraft::new_at(at("2026-12-14", "11:00"));
        assert_eq!(on_hour.start_time, "12:00", "strictly after now");
        let year_edge = EventDraft::new_at(at("2026-12-31", "23:45"));
        assert_eq!(year_edge.start_date, "2027-01-01");
        assert_eq!(year_edge.start_time, "00:00");
        assert_eq!(year_edge.end_date, "2027-01-01");
    }

    #[test]
    fn date_only_edit_shifts_the_untouched_end_date() {
        let mut draft = EventDraft {
            name: "Review".to_string(),
            start_date: "2026-12-12".to_string(),
            start_time: "19:00".to_string(),
            end_date: "2026-12-10".to_string(),
            end_time: "21:00".to_string(),
            ..EventDraft::default()
        };
        // The raw draft reads end before start; the edit
        // submit shifts the untouched end by the same
        // two days the start moved.
        assert!(!draft.can_create());
        let shifted = draft.for_edit_submit("2026-12-10", "2026-12-10");
        assert_eq!(shifted.end_date, "2026-12-12");
        assert!(shifted.can_create());
        // A touched end date stands as typed.
        draft.end_date = "2026-12-11".to_string();
        let touched = draft.for_edit_submit("2026-12-10", "2026-12-10");
        assert_eq!(touched.end_date, "2026-12-11");
        // No end time, no shift.
        draft.end_date = "2026-12-10".to_string();
        draft.end_time.clear();
        let open = draft.for_edit_submit("2026-12-10", "2026-12-10");
        assert_eq!(open.end_date, "2026-12-10");
    }

    #[test]
    fn edit_seed_without_an_end_saves_as_it_stands() {
        // The edit seed of an event without an end:
        // end date carries the start date, end time
        // empty. The egui rule reads that as no end,
        // so Save stands enabled before any touch.
        let draft = EventDraft {
            name: "Review".to_string(),
            start_date: "2026-12-10".to_string(),
            start_time: "19:00".to_string(),
            end_date: "2026-12-10".to_string(),
            end_time: String::new(),
            ..EventDraft::default()
        };
        assert_eq!(draft.validation_error(), None);
        assert!(draft.can_create());
    }

    #[test]
    fn malformed_end_reads_as_format_not_order() {
        // The egui split: an end that does not parse
        // is the format refusal, only an end at or
        // before the start is the order one.
        let mut draft = EventDraft {
            name: "Review".to_string(),
            start_date: "2026-12-10".to_string(),
            start_time: "19:00".to_string(),
            end_date: "2026-13-40".to_string(),
            end_time: "21:00".to_string(),
            ..EventDraft::default()
        };
        assert_eq!(draft.validation_error(), Some("event.error_start"));
        draft.end_date = "2026-12-10".to_string();
        draft.end_time = "not-a-time".to_string();
        assert_eq!(draft.validation_error(), Some("event.error_start"));
        draft.end_time = "19:00".to_string();
        assert_eq!(draft.validation_error(), Some("event.error_end"));
        draft.end_time = "18:00".to_string();
        assert_eq!(draft.validation_error(), Some("event.error_end"));
        draft.end_time = "21:00".to_string();
        assert_eq!(draft.validation_error(), None);
    }

    #[test]
    fn picker_scroll_height_yields_on_a_short_window() {
        // The standard body stands at desktop heights
        // and with no caller bound; at the window
        // minimum the body yields so the tab strip and
        // search field stay inside the window, and a
        // stray measure rests at the standard height.
        assert_eq!(picker_scroll_height(None), 320.0);
        assert_eq!(picker_scroll_height(Some(900.0)), 320.0);
        assert_eq!(picker_scroll_height(Some(376.0)), 216.0);
        assert_eq!(picker_scroll_height(Some(200.0)), 96.0);
        assert_eq!(picker_scroll_height(Some(f32::NAN)), 320.0);
    }

    #[test]
    fn format_helpers_and_grid_geometry() {
        assert_eq!(format_duration(65), "1:05");
        assert_eq!(format_duration(3661), "1:01:01");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(470 * 1024), "470 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024 / 2), "1.5 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
        assert_eq!(link_host("https://example.com/a?b=1"), "example.com");
        // The Links row title: the preview title trimmed
        // of the padding it rode the wire with, the host
        // standing in when the preview stated none or
        // only whitespace, the egui and dock rule.
        assert_eq!(link_row_title("https://example.com/a", "  Guide\n"), "Guide");
        assert_eq!(link_row_title("https://example.com/a", ""), concat!("example", ".com"));
        assert_eq!(link_row_title("https://example.com/a", " \n\t "), concat!("example", ".com"));
        // The dock Docs row meta: size, day and clock,
        // the egui meta whole. Today and an unstated
        // day paint no day word, yesterday localizes,
        // an older label stands as resolved, and a
        // zero size states nothing.
        assert_eq!(
            document_row_meta(470 * 1024, "Today", "14:02", Locale::En),
            "470 KB \u{b7} 14:02"
        );
        assert_eq!(
            document_row_meta(470 * 1024, "Yesterday", "14:02", Locale::En),
            "470 KB \u{b7} Yesterday \u{b7} 14:02"
        );
        assert_eq!(
            document_row_meta(470 * 1024, "Yesterday", "14:02", Locale::Id),
            "470 KB \u{b7} Kemarin \u{b7} 14:02"
        );
        assert_eq!(
            document_row_meta(0, "12 November 2026", "09:15", Locale::En),
            "12 November 2026 \u{b7} 09:15"
        );
        assert_eq!(document_row_meta(0, "", "09:15", Locale::En), "09:15");
        assert_eq!(grid_columns(376.0), 3, "drawer width is three columns");
        assert_eq!(grid_columns(1200.0), 6, "global gallery caps at six");
        assert_eq!(grid_columns(f32::NAN), 3);
        assert!(grid_cell(376.0, 3) > 120.0);
        // The grid sizes off the panel less both side
        // insets: at the shell panel width and at drawer
        // width the row of cells, gaps and insets spans
        // the panel exactly, never past its edge.
        for (panel, inset) in [(440.0, 16.0), (408.0, 16.0), (1200.0, 16.0)] {
            let (columns, cell) = grid_geometry(panel, inset);
            let row = inset * 2.0 + cell * columns as f32 + GRID_GAP * (columns - 1) as f32;
            assert!((row - panel).abs() < 0.01, "row {row} spans panel {panel}");
        }
        let (columns, cell) = grid_geometry(440.0, 16.0);
        assert_eq!(columns, 3, "panel width is three columns");
        assert!((cell - 133.33).abs() < 0.01, "cell {cell} leaves both insets");
        assert_eq!(grid_geometry(1200.0, 16.0).0, 6, "global gallery caps at six");
        assert_eq!(grid_geometry(f32::NAN, 16.0), (3, 48.0));
        assert_eq!(grid_geometry(20.0, 16.0), (3, 48.0), "narrow panels keep the floor");
    }

    #[test]
    fn viewer_stage_spans_the_surface_measure() {
        // The 1000 pt critic surface: the stage stands at
        // 860 wide, not the old square placeholder's 619.
        let (w, h) = viewer_stage_size(1000.0);
        assert!((w - 860.0).abs() < 0.01);
        assert!((h - 619.2).abs() < 0.01);
        // Narrow windows keep the floors.
        assert_eq!(viewer_stage_size(200.0), (240.0, 200.0));
        assert!(viewer_stage_size(f32::MAX).0.is_finite());
        assert!(viewer_stage_size(f32::MAX).1.is_finite());
    }

    #[test]
    fn photo_bytes_resolve_to_tile_and_viewer_sources() {
        // Encoded model bytes stand as both sources, so the
        // grid tile, the viewer stage and the strip all
        // paint the same pixels.
        let resolved =
            item(1, MediaKind::Photo).with_photo_bytes(Some(crate::model::DEMO_PHOTO_PNG));
        assert_eq!(resolved.load, LoadState::Ready);
        assert!(resolved.tile_source().is_some());
        assert!(resolved.viewer_source().is_some());
        // A JPEG header claims a source too: the format is
        // sniffed, never assumed from the caller.
        let jpeg =
            item(2, MediaKind::Photo).with_photo_bytes(Some(crate::model::DEMO_MEDIA_PHOTO_JPEG));
        assert_eq!(jpeg.load, LoadState::Ready);
        assert!(jpeg.tile_source().is_some());
    }

    #[test]
    fn photo_bytes_absent_or_unclaimed_read_honest_states() {
        // No bytes yet is not-downloaded, not a ready
        // placeholder; bytes no format claims are failed,
        // never a broken image.
        let missing = item(1, MediaKind::Photo).with_photo_bytes(None);
        assert_eq!(missing.load, LoadState::NotDownloaded);
        assert!(missing.tile_source().is_none());
        let bogus = item(2, MediaKind::Photo).with_photo_bytes(Some(b"not an image"));
        assert_eq!(bogus.load, LoadState::Failed);
        assert!(bogus.tile_source().is_none());
        assert!(bogus.viewer_source().is_none());
        let empty = item(3, MediaKind::Photo).with_photo_bytes(Some(&[]));
        assert_eq!(empty.load, LoadState::Failed);
    }

    #[test]
    fn view_once_never_stores_photo_bytes() {
        let mut once = item(1, MediaKind::Photo);
        once.view_once = true;
        once.set_photo_bytes(Some(crate::model::DEMO_PHOTO_PNG));
        assert!(once.thumb.is_none() && once.full.is_none());
        assert!(once.tile_source().is_none());
        assert!(once.viewer_source().is_none());
    }

    #[test]
    fn message_media_bytes_resolve_the_gallery_item() {
        let model = crate::model::DemoModel::demo();
        let photo = model
            .messages_for(ChatId(1))
            .into_iter()
            .find(|message| message.kind == crate::model::MessageKind::Image)
            .expect("demo dataset carries a photo")
            .clone();
        // The demo photo carries its bytes now, so the
        // unresolved leg clears them first: no bytes yet
        // stands on the placeholder tile.
        let mut bare = photo.clone();
        bare.media_bytes = None;
        let mut unresolved = item(photo.id.0, MediaKind::Photo);
        unresolved.apply_message_media(&bare);
        assert!(!unresolved.view_once);
        assert_eq!(unresolved.load, LoadState::NotDownloaded);
        assert!(unresolved.tile_source().is_none());
        assert!(unresolved.viewer_source().is_none());
        // Bytes landed on the message resolve the item
        // through the same field the conversation tile
        // paints.
        let mut landed = photo.clone();
        landed.media_bytes = Some(std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG));
        let mut resolved = item(photo.id.0, MediaKind::Photo);
        resolved.apply_message_media(&landed);
        assert!(!resolved.view_once);
        assert_eq!(resolved.load, LoadState::Ready);
        assert!(resolved.tile_source().is_some());
        assert!(resolved.viewer_source().is_some());
        // View-once travels with the message and stores
        // no source, whatever bytes sit on it.
        let mut once_message = photo.clone();
        once_message.view_once = true;
        let mut once = item(photo.id.0, MediaKind::Photo);
        once.apply_message_media(&once_message);
        assert!(once.view_once);
        assert!(once.thumb.is_none() && once.full.is_none());
        assert!(once.tile_source().is_none());
        // A document item keeps its row state: preview
        // bytes on the message never read as a photo load,
        // and a message stating no document facts leaves
        // the caller's resolved size standing.
        let mut document = item(
            photo.id.0,
            MediaKind::Document {
                name: "report.pdf".to_string(),
                size_bytes: Some(2048),
                page_count: None,
            },
        );
        document.apply_message_media(&photo);
        assert_eq!(document.load, LoadState::Ready);
        assert!(document.thumb.is_none() && document.full.is_none());
        assert!(matches!(
            document.kind,
            MediaKind::Document { size_bytes: Some(2048), page_count: None, .. }
        ));
        // The size and page count the wire stated travel
        // onto the item the shell mapped with none, so
        // the Docs row paints its size line.
        let mut stated = photo.clone();
        stated.document_size_bytes = 470 * 1024;
        stated.document_page_count = Some(12);
        let mut mapped = document.clone();
        if let MediaKind::Document { size_bytes, page_count, .. } = &mut mapped.kind {
            *size_bytes = None;
            *page_count = None;
        }
        mapped.apply_message_media(&stated);
        assert!(matches!(
            mapped.kind,
            MediaKind::Document { size_bytes: Some(481_280), page_count: Some(12), .. }
        ));
    }

    #[test]
    fn tile_source_falls_back_to_full_pixels() {
        // Only full-size pixels resolved: the tile paints
        // them cover-cropped instead of a placeholder.
        let mut full_only = item(1, MediaKind::Photo);
        full_only.full = crate::avatar::photo_source(crate::model::DEMO_PHOTO_PNG);
        assert!(full_only.thumb.is_none());
        assert!(full_only.tile_source().is_some());
    }

    #[test]
    fn view_once_offered_only_for_single_photo_or_video() {
        let staged = |kind| StagedItem {
            id: 1,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        assert!(view_once_offered(&[staged(StagedKind::Photo)]));
        assert!(!view_once_offered(&[staged(StagedKind::Document)]));
        assert!(!view_once_offered(&[staged(StagedKind::Photo), staged(StagedKind::Photo)]));
        assert!(!view_once_offered(&[]));
    }

    /// The send gate behind the toggle, the egui rule:
    /// view-once reaches the wire only for the single
    /// photo or video it was armed on. An album that
    /// grew after arming, and a flag on a GIF, document
    /// or audio file, send plain.
    #[test]
    fn staged_view_once_sent_only_for_the_single_armed_photo_or_video() {
        let armed = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: true,
            hd: false,
        };
        assert!(staged_view_once_sent(&[armed(1, StagedKind::Photo)]));
        assert!(staged_view_once_sent(&[armed(1, StagedKind::Video)]));
        assert!(
            !staged_view_once_sent(&[armed(1, StagedKind::Photo), armed(2, StagedKind::Photo)]),
            "an album sends plain even when its first file was armed alone"
        );
        for kind in [StagedKind::Gif, StagedKind::Document, StagedKind::Audio] {
            assert!(!staged_view_once_sent(&[armed(1, kind)]), "{kind:?} never view-once");
        }
        let mut unarmed = armed(1, StagedKind::Photo);
        unarmed.view_once = false;
        assert!(!staged_view_once_sent(&[unarmed]));
        assert!(!staged_view_once_sent(&[]));
    }

    /// Album reorder targets: a tile stop moves its own
    /// staging id one place, edges and non-tile stops
    /// answer nothing instead of wrapping.
    #[test]
    fn staged_reorder_target_moves_the_ring_tile_inside_the_album() {
        let item = |id| StagedItem {
            id,
            name: "file".into(),
            kind: StagedKind::Photo,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let album = [item(7), item(9), item(11)];
        assert_eq!(staged_reorder_target(&album, "staged-edit-9", -1), Some((9, 0)));
        assert_eq!(staged_reorder_target(&album, "staged-remove-9", 1), Some((9, 2)));
        assert_eq!(staged_reorder_target(&album, "staged-hd-7", 1), Some((7, 1)));
        assert_eq!(staged_reorder_target(&album, "staged-edit-7", -1), None, "left edge");
        assert_eq!(staged_reorder_target(&album, "staged-edit-11", 1), None, "right edge");
        assert_eq!(staged_reorder_target(&album, "media-staged-caption", 1), None);
        assert_eq!(staged_reorder_target(&album, "media-staged-send", -1), None);
        assert_eq!(staged_reorder_target(&album, "staged-edit-99", 1), None, "unknown id");
        assert_eq!(staged_reorder_target(&album, "staged-edit-x", 1), None, "unparsable id");
    }

    /// The standing tray replays its interned stops:
    /// a second derivation under the same key shares
    /// every id and label allocation, the tile labels
    /// share across tiles, and a moved key leg (the
    /// sending flag, the locale, a tile kind) rebuilds
    /// instead of replaying the standing words.
    #[test]
    fn staged_focus_stops_replay_the_interned_pair() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let album = [item(5701, StagedKind::Photo), item(5702, StagedKind::Photo)];
        let first = staged_focus_stops(&album, Locale::En, false);
        let replay = staged_focus_stops(&album, Locale::En, false);
        assert_eq!(first, replay);
        // The replay shares the stop buffer itself, not
        // only the interned pair inside it, and the
        // keys-only form a shell entry walk uses shares
        // the same buffer without an item list.
        assert!(std::rc::Rc::ptr_eq(&first, &replay));
        let by_keys = staged_focus_stops_by(
            || album.iter().map(|item| (item.id, item.kind)),
            album.len(),
            Locale::En,
            false,
        );
        assert!(std::rc::Rc::ptr_eq(&first, &by_keys));
        for (standing, replayed) in first.iter().zip(replay.iter()) {
            assert!(std::rc::Rc::ptr_eq(&standing.id, &replayed.id));
            assert!(std::rc::Rc::ptr_eq(&standing.label, &replayed.label));
        }
        // The edit, remove and HD labels intern once
        // and share across the album's tiles.
        assert!(std::rc::Rc::ptr_eq(&first[0].label, &first[3].label));
        assert!(std::rc::Rc::ptr_eq(&first[1].label, &first[4].label));
        assert!(std::rc::Rc::ptr_eq(&first[2].label, &first[5].label));
        // A moved tail rebuilds: Send leaves while a
        // send stands, the matched tile prefix shares
        // its standing allocations whole, and the
        // rebuilt caption shares the standing pair,
        // its word standing the same.
        let sending = staged_focus_stops(&album, Locale::En, true);
        assert!(!sending.iter().any(|stop| &*stop.id == "media-staged-send"));
        assert!(std::rc::Rc::ptr_eq(&first[0].id, &sending[0].id));
        assert!(std::rc::Rc::ptr_eq(
            &first[first.len() - 2].id,
            &sending[sending.len() - 1].id
        ));
        assert!(std::rc::Rc::ptr_eq(
            &first[first.len() - 2].label,
            &sending[sending.len() - 1].label
        ));
        // The locale leg rebuilds the labels whole.
        let localized = staged_focus_stops(&album, Locale::Id, false);
        assert!(!std::rc::Rc::ptr_eq(&first[0].label, &localized[0].label));
        // A kind leg rebuilds the tile stops: a GIF
        // tile offers its badge alone.
        let gif = [item(5701, StagedKind::Gif), item(5702, StagedKind::Photo)];
        let rebuilt = staged_focus_stops(&gif, Locale::En, false);
        assert_eq!(&*rebuilt[0].id, "staged-remove-5701");
        assert!(!std::rc::Rc::ptr_eq(&first[0].id, &rebuilt[0].id));
    }

    /// The borrowed props shape and the shared word
    /// values: the props name the standing caller
    /// entry slice whole, each entry naming its item
    /// in place with no reference list between, and a
    /// clone of either shared tile word carries its
    /// value.
    #[test]
    fn staged_paint_borrows_items_and_shares_tile_words() {
        struct Entry {
            item: StagedItem,
        }
        impl AsRef<StagedItem> for Entry {
            fn as_ref(&self) -> &StagedItem {
                &self.item
            }
        }
        let entries = [Entry {
            item: StagedItem {
                id: 5801,
                name: "weekend".into(),
                kind: StagedKind::Photo,
                thumb: None,
                size_label: "large".into(),
                view_once: false,
                hd: false,
            },
        }];
        let props = StagedProps {
            theme: Theme::dark(),
            locale: Locale::En,
            items: &entries[..],
            caption: "",
            sending: false,
            caption_focused: false,
            focused_stop: None,
        };
        assert!(std::ptr::eq(props.items[0].as_ref(), &entries[0].item));
        assert_eq!(&*props.items[0].as_ref().name.clone(), "weekend");
        assert_eq!(&*props.items[0].as_ref().size_label.clone(), "large");
    }

    /// The standing stops carry the cache legs whole:
    /// a kind move no stop reads replays the buffer,
    /// a document standing where a video stood behind
    /// the first tile and an audio file where a GIF
    /// stood alone, while a single video standing
    /// where a GIF stood rebuilds, the view-once stop
    /// arriving with it.
    #[test]
    fn staged_stops_replay_a_kind_no_stop_reads() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let album = [item(5901, StagedKind::Photo), item(5902, StagedKind::Video)];
        let first = staged_focus_stops(&album, Locale::En, false);
        let moved = [item(5901, StagedKind::Photo), item(5902, StagedKind::Document)];
        let replay = staged_focus_stops(&moved, Locale::En, false);
        assert!(std::rc::Rc::ptr_eq(&first, &replay));
        let gif = [item(5903, StagedKind::Gif)];
        let standing = staged_focus_stops(&gif, Locale::En, false);
        assert!(!standing.iter().any(|stop| &*stop.id == "media-staged-view-once"));
        let audio = [item(5903, StagedKind::Audio)];
        let replay = staged_focus_stops(&audio, Locale::En, false);
        assert!(std::rc::Rc::ptr_eq(&standing, &replay));
        let video = [item(5903, StagedKind::Video)];
        let rebuilt = staged_focus_stops(&video, Locale::En, false);
        assert!(rebuilt.iter().any(|stop| &*stop.id == "media-staged-view-once"));
        assert!(!std::rc::Rc::ptr_eq(&standing, &rebuilt));
    }

    /// A cache miss walks the keys once: the matched
    /// standing prefix and its tile words share whole
    /// into the rebuilt stops, the moved tile builds
    /// from the same walk, and the caption and Send
    /// words the paint reads stand on the standing
    /// stops themselves.
    #[test]
    fn staged_miss_walks_keys_once_and_shares_the_standing_prefix() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let album = [item(6101, StagedKind::Photo), item(6102, StagedKind::Photo)];
        let first = staged_focus_stops(&album, Locale::En, false);
        let walks = std::cell::Cell::new(0usize);
        let moved = [item(6101, StagedKind::Photo), item(6103, StagedKind::Photo)];
        let rebuilt = staged_focus_stops_by(
            || {
                walks.set(walks.get() + 1);
                moved.iter().map(|item| (item.id, item.kind))
            },
            moved.len(),
            Locale::En,
            false,
        );
        assert_eq!(walks.get(), 1, "a miss walks the keys once");
        // The matched first tile shares its standing
        // id and label allocations, and the moved tile
        // shares the standing tile words behind it.
        assert!(std::rc::Rc::ptr_eq(&first[0].id, &rebuilt[0].id));
        assert!(std::rc::Rc::ptr_eq(&first[0].label, &rebuilt[0].label));
        assert_eq!(&*rebuilt[3].id, "staged-edit-6103");
        assert!(std::rc::Rc::ptr_eq(&first[0].label, &rebuilt[3].label));
        assert!(std::rc::Rc::ptr_eq(&first[1].label, &rebuilt[4].label));
        // The caption and Send stops stand direct
        // in the standing tail, shared whole from
        // it, the count riding Send.
        let (caption, view_once, send) = staged_tail_stops(&rebuilt);
        let caption = caption.expect("caption stop stands");
        assert!(view_once.is_none(), "an album offers no view-once stop");
        assert!(std::rc::Rc::ptr_eq(&caption.id, &first[first.len() - 2].id));
        assert!(std::rc::Rc::ptr_eq(&caption.label, &first[first.len() - 2].label));
        assert_eq!(&*caption.label, "Add a caption\u{2026}");
        let send = send.expect("send stop stands");
        assert!(std::rc::Rc::ptr_eq(&send.id, &first[first.len() - 1].id));
        assert!(std::rc::Rc::ptr_eq(&send.label, &first[first.len() - 1].label));
        assert_eq!(&*send.label, "Send 2");
        // A hit walks once too and replays the buffer.
        walks.set(0);
        let replay = staged_focus_stops_by(
            || {
                walks.set(walks.get() + 1);
                moved.iter().map(|item| (item.id, item.kind))
            },
            moved.len(),
            Locale::En,
            false,
        );
        assert_eq!(walks.get(), 1, "a hit walks the keys once");
        assert!(std::rc::Rc::ptr_eq(&rebuilt, &replay));
    }

    /// A moved first tile and a moved tail intern
    /// their words from the standing stops where the
    /// word stands the same: the tile labels and the
    /// caption, view-once and Send pairs share whole
    /// behind a tile no prefix matched, and a Send
    /// word the count moved interns fresh under the
    /// shared id.
    #[test]
    fn staged_moved_tile_and_tail_share_the_standing_words() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let single = [item(6201, StagedKind::Photo)];
        let first = staged_focus_stops(&single, Locale::En, false);
        // The first tile moves with no matched prefix:
        // its labels and the whole tail share the
        // standing allocations, the count standing.
        let moved = [item(6202, StagedKind::Photo)];
        let rebuilt = staged_focus_stops(&moved, Locale::En, false);
        assert_eq!(&*rebuilt[0].id, "staged-edit-6202");
        assert!(std::rc::Rc::ptr_eq(&first[0].label, &rebuilt[0].label));
        assert!(std::rc::Rc::ptr_eq(&first[1].label, &rebuilt[1].label));
        assert!(std::rc::Rc::ptr_eq(&first[2].label, &rebuilt[2].label));
        let (caption, view_once, send) = staged_tail_stops(&rebuilt);
        let caption = caption.expect("caption stop stands");
        let view_once = view_once.expect("view-once stop stands");
        let send = send.expect("send stop stands");
        assert!(std::rc::Rc::ptr_eq(&caption.id, &first[3].id));
        assert!(std::rc::Rc::ptr_eq(&caption.label, &first[3].label));
        assert!(std::rc::Rc::ptr_eq(&view_once.id, &first[4].id));
        assert!(std::rc::Rc::ptr_eq(&view_once.label, &first[4].label));
        assert!(std::rc::Rc::ptr_eq(&send.id, &first[5].id));
        assert!(std::rc::Rc::ptr_eq(&send.label, &first[5].label));
        // The count moves: the Send word interns
        // fresh under the shared id, the caption pair
        // still sharing whole.
        let album = [item(6202, StagedKind::Photo), item(6203, StagedKind::Photo)];
        let grown = staged_focus_stops(&album, Locale::En, false);
        let (caption, _, send) = staged_tail_stops(&grown);
        let caption = caption.expect("caption stop stands");
        let send = send.expect("send stop stands");
        assert!(std::rc::Rc::ptr_eq(&caption.label, &first[3].label));
        assert!(std::rc::Rc::ptr_eq(&send.id, &first[5].id));
        assert!(!std::rc::Rc::ptr_eq(&send.label, &first[5].label));
        assert_eq!(&*send.label, "Send 2");
    }

    /// The paint forms stand on the stops themselves:
    /// every stop's element id and word read as its
    /// interned id and label, the long view-once word
    /// clones by refcount, a partial tail gaining the
    /// view-once toggle or Send shares the literal id
    /// and its standing word whole, and the locale
    /// words replay whole across a locale move and
    /// back, no locale evicting another.
    #[test]
    fn staged_paint_forms_and_partial_tail_ids_share_the_standing_words() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let album = [item(6301, StagedKind::Photo), item(6302, StagedKind::Photo)];
        let standing = staged_focus_stops(&album, Locale::En, false);
        for stop in standing.iter() {
            assert_eq!(&*stop.element_id, &*stop.id);
            assert_eq!(&*stop.word, &*stop.label);
        }
        // The album tail names no view-once stop: the
        // single gaining it shares the literal id and
        // the standing locale word whole, and that
        // word clones by refcount for the paint and
        // its accessibility node.
        let single = [item(6301, StagedKind::Photo)];
        let gained = staged_focus_stops(&single, Locale::En, false);
        let (_, view_once, send) = staged_tail_stops(&gained);
        let view_once = view_once.expect("view-once stop stands");
        let send = send.expect("send stop stands");
        assert_eq!(&*view_once.element_id, "media-staged-view-once");
        assert!(std::ptr::eq(
            view_once.word.as_ptr(),
            view_once.word.clone().as_ptr()
        ));
        let first_view_once_id = view_once.id.clone();
        let first_view_once_label = view_once.label.clone();
        let first_send_id = send.id.clone();
        let first_send_label = send.label.clone();
        // The toggle leaves with the album and gains
        // again behind a moved tile: the literal id
        // and the standing word share across both
        // gains, the word standing in its locale
        // cache while the tail lacked it.
        let _ = staged_focus_stops(&album, Locale::En, false);
        let moved = [item(6303, StagedKind::Photo)];
        let regained = staged_focus_stops(&moved, Locale::En, false);
        let (_, view_once, _) = staged_tail_stops(&regained);
        let view_once = view_once.expect("view-once stop stands");
        assert!(std::rc::Rc::ptr_eq(&view_once.id, &first_view_once_id));
        assert!(std::rc::Rc::ptr_eq(&view_once.label, &first_view_once_label));
        // Send leaves while a send stands and gains
        // again when it settles: the literal id and
        // the standing Send word share the same way.
        let sending = staged_focus_stops(&moved, Locale::En, true);
        assert!(!sending.iter().any(|stop| &*stop.id == "media-staged-send"));
        let settled = staged_focus_stops(&moved, Locale::En, false);
        let (_, _, send) = staged_tail_stops(&settled);
        let send = send.expect("send stop stands");
        assert!(std::rc::Rc::ptr_eq(&send.id, &first_send_id));
        assert!(std::rc::Rc::ptr_eq(&send.label, &first_send_label));
        assert_eq!(&*send.word, "Send");
        // The locale words replay whole in their
        // locale, the sending word among them, and
        // moving to the other locale and back evicts
        // nothing.
        let english = staged_locale_words(Locale::En);
        assert!(std::rc::Rc::ptr_eq(&english, &staged_locale_words(Locale::En)));
        assert_eq!(&*english.sending, "Sending\u{2026}");
        assert_eq!(&*english.view_once_short, "View once");
        assert!(english.hd_hint.contains("HD"));
        let indonesian = staged_locale_words(Locale::Id);
        assert!(!std::rc::Rc::ptr_eq(&english, &indonesian));
        assert_eq!(&*indonesian.sending, "Mengirim\u{2026}");
        assert!(std::rc::Rc::ptr_eq(&english, &staged_locale_words(Locale::En)));
    }

    /// The tail names its stops direct behind the
    /// tiles and a moved tile shares its id words
    /// whole: the direct tail reads the caption,
    /// view-once and Send stops in painted order
    /// with no scan, a slice naming tile stops
    /// answers nothing for the fallback, tiles
    /// standing in the other order share every id
    /// allocation with the order they left, and
    /// the caption value shares whole while it
    /// stands and again behind another caption.
    #[test]
    fn staged_tail_direct_and_moved_tile_ids_share_the_standing_words() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let album = [item(6401, StagedKind::Photo), item(6402, StagedKind::Photo)];
        let standing = staged_focus_stops(&album, Locale::En, false);
        // The tail stands direct behind the six
        // tile stops: caption then Send, no
        // view-once stop in an album.
        let (caption, view_once, send) =
            staged_tail_direct(&standing[6..]).expect("the tail names its stops direct");
        assert_eq!(&*caption.expect("caption stands").id, "media-staged-caption");
        assert!(view_once.is_none());
        assert_eq!(&*send.expect("send stands").label, "Send 2");
        assert!(staged_tail_direct(&standing[..2]).is_none());
        assert!(staged_tail_direct(&[]).is_none());
        // The tiles stand in the other order: every
        // moved tile id shares its standing
        // allocation, and the tail shares whole.
        let moved = [item(6402, StagedKind::Photo), item(6401, StagedKind::Photo)];
        let rebuilt = staged_focus_stops(&moved, Locale::En, false);
        for (before, after) in [(0, 3), (1, 4), (2, 5), (3, 0), (4, 1), (5, 2)] {
            assert!(std::rc::Rc::ptr_eq(
                &standing[before].id,
                &rebuilt[after].id
            ));
        }
        assert!(std::rc::Rc::ptr_eq(&standing[6].id, &rebuilt[6].id));
        assert!(std::rc::Rc::ptr_eq(&standing[7].label, &rebuilt[7].label));
        // The caption value shares while it stands.
        let value = staged_caption_value("Weekend plans with the whole album attached");
        assert!(std::ptr::eq(
            value.as_ptr(),
            staged_caption_value("Weekend plans with the whole album attached").as_ptr()
        ));
        assert_eq!(
            &*staged_caption_value("Other plans with the whole album attached"),
            "Other plans with the whole album attached"
        );
        // The first caption stands again behind the
        // other caption, sharing its allocation
        // whole from the bounded row.
        assert!(std::ptr::eq(
            value.as_ptr(),
            staged_caption_value("Weekend plans with the whole album attached").as_ptr()
        ));
        // The row holds eight captions: six further
        // captions beside the two standing leave the
        // first sharing whole, and eight newer
        // captions behind it evict it, so it rebuilds
        // in a fresh allocation.
        for n in 0..6 {
            staged_caption_value(&format!("Filler caption {n} for the row"));
        }
        assert!(std::ptr::eq(
            value.as_ptr(),
            staged_caption_value("Weekend plans with the whole album attached").as_ptr()
        ));
        for n in 0..8 {
            staged_caption_value(&format!("Newer caption {n} for the row"));
        }
        assert!(!std::ptr::eq(
            value.as_ptr(),
            staged_caption_value("Weekend plans with the whole album attached").as_ptr()
        ));
        // The seats stand fixed and a hit stands
        // most recent by relinking its seat alone:
        // eight fresh captions fill the row, a hit
        // on the first
        // behind the other seven refreshes it, seven
        // newer captions evict the other seven
        // around it while it still shares whole, and
        // eight newer captions behind that hit evict
        // it, so it rebuilds in a fresh allocation.
        let seats: Vec<String> = (0..8)
            .map(|n| format!("Seat direct caption {n} standing"))
            .collect();
        let first = staged_caption_value(&seats[0]);
        for caption in &seats[1..] {
            staged_caption_value(caption);
        }
        assert!(std::ptr::eq(
            first.as_ptr(),
            staged_caption_value(&seats[0]).as_ptr()
        ));
        for n in 0..7 {
            staged_caption_value(&format!("Seat direct newer {n} standing"));
        }
        assert!(std::ptr::eq(
            first.as_ptr(),
            staged_caption_value(&seats[0]).as_ptr()
        ));
        for n in 7..15 {
            staged_caption_value(&format!("Seat direct newer {n} standing"));
        }
        assert!(!std::ptr::eq(
            first.as_ptr(),
            staged_caption_value(&seats[0]).as_ptr()
        ));
        // Captions of one length stand beside each
        // other in seats of their own, each sharing
        // whole behind the other, and a caption of a
        // length no standing seat names builds whole
        // and shares behind its own length mask.
        // The pair stands past the shared string
        // inline bound, where a clone copies the
        // bytes into its own buffer and pointer
        // identity names no shared allocation.
        let amber = staged_caption_value("Seat direct amber standing x");
        let ivory = staged_caption_value("Seat direct ivory standing x");
        assert_eq!(amber.len(), ivory.len());
        assert!(std::ptr::eq(
            amber.as_ptr(),
            staged_caption_value("Seat direct amber standing x").as_ptr()
        ));
        assert!(std::ptr::eq(
            ivory.as_ptr(),
            staged_caption_value("Seat direct ivory standing x").as_ptr()
        ));
        let apart =
            staged_caption_value("Seat direct length mask caption standing apart from the row");
        assert!(std::ptr::eq(
            apart.as_ptr(),
            staged_caption_value("Seat direct length mask caption standing apart from the row")
                .as_ptr()
        ));
        // Captions whose lengths differ by the
        // whole residue cycle share one mask byte
        // and stand in seats of their own beside
        // each other, each sharing whole behind the
        // other where the mask names both seats and
        // the length alone tells them apart.
        let mask_short = format!("Seat direct mask {}", "x".repeat(10));
        let mask_long = format!("Seat direct mask {}", "x".repeat(74));
        assert_eq!(mask_long.len(), mask_short.len() + 64);
        let short_value = staged_caption_value(&mask_short);
        let long_value = staged_caption_value(&mask_long);
        assert!(std::ptr::eq(
            short_value.as_ptr(),
            staged_caption_value(&mask_short).as_ptr()
        ));
        assert!(std::ptr::eq(
            long_value.as_ptr(),
            staged_caption_value(&mask_long).as_ptr()
        ));
    }

    /// The drift and bound legs answer direct: the
    /// probe dedupe keeps the first stop under one
    /// id, tile ids past the map bound evict the
    /// least recent alone while the standing ids share
    /// whole, the plain Send word shares the locale
    /// base word on its first gain and an album
    /// word shares behind another album count, and
    /// a tray shape standing again behind another
    /// shape replays its buffer whole.
    #[test]
    fn staged_drift_bounds_and_shape_return_share_the_standing_words() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        // The probe keeps the first registration
        // under one id and admits the next id.
        let album = [item(6501, StagedKind::Photo), item(6502, StagedKind::Photo)];
        let standing = staged_focus_stops(&album, Locale::En, false);
        let (_, collected) = collect_staged_focus_stops(|| {
            register_staged_stop(&standing[0]);
            register_staged_stop(&standing[0]);
            register_staged_stop(&standing[1]);
        });
        assert_eq!(collected.len(), 2);
        assert!(std::rc::Rc::ptr_eq(&collected[0].id, &standing[0].id));
        assert!(std::rc::Rc::ptr_eq(&collected[1].id, &standing[1].id));
        // Past the tile id bound the least recent id alone
        // leaves: a recent id still shares whole
        // after the map fills past its bound.
        for id in 9_650_100..9_650_100 + 96 {
            let _ = staged_tile_id(1, "staged-remove-", id);
        }
        let recent = staged_tile_id(1, "staged-remove-", 9_650_001);
        for id in 9_650_300..9_650_308 {
            let _ = staged_tile_id(1, "staged-remove-", id);
        }
        assert!(std::rc::Rc::ptr_eq(
            &recent.text,
            &staged_tile_id(1, "staged-remove-", 9_650_001).text
        ));
        let standing_ids = STAGED_TILE_IDS.with(|standing| standing.borrow().len());
        assert!(standing_ids <= 96, "the tile id map stands at its bound");
        // A hit stands most recent whole: the id
        // the paint keeps naming survives a fill
        // that evicts every other standing id, the
        // least recent leaving first.
        let evicted = staged_tile_id(1, "staged-remove-", 9_650_307);
        let _ = staged_tile_id(1, "staged-remove-", 9_650_001);
        for id in 9_650_400..9_650_400 + 95 {
            let _ = staged_tile_id(1, "staged-remove-", id);
        }
        assert!(std::rc::Rc::ptr_eq(
            &recent.text,
            &staged_tile_id(1, "staged-remove-", 9_650_001).text
        ));
        assert!(!std::rc::Rc::ptr_eq(
            &evicted.text,
            &staged_tile_id(1, "staged-remove-", 9_650_307).text
        ));
        // The plain Send word is the locale base
        // word whole, and an album word standing
        // again behind another album count shares.
        let base = staged_locale_words(Locale::En).send_base.clone();
        assert!(std::rc::Rc::ptr_eq(
            &staged_send_word(1, Locale::En).text,
            &base.text
        ));
        let album_word = staged_send_word(7, Locale::En);
        let _ = staged_send_word(9, Locale::En);
        assert!(std::rc::Rc::ptr_eq(
            &album_word.text,
            &staged_send_word(7, Locale::En).text
        ));
        assert_eq!(&*album_word.text, "Send 7");
        // A shape standing again behind another
        // shape replays its buffer whole, the
        // single behind the album and the album
        // behind the single alike.
        let single = [item(6501, StagedKind::Photo)];
        let single_stops = staged_focus_stops(&single, Locale::En, false);
        let album_again = staged_focus_stops(&album, Locale::En, false);
        assert!(std::rc::Rc::ptr_eq(&standing, &album_again));
        let single_again = staged_focus_stops(&single, Locale::En, false);
        assert!(std::rc::Rc::ptr_eq(&single_stops, &single_again));
        // The direct tail validates slot by slot
        // against the tray standing now: the
        // view-once toggle only while it stands
        // offered, Send only while no send stands
        // and its word names the count standing
        // now, and an empty tray stands no slot.
        let single_tail = staged_tail_direct(&single_stops[3..]);
        assert_eq!(
            staged_direct_tail_stands(
                single_tail,
                1,
                Some(StagedKind::Photo),
                false,
                Locale::En
            ),
            [true, true, true]
        );
        assert_eq!(
            staged_direct_tail_stands(
                single_tail,
                1,
                Some(StagedKind::Photo),
                true,
                Locale::En
            ),
            [true, true, false],
            "a Send behind a standing send registers nothing"
        );
        assert_eq!(
            staged_direct_tail_stands(
                single_tail,
                2,
                Some(StagedKind::Photo),
                false,
                Locale::En
            ),
            [true, false, false],
            "a toggle no longer offered and a Send word another count named stand nowhere"
        );
        assert_eq!(
            staged_direct_tail_stands(
                single_tail,
                0,
                None,
                false,
                Locale::En
            ),
            [false, false, false],
            "an empty tray stands no tail slot"
        );
        // An album word hit stands most recent
        // whole: the count the paint keeps naming
        // survives the fill that evicts the count
        // behind it.
        let mut album_words = Vec::new();
        for count in 20..28 {
            album_words.push(staged_send_word(count, Locale::En));
        }
        let _ = staged_send_word(20, Locale::En);
        let _ = staged_send_word(28, Locale::En);
        assert!(std::rc::Rc::ptr_eq(
            &album_words[0].text,
            &staged_send_word(20, Locale::En).text
        ));
        assert!(!std::rc::Rc::ptr_eq(
            &album_words[1].text,
            &staged_send_word(21, Locale::En).text
        ));
        // A caption hit stands most recent whole
        // the same way, the caption behind it
        // leaving first past the row's eight seats.
        // Eight fresh captions seat the whole row
        // whatever stood there before them, and
        // each stands past the shared string inline
        // bound so pointer identity names the
        // shared allocation.
        let captions: Vec<SharedString> = [
            "caption alpha standing direct",
            "caption bravo standing direct",
            "caption charlie standing direct",
            "caption delta standing direct",
            "caption echo standing direct",
            "caption foxtrot standing direct",
            "caption golf standing direct",
            "caption hotel standing direct",
        ]
        .into_iter()
        .map(staged_caption_value)
        .collect();
        let _ = staged_caption_value("caption alpha standing direct");
        let _ = staged_caption_value("caption india standing direct");
        assert!(std::ptr::eq(
            captions[0].as_ptr(),
            staged_caption_value("caption alpha standing direct").as_ptr()
        ));
        assert!(!std::ptr::eq(
            captions[1].as_ptr(),
            staged_caption_value("caption bravo standing direct").as_ptr()
        ));
    }

    /// The direct key names the first tile, its
    /// photo leg and the view-once leg beside the
    /// locale, count and sending legs: a miss a
    /// moved first tile, first photo or view-once
    /// leg settles walks the keys the resolve leg
    /// alone behind another standing shape, a
    /// kind move no stop reads still replays the
    /// standing buffer whole in the shapes walk,
    /// and a later tile move under a standing
    /// first tile settles on its own direct leg
    /// the same way.
    #[test]
    fn staged_direct_key_first_tile_and_view_once_legs_settle_the_miss() {
        let walks = std::cell::Cell::new(0usize);
        let call = |standing: &[(u64, StagedKind)]| {
            walks.set(0);
            let stops = staged_focus_stops_by(
                || {
                    walks.set(walks.get() + 1);
                    standing.iter().copied()
                },
                standing.len(),
                Locale::En,
                false,
            );
            (stops, walks.get())
        };
        // A single video stands behind an album,
        // then the same tile as a GIF: the
        // view-once leg alone settles the standing
        // shape apart, so the miss walks the
        // resolve leg alone and builds no toggle.
        let (video, _) = call(&[(9_730_101, StagedKind::Video)]);
        assert_eq!(video.len(), 4, "the single video offers view once");
        let (album, _) = call(&[
            (9_730_201, StagedKind::Photo),
            (9_730_202, StagedKind::Photo),
        ]);
        let (gif, walked) = call(&[(9_730_101, StagedKind::Gif)]);
        assert_eq!(walked, 1, "a view-once move walks the resolve leg alone");
        assert_eq!(gif.len(), 3, "the single GIF offers no view once");
        assert!(
            gif.iter()
                .all(|stop| stop.action != MediaAction::ToggleStagedViewOnce),
            "no view-once stop stands for the GIF"
        );
        // The same tile as a photo behind those
        // shapes: the first photo leg settles both
        // single shapes apart the same way.
        let (photo, walked) = call(&[(9_730_101, StagedKind::Photo)]);
        assert_eq!(walked, 1, "a first photo move walks the resolve leg alone");
        assert_eq!(photo.len(), 6, "the single photo names its editor stops");
        assert_eq!(&*photo[0].id, "staged-edit-9730101");
        // A kind move no stop reads replays whole:
        // an audio tile standing again as a GIF
        // behind the album replays its buffer in
        // the one shapes walk.
        let (audio, _) = call(&[(9_730_301, StagedKind::Audio)]);
        let (replay, walked) = call(&[
            (9_730_201, StagedKind::Photo),
            (9_730_202, StagedKind::Photo),
        ]);
        assert_eq!(walked, 1, "the album hit walks the keys once");
        assert!(std::rc::Rc::ptr_eq(&album, &replay));
        let (replay, walked) = call(&[(9_730_301, StagedKind::Gif)]);
        assert_eq!(walked, 1, "the kind move hit walks the keys once");
        assert!(
            std::rc::Rc::ptr_eq(&audio, &replay),
            "a kind move no stop reads replays the standing buffer"
        );
        // A later tile move under the standing
        // first tile settles on its own direct
        // leg: no shapes walk stands beside the
        // resolve walk.
        let (moved, walked) = call(&[
            (9_730_201, StagedKind::Photo),
            (9_730_299, StagedKind::Photo),
        ]);
        assert_eq!(walked, 1, "a later tile move walks the resolve leg alone");
        assert_eq!(&*moved[3].id, "staged-edit-9730299");
        // An album first kind move no stop reads
        // replays whole the same way: a document
        // standing where a video stood first, the
        // photo behind it standing whole.
        let (video_first, _) = call(&[
            (9_730_401, StagedKind::Video),
            (9_730_402, StagedKind::Photo),
        ]);
        let (_, _) = call(&[(9_730_501, StagedKind::Audio)]);
        let (replay, walked) = call(&[
            (9_730_401, StagedKind::Document),
            (9_730_402, StagedKind::Photo),
        ]);
        assert_eq!(walked, 1, "the album kind move hit walks the keys once");
        assert!(
            std::rc::Rc::ptr_eq(&video_first, &replay),
            "an album first kind move no stop reads replays whole"
        );
    }

    /// The direct key names the later tile legs
    /// behind the first, each leading tile id and
    /// photo leg for the first four tiles: a
    /// second, third or fourth tile move settles
    /// the standing shape apart behind another
    /// shape and walks the resolve leg alone, a
    /// kind move no stop reads on a later tile
    /// still replays the standing buffer whole
    /// in the one shapes walk, and a fifth tile
    /// move past the direct legs still pays both
    /// walks where the candidate stands past the
    /// recent shape.
    #[test]
    fn staged_direct_key_later_tile_legs_settle_the_miss() {
        let walks = std::cell::Cell::new(0usize);
        let call = |standing: &[(u64, StagedKind)]| {
            walks.set(0);
            let stops = staged_focus_stops_by(
                || {
                    walks.set(walks.get() + 1);
                    standing.iter().copied()
                },
                standing.len(),
                Locale::En,
                false,
            );
            (stops, walks.get())
        };
        // A four photo album stands behind a
        // single, then its second tile moves: the
        // second tile leg alone settles the album
        // apart, so the miss walks the resolve leg
        // alone.
        let album = [
            (9_740_101, StagedKind::Photo),
            (9_740_102, StagedKind::Photo),
            (9_740_103, StagedKind::Photo),
            (9_740_104, StagedKind::Photo),
        ];
        let (album_stops, _) = call(&album);
        let (_, _) = call(&[(9_740_201, StagedKind::Audio)]);
        let (moved, walked) = call(&[
            (9_740_101, StagedKind::Photo),
            (9_740_199, StagedKind::Photo),
            (9_740_103, StagedKind::Photo),
            (9_740_104, StagedKind::Photo),
        ]);
        assert_eq!(walked, 1, "a second tile move walks the resolve leg alone");
        assert_eq!(&*moved[3].id, "staged-edit-9740199");
        // The album standing again behind the
        // moved shape replays its buffer whole in
        // the one shapes walk.
        let (replay, walked) = call(&album);
        assert_eq!(walked, 1, "the album hit walks the keys once");
        assert!(std::rc::Rc::ptr_eq(&album_stops, &replay));
        // The third tile standing as a video on
        // the same id: its photo leg settles the
        // album apart the same way, and the tile
        // names its remove stop alone.
        let (moved, walked) = call(&[
            (9_740_101, StagedKind::Photo),
            (9_740_102, StagedKind::Photo),
            (9_740_103, StagedKind::Video),
            (9_740_104, StagedKind::Photo),
        ]);
        assert_eq!(walked, 1, "a third photo move walks the resolve leg alone");
        assert_eq!(moved.len(), 12, "the video tile names one stop");
        assert_eq!(&*moved[6].id, "staged-remove-9740103");
        // A kind move no stop reads on a later
        // tile replays whole: an audio tile behind
        // a photo standing again as a GIF behind
        // another shape replays its buffer in the
        // one shapes walk.
        let (pair, _) = call(&[
            (9_740_301, StagedKind::Photo),
            (9_740_302, StagedKind::Audio),
        ]);
        let (_, _) = call(&[(9_740_401, StagedKind::Audio)]);
        let (replay, walked) = call(&[
            (9_740_301, StagedKind::Photo),
            (9_740_302, StagedKind::Gif),
        ]);
        assert_eq!(walked, 1, "the later kind move hit walks the keys once");
        assert!(
            std::rc::Rc::ptr_eq(&pair, &replay),
            "a later kind move no stop reads replays the standing buffer"
        );
        // A five photo album behind a single: its
        // fourth tile move settles on the last
        // direct leg and walks the resolve leg
        // alone, the album standing again replays
        // whole, and its fifth tile move past the
        // direct legs still pays the shapes walk
        // beside the resolve walk.
        let five = [
            (9_740_501, StagedKind::Photo),
            (9_740_502, StagedKind::Photo),
            (9_740_503, StagedKind::Photo),
            (9_740_504, StagedKind::Photo),
            (9_740_505, StagedKind::Photo),
        ];
        let (five_stops, _) = call(&five);
        let (single, _) = call(&[(9_740_601, StagedKind::Audio)]);
        let (moved, walked) = call(&[
            (9_740_501, StagedKind::Photo),
            (9_740_502, StagedKind::Photo),
            (9_740_503, StagedKind::Photo),
            (9_740_599, StagedKind::Photo),
            (9_740_505, StagedKind::Photo),
        ]);
        assert_eq!(walked, 1, "a fourth tile move walks the resolve leg alone");
        assert_eq!(&*moved[9].id, "staged-edit-9740599");
        let (replay, walked) = call(&five);
        assert_eq!(walked, 1, "the five album hit walks the keys once");
        assert!(std::rc::Rc::ptr_eq(&five_stops, &replay));
        let (replay, walked) = call(&[(9_740_601, StagedKind::Audio)]);
        assert_eq!(walked, 1, "the single hit walks the keys once");
        assert!(std::rc::Rc::ptr_eq(&single, &replay));
        let (moved, walked) = call(&[
            (9_740_501, StagedKind::Photo),
            (9_740_502, StagedKind::Photo),
            (9_740_503, StagedKind::Photo),
            (9_740_504, StagedKind::Photo),
            (9_740_598, StagedKind::Photo),
        ]);
        assert_eq!(walked, 2, "a fifth tile move still pays both walks");
        assert_eq!(&*moved[12].id, "staged-edit-9740598");
    }

    /// The shape fingerprint names each direct
    /// leg alone: a shape differing in the
    /// locale, the tile count, the sending leg,
    /// a leading tile id, a leading photo leg
    /// or the view-once leg mixes another word,
    /// an empty slot stands apart from a tile
    /// id of zero, the same legs mix the same
    /// word whole, and a locale move alone
    /// settles the standing shape apart behind
    /// it while the standing locale replays its
    /// buffer whole behind the move.
    #[test]
    fn staged_shape_fingerprint_names_each_direct_leg() {
        let ids = [Some(9_750_101), Some(9_750_102), None, None];
        let photo = [true, false, false, false];
        let base = staged_shape_fingerprint(Locale::En, 2, false, &ids, &photo, false);
        assert_eq!(
            base,
            staged_shape_fingerprint(Locale::En, 2, false, &ids, &photo, false),
            "the same legs mix the same word whole"
        );
        assert_ne!(
            base,
            staged_shape_fingerprint(Locale::Id, 2, false, &ids, &photo, false),
            "the locale leg stands in the word"
        );
        assert_ne!(
            base,
            staged_shape_fingerprint(Locale::En, 3, false, &ids, &photo, false),
            "the tile count leg stands in the word"
        );
        assert_ne!(
            base,
            staged_shape_fingerprint(Locale::En, 2, true, &ids, &photo, false),
            "the sending leg stands in the word"
        );
        assert_ne!(
            base,
            staged_shape_fingerprint(
                Locale::En,
                2,
                false,
                &[Some(9_750_199), Some(9_750_102), None, None],
                &photo,
                false
            ),
            "a leading tile id stands in the word"
        );
        assert_ne!(
            base,
            staged_shape_fingerprint(
                Locale::En,
                2,
                false,
                &[Some(9_750_101), Some(9_750_198), None, None],
                &photo,
                false
            ),
            "a later leading tile id stands in the word"
        );
        assert_ne!(
            base,
            staged_shape_fingerprint(
                Locale::En,
                2,
                false,
                &ids,
                &[false, false, false, false],
                false
            ),
            "a leading photo leg stands in the word"
        );
        assert_ne!(
            base,
            staged_shape_fingerprint(Locale::En, 2, false, &ids, &photo, true),
            "the view-once leg stands in the word"
        );
        assert_ne!(
            base,
            staged_shape_fingerprint(
                Locale::En,
                2,
                false,
                &[Some(9_750_101), Some(9_750_102), Some(0), None],
                &photo,
                false
            ),
            "an empty slot stands apart from a tile id of zero"
        );
        // A locale move alone settles the standing
        // shape apart: the same tiles in the other
        // locale walk the resolve leg alone and
        // name their own labels, and the standing
        // locale replays its buffer whole behind
        // the move.
        let walks = std::cell::Cell::new(0usize);
        let call = |locale: Locale| {
            walks.set(0);
            let stops = staged_focus_stops_by(
                || {
                    walks.set(walks.get() + 1);
                    [(9_750_201, StagedKind::Photo)].into_iter()
                },
                1,
                locale,
                false,
            );
            (stops, walks.get())
        };
        let (english, _) = call(Locale::En);
        let (indonesian, walked) = call(Locale::Id);
        assert_eq!(walked, 1, "a locale move walks the resolve leg alone");
        assert!(
            !std::rc::Rc::ptr_eq(&english, &indonesian),
            "a locale move settles the standing shape apart"
        );
        assert_ne!(english[0].label, indonesian[0].label);
        let (replay, walked) = call(Locale::En);
        assert_eq!(walked, 1, "the standing locale hit walks the keys once");
        assert!(
            std::rc::Rc::ptr_eq(&english, &replay),
            "the standing locale replays its buffer whole"
        );
    }

    /// A keys walk that answers empty at the
    /// peek and names a tile only behind that
    /// answer stands empty whole: the peeked
    /// empty answer chains ahead of the fused
    /// rest, so no stop builds off the tile
    /// behind it and the keys walk the one leg
    /// alone.
    #[test]
    fn staged_peeked_empty_walk_stays_empty_behind_a_late_tile() {
        let walks = std::cell::Cell::new(0usize);
        let stops = staged_focus_stops_by(
            || {
                walks.set(walks.get() + 1);
                let mut step = 0usize;
                std::iter::from_fn(move || {
                    step += 1;
                    (step == 2).then_some((9_730_601, StagedKind::Photo))
                })
            },
            1,
            Locale::En,
            false,
        );
        assert!(stops.is_empty(), "the peeked empty walk builds no stops");
        assert_eq!(walks.get(), 1, "the empty walk walks the keys once");
    }

    /// The drift stops share whole and a shape
    /// miss the direct key settles walks the keys
    /// the resolve leg alone: a drifted HD
    /// control builds its stop once, shares its
    /// label from the locale words and shares
    /// both behind every paint,
    /// the drift tail stops share the same
    /// way, the probe keeps the first stop under
    /// one id past its index line, and a first
    /// tile miss behind two standing shapes pays
    /// the resolve walk alone while a shape
    /// standing again behind another replays in
    /// the one shapes walk.
    #[test]
    fn staged_drift_stops_share_and_shape_miss_walks_keys_once_per_leg() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        // Two shapes stand in the locale, then a
        // miss on a moved first tile settles on
        // the direct key whole, the single shape
        // apart on its first tile leg and the
        // album shape on its tile count, and walks
        // the keys the resolve build alone.
        let single = [item(9_660_201, StagedKind::Photo)];
        let single_stops = staged_focus_stops(&single, Locale::En, false);
        let album = [
            item(9_660_201, StagedKind::Photo),
            item(9_660_202, StagedKind::Photo),
        ];
        let album_stops = staged_focus_stops(&album, Locale::En, false);
        let walks = std::cell::Cell::new(0usize);
        let missed = staged_focus_stops_by(
            || {
                walks.set(walks.get() + 1);
                [(9_660_203, StagedKind::Photo)].into_iter()
            },
            1,
            Locale::En,
            false,
        );
        assert_eq!(walks.get(), 1, "a first tile miss walks the resolve leg alone");
        assert_eq!(&*missed[0].id, "staged-edit-9660203");
        // A shape standing again behind another
        // replays its buffer in the one shapes walk.
        walks.set(0);
        let replay = staged_focus_stops_by(
            || {
                walks.set(walks.get() + 1);
                album.iter().map(|item| (item.id, item.kind))
            },
            album.len(),
            Locale::En,
            false,
        );
        assert_eq!(walks.get(), 1, "a shape hit walks the keys once");
        assert!(std::rc::Rc::ptr_eq(&album_stops, &replay));
        walks.set(0);
        let replay = staged_focus_stops_by(
            || {
                walks.set(walks.get() + 1);
                single.iter().map(|item| (item.id, item.kind))
            },
            single.len(),
            Locale::En,
            false,
        );
        assert_eq!(walks.get(), 1, "the older shape hit walks the keys once");
        assert!(std::rc::Rc::ptr_eq(&single_stops, &replay));
        // A drifted HD control builds its stop once
        // and shares its label whole from the
        // standing locale words: the fallback word
        // reads nowhere for a control a locale word
        // names and every paint behind it shares
        // the stop whole.
        let builds = std::cell::Cell::new(0usize);
        let fallback = || {
            builds.set(builds.get() + 1);
            "HD"
        };
        let drift = staged_drift_tile_stop(
            2,
            "staged-hd-",
            9_660_001,
            Locale::En,
            MediaAction::ToggleStagedHd(9_660_001),
            &fallback,
        );
        let drift_again = staged_drift_tile_stop(
            2,
            "staged-hd-",
            9_660_001,
            Locale::En,
            MediaAction::ToggleStagedHd(9_660_001),
            &fallback,
        );
        assert_eq!(builds.get(), 0, "the drift label shares the locale word");
        assert!(std::rc::Rc::ptr_eq(&drift, &drift_again));
        assert!(std::rc::Rc::ptr_eq(&drift.label, &drift_again.label));
        assert!(std::rc::Rc::ptr_eq(
            &drift.label,
            &staged_locale_words(Locale::En).hd.text
        ));
        assert_eq!(&*drift.id, "staged-hd-9660001");
        assert_eq!(&*drift.label, "HD");
        // A hit drift stop stands most recent whole:
        // it survives the fill past the map bound
        // that evicts the stop behind it.
        for id in 9_661_100..9_661_100 + 95 {
            let _ = staged_drift_tile_stop(
                1,
                "staged-remove-",
                id,
                Locale::En,
                MediaAction::RemoveStaged(id),
                &|| "Remove",
            );
        }
        let _ = staged_drift_tile_stop(
            2,
            "staged-hd-",
            9_660_001,
            Locale::En,
            MediaAction::ToggleStagedHd(9_660_001),
            &fallback,
        );
        let _ = staged_drift_tile_stop(
            1,
            "staged-remove-",
            9_661_300,
            Locale::En,
            MediaAction::RemoveStaged(9_661_300),
            &|| "Remove",
        );
        assert!(std::rc::Rc::ptr_eq(
            &drift,
            &staged_drift_tile_stop(
                2,
                "staged-hd-",
                9_660_001,
                Locale::En,
                MediaAction::ToggleStagedHd(9_660_001),
                &fallback,
            )
        ));
        assert_eq!(builds.get(), 0, "the standing drift stop builds nothing again");
        // The drift tail stops share whole, the
        // Send stop behind another count alike.
        assert!(std::rc::Rc::ptr_eq(
            &staged_drift_caption_stop(Locale::En),
            &staged_drift_caption_stop(Locale::En)
        ));
        assert!(std::rc::Rc::ptr_eq(
            &staged_drift_view_once_stop(Locale::En),
            &staged_drift_view_once_stop(Locale::En)
        ));
        let send = staged_drift_send_stop(7, Locale::En);
        let _ = staged_drift_send_stop(9, Locale::En);
        assert!(std::rc::Rc::ptr_eq(
            &send,
            &staged_drift_send_stop(7, Locale::En)
        ));
        assert_eq!(&*send.label, "Send 7");
        // The probe keeps the first registration
        // under one id past its index line, the
        // short tray the earlier legs collected
        // answering off the inline table alone.
        let long: Vec<StagedItem> = (0..24)
            .map(|at| item(9_660_100 + at as u64, StagedKind::Photo))
            .collect();
        let standing = staged_focus_stops(&long, Locale::En, false);
        let (_, collected) = collect_staged_focus_stops(|| {
            for stop in standing.iter() {
                register_staged_stop(stop);
            }
            register_staged_stop(&standing[0]);
            register_staged_stop(&standing[standing.len() - 1]);
        });
        assert_eq!(collected.len(), standing.len());
        assert!(std::rc::Rc::ptr_eq(&collected[0].id, &standing[0].id));
        assert!(std::rc::Rc::ptr_eq(
            &collected[collected.len() - 1].id,
            &standing[standing.len() - 1].id
        ));
    }

    /// The bounded caches answer a hit and a miss
    /// direct: an album word, a drift Send stop and
    /// a caption hit stand most recent whole and
    /// survive the fill past the bound that evicts
    /// the entry behind each, the caption answering
    /// on length first over its eight seats and no
    /// stamp scan on any eviction, and the probe
    /// keeps the first stop under one
    /// id on a short tray and registers no blank id.
    #[test]
    fn staged_caches_evict_the_head_and_answer_hits_direct() {
        // An album hit stands most recent whole.
        let mut album_words = Vec::new();
        for count in 510..518 {
            album_words.push(staged_send_word(count, Locale::En));
        }
        let _ = staged_send_word(510, Locale::En);
        let _ = staged_send_word(518, Locale::En);
        assert!(std::rc::Rc::ptr_eq(
            &album_words[0].text,
            &staged_send_word(510, Locale::En).text
        ));
        assert!(!std::rc::Rc::ptr_eq(
            &album_words[1].text,
            &staged_send_word(511, Locale::En).text
        ));
        // A drift Send hit stands most recent whole
        // the same way.
        let mut send_stops = Vec::new();
        for count in 410..418 {
            send_stops.push(staged_drift_send_stop(count, Locale::En));
        }
        let _ = staged_drift_send_stop(410, Locale::En);
        let _ = staged_drift_send_stop(418, Locale::En);
        assert!(std::rc::Rc::ptr_eq(
            &send_stops[0],
            &staged_drift_send_stop(410, Locale::En)
        ));
        assert!(!std::rc::Rc::ptr_eq(
            &send_stops[1],
            &staged_drift_send_stop(411, Locale::En)
        ));
        // A caption hit stands most recent whole,
        // same-length captions answering apart.
        // Eight fresh captions seat the whole row
        // whatever stood there before them.
        let captions: Vec<SharedString> = [
            "caption kilo standing direct",
            "caption lima standing direct",
            "caption mike standing direct",
            "caption november standing x",
            "caption oscar standing direct",
            "caption papa standing direct",
            "caption quebec standing direct",
            "caption romeo standing direct",
        ]
        .into_iter()
        .map(staged_caption_value)
        .collect();
        let _ = staged_caption_value("caption kilo standing direct");
        let _ = staged_caption_value("caption sierra standing direct");
        assert!(std::ptr::eq(
            captions[0].as_ptr(),
            staged_caption_value("caption kilo standing direct").as_ptr()
        ));
        assert!(!std::ptr::eq(
            captions[1].as_ptr(),
            staged_caption_value("caption lima standing direct").as_ptr()
        ));
        // Two captions of one length stand in seats
        // of their own: naming each in turn shares
        // both allocations whole instead of either
        // evicting the other behind a shared hash
        // and length.
        let amber = staged_caption_value("caption amber standing x");
        let ivory = staged_caption_value("caption ivory standing x");
        assert!(std::ptr::eq(
            amber.as_ptr(),
            staged_caption_value("caption amber standing x").as_ptr()
        ));
        assert!(std::ptr::eq(
            ivory.as_ptr(),
            staged_caption_value("caption ivory standing x").as_ptr()
        ));
        // The probe on a short tray keeps the first
        // stop under one id and registers no blank.
        let item = StagedItem {
            id: 9_670_001,
            name: "file".into(),
            kind: StagedKind::Photo,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        let standing = staged_focus_stops(&[item], Locale::En, false);
        let mut blank = standing[0].clone();
        blank.id = " ".into();
        let (_, collected) = collect_staged_focus_stops(|| {
            register_staged_stop(&standing[0]);
            register_staged_stop(&standing[0]);
            register_staged_stop(&blank);
            register_staged_stop(&standing[1]);
        });
        assert_eq!(collected.len(), 2);
        assert!(std::rc::Rc::ptr_eq(&collected[0].id, &standing[0].id));
        assert!(std::rc::Rc::ptr_eq(&collected[1].id, &standing[1].id));
    }

    /// The direct shape key, the caption samples
    /// and the narrow caches answer direct: a
    /// count or sending move pays the resolve walk
    /// alone with no shapes walk behind it, a
    /// shape behind fifteen newer shapes replays
    /// whole and a shape behind sixteen newer
    /// shapes rebuilds once while the sixteen
    /// standing replay whole, the eight standing
    /// shapes and the shape behind eight newer
    /// shapes standing within the sixteen, a tile
    /// move past the fourth
    /// behind an unrelated recent tray seeds its
    /// rebuild from the standing candidate whole
    /// and a deeper move seeds from the candidate
    /// the shapes walk left standing deepest over
    /// a more recent candidate and the recent
    /// shape alike while a candidate settling at
    /// the fifth tile, and a candidate matching
    /// five tiles against a recent shape matching
    /// six, leave the recent seed standing,
    /// candidates tied deepest off sparse seats
    /// compacted in seat order under the seat
    /// and alive masks name the most recent of
    /// them beside the seed depth the same walk
    /// measured, a candidate settling shallower
    /// between tied candidates and a walk
    /// settling every candidate leave the
    /// deepest standing as named, and a
    /// candidate off a sparse seat matching
    /// whole stands named off its compacted
    /// entry,
    /// same-length captions sharing their head and
    /// tail samples stand apart on their middles
    /// and a caption inside its samples shares
    /// whole, a narrow cache evicts its head with
    /// no map standing, and staging ids a bucket
    /// cycle apart scatter under the mixed fold.
    #[test]
    fn staged_direct_key_samples_and_narrow_caches_answer_direct() {
        let item = |id, kind| StagedItem {
            id,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        // Two shapes stand, a single and an album.
        // A count move no direct key names and a
        // sending move behind it each walk the
        // keys the resolve leg alone.
        let single = [item(9_680_201, StagedKind::Photo)];
        let single_stops = staged_focus_stops(&single, Locale::En, false);
        let album = [
            item(9_680_201, StagedKind::Photo),
            item(9_680_202, StagedKind::Photo),
        ];
        let album_stops = staged_focus_stops(&album, Locale::En, false);
        let walks = std::cell::Cell::new(0usize);
        let trio = [
            item(9_680_201, StagedKind::Photo),
            item(9_680_202, StagedKind::Photo),
            item(9_680_203, StagedKind::Photo),
        ];
        let grown = staged_focus_stops_by(
            || {
                walks.set(walks.get() + 1);
                trio.iter().map(|item| (item.id, item.kind))
            },
            trio.len(),
            Locale::En,
            false,
        );
        assert_eq!(walks.get(), 1, "a count move walks the resolve leg alone");
        assert_eq!(&*grown[grown.len() - 1].label, "Send 3");
        walks.set(0);
        let sending = staged_focus_stops_by(
            || {
                walks.set(walks.get() + 1);
                trio.iter().map(|item| (item.id, item.kind))
            },
            trio.len(),
            Locale::En,
            true,
        );
        assert_eq!(walks.get(), 1, "a sending move walks the resolve leg alone");
        assert!(!sending.iter().any(|stop| &*stop.id == "media-staged-send"));
        // The shapes the direct key left standing
        // still replay whole behind the moves.
        assert!(std::rc::Rc::ptr_eq(
            &album_stops,
            &staged_focus_stops(&album, Locale::En, false)
        ));
        assert!(std::rc::Rc::ptr_eq(
            &single_stops,
            &staged_focus_stops(&single, Locale::En, false)
        ));
        // The eight standing shapes and the shape
        // behind eight newer shapes stand within
        // the sixteen seats: the eight replay whole
        // in turn and the oldest shape behind the
        // eight newer shapes replays whole beside
        // them, no shape leaving the row.
        let shapes: Vec<std::rc::Rc<[StagedFocusStop]>> = (0..9)
            .map(|at| {
                staged_focus_stops(
                    &[item(9_680_300 + at, StagedKind::Photo)],
                    Locale::En,
                    false,
                )
            })
            .collect();
        for at in 1..9 {
            assert!(std::rc::Rc::ptr_eq(
                &shapes[at],
                &staged_focus_stops(
                    &[item(9_680_300 + at as u64, StagedKind::Photo)],
                    Locale::En,
                    false,
                )
            ));
        }
        assert!(std::rc::Rc::ptr_eq(
            &shapes[0],
            &staged_focus_stops(
                &[item(9_680_300, StagedKind::Photo)],
                Locale::En,
                false,
            )
        ));
        // Sixteen standing shapes named again
        // oldest first replay whole, the oldest
        // behind the other fifteen, and a
        // seventeenth shape evicts the oldest alone:
        // the sixteen standing replay whole in turn
        // and the evicted shape rebuilds once in a
        // fresh buffer, standing whole behind it.
        let wide_shapes: Vec<std::rc::Rc<[StagedFocusStop]>> = (0..16)
            .map(|at| {
                staged_focus_stops(
                    &[item(9_680_320 + at, StagedKind::Photo)],
                    Locale::En,
                    false,
                )
            })
            .collect();
        for at in 0..16 {
            assert!(std::rc::Rc::ptr_eq(
                &wide_shapes[at],
                &staged_focus_stops(
                    &[item(9_680_320 + at as u64, StagedKind::Photo)],
                    Locale::En,
                    false,
                )
            ));
        }
        let seventeenth_stops = staged_focus_stops(
            &[item(9_680_336, StagedKind::Photo)],
            Locale::En,
            false,
        );
        for at in 1..16 {
            assert!(std::rc::Rc::ptr_eq(
                &wide_shapes[at],
                &staged_focus_stops(
                    &[item(9_680_320 + at as u64, StagedKind::Photo)],
                    Locale::En,
                    false,
                )
            ));
        }
        assert!(std::rc::Rc::ptr_eq(
            &seventeenth_stops,
            &staged_focus_stops(
                &[item(9_680_336, StagedKind::Photo)],
                Locale::En,
                false,
            )
        ));
        let rebuilt_stops = staged_focus_stops(
            &[item(9_680_320, StagedKind::Photo)],
            Locale::En,
            false,
        );
        assert!(!std::rc::Rc::ptr_eq(&wide_shapes[0], &rebuilt_stops));
        assert!(std::rc::Rc::ptr_eq(
            &rebuilt_stops,
            &staged_focus_stops(
                &[item(9_680_320, StagedKind::Photo)],
                Locale::En,
                false,
            )
        ));
        // A tile move past the fourth behind an
        // unrelated recent tray seeds the rebuild
        // from the standing candidate, not the
        // recent shape: the candidate album stands,
        // a single tray stands recent behind it,
        // and the tile id cache evicts the album
        // ids whole, so only a prefix copied from
        // the candidate shares its stop ids whole
        // where a rebuild behind the single would
        // mint them fresh.
        let seeded_album: Vec<StagedItem> = (0..6)
            .map(|at| item(9_680_400 + at, StagedKind::Photo))
            .collect();
        let seeded_stops = staged_focus_stops(&seeded_album, Locale::En, false);
        let unrelated = [item(9_680_499, StagedKind::Photo)];
        let unrelated_stops = staged_focus_stops(&unrelated, Locale::En, false);
        for at in 0..200u64 {
            let _ = staged_tile_id(1, "staged-remove-", 9_681_000 + at);
        }
        let mut moved_album = seeded_album.clone();
        moved_album[4] = item(9_680_406, StagedKind::Photo);
        let moved_stops = staged_focus_stops(&moved_album, Locale::En, false);
        assert_eq!(moved_stops.len(), seeded_stops.len());
        for at in 0..12 {
            assert!(
                std::rc::Rc::ptr_eq(&moved_stops[at].id, &seeded_stops[at].id),
                "the seeded prefix shares the candidate stop ids whole"
            );
            assert_eq!(moved_stops[at].action, seeded_stops[at].action);
        }
        assert_eq!(
            moved_stops[13].action,
            MediaAction::RemoveStaged(9_680_406)
        );
        assert_eq!(
            &*moved_stops[moved_stops.len() - 1].label,
            "Send 6"
        );
        // The candidate and the unrelated recent
        // tray still replay whole behind the move.
        assert!(std::rc::Rc::ptr_eq(
            &seeded_stops,
            &staged_focus_stops(&seeded_album, Locale::En, false)
        ));
        assert!(std::rc::Rc::ptr_eq(
            &unrelated_stops,
            &staged_focus_stops(&unrelated, Locale::En, false)
        ));
        // A move deeper than the fourth tile
        // seeds from the candidate the shapes
        // walk left standing deepest, not the
        // most recent candidate and not the
        // recent shape whose leading legs stand:
        // the deep album matches six tiles, a
        // more recent candidate and the recent
        // tray settle at the fifth, and the tile
        // id cache evicts the deep ids whole, so
        // only a prefix copied from the deep
        // candidate shares its fifth and sixth
        // tile stop ids whole where either other
        // seed would mint them fresh.
        let deep_album: Vec<StagedItem> = (0..7)
            .map(|at| item(9_680_500 + at, StagedKind::Photo))
            .collect();
        let deep_stops = staged_focus_stops(&deep_album, Locale::En, false);
        let mut shallow_album = deep_album[..4].to_vec();
        shallow_album.extend(
            (0..3).map(|at| item(9_680_520 + at, StagedKind::Photo)),
        );
        let shallow_stops =
            staged_focus_stops(&shallow_album, Locale::En, false);
        let mut recent_tray = deep_album[..4].to_vec();
        recent_tray.push(item(9_680_530, StagedKind::Photo));
        let recent_stops = staged_focus_stops(&recent_tray, Locale::En, false);
        for at in 0..200u64 {
            let _ = staged_tile_id(1, "staged-remove-", 9_682_000 + at);
        }
        let mut deep_moved = deep_album.clone();
        deep_moved[6] = item(9_680_507, StagedKind::Photo);
        let deep_moved_stops =
            staged_focus_stops(&deep_moved, Locale::En, false);
        assert_eq!(deep_moved_stops.len(), deep_stops.len());
        for at in 0..18 {
            assert!(
                std::rc::Rc::ptr_eq(&deep_moved_stops[at].id, &deep_stops[at].id),
                "the deepest prefix shares the deep candidate stop ids whole"
            );
            assert_eq!(deep_moved_stops[at].action, deep_stops[at].action);
        }
        assert_eq!(
            deep_moved_stops[19].action,
            MediaAction::RemoveStaged(9_680_507)
        );
        assert_eq!(
            &*deep_moved_stops[deep_moved_stops.len() - 1].label,
            "Send 7"
        );
        // The deep and shallow candidates and
        // the recent tray still replay whole
        // behind the move.
        assert!(std::rc::Rc::ptr_eq(
            &deep_stops,
            &staged_focus_stops(&deep_album, Locale::En, false)
        ));
        assert!(std::rc::Rc::ptr_eq(
            &shallow_stops,
            &staged_focus_stops(&shallow_album, Locale::En, false)
        ));
        assert!(std::rc::Rc::ptr_eq(
            &recent_stops,
            &staged_focus_stops(&recent_tray, Locale::En, false)
        ));
        // A candidate settling at the fifth
        // tile leaves the recent seed standing:
        // the candidate matches the direct four
        // alone, the recent tray matches six
        // tiles behind a count move, and only
        // the recent prefix shares the fifth and
        // sixth tile stop ids whole behind the
        // tile id eviction.
        let mut settling_album: Vec<StagedItem> = (0..4)
            .map(|at| item(9_680_600 + at, StagedKind::Photo))
            .collect();
        settling_album.extend(
            (0..3).map(|at| item(9_680_620 + at, StagedKind::Photo)),
        );
        let settling_stops =
            staged_focus_stops(&settling_album, Locale::En, false);
        let standing_tray: Vec<StagedItem> = (0..6)
            .map(|at| item(9_680_600 + at, StagedKind::Photo))
            .collect();
        let standing_stops =
            staged_focus_stops(&standing_tray, Locale::En, false);
        for at in 0..200u64 {
            let _ = staged_tile_id(1, "staged-remove-", 9_683_000 + at);
        }
        let mut standing_moved = standing_tray.clone();
        standing_moved.push(item(9_680_607, StagedKind::Photo));
        let standing_moved_stops =
            staged_focus_stops(&standing_moved, Locale::En, false);
        for at in 0..18 {
            assert!(
                std::rc::Rc::ptr_eq(
                    &standing_moved_stops[at].id,
                    &standing_stops[at].id
                ),
                "the recent prefix shares its stop ids whole"
            );
        }
        assert_eq!(
            standing_moved_stops[19].action,
            MediaAction::RemoveStaged(9_680_607)
        );
        assert_eq!(
            &*standing_moved_stops[standing_moved_stops.len() - 1].label,
            "Send 7"
        );
        assert!(std::rc::Rc::ptr_eq(
            &settling_stops,
            &staged_focus_stops(&settling_album, Locale::En, false)
        ));
        // A candidate matching five tiles leaves
        // a recent shape matching six seeding the
        // rebuild: the candidate stands past the
        // fourth tile yet shallower than the seed
        // the same walk measured, so only the
        // recent prefix shares its first six tile
        // stop ids whole behind the tile id
        // eviction, where the candidate seed
        // would mint the sixth tile ids fresh.
        let mut five_album: Vec<StagedItem> = (0..5)
            .map(|at| item(9_680_700 + at, StagedKind::Photo))
            .collect();
        five_album.extend(
            (0..2).map(|at| item(9_680_720 + at, StagedKind::Photo)),
        );
        let five_stops = staged_focus_stops(&five_album, Locale::En, false);
        let six_tray: Vec<StagedItem> = (0..6)
            .map(|at| item(9_680_700 + at, StagedKind::Photo))
            .collect();
        let six_stops = staged_focus_stops(&six_tray, Locale::En, false);
        for at in 0..200u64 {
            let _ = staged_tile_id(1, "staged-remove-", 9_684_000 + at);
        }
        let mut six_moved = six_tray.clone();
        six_moved.push(item(9_680_707, StagedKind::Photo));
        let six_moved_stops =
            staged_focus_stops(&six_moved, Locale::En, false);
        for at in 0..18 {
            assert!(
                std::rc::Rc::ptr_eq(&six_moved_stops[at].id, &six_stops[at].id),
                "the deeper recent prefix shares its stop ids whole"
            );
            assert_eq!(six_moved_stops[at].action, six_stops[at].action);
        }
        assert_eq!(
            six_moved_stops[19].action,
            MediaAction::RemoveStaged(9_680_707)
        );
        assert_eq!(
            &*six_moved_stops[six_moved_stops.len() - 1].label,
            "Send 7"
        );
        assert!(std::rc::Rc::ptr_eq(
            &five_stops,
            &staged_focus_stops(&five_album, Locale::En, false)
        ));
        assert!(std::rc::Rc::ptr_eq(
            &six_stops,
            &staged_focus_stops(&six_tray, Locale::En, false)
        ));
        // Candidates tied at the deepest depth
        // name the most recent of them, and the
        // seed lane beside them measures the
        // standing seed depth in the same walk:
        // both candidates match six tiles and
        // settle at the seventh, the seed matches
        // the same six, and the deeper seat
        // stands named beside that seed depth.
        let tied_shape = |last: u64| {
            let mut stops = Vec::new();
            for id in (9_680_800..9_680_806).chain([last]) {
                for action in [
                    MediaAction::EditStaged(id),
                    MediaAction::RemoveStaged(id),
                    MediaAction::ToggleStagedHd(id),
                ] {
                    stops.push(staged_stop(
                        StagedWord::new("tied"),
                        StagedWord::new("tied"),
                        action,
                    ));
                }
            }
            staged_shape(
                Locale::En,
                stops.into(),
                7,
                false,
                [
                    Some((9_680_800, StagedKind::Photo)),
                    Some((9_680_801, StagedKind::Photo)),
                    Some((9_680_802, StagedKind::Photo)),
                    Some((9_680_803, StagedKind::Photo)),
                ],
            )
        };
        let tied_seed = tied_shape(9_680_840).stops;
        // The candidates stand compacted in seat
        // order off sparse seats, their stops
        // alone under the alive mask, so the tie
        // still names the candidate off the later
        // seat whole.
        let tied_retained: [Option<std::rc::Rc<[StagedFocusStop]>>; 2] = [
            Some(tied_shape(9_680_820).stops),
            Some(tied_shape(9_680_830).stops),
        ];
        let (tied_matched, tied_deepest, tied_seed_depth) =
            staged_shapes_match(
                &tied_retained,
                Some(&tied_seed),
                None,
                (9_680_800..9_680_807)
                    .map(|id| (id, StagedKind::Photo)),
                7,
                false,
            );
        assert_eq!(tied_matched, None);
        assert_eq!(tied_deepest, Some((6, 1)));
        assert_eq!(tied_seed_depth, 6);
        // A candidate off a sparse seat matching
        // whole beside a more recent candidate
        // settling at the seventh tile still
        // stands named whole off its compacted
        // entry, tail included.
        let mut whole_stops = tied_shape(9_680_806).stops.to_vec();
        for action in [
            MediaAction::FocusField(FieldId::Caption),
            MediaAction::SendStaged,
        ] {
            whole_stops.push(staged_stop(
                StagedWord::new("tied"),
                StagedWord::new("tied"),
                action,
            ));
        }
        let whole_retained: [Option<std::rc::Rc<[StagedFocusStop]>>; 2] = [
            Some(whole_stops.into()),
            Some(tied_shape(9_680_830).stops),
        ];
        let (whole_matched, whole_deepest, _) = staged_shapes_match(
            &whole_retained,
            Some(&tied_seed),
            None,
            (9_680_800..9_680_807)
                .map(|id| (id, StagedKind::Photo)),
            7,
            false,
        );
        assert_eq!(whole_matched, Some(0));
        assert_eq!(whole_deepest, Some((7, 0)));
        // A candidate settling shallower between
        // two tied deepest candidates leaves the
        // alive mask at its tile, so the tie
        // still names the most recent standing
        // candidate, and a walk settling every
        // candidate leaves the deepest standing
        // as the tile before it named it, no
        // shallower candidate behind it taking
        // the deepest over the deeper one.
        let seated_shape = |ids: [u64; 7]| {
            let mut stops = Vec::new();
            for id in ids {
                for action in [
                    MediaAction::EditStaged(id),
                    MediaAction::RemoveStaged(id),
                    MediaAction::ToggleStagedHd(id),
                ] {
                    stops.push(staged_stop(
                        StagedWord::new("tied"),
                        StagedWord::new("tied"),
                        action,
                    ));
                }
            }
            staged_shape(
                Locale::En,
                stops.into(),
                7,
                false,
                [
                    Some((9_680_800, StagedKind::Photo)),
                    Some((9_680_801, StagedKind::Photo)),
                    Some((9_680_802, StagedKind::Photo)),
                    Some((9_680_803, StagedKind::Photo)),
                ],
            )
            .stops
        };
        let shallow_ids = [
            9_680_800, 9_680_801, 9_680_802, 9_680_803, 9_680_820, 9_680_821,
            9_680_822,
        ];
        let masked_retained: [Option<std::rc::Rc<[StagedFocusStop]>>; 3] = [
            Some(tied_shape(9_680_820).stops),
            Some(seated_shape(shallow_ids)),
            Some(tied_shape(9_680_830).stops),
        ];
        let (masked_matched, masked_deepest, masked_seed_depth) =
            staged_shapes_match(
                &masked_retained,
                Some(&tied_seed),
                None,
                (9_680_800..9_680_807)
                    .map(|id| (id, StagedKind::Photo)),
                7,
                false,
            );
        assert_eq!(masked_matched, None);
        assert_eq!(masked_deepest, Some((6, 2)));
        assert_eq!(masked_seed_depth, 6);
        let fallen_retained: [Option<std::rc::Rc<[StagedFocusStop]>>; 3] = [
            Some(tied_shape(9_680_820).stops),
            Some(seated_shape(shallow_ids)),
            Some(seated_shape([
                9_680_800, 9_680_801, 9_680_802, 9_680_803, 9_680_830,
                9_680_831, 9_680_832,
            ])),
        ];
        let (fallen_matched, fallen_deepest, fallen_seed_depth) =
            staged_shapes_match(
                &fallen_retained,
                Some(&tied_seed),
                None,
                (9_680_800..9_680_807)
                    .map(|id| (id, StagedKind::Photo)),
                7,
                false,
            );
        assert_eq!(fallen_matched, None);
        assert_eq!(fallen_deepest, Some((6, 0)));
        assert_eq!(fallen_seed_depth, 6);
        // A seed naming a candidate derives its
        // depth off that candidate alive bit
        // with no seed lane beside it. A seed
        // candidate settling at the fifth tile
        // beside a candidate settling there too
        // names the seed depth one short of that
        // tile at the early empty-mask return,
        // the deepest candidate standing at the
        // direct four alone, so no candidate
        // past the fourth takes the seed over
        // and the seed candidate stands.
        let alias_settling_retained: [Option<std::rc::Rc<[StagedFocusStop]>>; 2] = [
            Some(seated_shape(shallow_ids)),
            Some(seated_shape([
                9_680_800, 9_680_801, 9_680_802, 9_680_803, 9_680_830,
                9_680_831, 9_680_832,
            ])),
        ];
        let (alias_settling_matched, alias_settling_deepest, alias_settling_seed_depth) =
            staged_shapes_match(
                &alias_settling_retained,
                None,
                Some(0),
                (9_680_800..9_680_807)
                    .map(|id| (id, StagedKind::Photo)),
                7,
                false,
            );
        assert_eq!(alias_settling_matched, None);
        assert_eq!(alias_settling_deepest, Some((4, 1)));
        assert_eq!(alias_settling_seed_depth, 4);
        // The seed depth stands frozen where the
        // seed candidate settles behind later
        // tiles a deeper candidate still stands
        // through, and a short walk ending behind
        // that settling names the same frozen
        // depth beside the deepest candidate the
        // walked tiles left standing.
        let alias_frozen_retained: [Option<std::rc::Rc<[StagedFocusStop]>>; 2] = [
            Some(seated_shape(shallow_ids)),
            Some(tied_shape(9_680_830).stops),
        ];
        let (alias_frozen_matched, alias_frozen_deepest, alias_frozen_seed_depth) =
            staged_shapes_match(
                &alias_frozen_retained,
                None,
                Some(0),
                (9_680_800..9_680_807)
                    .map(|id| (id, StagedKind::Photo)),
                7,
                false,
            );
        assert_eq!(alias_frozen_matched, None);
        assert_eq!(alias_frozen_deepest, Some((6, 1)));
        assert_eq!(alias_frozen_seed_depth, 4);
        let (alias_short_matched, alias_short_deepest, alias_short_seed_depth) =
            staged_shapes_match(
                &alias_frozen_retained,
                None,
                Some(0),
                (9_680_800..9_680_806)
                    .map(|id| (id, StagedKind::Photo)),
                7,
                false,
            );
        assert_eq!(alias_short_matched, None);
        assert_eq!(alias_short_deepest, Some((6, 1)));
        assert_eq!(alias_short_seed_depth, 4);
        // A seed candidate tied deepest past the
        // fourth tile names the seed depth at
        // that tied depth whole, no deeper at
        // the tile settling both, so the most
        // recent tied candidate stands no
        // shallower than the seed and takes it
        // over.
        let (alias_tied_matched, alias_tied_deepest, alias_tied_seed_depth) =
            staged_shapes_match(
                &tied_retained,
                None,
                Some(0),
                (9_680_800..9_680_807)
                    .map(|id| (id, StagedKind::Photo)),
                7,
                false,
            );
        assert_eq!(alias_tied_matched, None);
        assert_eq!(alias_tied_deepest, Some((6, 1)));
        assert_eq!(alias_tied_seed_depth, 6);
        // A seed candidate standing whole beside
        // a tail miss names the seed depth at
        // the full count, its tiles matching
        // whole where its tail settles it apart.
        let alias_whole_retained: [Option<std::rc::Rc<[StagedFocusStop]>>; 2] = [
            Some(tied_shape(9_680_806).stops),
            Some(tied_shape(9_680_830).stops),
        ];
        let (alias_whole_matched, alias_whole_deepest, alias_whole_seed_depth) =
            staged_shapes_match(
                &alias_whole_retained,
                None,
                Some(0),
                (9_680_800..9_680_807)
                    .map(|id| (id, StagedKind::Photo)),
                7,
                false,
            );
        assert_eq!(alias_whole_matched, None);
        assert_eq!(alias_whole_deepest, Some((7, 0)));
        assert_eq!(alias_whole_seed_depth, 7);
        // Same-length captions sharing their head
        // and tail samples stand apart on the
        // middle byte between them, each sharing
        // whole behind the other, and a caption
        // inside its samples whole answers beside
        // a same-length neighbour, its bytes riding
        // inline in the shared string so content,
        // not pointer identity, names the answer.
        let amber = staged_caption_value("caption sample amber standing");
        let ember = staged_caption_value("caption sample ember standing");
        assert_eq!(amber.len(), ember.len());
        assert!(std::ptr::eq(
            amber.as_ptr(),
            staged_caption_value("caption sample amber standing").as_ptr()
        ));
        assert!(std::ptr::eq(
            ember.as_ptr(),
            staged_caption_value("caption sample ember standing").as_ptr()
        ));
        let short = staged_caption_value("caption amber");
        let neighbour = staged_caption_value("caption ember");
        assert_eq!(&*short, "caption amber");
        assert_eq!(&*staged_caption_value("caption amber"), "caption amber");
        assert_eq!(&*neighbour, "caption ember");
        assert_eq!(&*staged_caption_value("caption ember"), "caption ember");
        assert_eq!(
            staged_caption_sample(b"caption amber"),
            staged_caption_sample(b"caption amber")
        );
        assert_ne!(
            staged_caption_sample(b"caption amber"),
            staged_caption_sample(b"caption ember")
        );
        // A narrow cache answers off its slots
        // direct and evicts its head alone past
        // the bound, a hit standing most recent
        // whole behind the fill.
        let mut narrow: StagedLru<usize, usize> = StagedLru::new(2);
        narrow.insert(7, 70);
        narrow.insert(8, 80);
        assert_eq!(narrow.get(&7), Some(70));
        narrow.insert(9, 90);
        assert_eq!(narrow.len(), 2);
        assert_eq!(narrow.get(&8), None);
        assert_eq!(narrow.get(&7), Some(70));
        assert_eq!(narrow.get(&9), Some(90));
        narrow.insert(7, 71);
        assert_eq!(narrow.get(&7), Some(71));
        assert_eq!(narrow.len(), 2);
        // Staging ids a whole bucket cycle apart
        // scatter under the mixed fold instead of
        // naming the one bucket their shared low
        // bits named before it.
        use std::hash::Hasher as _;
        let mut buckets = std::collections::HashSet::new();
        for at in 0..96u64 {
            let mut hasher = StagedKeyHasher::default();
            hasher.write_u8(1);
            hasher.write_u64(at * 128);
            buckets.insert(hasher.finish() & 127);
        }
        assert!(
            buckets.len() > 64,
            "structured staging ids scatter over the buckets"
        );
    }

    #[test]
    fn editor_is_offered_for_photos_but_never_gifs() {
        let staged = |kind| StagedItem {
            id: 1,
            name: "file".into(),
            kind,
            thumb: None,
            size_label: "".into(),
            view_once: false,
            hd: false,
        };
        assert!(staged_photo_editable(&staged(StagedKind::Photo)));
        assert!(
            !staged_photo_editable(&staged(StagedKind::Gif)),
            "a GIF is never offered the editor"
        );
        assert!(!staged_photo_editable(&staged(StagedKind::Video)));
        assert!(!staged_photo_editable(&staged(StagedKind::Document)));
        assert!(!staged_photo_editable(&staged(StagedKind::Audio)));
    }
    #[test]
    fn open_route_follows_the_kind_and_view_once() {
        assert_eq!(open_route(&item(1, MediaKind::Photo)), OpenRoute::Viewer);
        assert_eq!(open_route(&item(2, MediaKind::Video { duration_secs: 3 })), OpenRoute::Viewer);
        assert_eq!(
            open_route(&item(
                3,
                MediaKind::Document {
                    name: "a.pdf".to_string(),
                    size_bytes: Some(1),
                    page_count: None
                }
            )),
            OpenRoute::Download
        );
        assert_eq!(
            open_route(&item(
                4,
                MediaKind::Link { url: "https://example.com".to_string(), title: String::new() }
            )),
            OpenRoute::OpenLink("https://example.com".to_string())
        );
        let mut once = item(5, MediaKind::Photo);
        once.view_once = true;
        assert_eq!(open_route(&once), OpenRoute::LocateInChat);
    }

    #[test]
    fn captioned_media_stands_on_the_links_tab_beside_its_own() {
        // Core counts a caption link beside the media:
        // the photo stands on Photos and Links, counts on
        // both, opens the viewer from Photos and the link
        // from Links, and offers Copy link. View-once
        // surfaces no link anywhere.
        let mut photo = item(1, MediaKind::Photo);
        photo.caption = "guide at https://example/a".to_string();
        photo.link = Some(MediaLink { url: "https://example/a".to_string(), title: String::new() });
        assert!(GalleryTab::Photos.matches_item(&photo));
        assert!(GalleryTab::Links.matches_item(&photo));
        let state = GalleryState::global();
        let counts = state.counts(std::slice::from_ref(&photo));
        assert_eq!((counts.photos, counts.links), (1, 1));
        assert_eq!(open_route_on_tab(&photo, GalleryTab::Photos), OpenRoute::Viewer);
        assert_eq!(
            open_route_on_tab(&photo, GalleryTab::Links),
            OpenRoute::OpenLink("https://example/a".to_string())
        );
        assert!(item_menu_rows(&photo).contains(&ItemAction::CopyLink));
        assert!(photo.matches_query("example"));
        let mut once = photo.clone();
        once.view_once = true;
        assert!(!GalleryTab::Links.matches_item(&once));
        assert_eq!(state.counts(std::slice::from_ref(&once)).links, 0);
        assert!(!item_menu_rows(&once).contains(&ItemAction::CopyLink));
    }

    #[test]
    fn gallery_links_open_only_through_the_external_allowlist() {
        // The preview URL is sender-stated and rides the
        // wire unchecked: only the external allowlist
        // decides what reaches the system opener, the
        // egui gallery rule. A refused link locates its
        // message instead of opening, on its own row and
        // carried beside a captioned photo alike, while
        // the photo still opens its viewer from Photos.
        for url in ["https://example.com/x", "http://example.com", "tel:+15550134472"] {
            let link = item(1, MediaKind::Link { url: url.to_string(), title: String::new() });
            assert_eq!(open_route(&link), OpenRoute::OpenLink(url.to_string()), "{url}");
        }
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "whatsapp://send?text=hi",
            "https://example.com/a b",
            "",
        ] {
            let link = item(2, MediaKind::Link { url: url.to_string(), title: String::new() });
            assert_eq!(open_route(&link), OpenRoute::LocateInChat, "{url}");
            assert_eq!(open_route_on_tab(&link, GalleryTab::Links), OpenRoute::LocateInChat);
        }
        let mut photo = item(3, MediaKind::Photo);
        photo.link =
            Some(MediaLink { url: "file:///etc/passwd".to_string(), title: String::new() });
        assert_eq!(open_route_on_tab(&photo, GalleryTab::Links), OpenRoute::LocateInChat);
        assert_eq!(open_route_on_tab(&photo, GalleryTab::Photos), OpenRoute::Viewer);
    }

    #[test]
    fn view_once_caption_and_link_stay_out_of_gallery_search() {
        // The sealed item paints a placeholder tile and no
        // caption or link anywhere in the gallery, so its
        // caption and carried link must not answer a search
        // either; the sender and chat lines the tile and
        // row do paint still answer, and the same item
        // unsealed answers on its caption and link whole.
        let mut photo = item(1, MediaKind::Photo);
        photo.sender = "Emma".to_string();
        photo.chat_name = "Weekend".to_string();
        photo.caption = "harbour lights".to_string();
        photo.link = Some(MediaLink {
            url: "https://example/guide".to_string(),
            title: "Harbour guide".to_string(),
        });
        assert!(photo.matches_query("harbour"));
        assert!(photo.matches_query("example"));
        photo.view_once = true;
        assert!(!photo.matches_query("harbour"), "sealed caption answers no search");
        assert!(!photo.matches_query("example"), "sealed link answers no search");
        assert!(photo.matches_query("emma"), "the painted sender still answers");
        assert!(photo.matches_query("weekend"), "the painted chat still answers");
        assert!(photo.matches_query(""), "no query narrows nothing away");
        // A view-once document row paints its file name, so
        // the name answers while its caption stays sealed.
        let mut document = item(
            2,
            MediaKind::Document {
                name: "report".to_string(),
                size_bytes: Some(2048),
                page_count: None,
            },
        );
        document.caption = "harbour lights".to_string();
        document.view_once = true;
        assert!(document.matches_query("report"));
        assert!(!document.matches_query("harbour"));
    }

    #[test]
    fn local_media_ids_are_stable_and_never_zero() {
        let a = std::path::Path::new("/data/plugin-state/stickers/pack/a.png");
        let b = std::path::Path::new("/data/plugin-state/stickers/other/a.png");
        assert_eq!(local_media_id(a), local_media_id(a));
        assert_ne!(local_media_id(a), local_media_id(b));
        assert_ne!(local_media_id(a), 0);
    }

    #[test]
    fn gif_mime_names_only_looping_containers() {
        assert_eq!(gif_mime(std::path::Path::new("loop.GIF")), Some("image/gif"));
        assert_eq!(gif_mime(std::path::Path::new("loop.mp4")), Some("video/mp4"));
        assert_eq!(gif_mime(std::path::Path::new("loop.webm")), Some("video/webm"));
        assert_eq!(gif_mime(std::path::Path::new("still.png")), None);
        assert_eq!(gif_mime(std::path::Path::new("noext")), None);
    }
}

#[cfg(test)]
mod modal_focus_tests {
    use super::tests::sample;
    use super::*;

    #[test]
    fn modal_focus_collection_registers_painted_order_once() {
        // Outside a collection a control registers
        // nothing and paints no ring.
        assert!(!register_focus_stop(
            "media-panel-close",
            "Close",
            MediaAction::ClosePoll
        ));
        let (rings, stops) = collect_focus_stops(Some("media-poll-send"), || {
            let first =
                register_focus_stop("media-panel-close", "Close", MediaAction::ClosePoll);
            let second =
                register_focus_stop("media-poll-send", "Send", MediaAction::SendPoll);
            // A repeated id registers once, first wins.
            let repeat =
                register_focus_stop("media-panel-close", "Close again", MediaAction::ClosePoll);
            (first, second, repeat)
        });
        assert_eq!(rings, (false, true, false));
        assert_eq!(stops.len(), 2);
        assert_eq!(&*stops[0].id, "media-panel-close");
        assert_eq!(&*stops[0].label, "Close");
        assert_eq!(&*stops[1].id, "media-poll-send");
        assert_eq!(stops[1].action, MediaAction::SendPoll);
    }

    #[test]
    fn gallery_item_stops_register_in_order_with_tap_actions() {
        let items = sample();
        let mut state = GalleryState::global();
        let (rings, stops) = collect_focus_stops(Some("media-row-2"), || {
            let cell = register_gallery_cell_stop(0, &items[0], Locale::En, false);
            let row = register_gallery_row_stop(2, &state, &items[2], Locale::En);
            (cell, row)
        });
        assert_eq!(rings, (false, true), "the ring answers its row");
        assert_eq!(stops.len(), 2);
        assert_eq!(&*stops[0].id, "media-cell-0");
        assert_eq!(stops[0].action, MediaAction::OpenItem(MediaId(1)));
        assert_eq!(&*stops[1].id, "media-row-2");
        assert!(stops[1].label.starts_with("report"), "{}", stops[1].label);
        assert_eq!(stops[1].action, MediaAction::OpenItem(MediaId(3)));
        // Selecting swaps the tap action for the pick
        // toggle on both shapes.
        state.selecting = true;
        let (_, stops) = collect_focus_stops(None, || {
            register_gallery_cell_stop(0, &items[0], Locale::En, true);
            register_gallery_row_stop(2, &state, &items[2], Locale::En);
        });
        assert_eq!(stops[0].action, MediaAction::ToggleSelect(MediaId(1)));
        assert_eq!(stops[1].action, MediaAction::ToggleSelect(MediaId(3)));
        // Outside a collection nothing registers and no
        // ring paints, the screenshot paint rule.
        assert!(!register_gallery_cell_stop(0, &items[0], Locale::En, false));
    }

    #[test]
    fn gallery_tab_stops_register_ahead_of_items() {
        let (rings, stops) = collect_focus_stops(Some("media-gallery-tab-1"), || {
            GalleryTab::ALL
                .iter()
                .enumerate()
                .map(|(index, tab)| {
                    register_gallery_tab_stop(index, *tab, index + 2, Locale::En)
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(rings, [false, true, false, false]);
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "media-gallery-tab-0",
                "media-gallery-tab-1",
                "media-gallery-tab-2",
                "media-gallery-tab-3",
            ]
        );
        assert_eq!(stops[0].action, MediaAction::SelectTab(GalleryTab::Photos));
        assert_eq!(stops[1].action, MediaAction::SelectTab(GalleryTab::Videos));
        // The label is the painted tab text, count
        // included.
        assert!(stops[0].label.ends_with(" (2)"), "{}", stops[0].label);
        assert!(!register_gallery_tab_stop(0, GalleryTab::Photos, 2, Locale::En));
    }

    #[test]
    fn gallery_menu_viewer_and_overflow_stops_register_and_park() {
        let items = sample();
        let (rings, stops) = collect_focus_stops(Some("media-viewer-strip-7"), || {
            let menu = register_item_menu_stop(1, &items[0], ItemAction::Forward, Locale::En);
            let overflow = register_viewer_overflow_stop(
                0,
                &items[0],
                ViewerOverflow::DeleteForMe,
                Locale::En,
            );
            let strip = register_viewer_strip_stop(7, &items[1], Locale::En);
            (menu, overflow, strip)
        });
        assert_eq!(rings, (false, false, true), "the ring answers its strip cell");
        assert_eq!(stops.len(), 3);
        assert_eq!(&*stops[0].id, "media-item-menu-row-1");
        assert_eq!(
            stops[0].action,
            MediaAction::Item { id: MediaId(1), action: ItemAction::Forward }
        );
        assert_eq!(&*stops[1].id, "media-viewer-overflow-row-0");
        assert_eq!(
            stops[1].action,
            MediaAction::ViewerOverflow { id: MediaId(1), action: ViewerOverflow::DeleteForMe }
        );
        assert_eq!(&*stops[2].id, "media-viewer-strip-7");
        assert_eq!(stops[2].action, MediaAction::ViewerJump(MediaId(2)));
        // The parked layer stops drain on take, so a
        // frame painting no layer reads none instead of
        // the last layer's rows.
        let _ = take_gallery_menu_focus_stops();
        let _ = take_gallery_viewer_focus_stops();
        let _ = take_gallery_viewer_overflow_focus_stops();
        store_gallery_menu_focus_stops(stops.clone());
        store_gallery_viewer_focus_stops(stops.clone());
        store_gallery_viewer_overflow_focus_stops(stops);
        assert_eq!(take_gallery_menu_focus_stops().len(), 3);
        assert!(take_gallery_menu_focus_stops().is_empty());
        assert_eq!(take_gallery_viewer_focus_stops().len(), 3);
        assert!(take_gallery_viewer_focus_stops().is_empty());
        assert_eq!(take_gallery_viewer_overflow_focus_stops().len(), 3);
        assert!(take_gallery_viewer_overflow_focus_stops().is_empty());
    }

    #[test]
    fn viewer_strip_stops_register_every_cell_and_replay() {
        // Every strip cell registers in strip order,
        // the cells a painted window would leave out
        // included, each jumping to its own item; the
        // standing strip replays its harvest, and a
        // moved sender or locale rebuilds the labels.
        let mut items = sample();
        items[0].sender = "Strip Sender".to_owned();
        let stops = |items: &[MediaItem], locale: Locale| {
            let strip: Vec<&MediaItem> = items.iter().collect();
            collect_focus_stops(Some("media-viewer-strip-3"), || {
                register_viewer_strip_stops(&strip, locale);
            })
            .1
        };
        let first = stops(&items, Locale::En);
        let ids: Vec<&str> = first.iter().map(|stop| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "media-viewer-strip-0",
                "media-viewer-strip-1",
                "media-viewer-strip-2",
                "media-viewer-strip-3",
            ]
        );
        assert_eq!(first[0].action, MediaAction::ViewerJump(MediaId(1)));
        assert_eq!(first[3].action, MediaAction::ViewerJump(MediaId(4)));
        assert!(first[0].label.contains("Strip Sender"), "{}", first[0].label);
        let replay = stops(&items, Locale::En);
        assert_eq!(replay, first, "the standing strip replays");
        // The replay shares the harvested id and label
        // allocations instead of cloning each string
        // into the standing collection again.
        assert!(std::rc::Rc::ptr_eq(&first[1].id, &replay[1].id));
        assert!(std::rc::Rc::ptr_eq(&first[1].label, &replay[1].label));
        items[0].sender = "Other Sender".to_owned();
        let moved = stops(&items, Locale::En);
        assert!(moved[0].label.contains("Other Sender"), "{}", moved[0].label);
        assert_ne!(stops(&items, Locale::Id)[0].label, moved[0].label);
        // The strip key answers its own legs whole: a
        // kind move and another locale miss, the
        // standing strip alone hits, and registering
        // outside a collection stands down. A sender
        // renamed at the same length under a standing
        // identity still misses, the tail identity
        // moving misses, and a sender repeated across
        // cells stands interned in the one allocation.
        let strip: Vec<&MediaItem> = items.iter().collect();
        let key = gallery_strip_harvest_key(Locale::En, &strip);
        assert!(gallery_strip_harvest_matches(&key, Locale::En, &strip));
        assert!(!gallery_strip_harvest_matches(&key, Locale::Id, &strip));
        assert!(std::rc::Rc::ptr_eq(&key.items[1].sender, &key.items[2].sender));
        items[0].sender = "Strip Sender".to_owned();
        let strip: Vec<&MediaItem> = items.iter().collect();
        assert!(!gallery_strip_harvest_matches(&key, Locale::En, &strip));
        items[0].sender = "Other Sender".to_owned();
        items[3].id = MediaId(99);
        let strip: Vec<&MediaItem> = items.iter().collect();
        assert!(!gallery_strip_harvest_matches(&key, Locale::En, &strip));
        items[3].id = MediaId(4);
        items[1].kind = MediaKind::Photo;
        let strip: Vec<&MediaItem> = items.iter().collect();
        assert!(!gallery_strip_harvest_matches(&key, Locale::En, &strip));
        register_viewer_strip_stops(&strip, Locale::En);
        // The replay keeps the registry rule whole: a
        // strip id already registered keeps its first
        // stop, the rest of the strip standing after it
        // in strip order with their jumps rebuilt.
        let strip: Vec<&MediaItem> = items.iter().collect();
        let (_, deduped) = collect_focus_stops(None, || {
            let _ = register_focus_stop(
                "media-viewer-strip-0",
                "Chrome first",
                MediaAction::CloseGallery,
            );
            register_viewer_strip_stops(&strip, Locale::En);
        });
        assert_eq!(deduped.len(), items.len());
        assert_eq!(&*deduped[0].label, "Chrome first");
        assert_eq!(deduped[0].action, MediaAction::CloseGallery);
        assert_eq!(&*deduped[1].id, "media-viewer-strip-1");
        assert_eq!(deduped[1].action, MediaAction::ViewerJump(MediaId(2)));
    }

    #[test]
    fn viewer_stage_doors_register_in_painted_order() {
        // The stage chrome toggle stands ahead of the
        // arrows and the transport it carries, each
        // stop dispatching its click whole, the seek
        // carrying the standing position it registered.
        let (rings, stops) = collect_focus_stops(Some("video-transport-seek"), || {
            let stage = register_viewer_stage_stop(true, Locale::En);
            let previous = register_viewer_arrow_stop(true, Locale::En);
            let next = register_viewer_arrow_stop(false, Locale::En);
            let play = register_viewer_transport_stop(
                "video-transport-play",
                "Pause",
                crate::video_stage::TransportAction::TogglePlay,
            );
            let seek = register_viewer_transport_stop(
                "video-transport-seek",
                "Seek",
                crate::video_stage::TransportAction::Seek(12.5),
            );
            let note = register_viewer_audio_note_stop("No audio output");
            (stage, previous, next, play, seek, note)
        });
        assert_eq!(
            (rings.0.0, rings.1.0, rings.2.0, rings.3, rings.4, rings.5),
            (false, false, false, false, true, false),
            "the ring answers its seek track"
        );
        assert_eq!(rings.0.1, "Hide controls");
        assert_eq!(rings.1.1, "Previous");
        assert_eq!(rings.2.1, "Next");
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "media-viewer-stage",
                "media-viewer-previous",
                "media-viewer-next",
                "video-transport-play",
                "video-transport-seek",
                "video-audio-note",
            ]
        );
        assert_eq!(stops[0].action, MediaAction::ViewerToggleChrome);
        assert_eq!(stops[1].action, MediaAction::ViewerPrevious);
        assert_eq!(stops[2].action, MediaAction::ViewerNext);
        assert_eq!(
            stops[4].action,
            MediaAction::ViewerTransport(crate::video_stage::TransportAction::Seek(12.5))
        );
        // The note line stands after the transport it
        // paints under, named by the note itself, its
        // activation claiming the stop alone.
        assert_eq!(&*stops[5].label, "No audio output");
        assert_eq!(stops[5].action, MediaAction::ViewerAudioNote);
        // The hidden chrome names the way back, and
        // the poster disc names the transport's play.
        let (doors, stops) = collect_focus_stops(Some("media-viewer-play-disc"), || {
            (
                register_viewer_stage_stop(false, Locale::Id),
                register_viewer_play_stop(Locale::Id),
            )
        });
        assert_eq!(doors.0, (false, "Tampilkan kontrol"));
        assert_eq!(doors.1, (true, "Putar".to_owned()));
        assert_eq!(stops[1].action, MediaAction::ViewerTogglePlay);
        // The looping GIF's badge and the caption
        // line register in painted order, each named
        // by the words it paints, the caption trimmed
        // whole, each activation claiming its stop
        // alone, the note line's rule.
        let (rings, stops) = collect_focus_stops(Some("media-viewer-gif-badge"), || {
            (
                register_viewer_gif_badge_stop(Locale::En),
                register_viewer_caption_stop("  harbour lights  "),
            )
        });
        assert_eq!(rings.0, (true, "GIF"));
        assert!(!rings.1, "the ring answers its badge");
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["media-viewer-gif-badge", "media-viewer-caption"]);
        assert_eq!(&*stops[0].label, "GIF");
        assert_eq!(stops[0].action, MediaAction::ViewerGifBadge);
        assert_eq!(&*stops[1].label, "harbour lights");
        assert_eq!(stops[1].action, MediaAction::ViewerCaption);
    }

    #[test]
    fn caption_note_and_gif_badge_ring_seats_stand_reserved() {
        // The caption, note and GIF badge seats carry
        // their 2 pt ring border from the first paint,
        // the width taken out of the padding (the
        // failure line, with no vertical padding, out
        // of its foot offset too; the badge, an
        // absolute overlay with no padding at all, out
        // of its offsets) and the rest colour
        // transparent, so no seat grows and no words
        // move when the ring lands. A conditional
        // border on any of them is the layout shift
        // returning.
        let media = include_str!(concat!("media", ".rs"));
        let badge = media
            .split(".id(\"media-viewer-gif-badge\")")
            .nth(1)
            .and_then(|rest| rest.split(".on_click").next())
            .expect("the GIF badge stands in this file");
        let caption = media
            .split(".id(\"media-viewer-caption\")")
            .nth(1)
            .and_then(|rest| rest.split(".on_click").next())
            .expect("the caption line stands in this file");
        let status = include_str!(concat!("status", ".rs"));
        let band = status
            .split("fn caption_band")
            .nth(1)
            .and_then(|rest| rest.split("fn viewer_footer").next())
            .expect("the caption band stands in the status file");
        let failure = status
            .split(".id(\"status-viewer-failure-note\")")
            .nth(1)
            .and_then(|rest| rest.split(".on_click").next())
            .expect("the failure line stands in the status file");
        let stage = include_str!(concat!("video_stage", ".rs"));
        let note = stage
            .split("pub fn render_audio_note")
            .nth(1)
            .and_then(|rest| rest.split("#[cfg(test)]").next())
            .expect("the note line stands in the stage file");
        for (seat, conditional) in [
            (badge, ".when(badge_focused"),
            (caption, ".when(caption_focused"),
            (band, ".when(caption_focused"),
            (failure, ".when(note_focused"),
            (note, ".when(focused"),
        ] {
            assert!(seat.contains(".border_2()"), "the ring seat stands reserved");
            assert!(seat.contains("Color::TRANSPARENT"), "the rest colour paints nothing");
            assert!(!seat.contains(conditional), "no conditional border beside the seat");
        }
        assert!(badge.contains("10.0 - 2.0"), "the badge seat comes out of its left offset");
        assert!(badge.contains("8.0 - 2.0"), "the badge seat comes out of its foot offset");
        assert!(caption.contains("theme.spacing.s6 - 2.0"));
        assert!(caption.contains("theme.spacing.s2 - 2.0"));
        assert!(band.contains("theme.spacing.s4 - 2.0"));
        assert!(band.contains("theme.spacing.s3 - 2.0"));
        assert_eq!(failure.matches("theme.spacing.s6 - 2.0").count(), 2);
        assert!(note.contains("theme.spacing.s3 - 2.0"));
        assert!(note.contains("theme.spacing.s1 - 2.0"));
        assert_eq!(Color::TRANSPARENT.alpha, 0, "the rest colour is fully clear");
    }

    #[test]
    fn gallery_escape_peels_the_viewer_overflow_first() {
        let mut state = GalleryState::global();
        state.viewer = Some(ViewerState::open(MediaId(1)));
        state.viewer.as_mut().expect("viewer stands").overflow_open = true;
        state.selecting = true;
        assert!(state.escape(), "the overflow sheet peels");
        assert!(state.viewer.is_some(), "the viewer stands under it");
        assert!(state.selecting, "the selection stands under both");
        assert!(state.escape(), "the viewer peels next");
        assert!(state.viewer.is_none());
        assert!(state.escape(), "the selection peels last");
        assert!(!state.selecting);
    }

    #[test]
    fn gallery_harvest_cache_replays_until_the_key_moves() {
        // The standing cells replay their harvested
        // stops frame after frame; a moved sender, kind,
        // selecting flag or locale rebuilds once, and a
        // replay into a collection that already holds a
        // cell id keeps the first stop, the direct
        // harvest's rule.
        let builds = std::cell::Cell::new(0usize);
        let mut items = sample();
        let harvest = |items: &[MediaItem], selecting: bool, locale: Locale| {
            let visible: Vec<&MediaItem> = items.iter().take(2).collect();
            collect_focus_stops(None, || {
                harvest_gallery_stops(
                    &GALLERY_HARVEST,
                    |key| gallery_cells_harvest_matches(key, locale, selecting, &visible),
                    || gallery_cells_harvest_key(locale, selecting, &visible),
                    visible.len(),
                    |index| {
                        builds.set(builds.get() + 1);
                        let _ = register_gallery_cell_stop(
                            index,
                            visible[index],
                            locale,
                            selecting,
                        );
                    },
                )
            })
            .1
        };
        let first = harvest(&items, false, Locale::En);
        assert_eq!(builds.get(), 2, "one build per cell on a miss");
        assert_eq!(harvest(&items, false, Locale::En), first);
        assert_eq!(builds.get(), 2);
        items[0].sender = "Mallory".to_owned();
        let moved = harvest(&items, false, Locale::En);
        assert_eq!(builds.get(), 4);
        assert_ne!(moved[0].label, first[0].label);
        let visible: Vec<&MediaItem> = items.iter().take(2).collect();
        let (_, deduped) = collect_focus_stops(None, || {
            let _ = register_focus_stop("media-cell-0", "Chrome first", MediaAction::ClosePoll);
            harvest_gallery_stops(
                &GALLERY_HARVEST,
                |key| gallery_cells_harvest_matches(key, Locale::En, false, &visible),
                || gallery_cells_harvest_key(Locale::En, false, &visible),
                visible.len(),
                |_| builds.set(builds.get() + 1),
            );
        });
        assert_eq!(builds.get(), 4);
        assert_eq!(deduped.len(), moved.len());
        assert_eq!(&*deduped[0].label, "Chrome first");
        let _ = harvest(&items, true, Locale::En);
        assert_eq!(builds.get(), 6);
        let _ = harvest(&items, true, Locale::Id);
        assert_eq!(builds.get(), 8);
        // The row key answers its own legs whole: a
        // same length document name move, a link title
        // move and the Links tab gate each miss, the
        // standing rows alone hit.
        let mut rows = sample();
        let visible: Vec<&MediaItem> = rows.iter().skip(2).collect();
        let key = gallery_rows_harvest_key(Locale::En, false, false, &visible);
        assert!(gallery_rows_harvest_matches(&key, Locale::En, false, false, &visible));
        assert!(!gallery_rows_harvest_matches(&key, Locale::En, false, true, &visible));
        if let MediaKind::Document { name, .. } = &mut rows[2].kind {
            name.pop();
            name.push('x');
        }
        let visible: Vec<&MediaItem> = rows.iter().skip(2).collect();
        assert!(!gallery_rows_harvest_matches(&key, Locale::En, false, false, &visible));
        if let MediaKind::Document { name, .. } = &mut rows[2].kind {
            name.pop();
            name.push('f');
        }
        rows[3].link = Some(MediaLink {
            url: "https://example/a".to_owned(),
            title: "Example".to_owned(),
        });
        let visible: Vec<&MediaItem> = rows.iter().skip(2).collect();
        assert!(
            gallery_rows_harvest_matches(&key, Locale::En, false, false, &visible),
            "a carried link on a link row stands behind its kind pair"
        );
        rows[2].link = Some(MediaLink {
            url: "https://example/b".to_owned(),
            title: String::new(),
        });
        let visible: Vec<&MediaItem> = rows.iter().skip(2).collect();
        assert!(
            gallery_rows_harvest_matches(&key, Locale::En, false, false, &visible),
            "a payload landing on a document row off the Links tab moves no heading leg"
        );
        let links_key = gallery_rows_harvest_key(Locale::En, false, true, &visible);
        rows[2].link = None;
        let visible: Vec<&MediaItem> = rows.iter().skip(2).collect();
        assert!(
            !gallery_rows_harvest_matches(&links_key, Locale::En, false, true, &visible),
            "the same payload leaving on the Links tab moves the heading leg"
        );
    }
}

#[cfg(test)]
mod batch11_grid_tests {
    use super::*;

    #[test]
    fn stray_width_rests_at_the_cell_floor() {
        assert_eq!(grid_cell(f32::INFINITY, 3), 48.0);
        assert_eq!(grid_cell(f32::NAN, 3), 48.0);
        assert!(grid_cell(400.0, 3) > 48.0);
        assert!(grid_cell(f32::MAX, 3).is_finite());
    }

    #[test]
    fn stray_zoom_recovers_to_fit() {
        let mut viewer = ViewerState::open(MediaId(1));
        viewer.zoom = f32::NAN;
        viewer.zoom_in();
        assert_eq!(viewer.zoom, 1.25);
        viewer.zoom = f32::INFINITY;
        viewer.zoom_out();
        assert_eq!(viewer.zoom, 1.0);
    }
}
