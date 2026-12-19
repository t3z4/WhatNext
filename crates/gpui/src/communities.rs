//! Communities surfaces for the GPUI rewrite, sliced in the
//! WhatsApp native anatomy the settled egui shell already
//! carries (`crates/app/src/panels/communities.rs` for the
//! overview and the community home,
//! `community_create.rs` for the create page, the
//! portrait overview in the frozen Android anatomy
//! (title and one kebab, the grey New community tile
//! with its green plus badge, then each community as
//! a header over a full width divider and flush
//! group rows, no connector indent),
//! `crates/app/src/rich_ui/group_join.rs` for joining by
//! link, and `crates/app/src/profile/community.rs` for the
//! community info anatomy): the 440pt Communities panel
//! (title, the outline plus while any community stands, the
//! accent New community row, then each community as a
//! header row over its announcement row and its first two
//! group rows indented on a connector hairline, truncated
//! under a See all link), the community home (back, the
//! rounded-square tile, name, the "Community, N groups"
//! line, the description with its Read more toggle, Groups
//! you're in opening with the announcement group, archived
//! groups behind See archive, the member list, Groups you
//! can join, and for admins the invite link, group
//! management and the deactivate action, with the Add
//! group bar pinned under the page), the New community
//! page (photo step, name, description, the two native
//! notes, Cancel and Create community), and the Join
//! group dialog (one invite link field, the two-step
//! preview-then-join primary button, the preview card).
//! For admins the home also carries the parent group's
//! settings in the native group-settings anatomy (approve
//! new members, then who can send messages, edit group
//! info, add members and share the invite link), backed
//! by the caller's observed permission record; with no
//! record observed the section states its unavailable
//! line instead of painting a standing choice nobody
//! read, and an unreported field checks no radio and
//! shows the unknown mark in place of a switch.
//!
//! Discipline, following `calls`, `media`, `business` and
//! `settings_deep`: pure state the caller entity owns
//! ([`CommunitiesState`]), caller-resolved data in
//! [`CommunitiesProps`], stateless render helpers that
//! build a fresh element tree each frame, and one
//! [`CommunitiesAction`] per tap through a plain function
//! pointer wired with `Context::listener`.
//! [`CommunitiesState::apply`] settles what this module
//! can settle itself (navigation, the description and
//! archive expanders, the Add group section and link
//! picker, menus and confirmation sheets, the create and
//! join guards) and returns `false` for what only the
//! caller can run (opening a chat, joining a group,
//! creating, linking, unlinking, member operations,
//! invite fetch, copy and reset, deactivation, leaving,
//! the examples help page, photo picking), so no tap is
//! silently swallowed. A guarded submit (create with no
//! name, join with no link, a second press while a
//! preview, join or create is already in flight) returns
//! `true` when the guard itself ate the tap, so a double
//! tap never double-sends; the caller settles or fails an
//! in-flight operation through the `note_*` methods.
//! Text entry belongs to the caller's text field: form
//! rows paint the caller's value and ask for focus with
//! [`CommunitiesAction::FocusField`], they never edit.
//!
//! Wording ports the settled locale catalogs
//! (`crates/app/locales/panels.toml` and its Indonesian
//! twin, plus the handful of shared keys these pages
//! read). Keys the central i18n catalog already carries
//! resolve through [`crate::i18n`]; the rest are copied
//! verbatim into the local tables below until the catalog
//! grows, never re-translated here. Row order and rules
//! port the egui surfaces rule for rule: the announcement
//! group opens Groups you're in rather than standing in a
//! section of its own, the overview preview is fixed
//! (announcement plus two groups, See all is the door
//! in), a joinable row is itself the way in with no Join
//! pill, managed group rows carry unlink behind a kebab
//! and never as a button in the row, the member list caps
//! at two hundred rows over an and-more line, the self
//! row reads You and carries no menu against itself, and
//! the empty overview shows no create row (creation lives
//! in the New chat page there, and in the header plus and
//! the New community row once any community stands).
//!
//! No fake final data anywhere: communities, groups,
//! members, link candidates and the invite preview are
//! caller-supplied, an empty list renders its native
//! empty state, a fetch in flight renders loading rows
//! and never the empty text, and a failure says so with
//! its retry. A community with no photo keeps the
//! rounded-square tile with the communities glyph; a
//! group or member with no photo keeps the native
//! default form, never a fake photo. The invite link paints only once the
//! caller fetched it, and a dispatched reset drops it at
//! once so a revoked link never stays copyable.
//!
//! Theme, icons, i18n and a11y ride the shared facades:
//! every color is a [`Theme`] token, every glyph is an
//! [`Icon`] through `icons::element` (selected means
//! filled, resting means outline), every string resolves
//! through the locale, and every control carries an
//! [`crate::a11y`] node (expanders announce their
//! expanded state, rows their position in the set, menus
//! and dialogs their role). Hit targets keep the 40pt
//! floor even where the painted glyph is smaller.
//!
//! Wiring: `lib.rs` declares the module and the shell
//! holds the state beside the model, feeds it backend
//! events, renders it in place of the old generic Communities
//! panel, and runs its actions against the backend.
//!
//! UNVERIFIED, stated plainly: pixel parity on a real
//! GPU window, the Material glyph family resolution the
//! icons module already flags, and pixel parity of the
//! connector hairline and the community tile against
//! native. The empty state's native illustration is a
//! raster pictogram in the egui shell; until the asset
//! pipeline lands this module paints the communities
//! glyph on the tile rung in its place, which is a
//! stand-in, not parity.

use gpui::{
    div, prelude::*, px, AnyElement, Context, Div, FontWeight, HighlightStyle, ImageSource,
    Stateful, StyledText,
};

use crate::a11y;
use crate::i18n::{self, Locale};
use crate::icons::{self, Icon};
use crate::theme::{Color, Theme};

// ----------------------------------------------------------------
// Geometry
// ----------------------------------------------------------------

/// Panel width in points: the native list width
/// (`Layout::chat_list`), the panel these pages replace.
/// The caller places the panel; this module never
/// positions itself.
pub const WIDTH: f32 = 440.0;
/// Community header row height in the overview (egui 62).
pub const HEADER_ROW_H: f32 = 62.0;
/// Group and member row height (the egui list row).
pub const ROW_H: f32 = 64.0;
/// Community tile edge in the overview and the home
/// header (egui 48).
pub const TILE: f32 = 48.0;
/// Group and member avatar diameter in rows
/// (`Layout::avatar_list`, 49).
pub const AVATAR: f32 = 49.0;
/// Indent of a community's children under its header in
/// the overview (egui 36).
pub const CHILD_INDENT: f32 = 36.0;
/// Groups shown per community in the overview before See
/// all (egui `INLINE_GROUP_PREVIEW`).
pub const INLINE_GROUP_PREVIEW: usize = 2;
/// Characters of description shown while collapsed (egui
/// `DESC_COLLAPSED_CHARS`, about two lines).
pub const DESC_COLLAPSED_CHARS: usize = 140;
/// Member rows painted before the and-more line (egui
/// `MEMBER_LIST_CAP`).
pub const MEMBER_LIST_CAP: usize = 200;
/// Create page photo disc diameter (egui 72).
pub const CREATE_PHOTO: f32 = 72.0;
/// The help page the empty state's examples link opens,
/// the native target the egui panel opens.
pub const EXAMPLES_URL: &str = "https://faq.whatsapp.com/495856382464992";
/// Mobile overview header height: the frozen Android
/// frame's title row, the chat list's mobile header
/// measure, over the desktop padded disc row.
const MOBILE_HEADER_H: f32 = 48.0;
/// Mobile header seat shift toward the right edge:
/// the kebab disc rides this far into the panel pad
/// so its ink rests at the frame's right inset. The
/// shift stood copied from the chat list header at
/// 13 pt until batch 115 measured this panel's own
/// frozen frame 07: the capture kebab ink rested at
/// x 379.5 to 384 pt against the frame's 379 to
/// 383, a point past its right edge at the same ink
/// height, so the row rides 12 pt into the panel
/// pad and the ink lands at 378.5 to 383, the disc
/// closing 4 pt from the panel edge with its centre
/// 24 pt in, the chat list seat measured in batch
/// 114.
const MOBILE_HEADER_SEAT_SHIFT: f32 = 12.0;
/// Mobile header glyph size: the frozen frame's kebab
/// stands near 24 pt, over the desktop menu step.
const MOBILE_HEADER_GLYPH: f32 = 24.0;
/// Mobile New community tile edge: the batch 99
/// anatomy measures the frozen frame's tile at
/// 56 pt scaled to the 440 pt desktop capture; at
/// the 405 pt portrait panel that seat is 51.5 pt,
/// so the tile stands 52 pt, over the desktop 48.
const MOBILE_TILE: f32 = 52.0;
/// Mobile people glyph box on the tile: the anatomy
/// measures the glyph ink 36.5 pt wide at the
/// capture scale, 33.6 pt at the portrait panel, so
/// the box stands 34 pt over the desktop share.
const MOBILE_TILE_GLYPH: f32 = 34.0;
/// Mobile plus badge diameter on the tile corner:
/// the frozen frame's green disc measures 23 pt
/// across inside a 1 pt panel ring, so a 25 pt
/// badge overhangs the 52 pt tile 4 pt right and
/// 2 pt below in the standing 56 by 54 pt
/// assembly, its right and bottom edges on the
/// assembly edges. The 22 pt badge with a 2 pt
/// ring painted an 18 pt green disc, 5 pt under
/// the frame (batch 107 region measure).
const MOBILE_BADGE: f32 = 25.0;
/// Mobile New community row seat under the header:
/// the anatomy measures the title baseline to tile
/// top gap at 41 pt at the capture scale, 37.7 pt
/// at the portrait panel; the 48 pt header centres
/// the title baseline near 31 pt, so the row stands
/// 21 pt under the header and the tile top lands
/// near 69 pt.
const MOBILE_NEW_ROW_TOP: f32 = 21.0;
/// Mobile row left pad: the batch 109 anatomy seat
/// checks stand every tile a point right of the
/// frozen frame (new and row tiles at x 16 and 20 pt
/// against the frame 15 and 19 pt, the header tile a
/// half point right), so the mobile rows pad 15 pt
/// on the left where the desktop rows keep the 16 pt
/// spacing step. The right pad keeps 16 pt. The
/// people glyph stays centred in its tile whole;
/// only the tile seat moves.
const MOBILE_ROW_PAD_LEFT: f32 = 15.0;
/// Mobile label seat past the tile assembly: the
/// anatomy measures the label 90 pt from the panel
/// edge at the capture scale, 82.8 pt at the
/// portrait panel; the 15 pt row pad and the 56 pt
/// assembly leave an 11 pt gap to that seat. A
/// community header row keeps the same label seat
/// past its 52 pt tile with a 15 pt gap.
const MOBILE_LABEL_GAP: f32 = 11.0;
const MOBILE_HEADER_LABEL_GAP: f32 = 15.0;
/// Mobile community section rhythm, measured on the
/// frozen Android frame at the 405 pt portrait panel
/// (batch 103): the header tile stands 23 pt under
/// the row above it (batch 110: at 24 pt the header
/// and child tiles stood a point under the frame
/// tops at 160, 247 and 333.5 pt), a full width
/// divider closes the header 15 pt under the tile
/// at 227 pt, and the announcement and group rows
/// stand flush at an 86 pt pitch with a 44 pt
/// avatar in the 52 pt tile column, so their labels
/// share the header label seat. The child content
/// stands 19 pt under its row top and 23 pt over
/// its row bottom (batch 111: centred content put
/// the divider at 225 pt to land the tiles, the
/// whole worst anatomy band), so a 4 pt bottom pad
/// seats it 2 pt over centre. The desktop
/// connector indent does not paint here.
const MOBILE_SECTION_TOP: f32 = 23.0;
const MOBILE_SECTION_HEADER_BOTTOM: f32 = 15.0;
const MOBILE_CHILD_ROW_H: f32 = 86.0;
const MOBILE_CHILD_AVATAR: f32 = 44.0;
const MOBILE_CHILD_BOTTOM_PAD: f32 = 4.0;
/// Mobile See all row: the chevron centred in the
/// tile column and the label on the group label
/// seat, in the secondary ink, at the frame's 58 pt
/// pitch under the last preview row.
const MOBILE_SEE_ALL_H: f32 = 58.0;

/// Whether the panel paints the mobile construction
/// at the theme's list measure: below the native
/// panel width the panel is the portrait phone or a
/// yielded window, the chat list's own rule, so the
/// two panels change construction at one width.
fn mobile_panel(theme: Theme) -> bool {
    crate::chat_list::mobile_panel_width(theme.layout.chat_list)
}

/// The painted panel width: the native measure at
/// full width, the yielded measure below it, so the
/// header kebab and the indented children land
/// inside the panel the shell actually paints
/// instead of clipping at the fixed 440 pt. A stray
/// measure rests at the native width.
fn panel_width(theme: Theme) -> f32 {
    if theme.layout.chat_list.is_finite() {
        theme.layout.chat_list.clamp(0.0, WIDTH)
    } else {
        WIDTH
    }
}

/// The dialog card width inside the panel: the
/// native 392 pt card, yielding to the panel with
/// a 16 pt scrim margin on each side so a narrow
/// portrait pane never clips the card.
fn sheet_card_width(theme: Theme) -> f32 {
    (panel_width(theme) - 32.0).clamp(0.0, 392.0)
}

/// The New community tile's fill and glyph ink: the
/// desktop accent tile with its on-accent glyph at
/// the native width, and below it the frozen
/// frame's grey tile with its light glyph, measured
/// #6D7578 (109,117,120) under #D8DBDE
/// (216,219,222) in dark, the exact inverse of the
/// desktop construction the capture painted. A
/// custom accent stands: only the native dark
/// accent takes the measured pair, a custom dark
/// accent and light take the neutral own-account
/// grey pair, no light phone frame stands to
/// measure against.
fn new_community_tile_pair(theme: Theme) -> (Color, Color) {
    if mobile_panel(theme) && theme.is_dark() && theme.colors.accent.hex == 0x21_c063 {
        (Color::opaque(0x6d_7578), Color::opaque(0xd8_dbde))
    } else if mobile_panel(theme) {
        let pair = theme.own_avatar_pair();
        (pair.disc, pair.glyph)
    } else {
        (theme.colors.accent, theme.colors.on_accent)
    }
}

/// The mobile plus badge fill: the frozen frame's
/// bright green disc, measured #66CF72
/// (102, 207, 114), over the dark badge token
/// #21C063 the capture painted. The same guard as
/// the tile pair: only the native dark accent
/// takes the measured fill, a custom accent and
/// light keep the badge token, and no light phone
/// frame stands to measure against.
fn mobile_badge_fill(theme: Theme) -> Color {
    if mobile_panel(theme) && theme.is_dark() && theme.colors.accent.hex == 0x21_c063 {
        Color::opaque(0x66_cf72)
    } else {
        theme.colors.badge_bg
    }
}

/// The overview tile edge for the panel's
/// construction, one seam for the New community
/// tile and the community header tiles, which stand
/// the same size in the frozen frame.
fn overview_tile(theme: Theme) -> f32 {
    if mobile_panel(theme) { MOBILE_TILE } else { TILE }
}

/// The announcement tile's fill and glyph ink: below
/// the native width the frozen frame's teal tile
/// under its pale megaphone, measured #2D6862 under
/// #6BC3B7 in dark for the native accent only, the
/// same guard as the New community tile pair; light,
/// a custom accent and the desktop panel keep the
/// neutral tile rung and secondary ink.
fn announcement_tile_pair(theme: Theme) -> (Color, Color) {
    if mobile_panel(theme) && theme.is_dark() && theme.colors.accent.hex == 0x21_c063 {
        (Color::opaque(0x2d_6862), Color::opaque(0x6b_c3b7))
    } else {
        (theme.colors.bg_tile, theme.colors.text_secondary)
    }
}

// ----------------------------------------------------------------
// Strings
// ----------------------------------------------------------------

/// One interface string in `locale`: the central i18n catalog
/// first, then this module's verbatim catalog copies,
/// then the key itself (visible in development, never a
/// panic), the same contract as [`i18n::t`].
#[must_use]
pub fn s(key: &str, locale: Locale) -> &str {
    if let Some(value) = i18n::try_t(key, locale) {
        return value;
    }
    let table = match locale {
        Locale::En => EN,
        Locale::Id => ID,
    };
    lookup(table, key).or_else(|| lookup(EN, key)).unwrap_or(key)
}

fn lookup(table: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table.binary_search_by(|(candidate, _)| (*candidate).cmp(key)).ok().map(|i| table[i].1)
}

/// [`s`] with one named placeholder filled, the
/// catalogs' `{name}` form. A placeholder with no value
/// supplied is left standing, visible rather than
/// silently dropped.
#[must_use]
pub fn sf(key: &str, locale: Locale, name: &str, value: &str) -> String {
    s(key, locale).replace(&format!("{{{name}}}"), value)
}

/// English copies from `crates/app/locales/`, for the
/// keys the central catalog has not copied yet. Sorted by
/// key. When the central catalog grows a key, delete the copy
/// here; the parity test below fails while a key lives
/// in both places.
pub const EN: &[(&str, &str)] = &[
    ("communities.see_examples", "See example communities"),
    ("community.add_group", "Add group"),
    ("community.add_photo", "Add photo"),
    ("community.back", "Back to community"),
    (
        "community.create_note_announcements",
        "Your community gets an announcement group, so you can reach every member at once.",
    ),
    (
        "community.create_note_groups",
        "You can add groups to the community, or create new ones, after it is created.",
    ),
    ("community.creating", "Creating community {name}"),
    ("community.creating_subgroup", "Creating subgroup"),
    ("community.deactivate", "Deactivate community"),
    (
        "community.deactivate_body",
        "If you deactivate this community:\n\u{2022} The community and its announcement group will be removed for everyone.\n\u{2022} Its groups will become standalone groups.\n\u{2022} This cannot be undone.",
    ),
    ("community.deactivate_confirm", "Deactivate"),
    ("community.deactivate_title", "Deactivate {name}?"),
    ("community.deactivating", "Deactivating community"),
    ("community.description_label", "Community description"),
    ("community.invite", "Invite link"),
    (
        "community.join_approval",
        "Your request to join {name} is pending approval.",
    ),
    ("community.joining", "Joining {name}"),
    ("community.link", "Link"),
    (
        "community.link_failed",
        "The server refused {count} of the group links.",
    ),
    ("community.link_group", "Link a group"),
    ("community.linking", "Linking group"),
    ("community.manage_groups", "Manage groups"),
    ("community.members_count_one", "1 member"),
    ("community.name_label", "Community name"),
    ("community.name_required", "Give the community a name first."),
    ("community.new_subgroup", "New subgroup name"),
    ("community.no_groups", "No groups in this community yet."),
    (
        "community.no_link_candidates",
        "No groups available to link. Groups you admin that have no community appear here.",
    ),
    ("community.other_groups", "Groups you can join"),
    ("community.read_more", "Read more"),
    ("community.remove_from_community", "Remove from community"),
    ("community.remove_member_title", "Remove {name} from {group}?"),
    ("community.see_all", "See all"),
    ("community.see_archive", "See archive"),
    ("community.show_less", "Show less"),
    ("community.shown_in_chat_list", "Shown together in the chat list"),
    ("community.subtitle", "Community \u{b7} {count} groups"),
    ("community.subtitle_one", "Community \u{b7} 1 group"),
    ("community.unlink_confirm", "Unlink"),
    (
        "community.unlink_failed",
        "The server refused {count} of the group unlinks.",
    ),
    ("community.unlink_group", "Unlink from community"),
    ("community.unlink_title", "Unlink {name} from this community?"),
    ("community.unlinking", "Unlinking group"),
    ("community.your_groups", "Groups you're in"),
    ("groups.join", "Join group"),
    ("groups.join_empty", "Paste an invite link first."),
    ("groups.join_label", "Invite link"),
    ("groups.join_live_only", "Joining by link needs a live session."),
    ("groups.join_preview_action", "Preview group"),
    ("groups.join_preview_checking", "Checking the invite link\u{2026}"),
    ("groups.join_preview_creator", "Created by {name}"),
    ("groups.join_preview_members", "{count} members"),
    ("groups.join_title", "Join group"),
    ("profile.and_more", "\u{2026} and {count} more"),
    ("profile.community_info", "Community info"),
    ("profile.exit_community", "Exit community"),
    ("profile.group_admin", "Group admin"),
];

/// Indonesian copies from `crates/app/locales/id/`, the
/// same keys in the same order.
pub const ID: &[(&str, &str)] = &[
    ("communities.see_examples", "Lihat contoh komunitas"),
    ("community.add_group", "Tambah grup"),
    ("community.add_photo", "Tambah foto"),
    ("community.back", "Kembali ke komunitas"),
    (
        "community.create_note_announcements",
        "Komunitas Anda akan mendapat grup pengumuman, jadi Anda dapat menjangkau semua anggota sekaligus.",
    ),
    (
        "community.create_note_groups",
        "Anda dapat menambahkan grup ke komunitas, atau membuat grup baru, setelah komunitas dibuat.",
    ),
    ("community.creating", "Membuat komunitas {name}"),
    ("community.creating_subgroup", "Membuat subgrup"),
    ("community.deactivate", "Nonaktifkan komunitas"),
    (
        "community.deactivate_body",
        "Jika Anda menonaktifkan komunitas ini:\n\u{2022} Komunitas dan grup pengumumannya akan dihapus untuk semua orang.\n\u{2022} Grup-grupnya akan menjadi grup mandiri.\n\u{2022} Tindakan ini tidak dapat dibatalkan.",
    ),
    ("community.deactivate_confirm", "Nonaktifkan"),
    ("community.deactivate_title", "Nonaktifkan {name}?"),
    ("community.deactivating", "Menonaktifkan komunitas"),
    ("community.description_label", "Deskripsi komunitas"),
    ("community.invite", "Tautan undangan"),
    (
        "community.join_approval",
        "Permintaan Anda untuk bergabung dengan {name} sedang menunggu persetujuan.",
    ),
    ("community.joining", "Bergabung dengan {name}"),
    ("community.link", "Tautkan"),
    (
        "community.link_failed",
        "Server menolak {count} tautan grup.",
    ),
    ("community.link_group", "Tautkan grup"),
    ("community.linking", "Menautkan grup"),
    ("community.manage_groups", "Kelola grup"),
    ("community.members_count_one", "1 anggota"),
    ("community.name_label", "Nama komunitas"),
    ("community.name_required", "Beri nama komunitas terlebih dahulu."),
    ("community.new_subgroup", "Nama subgrup baru"),
    ("community.no_groups", "Belum ada grup di komunitas ini."),
    (
        "community.no_link_candidates",
        "Tidak ada grup yang tersedia untuk ditautkan. Grup yang Anda kelola sebagai admin dan tidak memiliki komunitas akan muncul di sini.",
    ),
    ("community.other_groups", "Grup yang dapat Anda ikuti"),
    ("community.read_more", "Baca selengkapnya"),
    ("community.remove_from_community", "Hapus dari komunitas"),
    (
        "community.remove_member_title",
        "Keluarkan {name} dari {group}?",
    ),
    ("community.see_all", "Lihat semua"),
    ("community.see_archive", "Lihat arsip"),
    ("community.show_less", "Tampilkan lebih sedikit"),
    (
        "community.shown_in_chat_list",
        "Ditampilkan bersama di daftar chat",
    ),
    ("community.subtitle", "Komunitas \u{b7} {count} grup"),
    ("community.subtitle_one", "Komunitas \u{b7} 1 grup"),
    ("community.unlink_confirm", "Putuskan tautan"),
    (
        "community.unlink_failed",
        "Server menolak {count} pemutusan tautan grup.",
    ),
    ("community.unlink_group", "Putuskan tautan dari komunitas"),
    (
        "community.unlink_title",
        "Putuskan tautan {name} dari komunitas ini?",
    ),
    ("community.unlinking", "Memutuskan tautan grup"),
    ("community.your_groups", "Grup yang Anda ikuti"),
    ("groups.join", "Gabung grup"),
    ("groups.join_empty", "Tempel tautan undangan terlebih dahulu."),
    ("groups.join_label", "Tautan undangan"),
    (
        "groups.join_live_only",
        "Bergabung melalui tautan memerlukan sesi live.",
    ),
    ("groups.join_preview_action", "Pratinjau grup"),
    ("groups.join_preview_checking", "Memeriksa tautan undangan\u{2026}"),
    ("groups.join_preview_creator", "Dibuat oleh {name}"),
    ("groups.join_preview_members", "{count} anggota"),
    ("groups.join_title", "Gabung grup"),
    ("profile.and_more", "\u{2026} dan {count} lainnya"),
    ("profile.community_info", "Info komunitas"),
    ("profile.exit_community", "Keluar dari komunitas"),
    ("profile.group_admin", "Admin grup"),
];

// ----------------------------------------------------------------
// Data
// ----------------------------------------------------------------

/// Where a list load stands. Content already on screen
/// wins over every later failure; a fetch in flight reads
/// as loading and never as the empty text; a failure with
/// nothing to show says so with its retry. The catalog
/// honesty rule, applied to communities.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LoadState {
    /// Loaded; the list in props is the truth, empty or
    /// not.
    #[default]
    Ready,
    /// A fetch is in flight.
    Loading,
    /// The fetch failed, in user words.
    Failed(String),
}

/// One group row inside a community: the announcement
/// group, a joined group, a joinable group or a link
/// candidate. Caller-resolved from the chat store or the
/// subgroup report; the announcement group never joins
/// the chat list as a regular row, it only paints here.
#[derive(Clone)]
pub struct GroupRow {
    /// Stable chat id.
    pub id: String,
    /// Group subject.
    pub title: String,
    /// Preview or member-summary line, when the caller
    /// has one; the row paints the title alone without
    /// it.
    pub preview: Option<String>,
    /// Last-activity time label, caller-formatted; empty
    /// paints nothing.
    pub time: String,
    /// Unread count; zero paints no badge.
    pub unread: u32,
    /// Mentions inside the unread; paints the mention
    /// mark beside the badge.
    pub mentions: u32,
    /// Muted: the badge rests in the faint rung and the
    /// bell-off mark stands.
    pub muted: bool,
    /// Pinned in the chat list: the pin mark stands.
    pub pinned: bool,
    /// Archived: on the home it files behind See
    /// archive, never in the active run.
    pub archived: bool,
    /// Member count when the server reported one; the
    /// joinable row's member line reads it, and never
    /// guesses a count from free text.
    pub member_count: Option<u64>,
    /// The group chat's avatar tint seed, so the disc
    /// wears the chat list tint for that group.
    pub avatar_seed: u8,
    /// Group photo once the caller fetched its bytes;
    /// `None` keeps the group glyph form, never a fake photo.
    pub photo: Option<ImageSource>,
}

impl std::fmt::Debug for GroupRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GroupRow")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("unread", &self.unread)
            .field("archived", &self.archived)
            .finish_non_exhaustive()
    }
}

/// One member of the community's parent group, caller
/// resolved from the linked-participants report.
#[derive(Clone)]
pub struct MemberRow {
    /// Stable address (JID or LID); identity comparisons
    /// fold the device and domain parts away, the egui
    /// rule.
    pub address: String,
    /// Display name, or the phone number when no name is
    /// known.
    pub label: String,
    /// Phone number for the trailing column, under the
    /// admin pill, when resolved.
    pub detail: Option<String>,
    /// Community admin: the Group admin tag stands.
    pub admin: bool,
    /// The member's own label in this community, when
    /// they set one.
    pub member_label: Option<String>,
    /// Profile photo once fetched; `None` keeps the
    /// native default form.
    pub photo: Option<ImageSource>,
}

impl std::fmt::Debug for MemberRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemberRow")
            .field("address", &self.address)
            .field("label", &self.label)
            .field("admin", &self.admin)
            .finish_non_exhaustive()
    }
}

/// One community with everything its surfaces paint.
/// The caller derives it from the participating set once
/// fetched (the server's set is the truth then), else
/// from the group chats carrying the community tag.
#[derive(Clone)]
pub struct Community {
    /// Stable community id (the parent chat id).
    pub id: String,
    /// Community name.
    pub name: String,
    /// Description, when the server reported one; blank
    /// paints nothing.
    pub description: Option<String>,
    /// The parent chat's avatar tint seed for the tile;
    /// a community with no parent chat standing keeps
    /// the name seed the caller stamps.
    pub avatar_seed: u8,
    /// Community picture once fetched; `None` keeps the
    /// rounded-square tile with the communities glyph.
    pub photo: Option<ImageSource>,
    /// The announcement group; `None` while it cannot be
    /// resolved, and the sections paint without it rather
    /// than inventing one.
    pub announcement: Option<GroupRow>,
    /// Groups the user is in, archived ones included
    /// (the home partitions them), in the caller's
    /// order.
    pub groups: Vec<GroupRow>,
    /// Groups of this community the user can still join.
    pub other_groups: Vec<GroupRow>,
    /// The parent group's members; empty in demo mode,
    /// where the section does not paint at all.
    pub members: Vec<MemberRow>,
    /// Whether my account admins this community. Gates
    /// every management control; the member list itself
    /// is visible to members, with no menus, when false.
    pub own_admin: bool,
    /// The community invite link, once fetched. The
    /// caller clears it the moment a reset dispatches,
    /// so a revoked link never stays copyable.
    pub invite_link: Option<String>,
    /// Groups that could be linked in: my admin groups
    /// carrying no community of their own.
    pub link_candidates: Vec<GroupRow>,
    /// The parent group's permission standings, once
    /// the caller observed any of them. `None` paints
    /// the settings section's unavailable line; a
    /// standing record with an unreported field checks
    /// no radio for it and never invents its switch.
    pub permissions: Option<CommunityPermissions>,
}

/// The community parent group's permission standings
/// as the settings section paints them, the group
/// settings record whole: `None` per field is
/// unreported and paints no standing choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CommunityPermissions {
    /// Approve new members.
    pub approval: Option<bool>,
    /// Only admins can send messages.
    pub announce: Option<bool>,
    /// Only admins can edit group info.
    pub locked: Option<bool>,
    /// Only admins can add members.
    pub member_add_admins_only: Option<bool>,
    /// Only admins can share the invite link.
    pub member_link_admins_only: Option<bool>,
}

impl CommunityPermissions {
    /// Whether any standing was observed at all. A
    /// record of pure unknowns is no record: the
    /// section stands down behind its unavailable
    /// line rather than offering blind writes.
    #[must_use]
    pub fn observed(&self) -> bool {
        self.approval.is_some()
            || self.announce.is_some()
            || self.locked.is_some()
            || self.member_add_admins_only.is_some()
            || self.member_link_admins_only.is_some()
    }
}

/// Which community permission a settings row writes.
/// The value riding the action is the exact choice
/// the row promised, never re-derived at write time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    /// Approve new members, on or off.
    Approval,
    /// Who can send messages, admins only or everyone.
    Announce,
    /// Who can edit group info, admins only or everyone.
    Locked,
    /// Who can add members, admins only or everyone.
    MemberAddAdminsOnly,
    /// Who can share the invite link, admins only or
    /// everyone.
    MemberLinkAdminsOnly,
}

impl std::fmt::Debug for Community {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Community")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("groups", &self.groups.len())
            .field("other_groups", &self.other_groups.len())
            .field("members", &self.members.len())
            .field("own_admin", &self.own_admin)
            .finish_non_exhaustive()
    }
}

impl Community {
    /// Every group the subtitle counts: joined plus
    /// joinable, the egui total.
    #[must_use]
    pub fn total_groups(&self) -> usize {
        self.groups.len().saturating_add(self.other_groups.len())
    }

    /// Joined groups outside the archive, in order.
    #[must_use]
    pub fn active_groups(&self) -> Vec<&GroupRow> {
        self.groups.iter().filter(|g| !g.archived).collect()
    }

    /// Joined groups filed in the archive, in order.
    #[must_use]
    pub fn archived_groups(&self) -> Vec<&GroupRow> {
        self.groups.iter().filter(|g| g.archived).collect()
    }

    /// The overview preview run: the first
    /// [`INLINE_GROUP_PREVIEW`] active groups. Archived
    /// groups never preview; they live behind See
    /// archive on the home.
    #[must_use]
    pub fn preview_groups(&self) -> Vec<&GroupRow> {
        self.active_groups().into_iter().take(INLINE_GROUP_PREVIEW).collect()
    }

    /// Whether See all stands under the preview: more
    /// active groups than the preview shows.
    #[must_use]
    pub fn has_more_groups(&self) -> bool {
        self.active_groups().len() > INLINE_GROUP_PREVIEW
    }

    /// The header subtitle, "Community, N groups".
    #[must_use]
    pub fn subtitle(&self, locale: Locale) -> String {
        if self.total_groups() == 1 {
            return s("community.subtitle_one", locale).to_owned();
        }
        sf("community.subtitle", locale, "count", &self.total_groups().to_string())
    }
}

/// What an invite link points at, once the caller
/// fetched the preview: the card the join dialog paints
/// before the join, the native order.
#[derive(Clone)]
pub struct InvitePreview {
    /// The exact link this preview answers; a preview
    /// for any other link never paints and never joins.
    pub link: String,
    /// Group or community name the link opens.
    pub title: String,
    /// Member count the server reported.
    pub member_count: u64,
    /// Description, when the server reported one.
    pub description: Option<String>,
    /// Who created it, when the server reported a
    /// creator.
    pub creator_label: Option<String>,
    /// The target's picture state whole: landed bytes
    /// paint, a fetch in flight paints the loading
    /// disc, and only a target known to have no picture
    /// keeps the native default form.
    pub photo: crate::avatar::AvatarPhotoBytes,
    /// The target's avatar tint seed, derived from its
    /// wire identity by the caller.
    pub avatar_seed: u8,
    /// The target's wire address, so a landing picture
    /// restamps this preview; never painted.
    pub target_jid: String,
    /// The target is a community rather than a plain
    /// group: the tile wears the rounded square.
    pub community: bool,
}

impl std::fmt::Debug for InvitePreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InvitePreview")
            .field("title", &self.title)
            .field("member_count", &self.member_count)
            .field("community", &self.community)
            .finish_non_exhaustive()
    }
}

/// A member operation the caller runs against the
/// backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemberOp {
    /// Make the member a community admin.
    Promote,
    /// Remove the member's admin role.
    Demote,
    /// Remove the member from the whole community
    /// (confirmed in the sheet first).
    Remove,
}

/// Which text field a focus request names. Editing is
/// the caller's text field; these rows only paint the
/// value and ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    /// Create page community name.
    CreateName,
    /// Create page community description.
    CreateDescription,
    /// Join dialog invite link.
    JoinLink,
    /// Add group section subgroup name.
    SubgroupName,
}

/// The description as collapsed: cut on a word boundary
/// at [`DESC_COLLAPSED_CHARS`] with an ellipsis. Shorter
/// descriptions stand whole. Ported from the egui
/// `collapsed_description`.
#[must_use]
pub fn collapsed_description(description: &str) -> String {
    if description.chars().count() <= DESC_COLLAPSED_CHARS {
        return description.to_owned();
    }
    let cut: String = description.chars().take(DESC_COLLAPSED_CHARS).collect();
    let trimmed = match cut.rfind(char::is_whitespace) {
        Some(at) if at > 0 => &cut[..at],
        _ => cut.trim_end(),
    };
    format!("{}…", trimmed.trim_end())
}

/// Whether a description needs the Read more toggle.
#[must_use]
pub fn description_needs_toggle(description: &str) -> bool {
    description.chars().count() > DESC_COLLAPSED_CHARS
}

/// The description as painted, with its toggle riding
/// inline at the end of the text in the accent, the
/// egui layout job: one space, then the label, and the
/// returned byte range marks exactly that label for the
/// accent run. No toggle, no range, the text stands
/// alone.
fn description_paint(
    shown: &str,
    toggle: Option<&str>,
) -> (String, Option<std::ops::Range<usize>>) {
    match toggle {
        Some(label) => {
            let start = shown.len() + 1;
            (format!("{shown} {label}"), Some(start..start + label.len()))
        }
        None => (shown.to_owned(), None),
    }
}

/// Whether two addresses name the same account: the
/// device and domain parts fold away, so `123:4@lid` and
/// `123@s.whatsapp.net` are one person, the egui
/// self-row rule.
#[must_use]
pub fn same_account(a: &str, b: &str) -> bool {
    fn local(address: &str) -> &str {
        address.split(['@', ':']).next().unwrap_or(address)
    }
    !local(a).is_empty() && local(a) == local(b)
}

/// The detail line under a community member's name: the
/// phone number, only under a resolved name and only for
/// a number-addressed participant, the egui
/// `member_detail` rule. A phone-shaped or masked label
/// is not a name, so it never gains the full number
/// beneath it, and a LID-addressed row shows no number.
#[must_use]
pub fn member_detail(address: &str, label: &str) -> Option<String> {
    let label = label.trim();
    let user = address.strip_suffix("@s.whatsapp.net")?;
    let plausible = (7..=15).contains(&user.len()) && user.bytes().all(|b| b.is_ascii_digit());
    let digits = label.chars().filter(char::is_ascii_digit).count();
    let phone_shaped = digits >= 7
        && label.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '(' | ')'));
    if label.is_empty() || label.starts_with('\u{2026}') || phone_shaped || !plausible {
        return None;
    }
    Some(format!("+{user}"))
}

/// One member row's painted lines: the name (You for the
/// self row), the member's own label beside it, and the
/// number for the trailing column. The label and the
/// number are separate facts and both paint, the egui
/// member row; neither replaces the other.
fn member_lines(
    member: &MemberRow,
    is_self: bool,
    locale: Locale,
) -> (String, Option<String>, Option<String>) {
    let name = if is_self { s("profile.you", locale).to_owned() } else { member.label.clone() };
    let clean = |text: &Option<String>| {
        text.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
    };
    (name, clean(&member.member_label), clean(&member.detail))
}

/// The member row's accessible name: everything it
/// paints, in paint order.
fn member_a11y_label(member: &MemberRow, is_self: bool, locale: Locale) -> String {
    let (name, label, detail) = member_lines(member, is_self, locale);
    let mut parts = vec![name];
    if let Some(label) = label {
        parts.push(label);
    }
    if member.admin {
        parts.push(s("profile.group_admin", locale).to_owned());
    }
    if let Some(detail) = detail {
        parts.push(detail);
    }
    parts.join(", ")
}

/// The managed group row's kebab identity. It keys off
/// the row identity, never the a11y position: archived
/// rows restart their positions at one, so a
/// position-keyed kebab collides with an active row's.
fn group_kebab_id(id: (&'static str, usize)) -> (&'static str, usize) {
    ("communities-group-kebab", id.1)
}

/// The joinable row's member line: the reported count,
/// or nothing. Never guessed from free text, and a
/// reported zero is an unresolved count, never a
/// painted "0 members" under a standing group.
#[must_use]
pub fn member_line(group: &GroupRow, locale: Locale) -> Option<String> {
    match group.member_count {
        Some(1) => Some(s("community.members_count_one", locale).to_owned()),
        Some(count) if count > 1 => {
            Some(sf("community.members_count", locale, "count", &count.to_string()))
        }
        _ => None,
    }
}

/// A home group row's second line: its preview when one
/// stands, else the reported member count. The
/// announcement row in particular never paints as a
/// bare repeat of the community name in the header
/// while its member count is known, and a blank preview
/// never blanks the line.
fn group_subtitle(group: &GroupRow, locale: Locale) -> Option<String> {
    group
        .preview
        .as_deref()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .or_else(|| member_line(group, locale))
}

// ----------------------------------------------------------------
// Pages, sheets, actions
// ----------------------------------------------------------------

/// Which page stands open in the panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Page {
    /// The Communities overview.
    #[default]
    Overview,
    /// One community's home.
    Home {
        /// The open community's id.
        community_id: String,
    },
    /// The New community page.
    Create,
}

impl Page {
    /// Header title key for pages with a plain title;
    /// the home header carries the community itself.
    #[must_use]
    pub const fn title_key(&self) -> Option<&'static str> {
        match self {
            Self::Overview => Some("communities.title"),
            Self::Create => Some("community.new"),
            Self::Home { .. } => None,
        }
    }
}

/// The dialog or menu above the panel, if any.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Sheet {
    /// Nothing above the panel.
    #[default]
    None,
    /// The Join group dialog.
    JoinLink,
    /// The mobile overview kebab menu: the create
    /// and join doors the desktop header paints as
    /// its plus and link seats.
    OverviewMenu,
    /// A managed group row's kebab menu.
    GroupMenu {
        /// The group the menu acts on.
        group_id: String,
    },
    /// A member row's kebab menu.
    MemberMenu {
        /// The member the menu acts on.
        address: String,
    },
    /// Confirm unlinking a group.
    ConfirmUnlink {
        /// The group to unlink.
        group_id: String,
        /// Its title, for the confirm title.
        name: String,
    },
    /// Confirm removing a member from the community.
    ConfirmRemoveMember {
        /// The member to remove.
        address: String,
        /// Their display name, for the confirm title.
        name: String,
    },
    /// Confirm deactivating the open community.
    ConfirmDeactivate,
    /// Confirm leaving the open community.
    ConfirmExit,
}

impl Sheet {
    /// The (title, body, confirm label) one parked
    /// confirmation paints, the egui confirm modal's
    /// community family; `None` for every sheet that is
    /// not a confirmation. `community_name` names the
    /// open community for the sheets that carry no name
    /// of their own. Leaving rides the leave-group
    /// confirmation whole, the egui rule: leaving the
    /// announcement group is leaving the community, so
    /// the title names the community, the body states
    /// the message consequence and the pill reads Exit,
    /// never the exit row's label twice over the bare
    /// name. Removing a member confirms with the plain
    /// Remove pill; the longer wording is the member
    /// menu row's, not the confirmation's.
    #[must_use]
    pub fn confirm_text(
        &self,
        locale: Locale,
        community_name: &str,
    ) -> Option<(String, Option<String>, String)> {
        match self {
            Self::ConfirmUnlink { name, .. } => Some((
                sf("community.unlink_title", locale, "name", name),
                None,
                s("community.unlink_confirm", locale).to_owned(),
            )),
            Self::ConfirmRemoveMember { name, .. } => Some((
                s("community.remove_member_title", locale)
                    .replace("{name}", name)
                    .replace("{group}", community_name),
                None,
                s("common.remove", locale).to_owned(),
            )),
            Self::ConfirmDeactivate => Some((
                sf("community.deactivate_title", locale, "name", community_name),
                Some(s("community.deactivate_body", locale).to_owned()),
                s("community.deactivate_confirm", locale).to_owned(),
            )),
            Self::ConfirmExit => Some((
                sf("profile.leave_group_title", locale, "name", community_name),
                Some(s("profile.leave_group_body", locale).to_owned()),
                s("profile.exit_confirm", locale).to_owned(),
            )),
            _ => None,
        }
    }
}

/// Everything these surfaces can ask the caller to do.
/// State mutations [`CommunitiesState::apply`] can settle
/// are reported the same way as the ones only the caller
/// can run, so render stays stateless and ownership
/// stays in one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommunitiesAction {
    /// Header back arrow (home or create page).
    Back,
    /// Open one community's home (header row or See
    /// all).
    OpenHome(String),
    /// Open a chat: the announcement group or one of the
    /// community's groups. The caller remembers the
    /// community origin so back returns here.
    OpenChat(String),
    /// Join a not-yet-joined group from the home. The
    /// row itself is the tap; there is no Join pill.
    JoinGroup(String),
    /// Retry the communities fetch (the failed view).
    RetryLoad,
    /// The empty state's examples link.
    OpenExamples,
    /// Header plus or the New community row.
    OpenCreate,
    /// Create page photo disc.
    PickCreatePhoto,
    /// Create page primary button.
    SubmitCreate,
    /// Open the Join group dialog.
    OpenJoinLink,
    /// Mobile overview header kebab: open the menu
    /// carrying the create and join doors.
    OpenOverviewMenu,
    /// Join dialog primary button: preview first, join
    /// second, the label names the step.
    SubmitJoinLink,
    /// Close whatever sheet stands (X, Escape,
    /// backdrop, Cancel).
    CloseSheet,
    /// A text field asks for focus and editing.
    FocusField(Field),
    /// Clear the join link field.
    ClearJoinLink,
    /// Description Read more / Show less.
    ToggleDescription,
    /// See archive expander.
    ToggleArchive,
    /// The pinned Add group bar.
    ToggleAddGroup,
    /// Link a group picker toggle.
    ToggleLinkPicker,
    /// Link this candidate group into the community.
    LinkGroup(String),
    /// Create subgroup button.
    SubmitSubgroup,
    /// A managed group row's kebab.
    OpenGroupMenu(String),
    /// A member row's kebab.
    OpenMemberMenu(String),
    /// Menu: unlink this group (asks first).
    AskUnlink {
        /// The group to unlink.
        group_id: String,
        /// Its title, for the confirm title.
        name: String,
    },
    /// Confirmed: unlink this group.
    UnlinkGroup(String),
    /// Menu: promote or demote this member.
    MemberOp {
        /// The member's address.
        address: String,
        /// Promote or demote.
        op: MemberOp,
    },
    /// Menu: remove this member (asks first).
    AskRemoveMember {
        /// The member's address.
        address: String,
        /// Their display name, for the confirm title.
        name: String,
    },
    /// Confirmed: remove this member.
    RemoveMember(String),
    /// Invite link: fetch and show it.
    FetchInvite,
    /// Invite link: copy the standing link.
    CopyInvite(String),
    /// Invite link: reset it, revoking the old one.
    ResetInvite,
    /// Ask to deactivate the open community.
    AskDeactivate,
    /// Confirmed: deactivate it.
    Deactivate,
    /// Ask to leave the open community.
    AskExit,
    /// Confirmed: leave it.
    ExitCommunity,
    /// A settings row's choice: write this permission
    /// to exactly this value on the parent group.
    SetPermission(Permission, bool),
}

/// Callback into the caller entity, one action per tap.
/// A plain function pointer, like `calls::CallsHandler`.
pub type CommunitiesHandler<T> = fn(&mut T, CommunitiesAction, &mut Context<T>);

// ----------------------------------------------------------------
// State
// ----------------------------------------------------------------

/// Communities state the caller entity owns: the open
/// page and sheet, the expanders, the create and join
/// drafts, and the in-flight guards. Communities, groups
/// and members stay with the caller and arrive per frame
/// in [`CommunitiesProps`], so they can be rebuilt
/// without stale copies.
#[derive(Debug, Clone, Default)]
pub struct CommunitiesState {
    /// The open page.
    pub page: Page,
    /// The dialog or menu above the panel, if any.
    pub sheet: Sheet,
    /// Home description expanded, keyed by community so
    /// opening another home starts collapsed.
    pub desc_expanded_for: Option<String>,
    /// Home archive expander open, keyed the same way.
    pub archive_open_for: Option<String>,
    /// Add group section open, keyed the same way.
    pub add_group_open_for: Option<String>,
    /// Link a group picker expanded inside Add group.
    pub link_picker_open: bool,
    /// Create page name draft, as typed.
    pub create_name: String,
    /// Create page description draft, as typed.
    pub create_description: String,
    /// A create photo stands picked (the bytes are the
    /// caller's; the disc paints the picked state).
    pub create_photo_picked: bool,
    /// Create page inline error: a locale key or a
    /// backend message, painted verbatim unless it is a
    /// key this module knows.
    pub create_error: Option<String>,
    /// A create is in flight; a second press waits.
    pub create_pending: bool,
    /// Join dialog link draft, as typed.
    pub join_link: String,
    /// The fetched invite preview, when one stands. It
    /// paints and joins only for its exact link.
    pub join_preview: Option<InvitePreview>,
    /// The link whose preview fetch is in flight.
    pub join_preview_pending: Option<String>,
    /// A join send is in flight; a second press waits.
    pub join_pending: bool,
    /// Join dialog inline error, same contract as
    /// [`Self::create_error`].
    pub join_error: Option<String>,
    /// Subgroup name draft in the Add group section.
    pub subgroup_name: String,
    /// A subgroup create is in flight.
    pub subgroup_pending: bool,
    /// Groups with a join send in flight, by id; their
    /// rows rest and answer no second tap.
    pub joining_groups: Vec<String>,
    /// The field the caller should focus, set by
    /// [`CommunitiesAction::FocusField`] and cleared by
    /// the caller once focus lands.
    pub focused: Option<Field>,
    /// Overview scroll state kept across frames for the
    /// variable height list past the virtualization line.
    pub overview_scroll: crate::r#virtual::VariableScroll,
    /// Home scroll state, the same contract.
    pub home_scroll: crate::r#virtual::VariableScroll,
    /// Standing scroll below the virtualization line,
    /// keyed by page identity so another community home
    /// opens at the top at any count.
    pub standing_scroll: crate::r#virtual::StandingScroll,
    /// Sheet scroll, keyed by the standing sheet and
    /// its subject, so a Tab landing on a sheet
    /// control reveals it and another sheet opens at
    /// the top.
    pub sheet_scroll: crate::r#virtual::StandingScroll,
}

impl CommunitiesState {
    /// The open community's id, on the home page.
    #[must_use]
    pub fn open_community_id(&self) -> Option<&str> {
        match &self.page {
            Page::Home { community_id } => Some(community_id),
            _ => None,
        }
    }

    /// Whether the home description stands expanded for
    /// this community.
    #[must_use]
    pub fn desc_expanded(&self, community_id: &str) -> bool {
        self.desc_expanded_for.as_deref() == Some(community_id)
    }

    /// Whether the archive expander stands open for this
    /// community.
    #[must_use]
    pub fn archive_open(&self, community_id: &str) -> bool {
        self.archive_open_for.as_deref() == Some(community_id)
    }

    /// Whether the Add group section stands open for
    /// this community.
    #[must_use]
    pub fn add_group_open(&self, community_id: &str) -> bool {
        self.add_group_open_for.as_deref() == Some(community_id)
    }

    /// Whether a group join is already in flight.
    #[must_use]
    pub fn is_joining(&self, group_id: &str) -> bool {
        self.joining_groups.iter().any(|id| id == group_id)
    }

    /// The create draft as it would send: trimmed name,
    /// trimmed description or none. `None` while the
    /// name is blank, the guard the page paints.
    #[must_use]
    pub fn create_draft(&self) -> Option<(String, Option<String>)> {
        let name = self.create_name.trim().to_owned();
        if name.is_empty() {
            return None;
        }
        let description = self.create_description.trim().to_owned();
        Some((name, (!description.is_empty()).then_some(description)))
    }

    /// Whether the standing preview answers the link
    /// currently typed: the dialog's primary button
    /// names the step it will take, so the two steps
    /// never hide behind one label.
    #[must_use]
    pub fn join_preview_showing(&self) -> bool {
        self.join_preview.as_ref().is_some_and(|preview| preview.link == self.join_link.trim())
    }

    /// Whether the typed link's preview fetch is in
    /// flight.
    #[must_use]
    pub fn join_preview_pending(&self) -> bool {
        self.join_preview_pending.as_deref() == Some(self.join_link.trim())
    }

    /// The join dialog primary button's label key:
    /// preview first, join second.
    #[must_use]
    pub fn join_primary_key(&self) -> &'static str {
        if self.join_preview_showing() {
            "groups.join"
        } else {
            "groups.join_preview_action"
        }
    }

    /// Whether the join dialog's primary button answers:
    /// it paints only against a live session, rests with
    /// no link typed (the subgroup form's empty-name
    /// rule), and rests while the typed link's preview
    /// check or the join send is in flight.
    #[must_use]
    pub fn join_primary_enabled(&self, live_mode: bool) -> bool {
        live_mode
            && !self.join_link.trim().is_empty()
            && !self.join_pending
            && !self.join_preview_pending()
    }

    /// The caller fetched an invite preview. Only the
    /// outstanding fetch moves the dialog, the egui
    /// claim rule: an answer for a link whose check was
    /// closed, replaced or never sent is dropped whole,
    /// so a late preview can never paint or join on a
    /// reopened dialog. A claimed answer for a link no
    /// longer typed clears the claim and stores nothing.
    pub fn note_join_preview(&mut self, preview: InvitePreview) {
        if self.join_preview_pending.as_deref() != Some(preview.link.as_str()) {
            return;
        }
        self.join_preview_pending = None;
        if preview.link == self.join_link.trim() {
            self.join_preview = Some(preview);
            self.join_error = None;
        }
    }

    /// The preview fetch failed, in user words. Only the
    /// outstanding fetch moves the dialog; its failure
    /// drops any standing preview, the egui rule, and
    /// the error paints only under the link it answers.
    pub fn note_join_preview_failed(&mut self, link: &str, message: String) {
        if self.join_preview_pending.as_deref() == Some(link) {
            self.join_preview_pending = None;
            self.join_preview = None;
            if link == self.join_link.trim() {
                self.join_error = Some(message);
            }
        }
    }

    /// The join send settled: the dialog closes and the
    /// draft clears, the egui order. The joined group
    /// arrives as a chat upsert from the caller.
    pub fn note_join_settled(&mut self) {
        if !self.join_pending {
            return;
        }
        self.join_pending = false;
        self.join_link.clear();
        self.join_preview = None;
        self.join_preview_pending = None;
        self.join_error = None;
        self.sheet = Sheet::None;
    }

    /// The join send failed; the preview stands so the
    /// user can retry the same step.
    pub fn note_join_failed(&mut self, message: String) {
        if !self.join_pending {
            return;
        }
        self.join_pending = false;
        self.join_error = Some(message);
    }

    /// The create settled: back to the overview with a
    /// clean draft.
    pub fn note_create_settled(&mut self) {
        if !self.create_pending {
            return;
        }
        self.create_pending = false;
        self.create_name.clear();
        self.create_description.clear();
        self.create_photo_picked = false;
        self.create_error = None;
        self.page = Page::Overview;
    }

    /// The create failed; the draft stands for a retry.
    pub fn note_create_failed(&mut self, message: String) {
        if !self.create_pending {
            return;
        }
        self.create_pending = false;
        self.create_error = Some(message);
    }

    /// A subgroup create settled or failed; either way
    /// the guard lifts, and success clears the draft.
    pub fn note_subgroup_settled(&mut self, success: bool) {
        self.subgroup_pending = false;
        if success {
            self.subgroup_name.clear();
        }
    }

    /// A group join from the home settled or failed;
    /// the row answers taps again.
    pub fn note_group_join_settled(&mut self, group_id: &str) {
        self.joining_groups.retain(|id| id != group_id);
    }

    /// The open community vanished under the home (live
    /// data changed): close to the overview rather than
    /// painting a ghost, the egui rule. Returns whether
    /// it closed.
    pub fn note_community_vanished(&mut self, community_id: &str) -> bool {
        if self.open_community_id() == Some(community_id) {
            self.page = Page::Overview;
            self.sheet = Sheet::None;
            true
        } else {
            false
        }
    }

    fn toggle_keyed(slot: &mut Option<String>, community_id: &str) {
        *slot = if slot.as_deref() == Some(community_id) {
            None
        } else {
            Some(community_id.to_owned())
        };
    }

    /// Settles one action. Returns `true` when this
    /// module settled it (including a guard eating the
    /// tap) and `false` when only the caller can run it;
    /// either way the caller sees every action through
    /// the handler first, so nothing is swallowed.
    pub fn apply(&mut self, action: CommunitiesAction) -> bool {
        use CommunitiesAction as A;
        match action {
            A::Back => {
                // A create in flight holds its page: the
                // egui form closes on dispatch, so no door
                // here may leave or edit the draft the
                // settlement will clear or fail in place.
                if self.create_pending && self.page == Page::Create {
                    return true;
                }
                self.page = Page::Overview;
                self.sheet = Sheet::None;
                self.create_error = None;
                true
            }
            A::OpenHome(id) => {
                self.page = Page::Home { community_id: id };
                self.sheet = Sheet::None;
                self.link_picker_open = false;
                true
            }
            A::OpenCreate => {
                self.page = Page::Create;
                self.sheet = Sheet::None;
                true
            }
            A::OpenJoinLink => {
                self.sheet = Sheet::JoinLink;
                true
            }
            A::OpenOverviewMenu => {
                self.sheet = Sheet::OverviewMenu;
                true
            }
            A::CloseSheet => {
                if self.sheet == Sheet::JoinLink && self.join_pending {
                    // A join in flight holds its dialog,
                    // the create page's pending rule: the
                    // settlement closes it or fails in
                    // place, never under a reopened draft.
                    return true;
                }
                if self.sheet == Sheet::JoinLink {
                    // Closing the join dialog drops its
                    // error, preview and outstanding check,
                    // the egui finish rule; the typed link
                    // stands for the next opening. A late
                    // preview answer then finds no claim
                    // and is dropped by `note_join_preview`.
                    self.join_error = None;
                    self.join_preview = None;
                    self.join_preview_pending = None;
                }
                self.sheet = Sheet::None;
                true
            }
            A::FocusField(field) => {
                if self.create_pending
                    && matches!(field, Field::CreateName | Field::CreateDescription)
                {
                    return true;
                }
                if self.join_pending && field == Field::JoinLink {
                    return true;
                }
                self.focused = Some(field);
                true
            }
            A::ClearJoinLink => {
                if self.join_pending {
                    return true;
                }
                self.join_link.clear();
                self.join_preview = None;
                self.join_error = None;
                true
            }
            A::ToggleDescription => {
                if let Some(id) = self.open_community_id().map(str::to_owned) {
                    Self::toggle_keyed(&mut self.desc_expanded_for, &id);
                }
                true
            }
            A::ToggleArchive => {
                if let Some(id) = self.open_community_id().map(str::to_owned) {
                    Self::toggle_keyed(&mut self.archive_open_for, &id);
                }
                true
            }
            A::ToggleAddGroup => {
                if let Some(id) = self.open_community_id().map(str::to_owned) {
                    Self::toggle_keyed(&mut self.add_group_open_for, &id);
                    if !self.add_group_open(&id) {
                        self.link_picker_open = false;
                    }
                }
                true
            }
            A::ToggleLinkPicker => {
                self.link_picker_open = !self.link_picker_open;
                true
            }
            A::OpenGroupMenu(group_id) => {
                self.sheet = Sheet::GroupMenu { group_id };
                true
            }
            A::OpenMemberMenu(address) => {
                self.sheet = Sheet::MemberMenu { address };
                true
            }
            A::AskUnlink { group_id, name } => {
                self.sheet = Sheet::ConfirmUnlink { group_id, name };
                true
            }
            A::AskRemoveMember { address, name } => {
                self.sheet = Sheet::ConfirmRemoveMember { address, name };
                true
            }
            A::AskDeactivate => {
                self.sheet = Sheet::ConfirmDeactivate;
                true
            }
            A::AskExit => {
                self.sheet = Sheet::ConfirmExit;
                true
            }
            A::SubmitCreate => {
                if self.create_pending {
                    return true;
                }
                if self.create_draft().is_none() {
                    self.create_error = Some("community.name_required".to_owned());
                    return true;
                }
                self.create_error = None;
                self.create_pending = true;
                false
            }
            A::SubmitJoinLink => {
                if self.join_pending {
                    return true;
                }
                let link = self.join_link.trim().to_owned();
                if link.is_empty() {
                    self.join_error = Some("groups.join_empty".to_owned());
                    return true;
                }
                if !self.join_preview_showing() {
                    if self.join_preview_pending.as_deref() == Some(link.as_str()) {
                        // This link's preview is already in
                        // flight: wait, never dispatch a
                        // duplicate fetch.
                        return true;
                    }
                    self.join_preview_pending = Some(link);
                    self.join_preview = None;
                    self.join_error = None;
                    return false;
                }
                self.join_pending = true;
                self.join_error = None;
                false
            }
            A::SubmitSubgroup => {
                if self.subgroup_pending {
                    return true;
                }
                if self.subgroup_name.trim().is_empty() {
                    return true;
                }
                self.subgroup_pending = true;
                false
            }
            A::JoinGroup(group_id) => {
                if self.is_joining(&group_id) {
                    return true;
                }
                self.joining_groups.push(group_id);
                false
            }
            A::LinkGroup(_) => {
                self.link_picker_open = false;
                false
            }
            A::UnlinkGroup(_)
            | A::RemoveMember(_)
            | A::MemberOp { .. }
            | A::Deactivate
            | A::ExitCommunity => {
                self.sheet = Sheet::None;
                false
            }
            A::PickCreatePhoto => self.create_pending,
            A::OpenChat(_)
            | A::SetPermission(_, _)
            | A::RetryLoad
            | A::OpenExamples
            | A::FetchInvite
            | A::CopyInvite(_)
            | A::ResetInvite => false,
        }
    }
}

// ----------------------------------------------------------------
// Props
// ----------------------------------------------------------------

/// Everything one frame of the Communities surfaces
/// paints. Every list is the caller's; an empty list
/// renders its empty state, never invented communities.
#[derive(Clone, Copy)]
pub struct CommunitiesProps<'a> {
    /// Tokens for the active scheme.
    pub theme: Theme,
    /// Interface locale.
    pub locale: Locale,
    /// Caller-owned communities state.
    pub state: &'a CommunitiesState,
    /// The communities, in the caller's order.
    pub communities: &'a [Community],
    /// Where the communities load stands.
    pub load: &'a LoadState,
    /// The account's own addresses, so the self member
    /// row reads You and carries no menu against itself.
    pub own_addresses: &'a [String],
    /// Live mode: management, invite and join-by-link
    /// can run. In the offline demo those doors paint
    /// the same and the caller refuses with the
    /// live-only notice, the egui rule.
    pub live_mode: bool,
    /// The create page's picked photo, once the caller
    /// decoded it; `None` keeps the camera disc.
    pub create_photo: Option<&'a ImageSource>,
}

impl std::fmt::Debug for CommunitiesProps<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommunitiesProps")
            .field("theme", &self.theme)
            .field("locale", &self.locale)
            .field("state", &self.state)
            .field("communities", &self.communities)
            .field("load", &self.load)
            .field("own_addresses", &self.own_addresses)
            .field("live_mode", &self.live_mode)
            .field("create_photo", &self.create_photo.map(|_| "<image>"))
            .finish()
    }
}

impl<'a> CommunitiesProps<'a> {
    /// The community behind an id, when it stands.
    #[must_use]
    pub fn community(&self, id: &str) -> Option<&'a Community> {
        self.communities.iter().find(|c| c.id == id)
    }

    /// The open community, on the home page.
    #[must_use]
    pub fn open_community(&self) -> Option<&'a Community> {
        self.state.open_community_id().and_then(|id| self.community(id))
    }

    /// Whether an address is my own account.
    #[must_use]
    pub fn is_self(&self, address: &str) -> bool {
        self.own_addresses.iter().any(|own| same_account(own, address))
    }
}


/// One keyboard focus stop on this surface: the painted
/// control's stable id, its accessible name, and the
/// action Enter and Space dispatch, the same action its
/// click fires. The shell collects these while the panel
/// paints and registers them in its focus registry in
/// painted order, the toast and nav pattern, so no
/// painted control stays pointer-only.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusStop {
    /// Stable control id, the element id it paints with,
    /// interned so a replayed stop registers by sharing
    /// its allocation instead of cloning the string
    /// into the standing collection or the registry
    /// each frame.
    pub id: std::rc::Rc<str>,
    /// Accessible name, the control's own label,
    /// interned the same way.
    pub label: std::rc::Rc<str>,
    /// The click action, dispatched whole on activation.
    pub action: CommunitiesAction,
}

thread_local! {
    static FOCUS_COLLECT: std::cell::RefCell<
        Option<(Option<String>, Vec<FocusStop>, crate::primitives::FocusIdIndex)>,
    > =
        const { std::cell::RefCell::new(None) };
}

/// Paint `render` while collecting the focus stops its
/// controls register, in painted order, with
/// `focused_stop` naming the shell's standing ring so
/// the focused control paints its ring. Outside a
/// collection registration is a no-op and no ring
/// paints, so an overlay or a screenshot paint that
/// stands outside the shell registry stays exact.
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
fn register_focus_stop(id: &str, label: &str, action: CommunitiesAction) -> bool {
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
/// interned, a replay's shape: the standing
/// collection shares the harvested allocations, so a
/// repaint clones no string however long the list
/// stands. A blank label names its id, sharing that
/// allocation, the registry rule whole.
fn register_interned_stop(
    id: std::rc::Rc<str>,
    label: std::rc::Rc<str>,
    action: CommunitiesAction,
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

/// Whether a focus collection stands open, so a
/// virtualized list harvests its rows' stops only for
/// the shell registry, never for an overlay or
/// screenshot paint that collects nothing.
fn focus_collection_active() -> bool {
    FOCUS_COLLECT.with(|slot| slot.borrow().is_some())
}

/// The shell ring the standing collection paints, for a
/// virtualized list closure to carry into its window
/// paint: the closure runs after the collection closes,
/// so it captures the ring here and reopens a ring-only
/// collection per row build (see
/// [`collect_closure_ring`]). `None` outside a
/// collection or with no ring standing.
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

/// Build one virtualized row inside a ring-only
/// collection naming the captured shell ring, so the
/// focused row paints its ring in the window paint.
/// The stops it registers drop: the standing collection
/// already harvested every row in painted order before
/// the list closure was built, off-screen rows
/// included, so Tab reaches the whole list and the
/// window build only answers the ring.
fn collect_closure_ring<R>(focused_stop: Option<&str>, build: impl FnOnce() -> R) -> R {
    collect_focus_stops(focused_stop, build).0
}

/// Build one direct child of the standing (below the
/// virtualization line) scroll body inside its own
/// collection, replay its stops into the standing
/// collection in painted order, and answer whether the
/// shell ring stands on a stop inside it, so the caller
/// reveals that child once per Tab landing. The child
/// builds once and paints its ring under the captured
/// ring exactly as a direct build does; a stop an
/// earlier child already registered keeps its first
/// place through the one registry rule. Outside a
/// collection the child builds directly and rings
/// nothing, the overlay and screenshot rule.
fn standing_child<R>(build: impl FnOnce() -> R) -> (R, bool) {
    if !focus_collection_active() {
        return (build(), false);
    }
    let focused = collecting_focused_stop();
    let (painted, stops) = collect_focus_stops(focused.as_deref(), build);
    let mut ring = false;
    for stop in stops {
        if focused.as_deref() == Some(&*stop.id) {
            ring = true;
        }
        register_interned_stop(stop.id, stop.label, stop.action);
    }
    (painted, ring)
}

/// Append one standing child, naming the first child
/// the Tab ring stands on: a later child registering
/// the same stop id keeps the first child's place,
/// the registry's first registration rule.
fn push_standing_child(
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
    child: AnyElement,
    ring: bool,
) {
    if ring && focused_child.is_none() {
        *focused_child = Some(children.len());
    }
    children.push(child);
}

/// Build one piece of a non-list standing page as a
/// direct child of the panel scroll and append it, so
/// a Tab landing on a stop inside it reveals that
/// piece below the fold, the short list rule carried
/// to the standing pages whose body stood as one
/// child with no landing to reveal.
fn push_standing_piece(
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
    build: impl FnOnce() -> AnyElement,
) {
    let (child, ring) = standing_child(build);
    push_standing_child(children, focused_child, child, ring);
}

/// [`push_standing_piece`] for a page whose body stood
/// as one inset column with a top pad and a gap
/// between its pieces: each piece carries the inset
/// and the pad or gap above it, so the pieces stand
/// direct in the panel scroll at the same offsets the
/// one column painted them, and a trailing pad the
/// column carried stands as its own spacer piece at
/// the call site.
fn push_spaced_piece(
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
    inset: f32,
    top: f32,
    gap: f32,
    build: impl FnOnce() -> AnyElement,
) {
    let first = children.is_empty();
    push_standing_piece(children, focused_child, move || {
        div().px(px(inset)).pt(px(if first { top } else { gap })).child(build()).into_any_element()
    });
}

/// One non-list standing page's pieces in the render
/// dispatch shape: the pieces and the piece the Tab
/// ring stands on, never virtualized, so the panel
/// scroll reveals the landing piece.
fn standing_page(page: (Vec<AnyElement>, Option<usize>)) -> (Vec<AnyElement>, Option<usize>, bool) {
    (page.0, page.1, false)
}

thread_local! {
    static SHEET_FOCUS_STOPS: std::cell::RefCell<Vec<FocusStop>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Park the sheet stops the last panel render painted,
/// apart from the panel stops the standing collection
/// gathered, so the shell can trap Tab on the sheet
/// standing over its panel the way the channels sheet
/// traps over every destination. A render painting no
/// sheet parks none, so no stale stop stands for a
/// sheet already gone.
fn store_sheet_focus_stops(stops: Vec<FocusStop>) {
    SHEET_FOCUS_STOPS.with(|slot| *slot.borrow_mut() = stops);
}

/// Take the sheet stops the last panel render parked,
/// draining them so a later frame that paints no sheet
/// reads none instead of the last sheet's rows.
pub fn take_sheet_focus_stops() -> Vec<FocusStop> {
    SHEET_FOCUS_STOPS.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

/// One group row as the harvest cache keys read it:
/// every field a group stop or its row builder reads,
/// the photo alone left out because it paints the tile
/// and never names or gates a stop. Standing whole, the
/// key over-reads on purpose: a preview or time change
/// rebuilds the harvest once rather than risking a stop
/// the key forgot.
struct GroupHarvestKey {
    id: String,
    title: String,
    preview: Option<String>,
    time: String,
    unread: u32,
    mentions: u32,
    muted: bool,
    pinned: bool,
    archived: bool,
    member_count: Option<u64>,
    avatar_seed: u8,
}

fn group_harvest_key(group: &GroupRow) -> GroupHarvestKey {
    GroupHarvestKey {
        id: group.id.clone(),
        title: group.title.clone(),
        preview: group.preview.clone(),
        time: group.time.clone(),
        unread: group.unread,
        mentions: group.mentions,
        muted: group.muted,
        pinned: group.pinned,
        archived: group.archived,
        member_count: group.member_count,
        avatar_seed: group.avatar_seed,
    }
}

fn group_harvest_matches(key: &GroupHarvestKey, group: &GroupRow) -> bool {
    // Cheap legs first: the scalar legs and the string
    // lengths answer before any string content
    // compares, so a moved count misses without walking
    // a title. The string pass then compares whole,
    // never hashed.
    key.unread == group.unread
        && key.mentions == group.mentions
        && key.muted == group.muted
        && key.pinned == group.pinned
        && key.archived == group.archived
        && key.member_count == group.member_count
        && key.avatar_seed == group.avatar_seed
        && key.id.len() == group.id.len()
        && key.title.len() == group.title.len()
        && key.preview.as_ref().map(String::len) == group.preview.as_ref().map(String::len)
        && key.time.len() == group.time.len()
        && key.id == group.id
        && key.title == group.title
        && key.preview == group.preview
        && key.time == group.time
}

/// One member row as the home harvest key reads it, the
/// photo left out on the group key's rule.
struct MemberHarvestKey {
    address: String,
    label: String,
    detail: Option<String>,
    admin: bool,
    member_label: Option<String>,
}

fn member_harvest_key(member: &MemberRow) -> MemberHarvestKey {
    MemberHarvestKey {
        address: member.address.clone(),
        label: member.label.clone(),
        detail: member.detail.clone(),
        admin: member.admin,
        member_label: member.member_label.clone(),
    }
}

fn member_harvest_matches(key: &MemberHarvestKey, member: &MemberRow) -> bool {
    // The group rule: cheap legs and string lengths
    // first, string content whole after.
    key.admin == member.admin
        && key.address.len() == member.address.len()
        && key.label.len() == member.label.len()
        && key.detail.as_ref().map(String::len) == member.detail.as_ref().map(String::len)
        && key.member_label.as_ref().map(String::len)
            == member.member_label.as_ref().map(String::len)
        && key.address == member.address
        && key.label == member.label
        && key.detail == member.detail
        && key.member_label == member.member_label
}

/// The overview harvest cache key: every input an
/// overview block's stops read, in painted order. The
/// header stop reads its index (the order here), the
/// community name and id; each child row reads its
/// group whole and the locale; See all reads the locale,
/// the id, and whether more groups stand. Theme and
/// photos paint only. The key stands whole and compares
/// whole, never hashed, so a hit replays exactly the
/// stops the standing blocks would register.
struct OverviewHarvestKey {
    locale: Locale,
    blocks: Vec<OverviewBlockKey>,
}

struct OverviewBlockKey {
    id: String,
    name: String,
    announcement: Option<GroupHarvestKey>,
    preview: Vec<GroupHarvestKey>,
    has_more: bool,
}

thread_local! {
    /// The last overview harvest: one list's key, the
    /// snapshot allocation the key was read from, and
    /// its stops, so a frame that repaints the standing
    /// overview (scroll, hover, ring move) replays the
    /// stops instead of building every block element
    /// again. The snapshot identity is the cheap leg:
    /// the snapshot cache already walked its superset
    /// key against the standing blocks this frame, so
    /// the same allocation under the same locale proves
    /// every harvest leg stands and the key walk below
    /// never runs. Holding the allocation keeps its
    /// address from standing for another list. One
    /// entry bounds it; another list evicts and
    /// rebuilds once.
    static OVERVIEW_HARVEST: std::cell::RefCell<
        Option<(
            OverviewHarvestKey,
            std::rc::Rc<[Community]>,
            std::rc::Rc<[(FocusStop, usize)]>,
        )>,
    > = const { std::cell::RefCell::new(None) };

    /// The last home harvest, the overview cache's twin
    /// for the flattened home items, identity leg and
    /// all.
    static HOME_HARVEST: std::cell::RefCell<
        Option<(
            HomeHarvestKey,
            std::rc::Rc<[HomeItem]>,
            std::rc::Rc<[(FocusStop, usize)]>,
        )>,
    > = const { std::cell::RefCell::new(None) };
}

fn overview_harvest_key(locale: Locale, communities: &[Community]) -> OverviewHarvestKey {
    OverviewHarvestKey {
        locale,
        blocks: communities
            .iter()
            .map(|community| OverviewBlockKey {
                id: community.id.clone(),
                name: community.name.clone(),
                announcement: community.announcement.as_ref().map(group_harvest_key),
                preview: community
                    .preview_groups()
                    .iter()
                    .map(|group| group_harvest_key(group))
                    .collect(),
                has_more: community.has_more_groups(),
            })
            .collect(),
    }
}

fn overview_harvest_matches(
    key: &OverviewHarvestKey,
    locale: Locale,
    communities: &[Community],
) -> bool {
    // Cheap legs first, whole list: locale, block
    // count, and per block the See all gate, the
    // announcement shape, the preview count and the
    // string lengths answer before any string content
    // compares. The active run is counted and walked
    // in place, so the fallback walk allocates no
    // preview vector. The string pass then compares
    // whole, never hashed.
    key.locale == locale
        && key.blocks.len() == communities.len()
        && key.blocks.iter().zip(communities.iter()).all(|(cached, community)| {
            let active = community.groups.iter().filter(|group| !group.archived);
            cached.has_more
                == (active.clone().take(INLINE_GROUP_PREVIEW + 1).count()
                    > INLINE_GROUP_PREVIEW)
                && cached.announcement.is_some() == community.announcement.is_some()
                && cached.preview.len()
                    == active.clone().take(INLINE_GROUP_PREVIEW).count()
                && cached.id.len() == community.id.len()
                && cached.name.len() == community.name.len()
        })
        && key.blocks.iter().zip(communities.iter()).all(|(cached, community)| {
            if cached.id != community.id || cached.name != community.name {
                return false;
            }
            let announcement = match (&cached.announcement, &community.announcement) {
                (None, None) => true,
                (Some(cached), Some(group)) => group_harvest_matches(cached, group),
                _ => false,
            };
            announcement
                && cached
                    .preview
                    .iter()
                    .zip(
                        community
                            .groups
                            .iter()
                            .filter(|group| !group.archived)
                            .take(INLINE_GROUP_PREVIEW),
                    )
                    .all(|(cached, group)| group_harvest_matches(cached, group))
        })
}

/// Harvest the overview snapshot's stops into the
/// standing collection, building each block through
/// `build` only when the cache key moved. The snapshot
/// identity and locale answer first; a fresh snapshot
/// allocation (a photo seat moved) still replays when
/// the whole key stands, and its identity then stands
/// for the next frame. A miss harvests inside a nested
/// collection and replays, so the standing collection
/// sees the same sequence either way: the replay
/// registers through the one registry rule, and a stop
/// the chrome already registered keeps its first place
/// exactly as a direct harvest would leave it. Each
/// stop carries its block index, so the caller reveals
/// the block a Tab landing rings however far
/// off-screen it stands.
fn harvest_overview_stops(
    locale: Locale,
    snapshot: &std::rc::Rc<[Community]>,
    build: impl FnMut(usize),
) -> std::rc::Rc<[(FocusStop, usize)]> {
    let cached = OVERVIEW_HARVEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        match &mut *slot {
            Some((key, standing, stops))
                if key.locale == locale && std::rc::Rc::ptr_eq(standing, snapshot) =>
            {
                Some(stops.clone())
            }
            Some((key, standing, stops))
                if overview_harvest_matches(key, locale, snapshot) =>
            {
                *standing = snapshot.clone();
                Some(stops.clone())
            }
            _ => None,
        }
    });
    let stops = match cached {
        Some(stops) => stops,
        None => {
            let mut build = build;
            let mut harvested = Vec::new();
            for index in 0..snapshot.len() {
                let (_, block_stops) = collect_focus_stops(None, || build(index));
                harvested.extend(block_stops.into_iter().map(|stop| (stop, index)));
            }
            let stops: std::rc::Rc<[(FocusStop, usize)]> = harvested.into();
            OVERVIEW_HARVEST.with(|slot| {
                *slot.borrow_mut() =
                    Some((overview_harvest_key(locale, snapshot), snapshot.clone(), stops.clone()));
            });
            stops
        }
    };
    for (stop, _) in stops.iter() {
        register_interned_stop(stop.id.clone(), stop.label.clone(), stop.action.clone());
    }
    stops
}

/// One flattened home item as the harvest cache key
/// reads it: the item whole, photos aside, because the
/// home builder reads the theme, the locale and the
/// item alone, and the theme never names or gates a
/// stop. Standing whole, the key over-reads on purpose:
/// a caption or description change rebuilds the harvest
/// once rather than risking a stop the key forgot. The
/// key compares whole, never hashed, so a hit replays
/// exactly the stops the standing items would register.
enum HomeHarvestItem {
    Description {
        shown: String,
        expanded: bool,
        needs_toggle: bool,
    },
    Section(String),
    Caption(String),
    Group {
        id: (&'static str, usize),
        group: GroupHarvestKey,
        announcement: bool,
        subtitle: Option<String>,
        trailing: GroupTrailing,
        action: CommunitiesAction,
        position: usize,
        total: usize,
    },
    ArchiveToggle {
        open: bool,
    },
    GroupsEmpty(LoadState),
    Member {
        member: MemberHarvestKey,
        own_admin: bool,
        is_self: bool,
        position: usize,
        total: usize,
    },
    AndMore(String),
    Exit,
    Invite {
        link: Option<String>,
    },
    Settings {
        permissions: Option<CommunityPermissions>,
    },
    ManageHead,
    NoCandidates,
    SubgroupForm {
        name: String,
        pending: bool,
        focused: Option<Field>,
    },
    Danger,
}

struct HomeHarvestKey {
    locale: Locale,
    items: Vec<HomeHarvestItem>,
}

fn home_harvest_key(locale: Locale, items: &[HomeItem]) -> HomeHarvestKey {
    HomeHarvestKey {
        locale,
        items: items
            .iter()
            .map(|item| match item {
                HomeItem::Description { shown, expanded, needs_toggle } => {
                    HomeHarvestItem::Description {
                        shown: shown.clone(),
                        expanded: *expanded,
                        needs_toggle: *needs_toggle,
                    }
                }
                HomeItem::Section(text) => HomeHarvestItem::Section(text.clone()),
                HomeItem::Caption(text) => HomeHarvestItem::Caption(text.clone()),
                HomeItem::Group {
                    id,
                    group,
                    announcement,
                    subtitle,
                    trailing,
                    action,
                    position,
                    total,
                } => HomeHarvestItem::Group {
                    id: *id,
                    group: group_harvest_key(group),
                    announcement: *announcement,
                    subtitle: subtitle.clone(),
                    trailing: *trailing,
                    action: action.clone(),
                    position: *position,
                    total: *total,
                },
                HomeItem::ArchiveToggle { open } => HomeHarvestItem::ArchiveToggle { open: *open },
                HomeItem::GroupsEmpty(load) => HomeHarvestItem::GroupsEmpty(load.clone()),
                HomeItem::Member { member, own_admin, is_self, position, total } => {
                    HomeHarvestItem::Member {
                        member: member_harvest_key(member),
                        own_admin: *own_admin,
                        is_self: *is_self,
                        position: *position,
                        total: *total,
                    }
                }
                HomeItem::AndMore(text) => HomeHarvestItem::AndMore(text.clone()),
                HomeItem::Exit => HomeHarvestItem::Exit,
                HomeItem::Invite { link } => HomeHarvestItem::Invite { link: link.clone() },
                HomeItem::Settings { permissions } => {
                    HomeHarvestItem::Settings { permissions: *permissions }
                }
                HomeItem::ManageHead => HomeHarvestItem::ManageHead,
                HomeItem::NoCandidates => HomeHarvestItem::NoCandidates,
                HomeItem::SubgroupForm { name, pending, focused } => {
                    HomeHarvestItem::SubgroupForm {
                        name: name.clone(),
                        pending: *pending,
                        focused: *focused,
                    }
                }
                HomeItem::Danger => HomeHarvestItem::Danger,
            })
            .collect(),
    }
}

fn home_harvest_matches(key: &HomeHarvestKey, locale: Locale, items: &[HomeItem]) -> bool {
    key.locale == locale
        && key.items.len() == items.len()
        && key.items.iter().zip(items.iter()).all(|(cached, item)| match (cached, item) {
            (
                HomeHarvestItem::Description { shown, expanded, needs_toggle },
                HomeItem::Description {
                    shown: standing,
                    expanded: standing_expanded,
                    needs_toggle: standing_toggle,
                },
            ) => {
                shown == standing
                    && expanded == standing_expanded
                    && needs_toggle == standing_toggle
            }
            (HomeHarvestItem::Section(text), HomeItem::Section(standing)) => text == standing,
            (HomeHarvestItem::Caption(text), HomeItem::Caption(standing)) => text == standing,
            (
                HomeHarvestItem::Group {
                    id,
                    group,
                    announcement,
                    subtitle,
                    trailing,
                    action,
                    position,
                    total,
                },
                HomeItem::Group {
                    id: standing_id,
                    group: standing_group,
                    announcement: standing_announcement,
                    subtitle: standing_subtitle,
                    trailing: standing_trailing,
                    action: standing_action,
                    position: standing_position,
                    total: standing_total,
                },
            ) => {
                id == standing_id
                    && group_harvest_matches(group, standing_group)
                    && announcement == standing_announcement
                    && subtitle == standing_subtitle
                    && trailing == standing_trailing
                    && action == standing_action
                    && position == standing_position
                    && total == standing_total
            }
            (
                HomeHarvestItem::ArchiveToggle { open },
                HomeItem::ArchiveToggle { open: standing },
            ) => open == standing,
            (HomeHarvestItem::GroupsEmpty(load), HomeItem::GroupsEmpty(standing)) => {
                load == standing
            }
            (
                HomeHarvestItem::Member { member, own_admin, is_self, position, total },
                HomeItem::Member {
                    member: standing_member,
                    own_admin: standing_admin,
                    is_self: standing_self,
                    position: standing_position,
                    total: standing_total,
                },
            ) => {
                member_harvest_matches(member, standing_member)
                    && own_admin == standing_admin
                    && is_self == standing_self
                    && position == standing_position
                    && total == standing_total
            }
            (HomeHarvestItem::AndMore(text), HomeItem::AndMore(standing)) => text == standing,
            (HomeHarvestItem::Exit, HomeItem::Exit) => true,
            (HomeHarvestItem::Invite { link }, HomeItem::Invite { link: standing }) => {
                link == standing
            }
            (
                HomeHarvestItem::Settings { permissions },
                HomeItem::Settings { permissions: standing },
            ) => permissions == standing,
            (HomeHarvestItem::ManageHead, HomeItem::ManageHead) => true,
            (HomeHarvestItem::NoCandidates, HomeItem::NoCandidates) => true,
            (
                HomeHarvestItem::SubgroupForm { name, pending, focused },
                HomeItem::SubgroupForm {
                    name: standing_name,
                    pending: standing_pending,
                    focused: standing_focused,
                },
            ) => {
                name == standing_name && pending == standing_pending && focused == standing_focused
            }
            (HomeHarvestItem::Danger, HomeItem::Danger) => true,
            _ => false,
        })
}

/// Harvest the home items' stops into the standing
/// collection, building each item through `build` only
/// when the cache key moved, the overview harvest's
/// rule whole, identity leg and item index tagging
/// included.
fn harvest_home_stops(
    locale: Locale,
    items: &std::rc::Rc<[HomeItem]>,
    build: impl FnMut(usize),
) -> std::rc::Rc<[(FocusStop, usize)]> {
    let cached = HOME_HARVEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        match &mut *slot {
            Some((key, standing, stops))
                if key.locale == locale && std::rc::Rc::ptr_eq(standing, items) =>
            {
                Some(stops.clone())
            }
            Some((key, standing, stops)) if home_harvest_matches(key, locale, items) => {
                *standing = items.clone();
                Some(stops.clone())
            }
            _ => None,
        }
    });
    let stops = match cached {
        Some(stops) => stops,
        None => {
            let mut build = build;
            let mut harvested = Vec::new();
            for index in 0..items.len() {
                let (_, item_stops) = collect_focus_stops(None, || build(index));
                harvested.extend(item_stops.into_iter().map(|stop| (stop, index)));
            }
            let stops: std::rc::Rc<[(FocusStop, usize)]> = harvested.into();
            HOME_HARVEST.with(|slot| {
                *slot.borrow_mut() =
                    Some((home_harvest_key(locale, items), items.clone(), stops.clone()));
            });
            stops
        }
    };
    for (stop, _) in stops.iter() {
        register_interned_stop(stop.id.clone(), stop.label.clone(), stop.action.clone());
    }
    stops
}

/// Whether two photo seats hold the one picture: the
/// same delivered image allocation, or no picture on
/// either side. A fresh allocation rebuilds rather than
/// risking a stale tile, and a seat form this rule does
/// not name never matches, so it rebuilds too.
fn photo_same(a: &Option<ImageSource>, b: &Option<ImageSource>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(ImageSource::Image(x)), Some(ImageSource::Image(y))) => std::sync::Arc::ptr_eq(x, y),
        _ => false,
    }
}

/// One group row as the snapshot caches read it: the
/// harvest key whole, plus the photo seat the harvest
/// leaves out because no stop reads it and the window
/// row paints it.
struct GroupSnapshotKey {
    harvest: GroupHarvestKey,
    photo: Option<ImageSource>,
}

fn group_snapshot_key(group: &GroupRow) -> GroupSnapshotKey {
    GroupSnapshotKey { harvest: group_harvest_key(group), photo: group.photo.clone() }
}

fn group_snapshot_matches(key: &GroupSnapshotKey, group: &GroupRow) -> bool {
    // The photo identity is the cheapest leg: a moved
    // seat misses before the harvest legs walk at all.
    photo_same(&key.photo, &group.photo) && group_harvest_matches(&key.harvest, group)
}

/// One member row as the home items cache reads it:
/// the harvest key whole, plus the photo seat.
struct MemberSnapshotKey {
    harvest: MemberHarvestKey,
    photo: Option<ImageSource>,
}

fn member_snapshot_key(member: &MemberRow) -> MemberSnapshotKey {
    MemberSnapshotKey { harvest: member_harvest_key(member), photo: member.photo.clone() }
}

fn member_snapshot_matches(key: &MemberSnapshotKey, member: &MemberRow) -> bool {
    // The group rule: photo identity before the walk.
    photo_same(&key.photo, &member.photo) && member_harvest_matches(&key.harvest, member)
}

/// The overview snapshot cache key: every input an
/// overview block paints, in painted order, the harvest
/// key's legs plus the photo seats. The key stands
/// whole and compares whole, never hashed, so a hit
/// reuses exactly the snapshot the standing blocks
/// would clone. Legs the overview never paints
/// (description, members, invite, permissions) never
/// invalidate.
struct OverviewSnapshotKey {
    blocks: Vec<OverviewSnapshotBlock>,
}

struct OverviewSnapshotBlock {
    id: String,
    name: String,
    avatar_seed: u8,
    photo: Option<ImageSource>,
    announcement: Option<GroupSnapshotKey>,
    preview: Vec<GroupSnapshotKey>,
    has_more: bool,
}

thread_local! {
    /// The last overview snapshot: one list's key and
    /// its slim blocks, so a frame that repaints the
    /// standing overview (scroll, hover, ring move)
    /// hands the window closure the standing snapshot
    /// instead of cloning every block again. One entry
    /// bounds it; another list evicts and rebuilds
    /// once.
    static OVERVIEW_SNAPSHOT: std::cell::RefCell<
        Option<(OverviewSnapshotKey, std::rc::Rc<[Community]>)>,
    > = const { std::cell::RefCell::new(None) };

    /// The last flattened home: one home's key and its
    /// items, the overview snapshot's twin for the
    /// flattening that stands in front of the home
    /// harvest.
    static HOME_ITEMS: std::cell::RefCell<
        Option<(HomeItemsKey, std::rc::Rc<[HomeItem]>)>,
    > = const { std::cell::RefCell::new(None) };
}

fn overview_snapshot_key(communities: &[Community]) -> OverviewSnapshotKey {
    OverviewSnapshotKey {
        blocks: communities
            .iter()
            .map(|community| OverviewSnapshotBlock {
                id: community.id.clone(),
                name: community.name.clone(),
                avatar_seed: community.avatar_seed,
                photo: community.photo.clone(),
                announcement: community.announcement.as_ref().map(group_snapshot_key),
                preview: community
                    .groups
                    .iter()
                    .filter(|group| !group.archived)
                    .take(INLINE_GROUP_PREVIEW)
                    .map(group_snapshot_key)
                    .collect(),
                has_more: community
                    .groups
                    .iter()
                    .filter(|group| !group.archived)
                    .take(INLINE_GROUP_PREVIEW + 1)
                    .count()
                    > INLINE_GROUP_PREVIEW,
            })
            .collect(),
    }
}

fn overview_snapshot_matches(key: &OverviewSnapshotKey, communities: &[Community]) -> bool {
    // Cheap legs first, whole list: per block the See
    // all gate, the announcement shape, the preview
    // count, the string lengths and the photo identity
    // answer before any string content compares. The
    // active run is counted and walked in place, so
    // the walk allocates no preview vector, the
    // harvest fallback rule carried to the snapshot in
    // front of it. The string pass then compares
    // whole, never hashed.
    key.blocks.len() == communities.len()
        && key.blocks.iter().zip(communities.iter()).all(|(cached, community)| {
            let active = community.groups.iter().filter(|group| !group.archived);
            cached.has_more
                == (active.clone().take(INLINE_GROUP_PREVIEW + 1).count()
                    > INLINE_GROUP_PREVIEW)
                && cached.announcement.is_some() == community.announcement.is_some()
                && cached.preview.len()
                    == active.clone().take(INLINE_GROUP_PREVIEW).count()
                && cached.id.len() == community.id.len()
                && cached.name.len() == community.name.len()
                && cached.avatar_seed == community.avatar_seed
                && photo_same(&cached.photo, &community.photo)
        })
        && key.blocks.iter().zip(communities.iter()).all(|(cached, community)| {
            if cached.id != community.id || cached.name != community.name {
                return false;
            }
            let announcement = match (&cached.announcement, &community.announcement) {
                (None, None) => true,
                (Some(cached), Some(group)) => group_snapshot_matches(cached, group),
                _ => false,
            };
            announcement
                && cached
                    .preview
                    .iter()
                    .zip(
                        community
                            .groups
                            .iter()
                            .filter(|group| !group.archived)
                            .take(INLINE_GROUP_PREVIEW),
                    )
                    .all(|(cached, group)| group_snapshot_matches(cached, group))
        })
}

/// The overview blocks owned for the window closure,
/// cloned through `build` only when the snapshot key
/// moved, the harvest cache's rule carried to the
/// snapshot that stands in front of it.
fn overview_snapshot_cached(
    communities: &[Community],
    build: impl FnOnce() -> Vec<Community>,
) -> std::rc::Rc<[Community]> {
    let cached = OVERVIEW_SNAPSHOT.with(|slot| {
        let slot = slot.borrow();
        match &*slot {
            Some((key, snapshot)) if overview_snapshot_matches(key, communities) => {
                Some(snapshot.clone())
            }
            _ => None,
        }
    });
    match cached {
        Some(snapshot) => snapshot,
        None => {
            let snapshot: std::rc::Rc<[Community]> = build().into();
            OVERVIEW_SNAPSHOT.with(|slot| {
                *slot.borrow_mut() =
                    Some((overview_snapshot_key(communities), snapshot.clone()));
            });
            snapshot
        }
    }
}

/// The home items cache key: every input the flattening
/// reads, whole. The community legs stand whole (group
/// and member rows with their photo seats), the section
/// words under the locale, the empty-groups row under
/// the load, the expanders and the subgroup form under
/// their state legs, the joinable rows under their
/// joining flags in painted order, and the self member
/// row under the own addresses. The key stands whole
/// and compares whole, never hashed, so a hit reuses
/// exactly the items the standing home would flatten.
struct HomeItemsKey {
    locale: Locale,
    load: LoadState,
    id: String,
    description: Option<String>,
    own_admin: bool,
    announcement: Option<GroupSnapshotKey>,
    groups: Vec<GroupSnapshotKey>,
    other_groups: Vec<GroupSnapshotKey>,
    members: Vec<MemberSnapshotKey>,
    invite_link: Option<String>,
    permissions: Option<CommunityPermissions>,
    link_candidates: Vec<GroupSnapshotKey>,
    desc_expanded: bool,
    archive_open: bool,
    add_group_open: bool,
    link_picker_open: bool,
    subgroup_name: String,
    subgroup_pending: bool,
    focused: Option<Field>,
    joining: Vec<bool>,
    own_addresses: Vec<String>,
}

fn home_items_key(props: &CommunitiesProps<'_>, community: &Community) -> HomeItemsKey {
    let state = props.state;
    HomeItemsKey {
        locale: props.locale,
        load: props.load.clone(),
        id: community.id.clone(),
        description: community.description.clone(),
        own_admin: community.own_admin,
        announcement: community.announcement.as_ref().map(group_snapshot_key),
        groups: community.groups.iter().map(group_snapshot_key).collect(),
        other_groups: community.other_groups.iter().map(group_snapshot_key).collect(),
        members: community.members.iter().map(member_snapshot_key).collect(),
        invite_link: community.invite_link.clone(),
        permissions: community.permissions,
        link_candidates: community.link_candidates.iter().map(group_snapshot_key).collect(),
        desc_expanded: state.desc_expanded(&community.id),
        archive_open: state.archive_open(&community.id),
        add_group_open: state.add_group_open(&community.id),
        link_picker_open: state.link_picker_open,
        subgroup_name: state.subgroup_name.clone(),
        subgroup_pending: state.subgroup_pending,
        focused: state.focused,
        joining: community.other_groups.iter().map(|group| state.is_joining(&group.id)).collect(),
        own_addresses: props.own_addresses.to_vec(),
    }
}

fn group_snapshot_list_matches(keys: &[GroupSnapshotKey], groups: &[GroupRow]) -> bool {
    keys.len() == groups.len()
        && keys.iter().zip(groups.iter()).all(|(key, group)| group_snapshot_matches(key, group))
}

fn home_items_matches(
    key: &HomeItemsKey,
    props: &CommunitiesProps<'_>,
    community: &Community,
) -> bool {
    let state = props.state;
    // Cheap legs first, whole home: locale, the load
    // shape and its message length, the state and
    // scalar legs, every list length, the announcement
    // shape and the string lengths answer before any
    // group, member or string content walks, so an
    // expander flip or a moved count misses without
    // walking a roster. The content pass then compares
    // whole, never hashed, the harvest walk rule
    // carried to the flattening in front of it.
    key.locale == props.locale
        && match (&key.load, props.load) {
            (LoadState::Ready, LoadState::Ready) => true,
            (LoadState::Loading, LoadState::Loading) => true,
            (LoadState::Failed(cached), LoadState::Failed(standing)) => {
                cached.len() == standing.len()
            }
            _ => false,
        }
        && key.own_admin == community.own_admin
        && key.permissions == community.permissions
        && key.desc_expanded == state.desc_expanded(&community.id)
        && key.archive_open == state.archive_open(&community.id)
        && key.add_group_open == state.add_group_open(&community.id)
        && key.link_picker_open == state.link_picker_open
        && key.subgroup_pending == state.subgroup_pending
        && key.focused == state.focused
        && key.announcement.is_some() == community.announcement.is_some()
        && key.groups.len() == community.groups.len()
        && key.other_groups.len() == community.other_groups.len()
        && key.members.len() == community.members.len()
        && key.link_candidates.len() == community.link_candidates.len()
        && key.joining.len() == community.other_groups.len()
        && key.own_addresses.len() == props.own_addresses.len()
        && key.id.len() == community.id.len()
        && key.description.as_ref().map(String::len)
            == community.description.as_ref().map(String::len)
        && key.invite_link.as_ref().map(String::len)
            == community.invite_link.as_ref().map(String::len)
        && key.subgroup_name.len() == state.subgroup_name.len()
        && key
            .own_addresses
            .iter()
            .zip(props.own_addresses.iter())
            .all(|(cached, standing)| cached.len() == standing.len())
        && key.load == *props.load
        && key.id == community.id
        && key.description == community.description
        && match (&key.announcement, &community.announcement) {
            (None, None) => true,
            (Some(cached), Some(group)) => group_snapshot_matches(cached, group),
            _ => false,
        }
        && group_snapshot_list_matches(&key.groups, &community.groups)
        && group_snapshot_list_matches(&key.other_groups, &community.other_groups)
        && key
            .members
            .iter()
            .zip(community.members.iter())
            .all(|(cached, member)| member_snapshot_matches(cached, member))
        && key.invite_link == community.invite_link
        && group_snapshot_list_matches(&key.link_candidates, &community.link_candidates)
        && key.subgroup_name == state.subgroup_name
        && key
            .joining
            .iter()
            .zip(community.other_groups.iter())
            .all(|(joining, group)| *joining == state.is_joining(&group.id))
        && key.own_addresses.as_slice() == props.own_addresses
}

/// The flattened home items owned for the window
/// closure, built through `build` only when the items
/// key moved, the overview snapshot's rule whole.
fn home_items_cached(
    props: &CommunitiesProps<'_>,
    community: &Community,
    build: impl FnOnce() -> Vec<HomeItem>,
) -> std::rc::Rc<[HomeItem]> {
    let cached = HOME_ITEMS.with(|slot| {
        let slot = slot.borrow();
        match &*slot {
            Some((key, items)) if home_items_matches(key, props, community) => Some(items.clone()),
            _ => None,
        }
    });
    match cached {
        Some(items) => items,
        None => {
            let items: std::rc::Rc<[HomeItem]> = build().into();
            HOME_ITEMS.with(|slot| {
                *slot.borrow_mut() =
                    Some((home_items_key(props, community), items.clone()));
            });
            items
        }
    }
}

// ----------------------------------------------------------------
// Render helpers
// ----------------------------------------------------------------

/// A round icon control: 40pt hit target, hover wash,
/// one action, an a11y button node naming the action.
#[allow(clippy::too_many_arguments)]
fn icon_button<T: 'static>(
    theme: Theme,
    id: impl Into<String>,
    icon: Icon,
    label: String,
    color: Color,
    action: CommunitiesAction,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Stateful<Div> {
    let id = id.into();
    let focused = register_focus_stop(&id, &label, action.clone());
    let node = a11y::button(label);
    let button = div()
        .id(id)
        .size(px(40.0))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .when(focused, |button| button.border_2().border_color(theme.colors.focus_ring.gpui()))
        .child(icons::element(icon, icons::SIZE_MENU, color, false))
        .on_click(crate::r#virtual::dispatch(weak, on_action, action, true));
    node.apply(button)
}

/// A pill action button; disabled rests in the search
/// rung and answers no click, so a blocked submit looks
/// blocked.
#[allow(clippy::too_many_arguments)]
fn pill_button<T: 'static>(
    theme: Theme,
    id: &'static str,
    label: String,
    enabled: bool,
    primary: bool,
    danger: bool,
    action: CommunitiesAction,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Stateful<Div> {
    let colors = theme.colors;
    let focused = enabled && register_focus_stop(id, &label, action.clone());
    let node = a11y::button(label.clone()).with_disabled(!enabled);
    let button = div()
        .id(id)
        .min_h(px(40.0))
        .px(px(theme.spacing.s5))
        .py(px(theme.spacing.s2_5))
        .rounded(px(theme.radius.button_medium))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s2))
        .when(focused, |button| button.border_2().border_color(colors.focus_ring.gpui()))
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::MEDIUM)
        .child(div().min_w(px(0.0)).overflow_hidden().truncate().whitespace_nowrap().child(label));
    let button = if !enabled {
        button.bg(colors.bg_search.gpui()).text_color(colors.text_faint.gpui())
    } else if primary && danger {
        button
            .bg(colors.danger.gpui())
            .text_color(colors.on_danger.gpui())
            .cursor_pointer()
            .on_click(crate::r#virtual::dispatch(weak, on_action, action.clone(), false))
    } else if primary {
        button
            .bg(colors.accent.gpui())
            .text_color(colors.on_accent.gpui())
            .cursor_pointer()
            .on_click(crate::r#virtual::dispatch(weak, on_action, action.clone(), false))
    } else {
        button
            .text_color(if danger { colors.danger } else { colors.accent }.gpui())
            .cursor_pointer()
            .hover(|style| style.bg(colors.bg_search.gpui()))
            .on_click(crate::r#virtual::dispatch(weak, on_action, action.clone(), false))
    };
    node.apply(button)
}

/// Avatar through the shared facade: the caller's photo
/// when fetched, else the native default form. Never a
/// fake photo, and the mark is decorative to assistive
/// tech (the row names the person or group).
fn avatar(
    theme: Theme,
    name: &str,
    seed: u8,
    photo: Option<&ImageSource>,
    size: f32,
) -> AnyElement {
    crate::avatar::seeded(theme, name, crate::avatar::AvatarKind::Person, photo, size, seed)
}

fn avatar_kind(
    theme: Theme,
    name: &str,
    kind: crate::avatar::AvatarKind,
    seed: u8,
    photo: Option<&ImageSource>,
    size: f32,
) -> AnyElement {
    crate::avatar::seeded(theme, name, kind, photo, size, seed)
}

/// The community tile: the picture on the rounded
/// square when fetched, else the communities glyph in
/// the identity tint pair. Communities wear the square, groups
/// and people wear the circle, the native distinction.
fn community_tile(
    theme: Theme,
    name: &str,
    seed: u8,
    photo: Option<&ImageSource>,
    size: f32,
) -> AnyElement {
    crate::avatar::seeded(theme, name, crate::avatar::AvatarKind::Community, photo, size, seed)
}

/// Section header: semibold label at the panel inset.
fn section_label(theme: Theme, label: String) -> Div {
    div()
        .px(px(theme.spacing.s4))
        .pt(px(theme.spacing.s4))
        .pb(px(theme.spacing.s1))
        .overflow_hidden()
        .truncate()
        .whitespace_nowrap()
        .text_size(px(theme.type_scale.dialog_body))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.colors.text_primary.gpui())
        .child(label)
}

/// The inline error line under a form field, danger ink
/// at caption size. A stored locale key resolves here
/// so a locale switch rewords it; a backend message
/// paints verbatim.
fn error_line(theme: Theme, locale: Locale, id: &'static str, error: &str) -> Stateful<Div> {
    let text = if error.starts_with("community.")
        || error.starts_with("groups.")
        || error.starts_with("communities.")
    {
        s(error, locale).to_owned()
    } else {
        error.to_owned()
    };
    let node = a11y::alert(text.clone());
    node.apply(
        div()
            .id(id)
            .pt(px(theme.spacing.s2))
            .min_w(px(0.0))
            .text_size(px(theme.type_scale.caption))
            .line_height(px(theme.type_scale.leading_caption))
            .text_color(theme.colors.danger.gpui())
            .child(text),
    )
}

/// Loading rows: neutral bars at row rhythm, never the
/// empty text while a fetch stands.
fn loading_rows(theme: Theme, count: usize) -> Div {
    let colors = theme.colors;
    div().flex().flex_col().children((0..count).map(|i| {
        div()
            .id(("communities-loading", i))
            .h(px(ROW_H))
            .px(px(theme.spacing.s4))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s3))
            .child(
                div()
                    .size(px(TILE))
                    .flex_none()
                    .rounded(px(theme.radius.small))
                    .bg(colors.bg_tile.gpui()),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.s2))
                    .child(
                        div().h(px(12.0)).w(px(140.0)).rounded_full().bg(colors.bg_tile.gpui()),
                    )
                    .child(
                        div().h(px(10.0)).w(px(90.0)).rounded_full().bg(colors.bg_tile.gpui()),
                    ),
            )
    }))
}

/// A labeled text field row: caption label over the
/// field, the caller's value or the field's own
/// placeholder in the search rung, never the label
/// repeated inside. A single-line value ellipsizes
/// inside the field instead of widening or wrapping
/// the form; a multiline value wraps. A disabled field
/// (its submit is in flight) rests: no focus ask, no
/// clear control, and the a11y node says so. Editing
/// is the caller's text field; the row asks for focus.
#[allow(clippy::too_many_arguments)]
fn text_field<T: 'static>(
    theme: Theme,
    locale: Locale,
    id: &'static str,
    label: String,
    placeholder: &str,
    value: &str,
    multiline: bool,
    enabled: bool,
    field: Field,
    focused: Option<Field>,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let colors = theme.colors;
    let empty = value.is_empty();
    let ring_focused =
        enabled && register_focus_stop(id, &label, CommunitiesAction::FocusField(field));
    let node = if multiline {
        a11y::multiline_input(label.clone(), value.to_owned(), placeholder.to_owned())
    } else {
        a11y::text_input(label.clone(), value.to_owned(), placeholder.to_owned())
    }
    .with_disabled(!enabled);
    let mut row = div()
        .id(id)
        .min_h(px(if multiline { 76.0 } else { theme.layout.search_pill }))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2_5))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.small))
        .bg(colors.bg_search.gpui())
        .border_1()
        .border_color(
            if enabled && focused == Some(field) { colors.accent } else { colors.bg_search }
                .gpui(),
        )
        .when(ring_focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child({
            let mut painted = div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(
                    if empty || !enabled { colors.text_secondary } else { colors.text_primary }
                        .gpui(),
                )
                .child(if empty { placeholder.to_owned() } else { value.to_owned() });
            if !multiline {
                painted = painted.truncate().whitespace_nowrap();
            }
            painted
        });
    if enabled {
        row = row.cursor_pointer().on_click(crate::r#virtual::dispatch(
            weak,
            on_action,
            CommunitiesAction::FocusField(field),
            false,
        ));
    }
    if field == Field::JoinLink && !empty && enabled {
        let clear_label = s("search.clear", locale).to_owned();
        let clear_id = format!("{id}-clear");
        let clear_focused =
            register_focus_stop(&clear_id, &clear_label, CommunitiesAction::ClearJoinLink);
        let clear_node = a11y::button(clear_label);
        let clear = div()
            .id(clear_id)
            .size(px(40.0))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|style| style.bg(colors.bg_tile.gpui()))
            .when(clear_focused, |disc| disc.border_2().border_color(colors.focus_ring.gpui()))
            .child(icons::element(Icon::X, icons::SIZE_ROW, colors.text_secondary, false))
            .on_click(crate::r#virtual::dispatch(
                weak,
                on_action,
                CommunitiesAction::ClearJoinLink,
                true,
            ));
        row = row.child(clear_node.apply(clear));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s1_5))
        .child(
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .whitespace_nowrap()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_secondary.gpui())
                .child(label),
        )
        .child(node.apply(row))
}

/// What a group row's trailing slot carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupTrailing {
    /// Time and unread badge, the chat row anatomy.
    Chat,
    /// The Link pill (link candidates).
    LinkPill,
    /// The admin kebab (managed groups).
    Kebab,
    /// Nothing: a joinable row is itself the way in.
    None,
}

/// The unread badge height and minimum width, the chat
/// row's `BADGE_H`; the mention circle stands at the
/// same height, its circle form.
const BADGE_H: f32 = 20.0;

/// The unread pill's count form, the shared badge
/// formatter the chat list reads: exact below a
/// thousand, then the floored `K+` or `M+` form, never
/// the raw count widening the pill without bound.
fn unread_label(count: u32) -> String {
    crate::platform::format_count(u64::from(count))
}

/// One group row: avatar or announcement tile, then the
/// shared chat row's two lines. A chat row carries the
/// title beside the time and mute bell, and the preview
/// or member line beside the pin, the mention circle
/// and the unread pill at the right edge, so each line
/// truncates into the width its own trailing cluster
/// leaves instead of both lines truncating against one
/// stacked trailing column. A managed or joinable row
/// keeps the plain title over preview, its kebab or
/// Link pill at the right edge, the egui construction.
/// The whole row takes the tap except where a kebab
/// stands; there the open target stops short of it so
/// the two never compete.
#[allow(clippy::too_many_arguments)]
fn group_row<T: 'static>(
    theme: Theme,
    locale: Locale,
    id: (&'static str, usize),
    group: &GroupRow,
    announcement: bool,
    subtitle: Option<String>,
    trailing: GroupTrailing,
    action: CommunitiesAction,
    position: usize,
    total: usize,
    overview: bool,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let colors = theme.colors;
    let label = a11y::chat_row_label(
        &group.title,
        group.unread,
        group.mentions > 0,
        group.muted,
        group.pinned,
        locale,
    );
    let row_id = format!("{}-{}", id.0, id.1);
    let focused = trailing != GroupTrailing::LinkPill
        && register_focus_stop(&row_id, &label, action.clone());
    let node = a11y::list_item(label, false, position, total);
    let mobile = mobile_panel(theme);
    let leading_size = if mobile { MOBILE_CHILD_AVATAR } else { AVATAR };
    let leading: AnyElement = if announcement {
        // The announcement group wears the community's
        // rounded-square tile with the megaphone, as in
        // WhatsApp; its own photo never paints here.
        let (tile_fill, tile_glyph) = announcement_tile_pair(theme);
        div()
            .size(px(leading_size))
            .flex_none()
            .rounded(px(theme.radius.small))
            .bg(tile_fill.gpui())
            .flex()
            .items_center()
            .justify_center()
            .child(icons::element(Icon::Megaphone, icons::SIZE_LARGE, tile_glyph, false))
            .into_any_element()
    } else {
        avatar_kind(
            theme,
            &group.title,
            crate::avatar::AvatarKind::Group,
            group.avatar_seed,
            group.photo.as_ref(),
            leading_size,
        )
    };
    // Below the native width the avatar centres in
    // the 52 pt tile column, so the label lands on
    // the community header label seat; the desktop
    // row paints the avatar at its own edge.
    let leading: AnyElement = if mobile {
        div()
            .w(px(MOBILE_TILE))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(leading)
            .into_any_element()
    } else {
        leading
    };
    let subtitle = subtitle.filter(|line| !line.is_empty());
    let title = div()
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .truncate()
        .whitespace_nowrap()
        .text_size(px(theme.type_scale.body))
        .line_height(px(theme.type_scale.leading_body))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.text_primary.gpui())
        .child(group.title.clone());
    let preview = subtitle.map(|line| {
        div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .truncate()
            .whitespace_nowrap()
            .text_size(px(theme.type_scale.body2))
            .line_height(px(theme.type_scale.leading_body2))
            .text_color(colors.text_secondary.gpui())
            .child(line)
    });
    let mut text = div()
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.half));
    if trailing == GroupTrailing::Chat {
        // Title line: the title ellipsizes into the width
        // the time and mute bell leave, the chat row's
        // own cluster at the right edge.
        let mut title_line = div().flex().items_center().gap(px(theme.spacing.s2)).child(title);
        if !group.time.is_empty() || group.muted {
            let mut cluster = div().flex_none().flex().items_center().gap(px(theme.spacing.s2));
            if !group.time.is_empty() {
                cluster = cluster.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(px(theme.type_scale.caption))
                        .text_color(
                            if group.unread > 0 && !group.muted {
                                colors.accent
                            } else {
                                colors.text_faint
                            }
                            .gpui(),
                        )
                        .child(group.time.clone()),
                );
            }
            if group.muted {
                cluster = cluster.child(icons::element(
                    Icon::BellOff,
                    icons::SIZE_ROW,
                    colors.text_faint,
                    false,
                ));
            }
            title_line = title_line.child(cluster);
        }
        text = text.child(title_line);
        // Preview line: the preview ellipsizes into the
        // width the pin, mention circle and unread pill
        // leave. The line stands while marks stand even
        // with no preview, so the pill keeps its seat
        // under the time instead of rising beside the
        // title.
        let has_marks = group.pinned || group.mentions > 0 || group.unread > 0;
        if preview.is_some() || has_marks {
            let mut line = div().flex().items_center().gap(px(theme.spacing.s1_5));
            line = match preview {
                Some(preview) => line.child(preview),
                None => line.child(div().flex_1()),
            };
            if group.pinned {
                line = line.child(icons::element(
                    Icon::Pin,
                    icons::SIZE_BADGE,
                    colors.text_faint,
                    false,
                ));
            }
            if group.mentions > 0 {
                // The mention circle, the badge component's
                // circle form in the badge fill and ink
                // even on a muted group, the chat row's
                // treatment; never a bare accent at-sign.
                line = line.child(
                    div()
                        .size(px(BADGE_H))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(colors.badge_bg.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.badge_text.gpui())
                        .child("@"),
                );
            }
            if group.unread > 0 {
                // Muted groups wear the grey muted
                // derivation, the chat row's treatment
                // (`Colors::muted_badge`).
                let (fill, ink) = if group.muted {
                    colors.muted_badge()
                } else {
                    (colors.badge_bg, colors.badge_text)
                };
                line = line.child(
                    div()
                        .min_w(px(BADGE_H))
                        .h(px(BADGE_H))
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
                        .child(unread_label(group.unread)),
                );
            }
            text = text.child(line);
        }
    } else {
        text = text.child(title);
        if let Some(preview) = preview {
            text = text.child(preview);
        }
    }
    let mut row = div()
        .id(row_id)
        .min_h(px(if mobile { MOBILE_CHILD_ROW_H } else { ROW_H }))
        .pl(px(if mobile { MOBILE_ROW_PAD_LEFT } else { theme.spacing.s4 }))
        .pr(px(theme.spacing.s4))
        .when(!mobile, |row| row.py(px(theme.spacing.s2)))
        .when(mobile && overview, |row| row.pb(px(MOBILE_CHILD_BOTTOM_PAD)))
        .flex()
        .items_center()
        .gap(px(if mobile {
            MOBILE_HEADER_LABEL_GAP
        } else {
            theme.spacing.s3
        }))
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(leading)
        .child(text);
    match trailing {
        // The chat row's marks ride its two lines above;
        // no trailing column stands beside them.
        GroupTrailing::Chat => {}
        GroupTrailing::LinkPill => {
            // A quiet tinted outline pill, never a filled
            // button sitting inside a list row. The pill
            // is the only way to link, the egui row: the
            // row itself takes no tap, so a stray click
            // on the candidate never links it.
            let pill_label = format!("{}: {}", s("community.link", locale), group.title);
            let pill_focused = register_focus_stop(
                &format!("communities-link-pill-{}", id.1),
                &pill_label,
                action.clone(),
            );
            let node = a11y::button(pill_label);
            let pill = div()
                .id(format!("communities-link-pill-{}", id.1))
                .flex_none()
                .min_h(px(40.0))
                .px(px(theme.spacing.s3))
                .rounded_full()
                .border_1()
                .border_color(colors.accent.gpui())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|style| style.bg(colors.chip_active.gpui()))
                .when(pill_focused, |pill| pill.border_2().border_color(colors.focus_ring.gpui()))
                .text_size(px(theme.type_scale.body2))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.accent.gpui())
                .child(s("community.link", locale).to_owned())
                .on_click(crate::r#virtual::dispatch(weak, on_action, action.clone(), true));
            row = row.child(node.apply(pill));
        }
        GroupTrailing::Kebab => {
            row = row.child(icon_button(
                theme,
                format!("{}-{}", group_kebab_id(id).0, group_kebab_id(id).1),
                Icon::MoreVert,
                format!("{}: {}", s("conversation.more_options", locale), group.title),
                colors.text_secondary,
                CommunitiesAction::OpenGroupMenu(group.id.clone()),
                weak,
                on_action,
            ));
        }
        GroupTrailing::None => {}
    }
    // Link candidates answer only on their pill (above);
    // every other row is itself the tap target.
    let row = if trailing == GroupTrailing::LinkPill {
        row
    } else {
        row.cursor_pointer().on_click(crate::r#virtual::dispatch(weak, on_action, action, false))
    };
    div().child(node.apply(row))
}

/// The member row's admin pill height, the egui row's
/// 18 pt pill, fully rounded at half its height. The
/// info dock member row carries the same pill; the two
/// rows never drift apart.
const MEMBER_ADMIN_PILL_H: f32 = 18.0;
/// The admin pill's text step, the egui micro size.
const MEMBER_ADMIN_PILL_TEXT: f32 = 10.0;

/// One piece of the member row's trailing column, in
/// paint order: the filled Group admin pill on top, the
/// phone number under it, both right aligned, the egui
/// `dock_member_row_labeled` anatomy. The number never
/// rides under the name.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MemberTrailing {
    AdminPill,
    Number(String),
}

/// The trailing column for one member: the pill for an
/// admin, the number when one resolved, neither for a
/// plain member with no number.
fn member_trailing(admin: bool, detail: Option<String>) -> Vec<MemberTrailing> {
    let mut trailing = Vec::new();
    if admin {
        trailing.push(MemberTrailing::AdminPill);
    }
    if let Some(number) = detail {
        trailing.push(MemberTrailing::Number(number));
    }
    trailing
}

/// One member row: avatar, name (You for the self row)
/// with the member's own label beside it, the trailing
/// column (admin pill over the phone number), and for
/// admins the kebab menu against everyone but
/// themselves. Label and number both paint, the egui
/// member row.
#[allow(clippy::too_many_arguments)]
fn member_row<T: 'static>(
    theme: Theme,
    locale: Locale,
    member: &MemberRow,
    own_admin: bool,
    is_self: bool,
    position: usize,
    total: usize,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let colors = theme.colors;
    let (name, member_label, detail) = member_lines(member, is_self, locale);
    let node = a11y::list_item(member_a11y_label(member, is_self, locale), false, position, total);
    let mut name_line = div().flex().items_center().gap(px(theme.spacing.s2)).child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .truncate()
            .whitespace_nowrap()
            .text_size(px(theme.type_scale.body))
            .line_height(px(theme.type_scale.leading_body))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.text_primary.gpui())
            .child(name),
    );
    if let Some(label) = member_label {
        // The member's own words beside the name, capped
        // so a long label truncates instead of driving
        // the name out of the row, the egui budget rule.
        name_line = name_line.child(
            div()
                .flex_none()
                .max_w(px(140.0))
                .overflow_hidden()
                .truncate()
                .whitespace_nowrap()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.accent.gpui())
                .child(label),
        );
    }
    let text = div().flex_1().min_w(px(0.0)).overflow_hidden().flex().flex_col().child(name_line);
    let mut row = div()
        .id(("communities-member", position))
        .min_h(px(ROW_H))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .child(avatar(theme, &member.label, crate::avatar::seed_for_identity(&member.address), member.photo.as_ref(), AVATAR))
        .child(text);
    let trailing = member_trailing(member.admin, detail);
    if !trailing.is_empty() {
        let mut column =
            div().flex_none().flex().flex_col().items_end().gap(px(theme.spacing.half));
        for piece in trailing {
            column = column.child(match piece {
                MemberTrailing::AdminPill => div()
                    .flex_none()
                    .h(px(MEMBER_ADMIN_PILL_H))
                    .px(px(MEMBER_ADMIN_PILL_H / 2.0))
                    .rounded(px(MEMBER_ADMIN_PILL_H / 2.0))
                    .bg(colors.accent.gpui())
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .text_size(px(MEMBER_ADMIN_PILL_TEXT))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.on_accent.gpui())
                    .child(s("profile.group_admin", locale).to_owned()),
                // The number truncates inside its own cap
                // instead of driving the name out of the
                // row or pushing the admin pill and kebab
                // past the panel edge.
                MemberTrailing::Number(number) => div()
                    .flex_none()
                    .max_w(px(140.0))
                    .overflow_hidden()
                    .truncate()
                    .whitespace_nowrap()
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.text_faint.gpui())
                    .child(number),
            });
        }
        row = row.child(column);
    }
    if own_admin && !is_self {
        row = row.child(icon_button(
            theme,
            format!("communities-member-kebab-{position}"),
            Icon::MoreVert,
            format!("{}: {}", s("conversation.more_options", locale), member.label),
            colors.text_secondary,
            CommunitiesAction::OpenMemberMenu(member.address.clone()),
            weak,
            on_action,
        ));
    }
    div().child(node.apply(row))
}

// ----------------------------------------------------------------
// Overview
// ----------------------------------------------------------------

/// The lead row: New community, a squircle carrying
/// the communities glyph where the cover thumbs sit,
/// no trailing chevron. At the native width the tile
/// is the accent squircle; below it the frozen
/// Android construction stands: the larger grey
/// tile, its light glyph, and the green plus badge
/// on the corner, seated under the title at the
/// frame's rhythm. It opens the create page; the
/// backend exposes a real creation command, so the
/// row is a working entry, not a placeholder.
fn new_community_row<T: 'static>(
    theme: Theme,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let colors = theme.colors;
    let mobile = mobile_panel(theme);
    let label = s("community.new", locale).to_owned();
    let focused =
        register_focus_stop("communities-new-row", &label, CommunitiesAction::OpenCreate);
    let node = a11y::button(label.clone());
    let (tile_fill, tile_glyph) = new_community_tile_pair(theme);
    let tile = div()
        .size(px(overview_tile(theme)))
        .flex_none()
        .rounded(px(theme.radius.small))
        .bg(tile_fill.gpui())
        .flex()
        .items_center()
        .justify_center()
        .child(icons::element(
            Icon::Communities,
            if mobile { MOBILE_TILE_GLYPH } else { TILE * 0.57 },
            tile_glyph,
            true,
        ));
    // The badge assembly: the tile with the green
    // plus disc overhanging its bottom right corner
    // inside a panel-coloured ring, the frozen
    // frame's seat. Desktop paints the tile alone.
    let leading = if mobile {
        div()
            .relative()
            .flex_none()
            .w(px(MOBILE_TILE + 4.0))
            .h(px(MOBILE_TILE + 2.0))
            .child(tile)
            .child(
                div()
                    .absolute()
                    .left(px(MOBILE_TILE + 4.0 - MOBILE_BADGE))
                    .top(px(MOBILE_TILE + 2.0 - MOBILE_BADGE))
                    .size(px(MOBILE_BADGE))
                    .rounded_full()
                    .border_1()
                    .border_color(colors.bg_panel.gpui())
                    .bg(mobile_badge_fill(theme).gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::element(
                        Icon::Plus,
                        icons::SIZE_ROW - 2.0,
                        colors.on_accent,
                        true,
                    )),
            )
    } else {
        tile
    };
    let row = div()
        .id("communities-new-row")
        .min_h(px(ROW_H))
        .pl(px(if mobile { MOBILE_ROW_PAD_LEFT } else { theme.spacing.s4 }))
        .pr(px(theme.spacing.s4))
        .when(mobile, |row| row.pt(px(MOBILE_NEW_ROW_TOP)).pb(px(theme.spacing.s3_5)))
        .when(!mobile, |row| row.py(px(theme.spacing.s2)))
        .flex()
        .items_center()
        .gap(px(if mobile { MOBILE_LABEL_GAP } else { theme.spacing.s3 }))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(leading)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .whitespace_nowrap()
                .text_size(px(theme.type_scale.body))
                .line_height(px(theme.type_scale.leading_body))
                // The frozen frame's label stands at
                // regular weight (3 px median stem at
                // the capture scale); medium painted
                // 4 px stems. Desktop keeps medium.
                .font_weight(if mobile { FontWeight::NORMAL } else { FontWeight::MEDIUM })
                .text_color(colors.text_primary.gpui())
                .child(label),
        )
        .on_click(crate::r#virtual::dispatch(
            weak,
            on_action,
            CommunitiesAction::OpenCreate,
            false,
        ));
    div().child(node.apply(row))
}

/// Width left for a community's indented children: the
/// panel minus the connector indent and its inset, so a
/// child row's trailing time and badge always land inside
/// the panel edge.
fn overview_child_width(panel: f32, inset: f32) -> f32 {
    if panel.is_finite() && inset.is_finite() {
        (panel.clamp(0.0, 16_384.0) - CHILD_INDENT - inset.clamp(0.0, 16_384.0)).clamp(0.0, 16_384.0)
    } else {
        0.0
    }
}

/// See all row height in the overview (egui 36, the
/// native fixed preview link under the group rows).
const SEE_ALL_ROW_H: f32 = 36.0;

/// Left inset of the See all label inside the children
/// column: the group rows' name column (row inset plus
/// avatar plus gap), so the link stands under the group
/// names it expands, the egui `TEXT_X` placement, never
/// under their avatars.
fn see_all_text_inset(theme: Theme) -> f32 {
    theme.spacing.s4 + AVATAR + theme.spacing.s3
}

/// One community in the overview: the header row, then
/// its announcement row and preview groups indented on
/// the connector hairline, then See all while more
/// groups stand behind it. Below the native width the
/// frozen Android section stands instead: the header
/// at the measured rhythm over a full width divider,
/// the rows flush under it, and See all as a chevron
/// row on the group label seat.
fn overview_community<T: 'static>(
    theme: Theme,
    locale: Locale,
    community: &Community,
    index: usize,
    total: usize,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let colors = theme.colors;
    let mobile = mobile_panel(theme);
    let header_focused = register_focus_stop(
        &format!("communities-header-{index}"),
        &community.name,
        CommunitiesAction::OpenHome(community.id.clone()),
    );
    let node = a11y::list_item(community.name.clone(), false, index + 1, total);
    let header = div()
        .id(format!("communities-header-{index}"))
        .min_h(px(HEADER_ROW_H))
        .pl(px(if mobile { MOBILE_ROW_PAD_LEFT } else { theme.spacing.s4 }))
        .pr(px(theme.spacing.s4))
        .when(mobile, |header| {
            header
                .pt(px(MOBILE_SECTION_TOP))
                .pb(px(MOBILE_SECTION_HEADER_BOTTOM))
        })
        .when(!mobile, |header| header.py(px(theme.spacing.s2)))
        .flex()
        .items_center()
        .gap(px(if mobile_panel(theme) {
            MOBILE_HEADER_LABEL_GAP
        } else {
            theme.spacing.s3
        }))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(header_focused, |header| header.border_2().border_color(colors.focus_ring.gpui()))
        .child(community_tile(
            theme,
            &community.name,
            community.avatar_seed,
            community.photo.as_ref(),
            overview_tile(theme),
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .whitespace_nowrap()
                .text_size(px(theme.type_scale.body))
                .line_height(px(theme.type_scale.leading_body))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_primary.gpui())
                .child(community.name.clone()),
        )
        .on_click(crate::r#virtual::dispatch(
            weak,
            on_action,
            CommunitiesAction::OpenHome(community.id.clone()),
            false,
        ));
    let preview = community.preview_groups();
    let child_total = usize::from(community.announcement.is_some()) + preview.len();
    let mut children = div().flex().flex_col();
    let mut position = 0usize;
    if let Some(announcement) = &community.announcement {
        position = position.saturating_add(1);
        children = children.child(group_row(
            theme,
            locale,
            ("communities-child", index.saturating_mul(100).saturating_add(position)),
            announcement,
            true,
            announcement.preview.clone(),
            GroupTrailing::Chat,
            CommunitiesAction::OpenChat(announcement.id.clone()),
            position,
            child_total,
            true,
            weak,
            on_action,
        ));
    }
    for group in &preview {
        position = position.saturating_add(1);
        children = children.child(group_row(
            theme,
            locale,
            ("communities-child", index.saturating_mul(100).saturating_add(position)),
            group,
            false,
            group.preview.clone(),
            GroupTrailing::Chat,
            CommunitiesAction::OpenChat(group.id.clone()),
            position,
            child_total,
            true,
            weak,
            on_action,
        ));
    }
    if community.has_more_groups() {
        let label = s("community.see_all", locale).to_owned();
        let see_all_focused = register_focus_stop(
            &format!("communities-see-all-{index}"),
            &label,
            CommunitiesAction::OpenHome(community.id.clone()),
        );
        let see_all_node = a11y::button(label.clone());
        let see_all = div()
            .id(format!("communities-see-all-{index}"))
            .min_h(px(if mobile { MOBILE_SEE_ALL_H } else { SEE_ALL_ROW_H }))
            .when(mobile, |row| row.pl(px(MOBILE_ROW_PAD_LEFT)))
            .when(!mobile, |row| row.pl(px(see_all_text_inset(theme))))
            .pr(px(theme.spacing.s4))
            .flex()
            .items_center()
            .when(mobile, |row| row.gap(px(MOBILE_HEADER_LABEL_GAP)))
            .cursor_pointer()
            .hover(|style| style.bg(colors.bg_search.gpui()))
            .when(see_all_focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
            .text_size(px(if mobile {
                theme.type_scale.body
            } else {
                theme.type_scale.body2
            }))
            .text_color(if mobile {
                colors.text_secondary.gpui()
            } else {
                colors.accent.gpui()
            })
            .when(mobile, |row| {
                row.child(
                    div()
                        .w(px(MOBILE_TILE))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::element(
                            Icon::ChevronRight,
                            MOBILE_HEADER_GLYPH,
                            colors.text_secondary,
                            false,
                        )),
                )
            })
            .child(label)
            .on_click(crate::r#virtual::dispatch(
                weak,
                on_action,
                CommunitiesAction::OpenHome(community.id.clone()),
                false,
            ));
        children = children.child(see_all_node.apply(see_all));
    }
    if mobile {
        // The frozen Android section whole: a full
        // width divider under the header, then the
        // announcement and preview rows flush at the
        // panel edge. No connector indent paints.
        let divider = div().h(px(1.0)).flex_none().bg(colors.border.gpui());
        return div()
            .flex()
            .flex_col()
            .child(node.apply(header))
            .child(divider)
            .child(children);
    }
    // The connector: one hairline on the header tile's
    // axis running through the children, so they read as
    // belonging to the header instead of sitting as its
    // peers.
    let connector = div()
        .flex()
        .child(
            div()
                .w(px(CHILD_INDENT + theme.spacing.s4))
                .flex_none()
                .flex()
                .justify_center()
                .child(div().w(px(1.0)).bg(colors.border.gpui())),
        )
        // The children column takes exactly the panel
        // width left of the connector indent. A plain
        // flex_1 let the row text min-content widen the
        // column past the panel, clipping the announcement
        // time and unread badge at the right edge (batch 8
        // critic); min_w(0) on the text column lets the
        // preview truncate instead.
        .child(
            div()
                .w(px(overview_child_width(panel_width(theme), theme.spacing.s4)))
                .flex_none()
                .min_w(px(0.0))
                .child(children),
        );
    div().flex().flex_col().child(node.apply(header)).child(connector)
}

/// The overview empty state: glyph tile, heading,
/// paragraph and the examples link, centered. Heading
/// and paragraph wrap to the panel and centre every
/// line, the native empty block's shape; centring the
/// text box alone would leave a wrapped second line
/// reading from the left edge. Native shows no create
/// row in this state; creation lives in the New chat
/// page, as it does here.
fn overview_empty<T: 'static>(
    props: &CommunitiesProps<'_>,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let link_label = s("communities.see_examples", locale).to_owned();
    let link_focused = register_focus_stop(
        "communities-see-examples",
        &link_label,
        CommunitiesAction::OpenExamples,
    );
    let link_node = a11y::link(link_label.clone());
    let link = div()
        .id("communities-see-examples")
        .min_h(px(40.0))
        .px(px(theme.spacing.s3))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(link_focused, |link| link.border_2().border_color(colors.focus_ring.gpui()))
        .text_size(px(theme.type_scale.body2))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.accent.gpui())
        .child(link_label)
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, CommunitiesAction::OpenExamples, cx);
        }));
    div()
        .px(px(theme.spacing.s6))
        .py(px(theme.spacing.s6))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s3))
        .child(community_tile(theme, "", crate::avatar::seed_for(""), None, 96.0))
        .child(
            div()
                .max_w_full()
                .text_center()
                .text_size(px(theme.type_scale.heading))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_primary.gpui())
                .child(s("communities.empty_title", locale).to_owned()),
        )
        .child(
            div()
                .max_w_full()
                .text_center()
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(colors.text_secondary.gpui())
                .child(s("communities.empty_body", locale).to_owned()),
        )
        .child(link_node.apply(link))
}

/// The overview body under the header. The bool says the
/// body owns its scroller (the variable height window
/// past the virtualization line, the New community row
/// pinned above it, standing as the one child); below
/// the line the New community row and every community
/// block stand as direct children of the panel scroll
/// with the child the Tab ring stands on.
fn overview_body<T: 'static>(
    props: &CommunitiesProps<'_>,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> (Vec<AnyElement>, Option<usize>, bool) {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let weak = cx.entity().downgrade();
    if props.communities.is_empty() {
        let (body, ring) = standing_child(|| match props.load {
            LoadState::Loading => loading_rows(theme, 5),
            LoadState::Failed(message) => div()
                .px(px(theme.spacing.s6))
                .py(px(theme.spacing.s6))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(
                    div()
                        .max_w_full()
                        .text_center()
                        .text_size(px(theme.type_scale.body2))
                        .line_height(px(theme.type_scale.leading_body2))
                        .text_color(colors.text_secondary.gpui())
                        .child(message.clone()),
                )
                .child(pill_button(
                    theme,
                    "communities-retry",
                    s("notice.retry", locale).to_owned(),
                    true,
                    false,
                    false,
                    CommunitiesAction::RetryLoad,
                    &weak,
                    on_action,
                )),
            LoadState::Ready => overview_empty(props, cx, on_action),
        });
        return (vec![body.into_any_element()], ring.then_some(0), false);
    }
    let total = props.communities.len();
    if crate::r#virtual::virtualizes(total) {
        // Each block snapshot keeps only what the overview
        // paints (header, announcement, preview run, the
        // See all gate), so cloning the window's source
        // never copies member rosters it never shows.
        // The snapshot cache reuses the standing blocks
        // while every paint leg stands, so a repaint
        // clones no block.
        let snapshot: std::rc::Rc<[Community]> = overview_snapshot_cached(props.communities, || {
            props.communities.iter().map(overview_snapshot).collect()
        });
        // One overview identity; the revision remeasures
        // when a block changes at the same community
        // count (preview run, announcement, unread).
        let revision: Vec<_> = props
            .communities
            .iter()
            .map(|community| {
                (
                    community.id.as_str(),
                    community.name.as_str(),
                    community.announcement.as_ref().map(|group| {
                        (group.title.as_str(), group.preview.as_deref(), group.unread)
                    }),
                    community
                        .preview_groups()
                        .iter()
                        .map(|group| (group.id.as_str(), group.preview.as_deref(), group.unread))
                        .collect::<Vec<_>>(),
                    community.active_groups().len(),
                )
            })
            .collect();
        props.state.overview_scroll.sync_keyed(total, "communities-overview", revision);
        let focused_stop = collecting_focused_stop();
        let harvest = snapshot.clone();
        let harvest_weak = weak.clone();
        let body = div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(new_community_row(theme, locale, &weak, on_action))
            .child(
                div().flex_1().min_h(px(0.0)).child(
                    gpui::list(props.state.overview_scroll.state(), move |index, _window, _app| {
                        collect_closure_ring(focused_stop.as_deref(), || {
                            overview_community(
                                theme,
                                locale,
                                &snapshot[index],
                                index,
                                total,
                                &weak,
                                on_action,
                            )
                            .into_any_element()
                        })
                    })
                    .size_full(),
                ),
            );
        // The list closure runs after the shell
        // collection closes, so harvest every block's
        // focus stops here in painted order, off-screen
        // blocks included. The harvest cache builds each
        // block once per standing overview and replays
        // its stops on later frames, the snapshot
        // identity answering before any key walk; the
        // window paint then only answers the captured
        // ring. The New
        // community row above registered first, as it
        // paints.
        if focus_collection_active() {
            let build_snapshot = harvest.clone();
            let stops = harvest_overview_stops(locale, &harvest, move |index| {
                let _ = overview_community(
                    theme,
                    locale,
                    &build_snapshot[index],
                    index,
                    total,
                    &harvest_weak,
                    on_action,
                );
            });
            // Tab landing on a block stop reveals that
            // block, the followed rows' rule.
            let focused = collecting_focused_stop();
            let focused_block = focused
                .as_deref()
                .and_then(|id| {
                    stops.iter().find(|(stop, _)| &*stop.id == id).map(|(_, block)| *block)
                });
            props
            .state
            .overview_scroll
            .reveal_focused_named(focused_block, collecting_focused_name());
        }
        return (vec![body.into_any_element()], None, true);
    }
    let mut children = Vec::new();
    let mut focused_child = None;
    let (new_row, ring) = standing_child(|| new_community_row(theme, locale, &weak, on_action));
    if ring {
        focused_child = Some(0);
    }
    children.push(new_row.into_any_element());
    for (index, community) in props.communities.iter().enumerate() {
        let (block, ring) = standing_child(|| {
            overview_community(theme, locale, community, index, total, &weak, on_action)
        });
        if ring && focused_child.is_none() {
            focused_child = Some(children.len());
        }
        children.push(block.into_any_element());
    }
    (children, focused_child, false)
}

/// The overview's paint inputs for one community, slimmed
/// for the virtual snapshot: the first three active
/// groups keep the preview run and the See all gate
/// exact, everything the overview never paints drops.
fn overview_snapshot(community: &Community) -> Community {
    let mut slim = community.clone();
    let mut active = 0usize;
    slim.groups.retain(|group| {
        if group.archived {
            return false;
        }
        active = active.saturating_add(1);
        active <= INLINE_GROUP_PREVIEW + 1
    });
    slim.other_groups.clear();
    slim.members.clear();
    slim.link_candidates.clear();
    slim.description = None;
    slim.invite_link = None;
    slim.permissions = None;
    slim
}

// ----------------------------------------------------------------
// Community home
// ----------------------------------------------------------------

/// One flattened home item: description, section chrome,
/// a group or member row carrying its a11y position, or a
/// bounded management chunk. The standing paint and the
/// virtual window walk the same sequence, so section
/// order, positions and totals cannot drift between them.
enum HomeItem {
    Description {
        shown: String,
        expanded: bool,
        needs_toggle: bool,
    },
    Section(String),
    Caption(String),
    Group {
        id: (&'static str, usize),
        group: GroupRow,
        announcement: bool,
        subtitle: Option<String>,
        trailing: GroupTrailing,
        action: CommunitiesAction,
        position: usize,
        total: usize,
    },
    ArchiveToggle {
        open: bool,
    },
    /// No announcement, joined, archived or joinable
    /// group stands: the load state decides whether
    /// that reads as loading, failed or honestly empty,
    /// never as a blank page over the exit row.
    GroupsEmpty(LoadState),
    Member {
        member: MemberRow,
        own_admin: bool,
        is_self: bool,
        position: usize,
        total: usize,
    },
    AndMore(String),
    Exit,
    Invite {
        link: Option<String>,
    },
    /// The parent group's settings, admin only: the
    /// observed record, or `None` for the unavailable
    /// line in its place.
    Settings {
        permissions: Option<CommunityPermissions>,
    },
    ManageHead,
    NoCandidates,
    SubgroupForm {
        name: String,
        pending: bool,
        focused: Option<Field>,
    },
    Danger,
}

fn home_items(props: &CommunitiesProps<'_>, community: &Community) -> Vec<HomeItem> {
    let locale = props.locale;
    let state = props.state;
    let admin_view = community.own_admin;
    let mut items = Vec::new();
    if let Some(description) =
        community.description.as_deref().map(str::trim).filter(|text| !text.is_empty())
    {
        let expanded = state.desc_expanded(&community.id);
        items.push(HomeItem::Description {
            shown: if expanded {
                description.to_owned()
            } else {
                collapsed_description(description)
            },
            expanded,
            needs_toggle: description_needs_toggle(description),
        });
    }
    // Groups you're in: the announcement group opens the
    // section (native files it here, not in a section of
    // its own), captioned with the chat-list note, then
    // the joined groups. The chrome waits for a row to
    // stand under it: a community whose announcement and
    // groups have not resolved paints no empty section,
    // and the chat-list caption stands only over rows
    // the chat list actually shows, never over the
    // archive alone.
    let active = community.active_groups();
    let archived = community.archived_groups();
    if community.announcement.is_some() || !active.is_empty() || !archived.is_empty() {
        items.push(HomeItem::Section(s("community.your_groups", locale).to_owned()));
        if community.announcement.is_some() || !active.is_empty() {
            items.push(HomeItem::Caption(s("community.shown_in_chat_list", locale).to_owned()));
        }
    }
    if community.announcement.is_none()
        && active.is_empty()
        && archived.is_empty()
        && community.other_groups.is_empty()
    {
        items.push(HomeItem::GroupsEmpty(props.load.clone()));
    }
    if let Some(announcement) = &community.announcement {
        items.push(HomeItem::Group {
            id: ("communities-announcement", 0),
            group: announcement.clone(),
            announcement: true,
            subtitle: group_subtitle(announcement, locale),
            trailing: GroupTrailing::Chat,
            action: CommunitiesAction::OpenChat(announcement.id.clone()),
            position: 1,
            total: active.len().saturating_add(1),
        });
    }
    // The announcement row opens this set, so the joined
    // rows continue its numbering instead of restarting
    // at one with a smaller set size.
    let announcement_offset = usize::from(community.announcement.is_some());
    push_group_run(
        &mut items,
        locale,
        &active,
        admin_view,
        0,
        announcement_offset,
        announcement_offset.saturating_add(active.len()),
    );
    // Archived subgroups sit behind the See archive
    // expander, the native partition: still the user's
    // groups, just filed away.
    if !archived.is_empty() {
        let open = state.archive_open(&community.id);
        items.push(HomeItem::ArchiveToggle { open });
        if open {
            push_group_run(&mut items, locale, &archived, admin_view, 1000, 0, archived.len());
        }
    }
    // The member and management sections.
    if !community.members.is_empty() {
        items.push(HomeItem::Section(format!(
            "{} ({})",
            s("profile.members", locale),
            community.members.len()
        )));
        let shown = community.members.len().min(MEMBER_LIST_CAP);
        for (index, member) in community.members.iter().take(shown).enumerate() {
            items.push(HomeItem::Member {
                member: member.clone(),
                own_admin: community.own_admin,
                is_self: props.is_self(&member.address),
                position: index + 1,
                total: shown,
            });
        }
        if community.members.len() > shown {
            items.push(HomeItem::AndMore(sf(
                "profile.and_more",
                locale,
                "count",
                &(community.members.len() - shown).to_string(),
            )));
        }
    }
    if !community.own_admin {
        // Members can still leave; deactivation and the
        // rest of management are admin-only.
        items.push(HomeItem::Exit);
    } else {
        // Invite link: fetched on demand, like the group
        // dock's; copy and reset act on the last reported
        // link.
        items.push(HomeItem::Invite { link: community.invite_link.clone() });
        // Parent group settings in the native anatomy,
        // backed by the observed record alone: an
        // unobserved record stands the section down
        // behind its unavailable line, never a checked
        // radio or a switch painted from a default.
        items.push(HomeItem::Settings {
            permissions: community.permissions.filter(|record| record.observed()),
        });
        // Group management behind the pinned Add group
        // bar: native reaches group adding from that
        // action, not from a section always on the page.
        if state.add_group_open(&community.id) {
            items.push(HomeItem::ManageHead);
            if state.link_picker_open {
                if community.link_candidates.is_empty() {
                    items.push(HomeItem::NoCandidates);
                }
                for (index, candidate) in community.link_candidates.iter().enumerate() {
                    items.push(HomeItem::Group {
                        id: ("communities-candidate", index),
                        group: candidate.clone(),
                        announcement: false,
                        subtitle: group_subtitle(candidate, locale),
                        trailing: GroupTrailing::LinkPill,
                        action: CommunitiesAction::LinkGroup(candidate.id.clone()),
                        position: index + 1,
                        total: community.link_candidates.len(),
                    });
                }
            }
            items.push(HomeItem::SubgroupForm {
                name: state.subgroup_name.clone(),
                pending: state.subgroup_pending,
                focused: state.focused,
            });
        }
        // Danger zone: deactivation and leaving are
        // confirmed in their sheets first.
        items.push(HomeItem::Danger);
    }
    // Groups of this community the user has not joined
    // yet: the row itself joins, no pill.
    if !community.other_groups.is_empty() {
        items.push(HomeItem::Section(s("community.other_groups", locale).to_owned()));
        for (index, group) in community.other_groups.iter().enumerate() {
            let joining = state.is_joining(&group.id);
            let subtitle = if joining {
                Some(sf("community.joining", locale, "name", &group.title))
            } else {
                member_line(group, locale).or_else(|| group.preview.clone())
            };
            items.push(HomeItem::Group {
                id: ("communities-joinable", index),
                group: group.clone(),
                announcement: false,
                subtitle,
                trailing: GroupTrailing::None,
                action: CommunitiesAction::JoinGroup(group.id.clone()),
                position: index + 1,
                total: community.other_groups.len(),
            });
        }
    }
    items
}

/// One run of joined-group rows: admins get the managed
/// row (a kebab carrying unlink), everyone else the
/// plain chat row. Shared by the active list and the
/// archive expander's list.
fn push_group_run(
    items: &mut Vec<HomeItem>,
    locale: Locale,
    groups: &[&GroupRow],
    admin_view: bool,
    id_base: usize,
    position_offset: usize,
    total: usize,
) {
    for (index, group) in groups.iter().enumerate() {
        items.push(HomeItem::Group {
            id: ("communities-joined", id_base.saturating_add(index)),
            group: (*group).clone(),
            announcement: false,
            subtitle: group_subtitle(group, locale),
            trailing: if admin_view { GroupTrailing::Kebab } else { GroupTrailing::Chat },
            action: CommunitiesAction::OpenChat(group.id.clone()),
            position: position_offset.saturating_add(index).saturating_add(1),
            total,
        });
    }
}

/// The native switch, the info dock's construction:
/// accent track when on, search-rung track when off,
/// panel knob riding the active end.
fn switch(theme: Theme, on: bool) -> Div {
    div()
        .w(px(40.0))
        .h(px(22.0))
        .rounded_full()
        .px(px(theme.spacing.half))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end())
        .bg(if on { theme.colors.accent } else { theme.colors.bg_search }.gpui())
        .child(
            div().size(px(18.0)).rounded_full().bg(if on {
                theme.colors.on_accent
            } else {
                theme.colors.text_secondary
            }
            .gpui()),
        )
}

/// Radio ring for a permission choice, accent-filled
/// with a panel dot when selected, the info dock's
/// construction.
fn radio(theme: Theme, selected: bool) -> Div {
    div()
        .size(px(20.0))
        .rounded_full()
        .border_1()
        .border_color(if selected { theme.colors.accent } else { theme.colors.text_faint }.gpui())
        .bg(if selected { theme.colors.accent } else { theme.colors.bg_panel }.gpui())
        .flex()
        .items_center()
        .justify_center()
        .when(selected, |ring| {
            ring.child(div().size(px(8.0)).rounded_full().bg(theme.colors.on_accent.gpui()))
        })
}

/// One admins-only permission choice block: the native
/// title over Everyone and Only admins radios. An
/// unreported standing checks neither radio; either
/// tap writes exactly the choice it names.
#[allow(clippy::too_many_arguments)]
fn permission_radios<T: 'static>(
    theme: Theme,
    locale: Locale,
    id: &'static str,
    title_key: &'static str,
    permission: Permission,
    current: Option<bool>,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let colors = theme.colors;
    let title = s(title_key, locale).to_owned();
    let mut block = div().flex().flex_col().child(section_label(theme, title.clone()));
    for (index, (label_key, admins_only)) in
        [("profile.everyone", false), ("profile.only_admins", true)].into_iter().enumerate()
    {
        let label = s(label_key, locale).to_owned();
        let selected = current == Some(admins_only);
        let focused = register_focus_stop(
            &format!("{id}-{index}"),
            &format!("{title}: {label}"),
            CommunitiesAction::SetPermission(permission, admins_only),
        );
        let node = a11y::radio(format!("{title}: {label}"), selected, index + 1, 2);
        block = block.child(
            node.apply(
                div()
                    .id(format!("{id}-{index}"))
                    .min_h(px(40.0))
                    .px(px(theme.spacing.s4))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
                    .child(radio(theme, selected))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .truncate()
                            .whitespace_nowrap()
                            .text_size(px(theme.type_scale.body))
                            .text_color(colors.text_primary.gpui())
                            .child(label),
                    )
                    .on_click(crate::r#virtual::dispatch(
                        weak,
                        on_action,
                        CommunitiesAction::SetPermission(permission, admins_only),
                        false,
                    )),
            ),
        );
    }
    block
}

/// The parent group's settings section, admin only:
/// approve new members, then the four who-can choices,
/// the native group settings order. No observed record
/// paints the unavailable line alone; an unreported
/// approval reads the unknown mark with no switch to
/// flip from a standing nobody read.
fn settings_section<T: 'static>(
    theme: Theme,
    locale: Locale,
    permissions: Option<CommunityPermissions>,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let colors = theme.colors;
    let mut body = div()
        .flex()
        .flex_col()
        .child(section_label(theme, s("profile.group_settings", locale).to_owned()));
    let Some(permissions) = permissions else {
        return body.child(
            div()
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s2))
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(colors.text_secondary.gpui())
                .child(s("profile.group_settings_empty", locale).to_owned()),
        );
    };
    let approval_label = s("profile.approve_members", locale).to_owned();
    let approval_row = div()
        .id("communities-settings-approval")
        .min_h(px(ROW_H))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s2))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .whitespace_nowrap()
                .text_size(px(theme.type_scale.body))
                .text_color(colors.text_primary.gpui())
                .child(approval_label.clone()),
        );
    body = body.child(match permissions.approval {
        Some(on) => {
            let focused = register_focus_stop(
                "communities-settings-approval",
                &approval_label,
                CommunitiesAction::SetPermission(Permission::Approval, !on),
            );
            let node = a11y::switch(approval_label, on);
            node.apply(
                approval_row
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
                    .child(switch(theme, on))
                    .on_click(crate::r#virtual::dispatch(
                        weak,
                        on_action,
                        CommunitiesAction::SetPermission(Permission::Approval, !on),
                        false,
                    )),
            )
            .into_any_element()
        }
        // Unreported: the unknown mark stands where the
        // switch would, and the row answers no tap.
        None => approval_row
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.type_scale.body2))
                    .text_color(colors.text_faint.gpui())
                    .child("-"),
            )
            .into_any_element(),
    });
    for (id, title_key, permission, current) in [
        (
            "communities-settings-announce",
            "profile.send_messages_permission",
            Permission::Announce,
            permissions.announce,
        ),
        (
            "communities-settings-locked",
            "profile.edit_group_info_permission",
            Permission::Locked,
            permissions.locked,
        ),
        (
            "communities-settings-add",
            "profile.add_members_permission",
            Permission::MemberAddAdminsOnly,
            permissions.member_add_admins_only,
        ),
        (
            "communities-settings-link",
            "profile.share_link_permission",
            Permission::MemberLinkAdminsOnly,
            permissions.member_link_admins_only,
        ),
    ] {
        body = body.child(permission_radios(
            theme, locale, id, title_key, permission, current, weak, on_action,
        ));
    }
    body
}

fn home_item<T: 'static>(
    theme: Theme,
    locale: Locale,
    item: &HomeItem,
    weak: &gpui::WeakEntity<T>,
    on_action: CommunitiesHandler<T>,
) -> AnyElement {
    let colors = theme.colors;
    match item {
        HomeItem::Description { shown, expanded, needs_toggle } => {
            // The toggle rides inline at the end of the
            // text, accent on the same body rung, and the
            // whole label takes the tap, the egui layout
            // job. It never stands as its own row under
            // the description.
            let label = needs_toggle.then(|| {
                s(if *expanded { "community.show_less" } else { "community.read_more" }, locale)
                    .to_owned()
            });
            let (text, toggle_range) = description_paint(shown, label.as_deref());
            let mut styled = StyledText::new(text);
            if let Some(range) = toggle_range {
                styled = styled.with_highlights([(
                    range,
                    HighlightStyle {
                        color: Some(gpui::rgb_to_hsla(colors.accent.gpui())),
                        ..Default::default()
                    },
                )]);
            }
            let block = div()
                .max_w_full()
                .px(px(theme.spacing.s4))
                .pt(px(theme.spacing.s3))
                .text_size(px(theme.type_scale.body2))
                .line_height(px(theme.type_scale.leading_body2))
                .text_color(colors.text_secondary.gpui())
                .child(styled);
            match label {
                Some(label) => {
                    let focused = register_focus_stop(
                        "communities-desc-toggle",
                        &label,
                        CommunitiesAction::ToggleDescription,
                    );
                    let node = a11y::disclosure_button(label, *expanded);
                    let block = block
                        .id("communities-desc-toggle")
                        .cursor_pointer()
                        .when(focused, |block| {
                            block.border_2().border_color(colors.focus_ring.gpui())
                        })
                        .on_click(crate::r#virtual::dispatch(
                            weak,
                            on_action,
                            CommunitiesAction::ToggleDescription,
                            false,
                        ));
                    node.apply(block).into_any_element()
                }
                None => block.into_any_element(),
            }
        }
        HomeItem::Section(label) => section_label(theme, label.clone()).into_any_element(),
        HomeItem::Caption(text) => div()
            .max_w_full()
            .px(px(theme.spacing.s4))
            .pb(px(theme.spacing.s1))
            .text_size(px(theme.type_scale.caption))
            .line_height(px(theme.type_scale.leading_caption))
            .text_color(colors.text_faint.gpui())
            .child(text.clone())
            .into_any_element(),
        HomeItem::Group {
            id,
            group,
            announcement,
            subtitle,
            trailing,
            action,
            position,
            total,
        } => group_row(
            theme,
            locale,
            *id,
            group,
            *announcement,
            subtitle.clone(),
            *trailing,
            action.clone(),
            *position,
            *total,
            false,
            weak,
            on_action,
        )
        .into_any_element(),
        HomeItem::ArchiveToggle { open } => {
            let label = s("community.see_archive", locale).to_owned();
            let focused = register_focus_stop(
                "communities-see-archive",
                &label,
                CommunitiesAction::ToggleArchive,
            );
            let node = a11y::disclosure_button(label.clone(), *open);
            let expander = div()
                .id("communities-see-archive")
                .min_h(px(40.0))
                .px(px(theme.spacing.s4))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .cursor_pointer()
                .hover(|style| style.bg(colors.bg_search.gpui()))
                .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
                .child(icons::element(
                    if *open { Icon::ChevronUp } else { Icon::ChevronDown },
                    icons::SIZE_MENU,
                    colors.text_secondary,
                    false,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .whitespace_nowrap()
                        .text_size(px(theme.type_scale.body2))
                        .text_color(colors.text_secondary.gpui())
                        .child(label),
                )
                .on_click(crate::r#virtual::dispatch(
                    weak,
                    on_action,
                    CommunitiesAction::ToggleArchive,
                    false,
                ));
            node.apply(expander).into_any_element()
        }
        HomeItem::GroupsEmpty(load) => match load {
            LoadState::Loading => loading_rows(theme, 3).into_any_element(),
            LoadState::Failed(message) => div()
                .px(px(theme.spacing.s6))
                .py(px(theme.spacing.s5))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(
                    div()
                        .max_w_full()
                        .text_center()
                        .text_size(px(theme.type_scale.body2))
                        .line_height(px(theme.type_scale.leading_body2))
                        .text_color(colors.text_secondary.gpui())
                        .child(message.clone()),
                )
                .child(pill_button(
                    theme,
                    "communities-home-retry",
                    s("notice.retry", locale).to_owned(),
                    true,
                    false,
                    false,
                    CommunitiesAction::RetryLoad,
                    weak,
                    on_action,
                ))
                .into_any_element(),
            LoadState::Ready => div()
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s3))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s3))
                .child(icons::element(Icon::Group, icons::SIZE_LARGE, colors.text_faint, false))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(theme.type_scale.body2))
                        .line_height(px(theme.type_scale.leading_body2))
                        .text_color(colors.text_secondary.gpui())
                        .child(s("community.no_groups", locale).to_owned()),
                )
                .into_any_element(),
        },
        HomeItem::Member { member, own_admin, is_self, position, total } => member_row(
            theme, locale, member, *own_admin, *is_self, *position, *total, weak, on_action,
        )
        .into_any_element(),
        HomeItem::AndMore(text) => div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s2))
            .overflow_hidden()
            .truncate()
            .whitespace_nowrap()
            .text_size(px(theme.type_scale.caption))
            .line_height(px(theme.type_scale.leading_caption))
            .text_color(colors.text_faint.gpui())
            .child(text.clone())
            .into_any_element(),
        HomeItem::Exit => div()
            .px(px(theme.spacing.s4))
            .pt(px(theme.spacing.s4))
            .flex()
            .child(pill_button(
                theme,
                "communities-exit",
                s("profile.exit_community", locale).to_owned(),
                true,
                false,
                true,
                CommunitiesAction::AskExit,
                weak,
                on_action,
            ))
            .into_any_element(),
        HomeItem::Invite { link } => {
            let mut body = div()
                .flex()
                .flex_col()
                .child(section_label(theme, s("community.invite", locale).to_owned()));
            body = match link {
                Some(link) => body
                    .child(
                        div()
                            .px(px(theme.spacing.s4))
                            .pb(px(theme.spacing.s2))
                            .overflow_hidden()
                            .truncate()
                            .whitespace_nowrap()
                            .text_size(px(theme.type_scale.caption))
                            .line_height(px(theme.type_scale.leading_caption))
                            .text_color(colors.text_faint.gpui())
                            .child(link.clone()),
                    )
                    .child(
                        div()
                            .px(px(theme.spacing.s4))
                            .flex()
                            .flex_wrap()
                            .gap(px(theme.spacing.s2))
                            .child(pill_button(
                                theme,
                                "communities-copy-invite",
                                s("profile.copy_link", locale).to_owned(),
                                true,
                                false,
                                false,
                                CommunitiesAction::CopyInvite(link.clone()),
                                weak,
                                on_action,
                            ))
                            .child(pill_button(
                                theme,
                                "communities-reset-invite",
                                s("profile.reset_link", locale).to_owned(),
                                true,
                                false,
                                false,
                                CommunitiesAction::ResetInvite,
                                weak,
                                on_action,
                            )),
                    ),
                None => body.child(div().px(px(theme.spacing.s4)).flex().child(pill_button(
                    theme,
                    "communities-show-invite",
                    s("profile.show_link", locale).to_owned(),
                    true,
                    false,
                    false,
                    CommunitiesAction::FetchInvite,
                    weak,
                    on_action,
                ))),
            };
            body.into_any_element()
        }
        HomeItem::Settings { permissions } => {
            settings_section(theme, locale, *permissions, weak, on_action).into_any_element()
        }
        HomeItem::ManageHead => div()
            .flex()
            .flex_col()
            .child(section_label(theme, s("community.manage_groups", locale).to_owned()))
            .child(div().px(px(theme.spacing.s4)).flex().child(pill_button(
                theme,
                "communities-link-group",
                s("community.link_group", locale).to_owned(),
                true,
                false,
                false,
                CommunitiesAction::ToggleLinkPicker,
                weak,
                on_action,
            )))
            .into_any_element(),
        HomeItem::NoCandidates => div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s3))
            .flex()
            .items_center()
            .gap(px(theme.spacing.s3))
            .child(icons::element(Icon::Group, icons::SIZE_LARGE, colors.text_faint, false))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(theme.type_scale.body2))
                    .line_height(px(theme.type_scale.leading_body2))
                    .text_color(colors.text_secondary.gpui())
                    .child(s("community.no_link_candidates", locale).to_owned()),
            )
            .into_any_element(),
        HomeItem::SubgroupForm { name, pending, focused } => div()
            .px(px(theme.spacing.s4))
            .pt(px(theme.spacing.s3))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.s2))
            .child(text_field(
                theme,
                locale,
                "communities-subgroup-name",
                s("community.new_subgroup", locale).to_owned(),
                "",
                name,
                false,
                !pending,
                Field::SubgroupName,
                *focused,
                weak,
                on_action,
            ))
            .child(div().flex().child(pill_button(
                theme,
                "communities-create-subgroup",
                s("community.create_subgroup", locale).to_owned(),
                !pending && !name.trim().is_empty(),
                false,
                false,
                CommunitiesAction::SubmitSubgroup,
                weak,
                on_action,
            )))
            .into_any_element(),
        HomeItem::Danger => div()
            .px(px(theme.spacing.s4))
            .pt(px(theme.spacing.s5))
            .flex()
            .flex_wrap()
            .gap(px(theme.spacing.s2))
            .child(pill_button(
                theme,
                "communities-deactivate",
                s("community.deactivate", locale).to_owned(),
                true,
                false,
                true,
                CommunitiesAction::AskDeactivate,
                weak,
                on_action,
            ))
            .child(pill_button(
                theme,
                "communities-exit-admin",
                s("profile.exit_community", locale).to_owned(),
                true,
                false,
                true,
                CommunitiesAction::AskExit,
                weak,
                on_action,
            ))
            .into_any_element(),
    }
}

/// The community home body under its header. The bool
/// carries the same scroller contract as the overview:
/// past the virtualization line the flattened items ride
/// the variable height window as the one child, below
/// it they stand as direct children of the panel
/// scroll with the child the Tab ring stands on.
fn home_body<T: 'static>(
    props: &CommunitiesProps<'_>,
    community: &Community,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> (Vec<AnyElement>, Option<usize>, bool) {
    let theme = props.theme;
    let locale = props.locale;
    let weak = cx.entity().downgrade();
    // The items cache reuses the standing flattening
    // while every leg it reads stands, so a repaint
    // clones no group or member row.
    let items = home_items_cached(props, community, || home_items(props, community));
    if crate::r#virtual::virtualizes(items.len()) {
        // Keyed by community: another home opens at the
        // top; the revision remeasures the same-length
        // changes (description expanded above all).
        let revision = (
            props.state.desc_expanded(&community.id),
            props.state.archive_open(&community.id),
            props.state.add_group_open(&community.id),
            props.state.link_picker_open,
            community.description.as_deref(),
            community.invite_link.is_some(),
            community.permissions,
            community
                .groups
                .iter()
                .chain(community.other_groups.iter())
                .map(|group| group.id.as_str())
                .collect::<Vec<_>>(),
            community.members.iter().map(|member| member.address.as_str()).collect::<Vec<_>>(),
            props.state.joining_groups.clone(),
        );
        props.state.home_scroll.sync_keyed(items.len(), community.id.as_str(), revision);
        let focused_stop = collecting_focused_stop();
        let harvest = items.clone();
        let harvest_weak = weak.clone();
        let body = div().flex_1().min_h(px(0.0)).child(
            gpui::list(props.state.home_scroll.state(), move |index, _window, _app| {
                collect_closure_ring(focused_stop.as_deref(), || {
                    home_item(theme, locale, &items[index], &weak, on_action)
                })
            })
            .size_full(),
        );
        // The list closure runs after the shell
        // collection closes, so harvest every item's
        // focus stops here in painted order, off-screen
        // items included. The harvest cache builds each
        // item once per standing home and replays its
        // stops on later frames, the items identity
        // answering before any key walk; the window
        // paint then only answers the captured ring.
        if focus_collection_active() {
            let build_items = harvest.clone();
            let stops = harvest_home_stops(locale, &harvest, move |index| {
                let _ = home_item(theme, locale, &build_items[index], &harvest_weak, on_action);
            });
            // Tab landing on a home item stop reveals
            // that item, the overview blocks' rule.
            let focused = collecting_focused_stop();
            let focused_item = focused
                .as_deref()
                .and_then(|id| stops.iter().find(|(stop, _)| &*stop.id == id).map(|(_, item)| *item));
            props
            .state
            .home_scroll
            .reveal_focused_named(focused_item, collecting_focused_name());
        }
        return (vec![body.into_any_element()], None, true);
    }
    let mut children = Vec::new();
    let mut focused_child = None;
    for item in items.iter() {
        let (child, ring) = standing_child(|| home_item(theme, locale, item, &weak, on_action));
        if ring && focused_child.is_none() {
            focused_child = Some(children.len());
        }
        children.push(child);
    }
    (children, focused_child, false)
}

// ----------------------------------------------------------------
// Create page
// ----------------------------------------------------------------

/// An in-flight form's status line: the operation in
/// its own catalog words, ellipsized, announced as a
/// status. The honest in-place signal while a submit
/// runs, never a toast claiming an outcome early.
fn pending_line(theme: Theme, id: &'static str, text: String) -> Stateful<Div> {
    let node = a11y::status(text.clone());
    node.apply(
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(theme.spacing.s2))
            .child(icons::element(
                Icon::Update,
                icons::SIZE_ROW,
                theme.colors.text_secondary,
                false,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .truncate()
                    .whitespace_nowrap()
                    .text_size(px(theme.type_scale.body2))
                    .text_color(theme.colors.text_secondary.gpui())
                    .child(text),
            ),
    )
}

/// The New community page: photo step, name,
/// description, the two native notes, Cancel and Create
/// community. The photo step paints only with a backend
/// behind it, the egui rule; in the demo the form stands
/// without it. Create rests until a name stands and
/// while a create is in flight, whose status line
/// stands in place of any outcome claim.
fn create_body<T: 'static>(
    props: &CommunitiesProps<'_>,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let state = props.state;
    let mut children = Vec::new();
    let mut focused_child = None;
    if props.live_mode {
        push_spaced_piece(
            &mut children,
            &mut focused_child,
            theme.spacing.s4,
            theme.spacing.s3,
            theme.spacing.s3,
            || {
        let label = s("community.add_photo", locale).to_owned();
        let photo_focused = !state.create_pending
            && register_focus_stop(
                "communities-create-photo",
                &label,
                CommunitiesAction::PickCreatePhoto,
            );
        let node = a11y::button(label.clone()).with_disabled(state.create_pending);
        let disc: AnyElement = match props.create_photo {
            Some(source) => avatar(theme, "", crate::avatar::seed_for(""), Some(source), CREATE_PHOTO),
            None => div()
                .size(px(CREATE_PHOTO))
                .flex_none()
                .rounded_full()
                .bg(colors.bg_tile.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element(
                    Icon::PhotoCamera,
                    icons::SIZE_LARGE,
                    colors.text_secondary,
                    false,
                ))
                .into_any_element(),
        };
        let mut step = div()
            .id("communities-create-photo")
            .flex()
            .flex_col()
            .items_center()
            .gap(px(theme.spacing.s1))
                    .when(photo_focused, |step| {
                        step.border_2().border_color(colors.focus_ring.gpui())
                    })
            .child(disc)
            .child(
                div()
                    .max_w_full()
                    .overflow_hidden()
                    .truncate()
                    .whitespace_nowrap()
                    .text_size(px(theme.type_scale.caption))
                    .text_color(colors.accent.gpui())
                    .child(label),
            );
        if !state.create_pending {
                    step = step.cursor_pointer().on_click(cx.listener(
                        move |this, _event, _window, cx| {
                on_action(this, CommunitiesAction::PickCreatePhoto, cx);
                        },
                    ));
        }

                node.apply(step).into_any_element()
            },
        );
    }
    push_spaced_piece(
        &mut children,
        &mut focused_child,
        theme.spacing.s4,
        theme.spacing.s3,
        theme.spacing.s3,
        || {
            text_field(
            theme,
            locale,
            "communities-create-name",
            s("community.name_label", locale).to_owned(),
            "",
            &state.create_name,
            false,
            !state.create_pending,
            Field::CreateName,
            state.focused,
            &cx.entity().downgrade(),
            on_action,
            )
            .into_any_element()
        },
    );
    push_spaced_piece(
        &mut children,
        &mut focused_child,
        theme.spacing.s4,
        theme.spacing.s3,
        theme.spacing.s3,
        || {
            text_field(
            theme,
            locale,
            "communities-create-description",
            s("community.description_label", locale).to_owned(),
            "",
            &state.create_description,
            true,
            !state.create_pending,
            Field::CreateDescription,
            state.focused,
            &cx.entity().downgrade(),
            on_action,
            )
            .into_any_element()
        },
    );
    for (icon, key) in [
        (Icon::Megaphone, "community.create_note_announcements"),
        (Icon::Group, "community.create_note_groups"),
    ] {
        push_spaced_piece(
            &mut children,
            &mut focused_child,
            theme.spacing.s4,
            theme.spacing.s3,
            theme.spacing.s3,
            || {
            div()
                .flex()
                .items_start()
                .gap(px(theme.spacing.s2))
                .child(icons::element(icon, icons::SIZE_ROW, colors.text_faint, false))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(theme.type_scale.caption))
                        .line_height(px(theme.type_scale.leading_caption))
                        .text_color(colors.text_secondary.gpui())
                        .child(s(key, locale).to_owned()),
                    )
                    .into_any_element()
            },
        );
    }
    if let Some(error) = &state.create_error {
        push_spaced_piece(
            &mut children,
            &mut focused_child,
            theme.spacing.s4,
            theme.spacing.s3,
            theme.spacing.s3,
            || error_line(theme, locale, "communities-create-error", error).into_any_element(),
        );
    }
    if state.create_pending {
        push_spaced_piece(
            &mut children,
            &mut focused_child,
            theme.spacing.s4,
            theme.spacing.s3,
            theme.spacing.s3,
            || {
                pending_line(
            theme,
            "communities-create-pending",
            sf("community.creating", locale, "name", state.create_name.trim()),
                )
                .into_any_element()
            },
        );
    }
    push_spaced_piece(
        &mut children,
        &mut focused_child,
        theme.spacing.s4,
        theme.spacing.s3,
        theme.spacing.s3,
        || {
        div()
            .pt(px(theme.spacing.s5))
            .flex()
            .items_center()
            .justify_between()
            .child(pill_button(
                theme,
                "communities-create-cancel",
                s("common.cancel", locale).to_owned(),
                !state.create_pending,
                false,
                false,
                CommunitiesAction::Back,
                &cx.entity().downgrade(),
                on_action,
            ))
            .child(pill_button(
                theme,
                "communities-create-submit",
                s("community.create", locale).to_owned(),
                !state.create_pending && state.create_draft().is_some(),
                true,
                false,
                CommunitiesAction::SubmitCreate,
                &cx.entity().downgrade(),
                on_action,
                ))
                .into_any_element()
        },
    );
    (children, focused_child)
}

// ----------------------------------------------------------------
// Sheets
// ----------------------------------------------------------------

/// A dialog sheet over the panel: scrim, centered card
/// at the dialog radius, title row with the close
/// control. The X closes; Escape and backdrop dismissal
/// are the shell's, through the same CloseSheet action.
/// The body pieces stand direct in the tracked sheet
/// scroll, keyed by the standing sheet and its
/// subject, so a Tab landing on a sheet control
/// reveals it below the fold once per landing and
/// another sheet opens at the top; a ring on the
/// close control clears the landing.
fn sheet<T: 'static>(
    props: &CommunitiesProps<'_>,
    title: String,
    alert: bool,
    body: (Vec<AnyElement>, Option<usize>),
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let (body, focused_child) = body;
    props.state.sheet_scroll.reset_for(&props.state.sheet);
    if focus_collection_active() {
        props
            .state
            .sheet_scroll
            .reveal_focused_child_named(focused_child, collecting_focused_name());
    }
    let node = if alert { a11y::alert_dialog(title.clone()) } else { a11y::dialog(title.clone()) };
    let card = div()
        .id("communities-sheet-card")
        .w(px(sheet_card_width(theme)))
        .max_h(px(640.0))
        .flex()
        .flex_col()
        .rounded(px(theme.radius.dialog))
        .bg(colors.popup.gpui())
        .shadow_lg()
        .child(
            div()
                .px(px(theme.spacing.s6))
                .pt(px(theme.spacing.s6))
                .pb(px(theme.spacing.s2))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme.spacing.s3))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .whitespace_nowrap()
                        .text_size(px(theme.type_scale.dialog_title))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.text_primary.gpui())
                        .child(title),
                )
                .child(icon_button(
                    theme,
                    "communities-sheet-close-0",
                    Icon::X,
                    s("common.close", props.locale).to_owned(),
                    colors.text_secondary,
                    CommunitiesAction::CloseSheet,
                    &cx.entity().downgrade(),
                    on_action,
                )),
        )
        .child(
            div()
                .id("communities-sheet-scroll")
                .overflow_y_scroll()
                .track_scroll(props.state.sheet_scroll.handle())
                .px(px(theme.spacing.s6))
                .pb(px(theme.spacing.s6))
                .flex()
                .flex_col()
                .children(body),
        );
    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(colors.modal_backdrop.gpui())
        .child(node.apply(card))
}

/// One menu row: glyph, label, whole row tappable.
#[allow(clippy::too_many_arguments)]
fn menu_row<T: 'static>(
    props: &CommunitiesProps<'_>,
    id: impl Into<String>,
    icon: Icon,
    label: String,
    danger: bool,
    action: CommunitiesAction,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let id = id.into();
    let focused = register_focus_stop(&id, &label, action.clone());
    let node = a11y::menu_item(label.clone(), false);
    let ink = if danger { colors.danger } else { colors.text_primary };
    let row = div()
        .id(id)
        .min_h(px(48.0))
        .px(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .rounded(px(theme.radius.micro))
        .cursor_pointer()
        .hover(|style| style.bg(colors.bg_search.gpui()))
        .when(focused, |row| row.border_2().border_color(colors.focus_ring.gpui()))
        .child(icons::element(icon, icons::SIZE_MENU, ink, false))
        .child(
            div().flex_1().text_size(px(theme.type_scale.body)).text_color(ink.gpui()).child(label),
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            on_action(this, action.clone(), cx);
        }));
    div().child(node.apply(row))
}

/// The invite preview card: photo or tile, name, member
/// count, description and creator, in that order. It
/// paints only for the exact link typed. The name and
/// creator ellipsize on one line and the description
/// collapses with an ellipsis at the home description's
/// cap, so a long invite never widens or floods the
/// dialog; a blank title or creator paints no line at
/// all rather than an invented name.
fn join_preview_card(props: &CommunitiesProps<'_>, preview: &InvitePreview) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let leading: AnyElement = crate::avatar::seeded_bytes_state(
        theme,
        &preview.title,
        if preview.community {
            crate::avatar::AvatarKind::Community
        } else {
            crate::avatar::AvatarKind::Group
        },
        &preview.photo,
        44.0,
        preview.avatar_seed,
    );
    let title = preview.title.trim();
    let mut card = div()
        .w_full()
        .min_w(px(0.0))
        .overflow_hidden()
        .p(px(theme.spacing.s3))
        .rounded(px(theme.radius.panel))
        .bg(colors.bg_panel_alt.gpui())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s2))
        .child(
            div().flex().items_center().gap(px(theme.spacing.s3)).child(leading).child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.half))
                    .children((!title.is_empty()).then(|| {
                        div()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .truncate()
                            .whitespace_nowrap()
                            .text_size(px(theme.type_scale.body2))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text_primary.gpui())
                            .child(title.to_owned())
                    }))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .truncate()
                            .whitespace_nowrap()
                            .text_size(px(theme.type_scale.caption))
                            .text_color(colors.text_secondary.gpui())
                            .child(sf(
                                "groups.join_preview_members",
                                locale,
                                "count",
                                &preview.member_count.to_string(),
                            )),
                    ),
            ),
        );
    if let Some(description) =
        preview.description.as_deref().map(str::trim).filter(|text| !text.is_empty())
    {
        card = card.child(
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_size(px(theme.type_scale.caption))
                .line_height(px(theme.type_scale.leading_caption))
                .text_color(colors.text_secondary.gpui())
                .child(collapsed_description(description)),
        );
    }
    if let Some(creator) =
        preview.creator_label.as_deref().map(str::trim).filter(|text| !text.is_empty())
    {
        card = card.child(
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .truncate()
                .whitespace_nowrap()
                .text_size(px(theme.type_scale.caption))
                .text_color(colors.text_faint.gpui())
                .child(sf("groups.join_preview_creator", locale, "name", creator)),
        );
    }
    card
}

/// The Join group dialog: one invite link field, the
/// live-only note under it without a session (the
/// unavailable state stated in place, with no primary
/// button at all), the checking or joining line, the
/// preview card and the inline error in that order,
/// then Cancel and, live only, the two-step primary
/// resting with no link typed or while its check or
/// the join itself runs.
fn join_sheet<T: 'static>(
    props: &CommunitiesProps<'_>,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let state = props.state;
    let mut children = Vec::new();
    let mut focused_child = None;
    push_spaced_piece(&mut children, &mut focused_child, 0.0, 0.0, theme.spacing.s3, || {
        text_field(
            theme,
            locale,
            "communities-join-link",
            s("groups.join_label", locale).to_owned(),
            "https://chat.whatsapp.com/...",
            &state.join_link,
            false,
            !state.join_pending,
            Field::JoinLink,
            state.focused,
            &cx.entity().downgrade(),
            on_action,
        )
        .into_any_element()
    });
    if !props.live_mode {
        // The live-only note under the field in the faint
        // rung, the egui dialog; the primary button does
        // not paint at all without a live session, it
        // never stands disabled.
        push_spaced_piece(&mut children, &mut focused_child, 0.0, 0.0, theme.spacing.s3, || {
            div()
                .text_size(px(theme.type_scale.caption))
                .line_height(px(theme.type_scale.leading_caption))
                .text_color(colors.text_faint.gpui())
                .child(s("groups.join_live_only", locale).to_owned())
                .into_any_element()
        });
    }
    if state.join_preview_pending() {
        push_spaced_piece(&mut children, &mut focused_child, 0.0, 0.0, theme.spacing.s3, || {
            pending_line(
                theme,
                "communities-join-checking",
                s("groups.join_preview_checking", locale).to_owned(),
            )
            .into_any_element()
        });
    }
    if state.join_pending {
        let name = state
            .join_preview
            .as_ref()
            .map(|preview| preview.title.trim())
            .filter(|title| !title.is_empty());
        push_spaced_piece(&mut children, &mut focused_child, 0.0, 0.0, theme.spacing.s3, || {
            pending_line(
                theme,
                "communities-join-pending",
                match name {
                    Some(name) => sf("community.joining", locale, "name", name),
                    None => s("groups.join", locale).to_owned(),
                },
            )
            .into_any_element()
        });
    }
    if state.join_preview_showing() {
        if let Some(preview) = &state.join_preview {
            push_spaced_piece(
                &mut children,
                &mut focused_child,
                0.0,
                0.0,
                theme.spacing.s3,
                || join_preview_card(props, preview).into_any_element(),
            );
        }
    }
    if let Some(error) = &state.join_error {
        push_spaced_piece(&mut children, &mut focused_child, 0.0, 0.0, theme.spacing.s3, || {
            error_line(theme, locale, "communities-join-error", error).into_any_element()
        });
    }
    push_spaced_piece(&mut children, &mut focused_child, 0.0, 0.0, theme.spacing.s3, || {
        let mut footer = div()
            .pt(px(theme.spacing.s2))
            .flex()
            .items_center()
            .justify_between()
            .child(pill_button(
                theme,
                "communities-join-cancel",
                s("common.cancel", locale).to_owned(),
                !state.join_pending,
                false,
                false,
                CommunitiesAction::CloseSheet,
                &cx.entity().downgrade(),
                on_action,
            ));
        if props.live_mode {
            footer = footer.child(pill_button(
                theme,
                "communities-join-submit",
                s(state.join_primary_key(), locale).to_owned(),
                state.join_primary_enabled(props.live_mode),
                true,
                false,
                CommunitiesAction::SubmitJoinLink,
                &cx.entity().downgrade(),
                on_action,
            ));
        }
        footer.into_any_element()
    });
    sheet(
        props,
        s("groups.join_title", locale).to_owned(),
        false,
        (children, focused_child),
        cx,
        on_action,
    )
}

/// A confirmation sheet: body line, Cancel and the
/// confirming pill.
#[allow(clippy::too_many_arguments)]
fn confirm_sheet<T: 'static>(
    props: &CommunitiesProps<'_>,
    title: String,
    body_text: Option<String>,
    confirm_label: String,
    action: CommunitiesAction,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    let mut children = Vec::new();
    let mut focused_child = None;
    if let Some(text) = body_text {
        push_spaced_piece(&mut children, &mut focused_child, 0.0, 0.0, theme.spacing.s3, || {
            div()
                .text_size(px(theme.type_scale.dialog_body))
                .line_height(px(theme.type_scale.leading_body))
                .text_color(colors.text_secondary.gpui())
                .child(text)
                .into_any_element()
        });
    }
    push_spaced_piece(&mut children, &mut focused_child, 0.0, 0.0, theme.spacing.s3, || {
        div()
            .pt(px(theme.spacing.s2))
            .flex()
            .items_center()
            .justify_between()
            .child(pill_button(
                theme,
                "communities-confirm-cancel",
                s("common.cancel", locale).to_owned(),
                true,
                false,
                false,
                CommunitiesAction::CloseSheet,
                &cx.entity().downgrade(),
                on_action,
            ))
            .child(pill_button(
                theme,
                "communities-confirm-submit",
                confirm_label,
                true,
                true,
                true,
                action,
                &cx.entity().downgrade(),
                on_action,
            ))
            .into_any_element()
    });
    sheet(props, title, true, (children, focused_child), cx, on_action)
}

/// Whether a parked sheet's subject and the authority
/// it needs still stand in the data painting now. Live
/// updates can land under an open sheet: the member is
/// removed by another admin, the group is unlinked, the
/// community is deactivated or left on the phone, or
/// own admin is revoked. The menus already resolve
/// their subject or paint nothing; the confirmations
/// painted on regardless, naming an empty community
/// and dispatching against a subject that is gone, so
/// every sheet but the join dialog answers here first.
/// Unlink, member and deactivate sheets are admin
/// doors, the egui sections that open them; leaving
/// needs only the community itself.
fn sheet_subject_stands(
    sheet: &Sheet,
    community: Option<&Community>,
    is_self: impl Fn(&str) -> bool,
) -> bool {
    let group_stands = |group_id: &str| {
        community.is_some_and(|community| {
            community.own_admin && community.groups.iter().any(|group| group.id == group_id)
        })
    };
    let member_stands = |address: &str| {
        community.is_some_and(|community| {
            community.own_admin
                && !is_self(address)
                && community.members.iter().any(|member| member.address == address)
        })
    };
    match sheet {
        Sheet::None | Sheet::JoinLink | Sheet::OverviewMenu => true,
        Sheet::GroupMenu { group_id } | Sheet::ConfirmUnlink { group_id, .. } => {
            group_stands(group_id)
        }
        Sheet::MemberMenu { address } | Sheet::ConfirmRemoveMember { address, .. } => {
            member_stands(address)
        }
        Sheet::ConfirmDeactivate => community.is_some_and(|community| community.own_admin),
        Sheet::ConfirmExit => community.is_some(),
    }
}

fn render_sheet<T: 'static>(
    props: &CommunitiesProps<'_>,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Option<Div> {
    let locale = props.locale;
    if !sheet_subject_stands(&props.state.sheet, props.open_community(), |address| {
        props.is_self(address)
    }) {
        props.state.sheet_scroll.reset_top();
        return None;
    }
    match &props.state.sheet {
        Sheet::None => {
            props.state.sheet_scroll.reset_top();
            None
        }
        Sheet::JoinLink => Some(join_sheet(props, cx, on_action)),
        Sheet::OverviewMenu => {
            // The mobile kebab menu whole: the create
            // and join doors the desktop header paints
            // as its outline plus and link seats, so
            // the one kebab seat loses neither door.
            let mut children = Vec::new();
            let mut focused_child = None;
            push_standing_piece(&mut children, &mut focused_child, || {
                menu_row(
                    props,
                    "communities-overview-menu-0",
                    Icon::Plus,
                    s("community.new", locale).to_owned(),
                    false,
                    CommunitiesAction::OpenCreate,
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                menu_row(
                    props,
                    "communities-overview-menu-1",
                    Icon::Link,
                    s("groups.join_title", locale).to_owned(),
                    false,
                    CommunitiesAction::OpenJoinLink,
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            Some(sheet(
                props,
                s("communities.title", locale).to_owned(),
                false,
                (children, focused_child),
                cx,
                on_action,
            ))
        }
        Sheet::GroupMenu { group_id } => {
            let community = props.open_community()?;
            let group = community.groups.iter().find(|g| &g.id == group_id)?;
            let mut children = Vec::new();
            let mut focused_child = None;
            push_standing_piece(&mut children, &mut focused_child, || {
                menu_row(
                    props,
                    "communities-group-menu-0",
                    Icon::Delete,
                    s("community.unlink_group", locale).to_owned(),
                    true,
                    CommunitiesAction::AskUnlink {
                        group_id: group.id.clone(),
                        name: group.title.clone(),
                    },
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            Some(sheet(
                props,
                group.title.clone(),
                false,
                (children, focused_child),
                cx,
                on_action,
            ))
        }
        Sheet::MemberMenu { address } => {
            let community = props.open_community()?;
            let member = community.members.iter().find(|m| &m.address == address)?;
            let (label_key, op) = if member.admin {
                ("profile.remove_admin", MemberOp::Demote)
            } else {
                ("profile.make_admin", MemberOp::Promote)
            };
            let mut children = Vec::new();
            let mut focused_child = None;
            push_standing_piece(&mut children, &mut focused_child, || {
                menu_row(
                    props,
                    "communities-member-menu-0",
                    Icon::Shield,
                    s(label_key, locale).to_owned(),
                    false,
                    CommunitiesAction::MemberOp { address: member.address.clone(), op },
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                menu_row(
                    props,
                    "communities-member-menu-1",
                    Icon::Delete,
                    s("community.remove_from_community", locale).to_owned(),
                    true,
                    CommunitiesAction::AskRemoveMember {
                        address: member.address.clone(),
                        name: member.label.clone(),
                    },
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            Some(sheet(
                props,
                member.label.clone(),
                false,
                (children, focused_child),
                cx,
                on_action,
            ))
        }
        Sheet::ConfirmUnlink { .. }
        | Sheet::ConfirmRemoveMember { .. }
        | Sheet::ConfirmDeactivate
        | Sheet::ConfirmExit => {
            let community_name = props.open_community()?.name.clone();
            let (title, body, confirm_label) =
                props.state.sheet.confirm_text(locale, &community_name)?;
            let action = match &props.state.sheet {
                Sheet::ConfirmUnlink { group_id, .. } => {
                    CommunitiesAction::UnlinkGroup(group_id.clone())
                }
                Sheet::ConfirmRemoveMember { address, .. } => {
                    CommunitiesAction::RemoveMember(address.clone())
                }
                Sheet::ConfirmDeactivate => CommunitiesAction::Deactivate,
                _ => CommunitiesAction::ExitCommunity,
            };
            Some(confirm_sheet(props, title, body, confirm_label, action, cx, on_action))
        }
    }
}

// ----------------------------------------------------------------
// Panel render
// ----------------------------------------------------------------

/// Panel header. Overview: title and, while any
/// community stands, the link seat and outline plus
/// at the right edge at the native width, the one
/// kebab seat below it (the empty state carries no
/// create door in either construction). Home: back,
/// the tile, name and group-count line. Create: back
/// and the page title.
fn panel_header<T: 'static>(
    props: &CommunitiesProps<'_>,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let theme = props.theme;
    let colors = theme.colors;
    let locale = props.locale;
    match &props.state.page {
        Page::Home { .. } => {
            let Some(community) = props.open_community() else {
                // The community vanished under the home:
                // paint the plain title and let the caller
                // close it through
                // `note_community_vanished`.
                return div()
                    .px(px(theme.spacing.s4))
                    .pt(px(theme.spacing.s4))
                    .pb(px(theme.spacing.s2))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s2))
                    .child(icon_button(
                        theme,
                        "communities-back-0",
                        Icon::ChevronLeft,
                        s("common.back", locale).to_owned(),
                        colors.text_primary,
                        CommunitiesAction::Back,
                        &cx.entity().downgrade(),
                        on_action,
                    ))
                    .child(
                        div()
                            .text_size(px(theme.type_scale.heading))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text_primary.gpui())
                            .child(s("communities.title", locale).to_owned()),
                    );
            };
            div()
                .px(px(theme.spacing.s4))
                .pt(px(theme.spacing.s3))
                .pb(px(theme.spacing.s2))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(icon_button(
                    theme,
                    "communities-back-0",
                    Icon::ChevronLeft,
                    s("common.back", locale).to_owned(),
                    colors.text_primary,
                    CommunitiesAction::Back,
                    &cx.entity().downgrade(),
                    on_action,
                ))
                .child(community_tile(theme, &community.name, community.avatar_seed, community.photo.as_ref(), TILE))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .gap(px(theme.spacing.half))
                        .child(
                            div()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .truncate()
                                .whitespace_nowrap()
                                .text_size(px(theme.type_scale.dialog_title))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.text_primary.gpui())
                                .child(community.name.clone()),
                        )
                        .child(
                            div()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .truncate()
                                .whitespace_nowrap()
                                .text_size(px(theme.type_scale.body2))
                                .line_height(px(theme.type_scale.leading_body2))
                                .text_color(colors.text_faint.gpui())
                                .child(community.subtitle(locale)),
                        ),
                )
                .child(icon_button(
                    theme,
                    "communities-join-link-0",
                    Icon::Link,
                    s("groups.join_title", locale).to_owned(),
                    colors.text_secondary,
                    CommunitiesAction::OpenJoinLink,
                    &cx.entity().downgrade(),
                    on_action,
                ))
        }
        Page::Overview if mobile_panel(theme) => {
            // The mobile overview header whole, measured
            // against the frozen Android frame: the
            // title at the dialog-title step on the
            // wider left seat, centred in the 48 pt
            // row with no top pad, and while any
            // community stands the one kebab seat at
            // the right edge in the primary ink, its
            // disc riding into the panel pad at the
            // frame's inset. The desktop link and
            // outline plus seats do not paint here;
            // their doors stand in the kebab menu.
            let mut row = div()
                .h(px(MOBILE_HEADER_H))
                .pl(px(theme.spacing.s4_5))
                .pr(px(theme.spacing.s4))
                .mr(px(-MOBILE_HEADER_SEAT_SHIFT))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .whitespace_nowrap()
                        .text_size(px(theme.type_scale.dialog_title))
                        // Regular, as the frozen frame
                        // stands (3 px median stem);
                        // semibold painted 5 px stems.
                        // The chat list brand title is
                        // the bold exception, not this
                        // destination title.
                        .font_weight(FontWeight::NORMAL)
                        .text_color(colors.text_primary.gpui())
                        .child(s("communities.title", locale).to_owned()),
                );
            if !props.communities.is_empty() {
                let label = i18n::t("conversation.more_options", locale).to_owned();
                let kebab_focused = register_focus_stop(
                    "communities-header-kebab",
                    &label,
                    CommunitiesAction::OpenOverviewMenu,
                );
                let node = a11y::button(label);
                let kebab = div()
                    .id("communities-header-kebab")
                    .size(px(40.0))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .when(kebab_focused, |kebab| {
                        kebab.border_2().border_color(colors.focus_ring.gpui())
                    })
                    .child(icons::element(
                        Icon::MoreVert,
                        MOBILE_HEADER_GLYPH,
                        colors.text_primary,
                        false,
                    ))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, CommunitiesAction::OpenOverviewMenu, cx);
                    }));
                row = row.child(node.apply(kebab));
            }
            row
        }
        Page::Overview | Page::Create => {
            let title_key = props.state.page.title_key().unwrap_or("communities.title");
            let mut row = div()
                .px(px(theme.spacing.s4))
                .pt(px(theme.spacing.s4))
                .pb(px(theme.spacing.s2))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2));
            if matches!(props.state.page, Page::Create) {
                row = row.child(icon_button(
                    theme,
                    "communities-back-0",
                    Icon::ChevronLeft,
                    s("common.back", locale).to_owned(),
                    colors.text_primary,
                    CommunitiesAction::Back,
                    &cx.entity().downgrade(),
                    on_action,
                ));
            }
            row = row.child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .truncate()
                    .text_size(px(theme.type_scale.heading))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text_primary.gpui())
                    .child(s(title_key, locale).to_owned()),
            );
            if matches!(props.state.page, Page::Overview) && !props.communities.is_empty() {
                // The outline plus circle, the native
                // create door beside the title.
                let label = s("community.new", locale).to_owned();
                let plus_focused = register_focus_stop(
                    "communities-header-plus",
                    &label,
                    CommunitiesAction::OpenCreate,
                );
                let node = a11y::button(label);
                let plus = div()
                    .id("communities-header-plus")
                    .size(px(40.0))
                    .flex_none()
                    .rounded_full()
                    .border_1()
                    .border_color(colors.border.gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.bg_search.gpui()))
                    .when(plus_focused, |plus| {
                        plus.border_2().border_color(colors.focus_ring.gpui())
                    })
                    .child(icons::element(Icon::Plus, icons::SIZE_MENU, colors.text_primary, false))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, CommunitiesAction::OpenCreate, cx);
                    }));
                row = row
                    .child(icon_button(
                        theme,
                        "communities-join-link-0",
                        Icon::Link,
                        s("groups.join_title", locale).to_owned(),
                        colors.text_secondary,
                        CommunitiesAction::OpenJoinLink,
                        &cx.entity().downgrade(),
                        on_action,
                    ))
                    .child(node.apply(plus));
            }
            row
        }
    }
}

/// The pinned Add group bar under the home, admins only:
/// the native placement, outside the scroll.
fn add_group_bar<T: 'static>(
    props: &CommunitiesProps<'_>,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Option<Div> {
    let community = props.open_community()?;
    if !community.own_admin {
        return None;
    }
    let theme = props.theme;
    Some(
        div()
            .px(px(theme.spacing.s4))
            .py(px(theme.spacing.s2_5))
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.colors.bg_panel.gpui())
            .border_t_1()
            .border_color(theme.colors.border.gpui())
            .child(pill_button(
                theme,
                "communities-add-group",
                format!("+ {}", s("community.add_group", props.locale)),
                true,
                true,
                false,
                CommunitiesAction::ToggleAddGroup,
                &cx.entity().downgrade(),
                on_action,
            )),
    )
}

/// The Communities panel: header, the open page, the
/// pinned Add group bar on an admin home, and whichever
/// sheet stands above. The caller places it as the left
/// panel (440pt) or the portrait pane.
pub fn render<T: 'static>(
    props: &CommunitiesProps<'_>,
    cx: &mut Context<T>,
    on_action: CommunitiesHandler<T>,
) -> Div {
    let theme = props.theme;
    // The overview and home hand back their standing
    // children and the child the Tab ring stands on
    // below the virtualization line, or their one
    // virtual body past it; the create page hands
    // back its pieces direct in the panel scroll the
    // same way, so a Tab landing reveals the piece
    // it rings, and the loading home stands as one
    // child with no landing to reveal.
    let (body, focused_child, virtualized): (Vec<AnyElement>, Option<usize>, bool) =
        match &props.state.page {
            Page::Overview => overview_body(props, cx, on_action),
            Page::Create => standing_page(create_body(props, cx, on_action)),
            Page::Home { .. } => match props.open_community() {
                Some(community) => home_body(props, community, cx, on_action),
                None => (vec![loading_rows(theme, 5).into_any_element()], None, false),
            },
        };
    let mut panel = div()
        .relative()
        .w(px(panel_width(theme)))
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.colors.bg_panel.gpui())
        .text_color(theme.colors.text_primary.gpui())
        .child(panel_header(props, cx, on_action));
    // Record the page identity at any count, so a home
    // that virtualized still breaks the standing key:
    // coming back below the line to another community
    // opens at the top, never at a stale offset.
    props.state.standing_scroll.reset_for(match &props.state.page {
        Page::Overview => ("communities-overview", ""),
        Page::Create => ("communities-create", ""),
        Page::Home { community_id } => ("communities-home", community_id.as_str()),
    });
    if focus_collection_active() {
        // Tab landing on a standing child or create
        // piece reveals it once, the virtual body's
        // rule; a virtualized body, the loading home
        // and a ring outside the children clear the
        // landing instead.
        props.state.standing_scroll.reveal_focused_child_named(
            if virtualized { None } else { focused_child },
            collecting_focused_name(),
        );
    }
    // A virtualized body owns its scroller; wrapping it
    // in the panel scroll would nest two scrollers and
    // paint the window at content height.
    panel = if virtualized {
        panel.children(body)
    } else {
        // Below the line the standing children scroll
        // here on the keyed handle above, direct in the
        // scroll body so the reveal answers for them.
        panel.child(
            div()
                .id("communities-scroll")
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(props.state.standing_scroll.handle())
                .flex()
                .flex_col()
                .pb(px(theme.spacing.s6))
                .children(body),
        )
    };
    if matches!(props.state.page, Page::Home { .. }) {
        if let Some(bar) = add_group_bar(props, cx, on_action) {
            panel = panel.child(bar);
        }
    }
    // The sheet paints inside the panel, so its stops
    // collect apart from the panel stops around them:
    // the nested collection carries the standing ring
    // in, and the parked stops are the shell's dialog
    // trap while the sheet stands over the panel.
    let focused = collecting_focused_stop();
    let (sheet, sheet_stops) =
        collect_focus_stops(focused.as_deref(), || render_sheet(props, cx, on_action));
    store_sheet_focus_stops(if sheet.is_some() { sheet_stops } else { Vec::new() });
    if let Some(sheet) = sheet {
        panel = panel.child(sheet);
    }
    panel
}

// ----------------------------------------------------------------
// Tests
// ----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: &str, archived: bool) -> GroupRow {
        GroupRow {
            id: id.to_owned(),
            title: format!("Group {id}"),
            preview: Some("preview".to_owned()),
            time: "18:42".to_owned(),
            unread: 0,
            mentions: 0,
            muted: false,
            pinned: false,
            archived,
            member_count: Some(12),
            avatar_seed: crate::avatar::seed_for(id),
            photo: None,
        }
    }

    fn community() -> Community {
        Community {
            id: "c1".to_owned(),
            name: "Weekend".to_owned(),
            description: None,
            avatar_seed: crate::avatar::seed_for("Weekend"),
            photo: None,
            announcement: Some(group("ann", false)),
            groups: vec![
                group("g1", false),
                group("g2", false),
                group("g3", false),
                group("g4", true),
            ],
            other_groups: vec![group("g5", false)],
            members: Vec::new(),
            own_admin: false,
            invite_link: None,
            link_candidates: Vec::new(),
            permissions: None,
        }
    }

    #[test]
    fn overview_snapshot_keeps_preview_and_see_all_gate() {
        let mut full = community();
        full.groups = (0..50).map(|i| group(&format!("g{i}"), i % 7 == 6)).collect();
        full.members = vec![MemberRow {
            address: "a".to_owned(),
            label: "A".to_owned(),
            detail: None,
            admin: false,
            member_label: None,
            photo: None,
        }];
        let slim = overview_snapshot(&full);
        let preview: Vec<&str> = slim.preview_groups().iter().map(|g| g.id.as_str()).collect();
        let full_preview: Vec<&str> = full.preview_groups().iter().map(|g| g.id.as_str()).collect();
        assert_eq!(preview, full_preview);
        assert_eq!(slim.has_more_groups(), full.has_more_groups());
        assert!(slim.members.is_empty());
        assert!(slim.groups.len() <= INLINE_GROUP_PREVIEW + 1);
    }

    #[test]
    fn overview_children_fit_inside_the_panel() {
        // 440 panel, 36 indent, 16 inset: children get 388
        // and the indent plus children exactly fill the
        // panel, so no trailing slot can clip.
        assert_eq!(overview_child_width(WIDTH, 16.0), 388.0);
        assert_eq!(CHILD_INDENT + 16.0 + overview_child_width(WIDTH, 16.0), WIDTH);
        assert_eq!(overview_child_width(40.0, 16.0), 0.0);
    }

    #[test]
    fn mobile_overview_paints_the_grey_tile_badge_and_kebab() {
        // The batch 99 anatomy against the frozen
        // Android frame, scaled from the 440 pt
        // desktop capture to the 405 pt portrait
        // panel: the New community tile stood solid
        // accent green at 48 pt with a dark glyph and
        // no badge, under a desktop link and outline
        // plus header, against the frame's grey 52 pt
        // tile, light glyph, green plus badge and one
        // kebab seat. The desktop construction stands
        // byte for byte at the native width.
        let desktop = Theme::dark();
        assert!(!mobile_panel(desktop));
        assert_eq!(panel_width(desktop), WIDTH);
        assert_eq!(overview_tile(desktop), TILE);
        assert_eq!(
            new_community_tile_pair(desktop),
            (desktop.colors.accent, desktop.colors.on_accent)
        );
        let mut mobile = Theme::dark().portrait_ground();
        mobile.layout.chat_list = 405.0;
        assert!(mobile_panel(mobile));
        assert_eq!(panel_width(mobile), 405.0);
        assert_eq!(overview_tile(mobile), 52.0);
        assert_eq!(MOBILE_TILE_GLYPH, 34.0);
        assert_eq!(MOBILE_BADGE, 25.0);
        assert_eq!(mobile_badge_fill(mobile).hex, 0x66_cf72);
        assert_eq!(mobile_badge_fill(desktop), desktop.colors.badge_bg);
        assert_eq!(MOBILE_TILE + 4.0, 56.0, "the badge assembly width");
        assert_eq!(MOBILE_TILE + 2.0, 54.0, "the badge assembly height");
        assert_eq!(MOBILE_HEADER_H + MOBILE_NEW_ROW_TOP, 69.0, "the tile top seat");
        // The kebab seat rides 12 pt into the panel
        // pad, measured on this panel's own frame in
        // batch 115: at the copied 13 pt shift the ink
        // rested a point past the frame's right edge.
        assert_eq!(MOBILE_HEADER_SEAT_SHIFT, 12.0);
        assert_eq!(mobile.spacing.s4 - MOBILE_HEADER_SEAT_SHIFT, 4.0);
        assert_eq!(MOBILE_ROW_PAD_LEFT, 15.0, "the mobile tile seat");
        assert_eq!(
            MOBILE_ROW_PAD_LEFT + MOBILE_TILE + 4.0 + MOBILE_LABEL_GAP,
            82.0,
            "the label seat past the assembly"
        );
        assert_eq!(
            MOBILE_ROW_PAD_LEFT + MOBILE_TILE + MOBILE_HEADER_LABEL_GAP,
            82.0,
            "the community header label seat"
        );
        let (fill, glyph) = new_community_tile_pair(mobile);
        assert_eq!(fill.hex, 0x6d_7578);
        assert_eq!(glyph.hex, 0xd8_dbde);
        // Light and a custom dark accent take the
        // neutral own-account grey pair, never the
        // measured dark pair or the desktop accent.
        let mut light = Theme::light();
        light.layout.chat_list = 405.0;
        assert_eq!(
            new_community_tile_pair(light),
            (light.own_avatar_pair().disc, light.own_avatar_pair().glyph)
        );
        let mut custom = mobile;
        custom.colors.accent = Color::opaque(0x53_bdeb);
        assert_eq!(
            new_community_tile_pair(custom),
            (custom.own_avatar_pair().disc, custom.own_avatar_pair().glyph)
        );
        // A stray panel measure rests at the native
        // width instead of painting unbounded.
        let mut stray = desktop;
        stray.layout.chat_list = f32::NAN;
        assert_eq!(panel_width(stray), WIDTH);
        // The dialog card keeps its native 392 pt on
        // desktop and yields with a 16 pt scrim margin
        // on each side in portrait, never clipping.
        assert_eq!(sheet_card_width(desktop), 392.0);
        assert_eq!(sheet_card_width(mobile), 373.0);
        // The kebab menu carries both desktop header
        // doors, and choosing one settles through the
        // standing actions.
        let mut state = CommunitiesState::default();
        assert!(state.apply(CommunitiesAction::OpenOverviewMenu));
        assert_eq!(state.sheet, Sheet::OverviewMenu);
        assert!(state.apply(CommunitiesAction::OpenJoinLink));
        assert_eq!(state.sheet, Sheet::JoinLink);
        assert!(state.apply(CommunitiesAction::OpenOverviewMenu));
        assert!(state.apply(CommunitiesAction::OpenCreate));
        assert_eq!(state.page, Page::Create);
        assert_eq!(state.sheet, Sheet::None);
        let source = include_str!(concat!("communities", ".rs"));
        let header = source
            .split("fn panel_header<")
            .nth(1)
            .and_then(|rest| rest.split("fn add_group_bar<").next())
            .expect("the panel header stands in this file");
        assert!(header.contains("communities-header-kebab"), "the mobile kebab seat");
        assert!(header.contains("Icon::MoreVert"), "the kebab glyph");
        assert!(
            header.contains("communities-header-plus"),
            "the desktop outline plus stands"
        );
        let row = source
            .split("fn new_community_row<")
            .nth(1)
            .and_then(|rest| rest.split("fn overview_child_width").next())
            .expect("the New community row stands in this file");
        assert!(row.contains("mobile_badge_fill(theme)"), "the green plus badge");
        assert!(row.contains("FontWeight::NORMAL"), "the regular label weight");
        assert!(row.contains("Icon::Plus"), "the badge plus glyph");
        assert!(row.contains("new_community_tile_pair(theme)"), "the tile pair seam");
    }

    #[test]
    fn mobile_overview_section_stands_flush_under_a_divider() {
        // Batch 103: the first true mobile capture
        // (405x720, portrait ground) measured 39/39 on
        // the header and New community chrome, and
        // showed the section body still painting the
        // desktop construction: announcement and group
        // rows indented 36 pt on a connector hairline
        // with 49 pt avatars at a 64 pt pitch, against
        // the frozen frame's flush rows under a full
        // width divider. The measures below are the
        // frame's at the 405 pt panel: header tile
        // 160 pt, divider 227 pt, child avatar tops
        // 247, 333.5 and 420 pt, See all glyph centre
        // near 512 pt, next header tile 567 pt.
        let mut mobile = Theme::dark().portrait_ground();
        mobile.layout.chat_list = 405.0;
        assert_eq!(MOBILE_SECTION_TOP, 23.0);
        assert_eq!(MOBILE_SECTION_HEADER_BOTTOM, 15.0);
        assert_eq!(MOBILE_CHILD_ROW_H, 86.0);
        assert_eq!(MOBILE_CHILD_AVATAR, 44.0);
        assert_eq!(MOBILE_SEE_ALL_H, 58.0);
        // The child label seat is the header label
        // seat: row inset, tile column, label gap.
        assert_eq!(
            MOBILE_ROW_PAD_LEFT + MOBILE_TILE + MOBILE_HEADER_LABEL_GAP,
            82.0,
            "the child and See all label seat"
        );
        // The section rhythm lands the divider and the
        // first avatar on the frame seats: New
        // community row end, section top, tile, header
        // bottom, divider, then the child content
        // centred in the row less its bottom pad.
        let new_row_end = MOBILE_HEADER_H + MOBILE_NEW_ROW_TOP + MOBILE_TILE + 2.0 + 14.0;
        let divider = new_row_end + MOBILE_SECTION_TOP + MOBILE_TILE + MOBILE_SECTION_HEADER_BOTTOM;
        assert_eq!(divider, 227.0, "the frame divider seat");
        let avatar_top = divider
            + 1.0
            + (MOBILE_CHILD_ROW_H - MOBILE_CHILD_BOTTOM_PAD - MOBILE_CHILD_AVATAR) / 2.0;
        assert_eq!(avatar_top, 247.0, "the frame avatar seat");
        // The header tile top stands on the frame seat:
        // new row end plus the section top is 160 pt.
        assert_eq!(new_row_end + MOBILE_SECTION_TOP, 160.0, "the header tile seat");
        // The announcement tile pair stands measured
        // in dark for the native accent only.
        let (fill, glyph) = announcement_tile_pair(mobile);
        assert_eq!(fill.hex, 0x2d_6862);
        assert_eq!(glyph.hex, 0x6b_c3b7);
        let desktop = Theme::dark();
        assert_eq!(
            announcement_tile_pair(desktop),
            (desktop.colors.bg_tile, desktop.colors.text_secondary)
        );
        let mut light = Theme::light();
        light.layout.chat_list = 405.0;
        assert_eq!(
            announcement_tile_pair(light),
            (light.colors.bg_tile, light.colors.text_secondary)
        );
        // The mobile section paints the divider and
        // flush children; the desktop connector stands.
        let source = include_str!(concat!("communities", ".rs"));
        let section = source
            .split("fn overview_community<")
            .nth(1)
            .and_then(|rest| rest.split("fn overview_empty<").next())
            .expect("the overview section stands in this file");
        assert!(section.contains("MOBILE_SECTION_TOP"), "the section rhythm");
        assert!(section.contains("Icon::ChevronRight"), "the See all chevron");
        assert!(section.contains("CHILD_INDENT"), "the desktop connector stands");
    }

    #[test]
    fn see_all_label_stands_on_the_group_name_column() {
        // The group row name column: 16 row inset, the
        // 49 avatar and the 12 gap. The See all label
        // shares that column at the egui 36 row height,
        // not the avatar column at 40.
        let theme = Theme::dark();
        assert_eq!(see_all_text_inset(theme), 77.0);
        assert_eq!(see_all_text_inset(theme), theme.spacing.s4 + AVATAR + theme.spacing.s3);
        assert_eq!(SEE_ALL_ROW_H, 36.0);
    }

    #[test]
    fn group_row_paints_the_native_chat_row_lines() {
        // The announcement and preview rows are shared
        // chat rows: time and mute bell share the title
        // line, pin, mention circle and unread pill share
        // the preview line, and each text line truncates
        // into its own cluster's width. The old stacked
        // trailing column truncated both lines against
        // the widest cluster and painted a bare accent
        // at-sign and the raw unread count.
        let source = include_str!(concat!("communities", ".rs"));
        let row = source
            .split("fn group_row<")
            .nth(1)
            .and_then(|rest| rest.split("const MEMBER_ADMIN_PILL_H").next())
            .expect("the group row stands in this file");
        assert!(row.contains("unread_label(group.unread)"), "pill reads the shared count form");
        assert!(!row.contains("group.unread.to_string()"), "never the raw count");
        assert!(row.contains("colors.badge_bg"), "mention circle wears the badge fill");
        assert!(
            row.contains("Icon::Pin,\n                    icons::SIZE_BADGE"),
            "pin at badge size"
        );
        assert_eq!(row.matches(".truncate()").count(), 2, "title and preview ellipsize");
        assert!(!row.contains(".items_end()"), "no stacked trailing column");
        assert_eq!(BADGE_H, 20.0, "the chat row badge height");
        assert_eq!(unread_label(7), "7");
        assert_eq!(unread_label(999), "999");
        assert_eq!(unread_label(1_000), "1K+");
    }

    #[test]
    fn empty_and_failed_lines_wrap_centred() {
        // The native empty paragraph centres line by
        // line; centring the box alone leaves wrapped
        // lines reading from the left edge. The failed
        // message above its retry follows the same shape.
        let source = include_str!(concat!("communities", ".rs"));
        let empty = source
            .split("fn overview_empty<")
            .nth(1)
            .and_then(|rest| rest.split("fn overview_body<").next())
            .expect("the empty state stands in this file");
        assert_eq!(empty.matches(".max_w_full()").count(), 2, "heading and paragraph wrap");
        assert_eq!(empty.matches(".text_center()").count(), 2, "both centre every line");
        let body = source
            .split("fn overview_body<")
            .nth(1)
            .and_then(|rest| rest.split("fn overview_snapshot").next())
            .expect("the overview body stands in this file");
        assert_eq!(body.matches(".text_center()").count(), 1, "the failed message centres");
    }

    #[test]
    fn strings_resolve_core_first_and_local_tables_stay_sorted() {
        for table in [EN, ID] {
            assert!(
                table.windows(2).all(|pair| pair[0].0 < pair[1].0),
                "local tables stay sorted for binary search"
            );
        }
        assert_eq!(EN.len(), ID.len(), "both locales carry the same keys");
        for ((en_key, _), (id_key, _)) in EN.iter().zip(ID.iter()) {
            assert_eq!(en_key, id_key, "key order matches across locales");
            assert!(
                i18n::try_t(en_key, Locale::En).is_none(),
                "{en_key} must not live in both the central catalog and here"
            );
            assert_ne!(s(en_key, Locale::En), *en_key);
            assert_ne!(s(en_key, Locale::Id), *en_key);
        }
        assert_eq!(s("communities.title", Locale::Id), "Komunitas");
        assert_eq!(s("community.your_groups", Locale::En), "Groups you're in");
        assert_eq!(s("community.your_groups", Locale::Id), "Grup yang Anda ikuti");
        assert_eq!(s("no.such.key", Locale::En), "no.such.key");
        assert_eq!(sf("community.subtitle", Locale::En, "count", "4"), "Community \u{b7} 4 groups");
    }

    #[test]
    fn preview_partitions_active_archived_and_joinable() {
        let community = community();
        assert_eq!(community.total_groups(), 5);
        assert_eq!(community.active_groups().len(), 3);
        assert_eq!(community.archived_groups().len(), 1);
        assert_eq!(community.preview_groups().len(), INLINE_GROUP_PREVIEW);
        assert!(community.has_more_groups());
        let mut small = community.clone();
        small.groups.truncate(2);
        assert!(!small.has_more_groups());
        assert_eq!(community.subtitle(Locale::Id), "Komunitas \u{b7} 5 grup");
        let mut one = community.clone();
        one.groups.truncate(1);
        one.other_groups.clear();
        assert_eq!(one.subtitle(Locale::En), "Community \u{b7} 1 group");
    }

    #[test]
    fn description_collapses_on_a_word_boundary() {
        assert_eq!(collapsed_description("short"), "short");
        assert!(!description_needs_toggle("short"));
        let long = "word ".repeat(60);
        assert!(description_needs_toggle(&long));
        let collapsed = collapsed_description(&long);
        assert!(collapsed.ends_with('…'));
        assert!(collapsed.chars().count() <= DESC_COLLAPSED_CHARS + 1);
        assert!(!collapsed.contains("  "));
    }

    #[test]
    fn description_toggle_rides_inline_at_the_text_end() {
        // The egui layout job: shown text, one space,
        // then the toggle label, and only the label
        // carries the accent run. Multibyte text before
        // it keeps the byte range exact.
        let (text, range) = description_paint("Weekend plans\u{2026}", Some("Read more"));
        assert_eq!(text, "Weekend plans\u{2026} Read more");
        let range = range.expect("a standing toggle marks its label");
        assert_eq!(&text[range], "Read more");
        let (text, range) = description_paint("Weekend plans in full", Some("Show less"));
        assert_eq!(text, "Weekend plans in full Show less");
        assert_eq!(&text[range.expect("expanded still toggles")], "Show less");
        let (text, range) = description_paint("Short", None);
        assert_eq!(text, "Short");
        assert_eq!(range, None);
    }

    #[test]
    fn same_account_folds_device_and_domain() {
        assert!(same_account("123:4@lid", "123@s.whatsapp.net"));
        assert!(same_account("123@lid", "123@lid"));
        assert!(!same_account("123@lid", "124@lid"));
        assert!(!same_account("", ""));
    }

    #[test]
    fn member_line_never_guesses_a_count() {
        let mut row = group("g", false);
        assert_eq!(member_line(&row, Locale::En).as_deref(), Some("12 members"));
        row.member_count = Some(1);
        assert_eq!(member_line(&row, Locale::En).as_deref(), Some("1 member"));
        row.member_count = Some(0);
        assert_eq!(member_line(&row, Locale::En), None, "zero is unresolved, never painted");
        row.member_count = None;
        assert_eq!(member_line(&row, Locale::En), None);
        // A blank preview falls back to the member line
        // instead of blanking the row's second line.
        row.preview = Some("  ".to_owned());
        row.member_count = Some(38);
        assert_eq!(group_subtitle(&row, Locale::En).as_deref(), Some("38 members"));
        row.preview = Some("Meetup next month".to_owned());
        assert_eq!(group_subtitle(&row, Locale::En).as_deref(), Some("Meetup next month"));
    }

    #[test]
    fn navigation_and_expanders_settle_locally() {
        let mut state = CommunitiesState::default();
        assert!(state.apply(CommunitiesAction::OpenHome("c1".to_owned())));
        assert_eq!(state.open_community_id(), Some("c1"));
        assert!(state.apply(CommunitiesAction::ToggleDescription));
        assert!(state.desc_expanded("c1"));
        assert!(state.apply(CommunitiesAction::ToggleDescription));
        assert!(!state.desc_expanded("c1"));
        assert!(state.apply(CommunitiesAction::ToggleArchive));
        assert!(state.archive_open("c1"));
        assert!(!state.archive_open("other"));
        assert!(state.apply(CommunitiesAction::ToggleAddGroup));
        assert!(state.add_group_open("c1"));
        assert!(state.apply(CommunitiesAction::ToggleLinkPicker));
        assert!(state.link_picker_open);
        assert!(state.apply(CommunitiesAction::ToggleAddGroup));
        assert!(!state.add_group_open("c1"));
        assert!(!state.link_picker_open, "closing Add group closes the picker");
        assert!(state.apply(CommunitiesAction::Back));
        assert_eq!(state.page, Page::Overview);
    }

    #[test]
    fn create_guard_eats_blank_and_double_presses() {
        let mut state = CommunitiesState::default();
        assert!(state.apply(CommunitiesAction::OpenCreate));
        assert!(state.apply(CommunitiesAction::SubmitCreate));
        assert_eq!(state.create_error.as_deref(), Some("community.name_required"));
        state.create_name = "  Weekend  ".to_owned();
        state.create_description = "  plans  ".to_owned();
        assert_eq!(state.create_draft(), Some(("Weekend".to_owned(), Some("plans".to_owned()))));
        assert!(!state.apply(CommunitiesAction::SubmitCreate));
        assert!(state.create_pending);
        assert!(state.apply(CommunitiesAction::SubmitCreate), "double press waits");
        // The pending create holds the whole form, not
        // just its buttons: no leaving, no field focus,
        // no new photo pick until it settles.
        assert!(state.apply(CommunitiesAction::Back));
        assert_eq!(state.page, Page::Create, "back waits for the settlement");
        assert!(state.apply(CommunitiesAction::FocusField(Field::CreateName)));
        assert_eq!(state.focused, None, "create fields rest while pending");
        assert!(state.apply(CommunitiesAction::PickCreatePhoto), "photo pick waits");
        state.note_create_failed("server said no".to_owned());
        assert!(!state.create_pending);
        assert_eq!(state.create_name, "  Weekend  ", "draft stands for retry");
        assert!(!state.apply(CommunitiesAction::PickCreatePhoto), "doors reopen on failure");
        assert!(!state.apply(CommunitiesAction::SubmitCreate));
        state.note_create_settled();
        assert_eq!(state.page, Page::Overview);
        assert!(state.create_name.is_empty());
        // A stale second settlement never clears a later
        // draft or fails it in place.
        state.create_name = "Later".to_owned();
        state.note_create_settled();
        state.note_create_failed("stale".to_owned());
        assert_eq!(state.create_name, "Later");
        assert!(state.create_error.is_none());
    }

    #[test]
    fn join_link_is_two_step_and_dedupes() {
        let mut state = CommunitiesState::default();
        assert!(state.apply(CommunitiesAction::OpenJoinLink));
        assert_eq!(state.join_primary_key(), "groups.join_preview_action");
        assert!(state.apply(CommunitiesAction::SubmitJoinLink));
        assert_eq!(state.join_error.as_deref(), Some("groups.join_empty"));
        state.join_link = "https://chat.whatsapp.com/abc".to_owned();
        assert!(!state.apply(CommunitiesAction::SubmitJoinLink));
        assert!(state.join_preview_pending());
        assert!(
            state.apply(CommunitiesAction::SubmitJoinLink),
            "preview in flight eats the second press"
        );
        state.note_join_preview(InvitePreview {
            link: "https://chat.whatsapp.com/abc".to_owned(),
            title: "Weekend".to_owned(),
            member_count: 42,
            description: None,
            creator_label: None,
            photo: crate::avatar::AvatarPhotoBytes::Absent,
            avatar_seed: 0,
            target_jid: String::new(),
            community: true,
        });
        assert!(state.join_preview_showing());
        assert_eq!(state.join_primary_key(), "groups.join");
        assert!(!state.apply(CommunitiesAction::SubmitJoinLink));
        assert!(state.join_pending);
        assert!(state.apply(CommunitiesAction::SubmitJoinLink));
        // The join in flight holds its dialog, field and
        // clear control until it settles in place.
        assert!(state.apply(CommunitiesAction::CloseSheet));
        assert_eq!(state.sheet, Sheet::JoinLink, "close waits for the settlement");
        assert!(state.apply(CommunitiesAction::FocusField(Field::JoinLink)));
        assert_eq!(state.focused, None, "the link field rests while joining");
        assert!(state.apply(CommunitiesAction::ClearJoinLink));
        assert_eq!(state.join_link, "https://chat.whatsapp.com/abc");
        assert!(state.join_preview_showing());
        state.note_join_settled();
        assert_eq!(state.sheet, Sheet::None);
        assert!(state.join_link.is_empty());
        assert!(state.join_preview.is_none());
        // A stale second settlement never clears a later
        // link or fails it in place.
        state.join_link = "https://chat.whatsapp.com/later".to_owned();
        state.note_join_settled();
        state.note_join_failed("stale".to_owned());
        assert_eq!(state.join_link, "https://chat.whatsapp.com/later");
        assert!(state.join_error.is_none());
    }

    #[test]
    fn stale_preview_never_paints_or_joins() {
        let mut state = CommunitiesState {
            join_link: "https://chat.whatsapp.com/new".to_owned(),
            join_preview_pending: Some("https://chat.whatsapp.com/old".to_owned()),
            ..CommunitiesState::default()
        };
        state.note_join_preview(InvitePreview {
            link: "https://chat.whatsapp.com/old".to_owned(),
            title: "Old".to_owned(),
            member_count: 1,
            description: None,
            creator_label: None,
            photo: crate::avatar::AvatarPhotoBytes::Absent,
            avatar_seed: 0,
            target_jid: String::new(),
            community: false,
        });
        assert!(!state.join_preview_showing());
        assert!(state.join_preview.is_none());
        assert!(state.join_preview_pending.is_none());
        // Editing the link after a preview drops back to
        // the preview step for the new link.
        state.join_preview = Some(InvitePreview {
            link: "https://chat.whatsapp.com/new".to_owned(),
            title: "New".to_owned(),
            member_count: 2,
            description: None,
            creator_label: None,
            photo: crate::avatar::AvatarPhotoBytes::Absent,
            avatar_seed: 0,
            target_jid: String::new(),
            community: false,
        });
        assert!(state.join_preview_showing());
        state.join_link = "https://chat.whatsapp.com/other".to_owned();
        assert!(!state.join_preview_showing());
        assert_eq!(state.join_primary_key(), "groups.join_preview_action");
    }

    #[test]
    fn join_dialog_close_drops_claim_and_primary_rests_while_checking() {
        let mut state = CommunitiesState::default();
        assert!(state.apply(CommunitiesAction::OpenJoinLink));
        assert!(!state.join_primary_enabled(true), "no link, no primary press");
        state.join_link = "   ".to_owned();
        assert!(!state.join_primary_enabled(true), "a blank link rests too");
        state.join_link = "https://chat.whatsapp.com/abc".to_owned();
        assert!(state.join_primary_enabled(true));
        assert!(!state.join_primary_enabled(false), "no primary without a session");
        assert!(!state.apply(CommunitiesAction::SubmitJoinLink));
        assert!(state.join_preview_pending());
        assert!(
            !state.join_primary_enabled(true),
            "the primary rests while the preview check runs"
        );
        // Closing drops the error, preview and claim; the
        // typed link stands, and the late answer finds no
        // claim, so reopening starts at the preview step.
        state.join_error = Some("stale".to_owned());
        assert!(state.apply(CommunitiesAction::CloseSheet));
        assert_eq!(state.sheet, Sheet::None);
        assert_eq!(state.join_link, "https://chat.whatsapp.com/abc");
        assert!(state.join_error.is_none());
        assert!(state.join_preview_pending.is_none());
        state.note_join_preview(InvitePreview {
            link: "https://chat.whatsapp.com/abc".to_owned(),
            title: "Weekend".to_owned(),
            member_count: 42,
            description: None,
            creator_label: None,
            photo: crate::avatar::AvatarPhotoBytes::Absent,
            avatar_seed: 0,
            target_jid: String::new(),
            community: true,
        });
        assert!(state.join_preview.is_none(), "a late preview never lands");
        assert_eq!(state.join_primary_key(), "groups.join_preview_action");
        // A claimed failure drops a standing preview and
        // speaks under its own link only.
        state.join_preview = Some(InvitePreview {
            link: "https://chat.whatsapp.com/old".to_owned(),
            title: "Old".to_owned(),
            member_count: 1,
            description: None,
            creator_label: None,
            photo: crate::avatar::AvatarPhotoBytes::Absent,
            avatar_seed: 0,
            target_jid: String::new(),
            community: false,
        });
        state.join_preview_pending = Some("https://chat.whatsapp.com/abc".to_owned());
        state.note_join_preview_failed("https://chat.whatsapp.com/abc", "link refused".to_owned());
        assert!(state.join_preview.is_none());
        assert_eq!(state.join_error.as_deref(), Some("link refused"));
        // An unclaimed failure moves nothing.
        state.note_join_preview_failed("https://chat.whatsapp.com/other", "stale".to_owned());
        assert_eq!(state.join_error.as_deref(), Some("link refused"));
    }

    #[test]
    fn create_and_join_forms_ellipsize_and_speak_in_place() {
        // Long names, descriptions and creators ellipsize
        // inside their form or preview card; an in-flight
        // submit speaks through its inline status line;
        // the offline join states its unavailable note in
        // place and paints no primary at all.
        let source = include_str!(concat!("communities", ".rs"));
        let field = source
            .split("fn text_field<")
            .nth(1)
            .and_then(|rest| rest.split("enum GroupTrailing").next())
            .expect("the form field stands in this file");
        assert!(field.contains("painted.truncate().whitespace_nowrap()"), "single line ellipsizes");
        assert!(field.contains(".with_disabled(!enabled)"), "a resting field says so");
        let create = source
            .split("fn create_body<")
            .nth(1)
            .and_then(|rest| rest.split("fn sheet<").next())
            .expect("the create page stands in this file");
        assert!(
            create.contains("!state.create_pending && state.create_draft().is_some()"),
            "create rests with no name"
        );
        assert!(create.contains("community.creating"), "the creating line stands in place");
        let preview = source
            .split("fn join_preview_card(")
            .nth(1)
            .and_then(|rest| rest.split("fn join_sheet<").next())
            .expect("the preview card stands in this file");
        assert!(preview.contains("collapsed_description(description)"), "description ellipsizes");
        assert!(preview.matches(".truncate()").count() >= 3, "name, members and creator ellipsize");
        let join = source
            .split("fn join_sheet<")
            .nth(1)
            .and_then(|rest| rest.split("fn confirm_sheet<").next())
            .expect("the join dialog stands in this file");
        assert!(join.contains("groups.join_live_only"), "offline unavailable stated in place");
        assert!(join.contains("if props.live_mode {"), "no primary without a session");
        assert!(join.contains("community.joining"), "the joining line stands in place");
        assert!(!join.contains("toast"), "no outcome claimed by toast");
        assert!(!create.contains("toast"), "no outcome claimed by toast");
    }

    #[test]
    fn group_join_guard_and_settle() {
        let mut state = CommunitiesState::default();
        assert!(!state.apply(CommunitiesAction::JoinGroup("g5".to_owned())));
        assert!(state.is_joining("g5"));
        assert!(state.apply(CommunitiesAction::JoinGroup("g5".to_owned())));
        state.note_group_join_settled("g5");
        assert!(!state.is_joining("g5"));
    }

    #[test]
    fn destructive_taps_ask_first_then_hand_back() {
        let mut state = CommunitiesState::default();
        assert!(state.apply(CommunitiesAction::OpenHome("c1".to_owned())));
        assert!(state.apply(CommunitiesAction::OpenGroupMenu("g1".to_owned())));
        assert!(state.apply(CommunitiesAction::AskUnlink {
            group_id: "g1".to_owned(),
            name: "Group g1".to_owned(),
        }));
        assert!(matches!(state.sheet, Sheet::ConfirmUnlink { .. }));
        assert!(!state.apply(CommunitiesAction::UnlinkGroup("g1".to_owned())));
        assert_eq!(state.sheet, Sheet::None);
        assert!(state.apply(CommunitiesAction::AskDeactivate));
        assert!(!state.apply(CommunitiesAction::Deactivate));
        assert!(state.apply(CommunitiesAction::AskExit));
        assert!(!state.apply(CommunitiesAction::ExitCommunity));
        assert!(state.apply(CommunitiesAction::OpenMemberMenu("123@lid".to_owned())));
        assert!(!state.apply(CommunitiesAction::MemberOp {
            address: "123@lid".to_owned(),
            op: MemberOp::Promote,
        }));
        assert_eq!(state.sheet, Sheet::None);
    }

    #[test]
    fn confirmation_texts_name_their_target_in_both_locales() {
        // Leaving rides the leave-group confirmation
        // whole and removing a member confirms with the
        // plain Remove pill, the egui confirm modal's
        // words; unlink and deactivate stand beside them
        // so the whole family stays locked.
        let exit = Sheet::ConfirmExit;
        let (title, body, label) = exit.confirm_text(Locale::En, "City Club").unwrap();
        assert_eq!(title, "Exit City Club?");
        assert_eq!(
            body.as_deref(),
            Some("You will no longer be able to send or receive messages in this group.")
        );
        assert_eq!(label, "Exit");
        let (title, body, label) = exit.confirm_text(Locale::Id, "City Club").unwrap();
        assert_eq!(title, "Keluar dari City Club?");
        assert_eq!(
            body.as_deref(),
            Some("Anda tidak akan dapat lagi mengirim atau menerima pesan di grup ini.")
        );
        assert_eq!(label, "Keluar");
        let remove =
            Sheet::ConfirmRemoveMember { address: "123@lid".to_owned(), name: "Ava".to_owned() };
        let (title, body, label) = remove.confirm_text(Locale::En, "City Club").unwrap();
        assert_eq!(title, "Remove Ava from City Club?");
        assert_eq!(body, None);
        assert_eq!(label, "Remove");
        let (title, _, label) = remove.confirm_text(Locale::Id, "City Club").unwrap();
        assert_eq!(title, "Keluarkan Ava dari City Club?");
        assert_eq!(label, "Hapus");
        let unlink = Sheet::ConfirmUnlink { group_id: "g1".to_owned(), name: "Plans".to_owned() };
        let (title, _, label) = unlink.confirm_text(Locale::En, "City Club").unwrap();
        assert_eq!(title, "Unlink Plans from this community?");
        assert_eq!(label, "Unlink");
        let (title, body, label) =
            Sheet::ConfirmDeactivate.confirm_text(Locale::En, "City Club").unwrap();
        assert_eq!(title, "Deactivate City Club?");
        assert!(body.is_some_and(|body| body.starts_with("If you deactivate")));
        assert_eq!(label, "Deactivate");
        assert_eq!(Sheet::None.confirm_text(Locale::En, "City Club"), None);
    }

    #[test]
    fn parked_sheet_rests_when_its_subject_or_admin_rights_leave() {
        // A live update under an open sheet: the member
        // or group is gone, the community itself is
        // gone, or own admin was revoked. The sheet
        // paints nothing then, confirmations included,
        // instead of naming an empty community or
        // dispatching against a subject that left.
        let mut admin = community();
        admin.own_admin = true;
        admin.members = vec![MemberRow {
            address: "123@lid".to_owned(),
            label: "Ava".to_owned(),
            detail: None,
            admin: false,
            member_label: None,
            photo: None,
        }];
        let never_self = |_: &str| false;
        let sheets = [
            Sheet::GroupMenu { group_id: "g1".to_owned() },
            Sheet::MemberMenu { address: "123@lid".to_owned() },
            Sheet::ConfirmUnlink { group_id: "g1".to_owned(), name: "Plans".to_owned() },
            Sheet::ConfirmRemoveMember { address: "123@lid".to_owned(), name: "Ava".to_owned() },
            Sheet::ConfirmDeactivate,
            Sheet::ConfirmExit,
        ];
        for sheet in &sheets {
            assert!(sheet_subject_stands(sheet, Some(&admin), never_self), "{sheet:?} stands");
            assert!(!sheet_subject_stands(sheet, None, never_self), "{sheet:?} needs a community");
        }
        // Admin revoked under the sheet: every admin
        // door rests, leaving still stands.
        let mut demoted = admin.clone();
        demoted.own_admin = false;
        for sheet in &sheets[..5] {
            assert!(!sheet_subject_stands(sheet, Some(&demoted), never_self), "{sheet:?} rests");
        }
        assert!(sheet_subject_stands(&Sheet::ConfirmExit, Some(&demoted), never_self));
        // Subject gone from the standing community.
        let mut emptied = admin.clone();
        emptied.groups.clear();
        emptied.members.clear();
        for sheet in &sheets[..4] {
            assert!(!sheet_subject_stands(sheet, Some(&emptied), never_self), "{sheet:?} rests");
        }
        // The self row never carries a member sheet.
        assert!(!sheet_subject_stands(&sheets[1], Some(&admin), |_| true));
        assert!(!sheet_subject_stands(&sheets[3], Some(&admin), |_| true));
        // The join dialog has no community subject.
        assert!(sheet_subject_stands(&Sheet::JoinLink, None, never_self));
        assert!(sheet_subject_stands(&Sheet::None, None, never_self));
    }

    #[test]
    fn caller_actions_hand_back_and_link_closes_picker() {
        let mut state = CommunitiesState { link_picker_open: true, ..CommunitiesState::default() };
        assert!(!state.apply(CommunitiesAction::LinkGroup("g9".to_owned())));
        assert!(!state.link_picker_open);
        for action in [
            CommunitiesAction::OpenChat("g1".to_owned()),
            CommunitiesAction::RetryLoad,
            CommunitiesAction::OpenExamples,
            CommunitiesAction::PickCreatePhoto,
            CommunitiesAction::FetchInvite,
            CommunitiesAction::CopyInvite("https://chat.whatsapp.com/x".to_owned()),
            CommunitiesAction::ResetInvite,
        ] {
            assert!(!state.apply(action));
        }
    }

    #[test]
    fn subgroup_guard_and_vanished_community() {
        let mut state = CommunitiesState::default();
        assert!(state.apply(CommunitiesAction::OpenHome("c1".to_owned())));
        assert!(state.apply(CommunitiesAction::SubmitSubgroup), "blank name waits");
        state.subgroup_name = "Plans".to_owned();
        assert!(!state.apply(CommunitiesAction::SubmitSubgroup));
        assert!(state.apply(CommunitiesAction::SubmitSubgroup));
        state.note_subgroup_settled(true);
        assert!(state.subgroup_name.is_empty());
        assert!(!state.note_community_vanished("other"));
        assert!(state.note_community_vanished("c1"));
        assert_eq!(state.page, Page::Overview);
    }

    #[test]
    fn home_group_positions_continue_past_the_announcement_row() {
        let community = community();
        let state = CommunitiesState {
            archive_open_for: Some(community.id.clone()),
            ..CommunitiesState::default()
        };
        let load = LoadState::Ready;
        let props = CommunitiesProps {
            theme: Theme::dark(),
            locale: Locale::En,
            state: &state,
            communities: std::slice::from_ref(&community),
            load: &load,
            own_addresses: &[],
            live_mode: true,
            create_photo: None,
        };
        let items = home_items(&props, &community);
        let positions: Vec<(&str, usize, usize)> = items
            .iter()
            .filter_map(|item| match item {
                HomeItem::Group { group, position, total, .. } => {
                    Some((group.id.as_str(), *position, *total))
                }
                _ => None,
            })
            .collect();
        // Announcement plus three active groups form one
        // set of four; the archived group is its own set
        // behind the expander; the joinable group is its
        // own section.
        assert_eq!(
            positions,
            [("ann", 1, 4), ("g1", 2, 4), ("g2", 3, 4), ("g3", 4, 4), ("g4", 1, 1), ("g5", 1, 1),]
        );
    }

    #[test]
    fn home_your_groups_chrome_waits_for_a_group_row() {
        let state = CommunitiesState::default();
        let load = LoadState::Ready;
        let kinds = |community: &Community| {
            let props = CommunitiesProps {
                theme: Theme::dark(),
                locale: Locale::En,
                state: &state,
                communities: std::slice::from_ref(community),
                load: &load,
                own_addresses: &[],
                live_mode: true,
                create_photo: None,
            };
            home_items(&props, community)
                .iter()
                .map(|item| match item {
                    HomeItem::Section(_) => "section",
                    HomeItem::Caption(_) => "caption",
                    HomeItem::ArchiveToggle { .. } => "archive",
                    HomeItem::GroupsEmpty(LoadState::Ready) => "empty",
                    HomeItem::GroupsEmpty(_) => "empty-unresolved",
                    HomeItem::Exit => "exit",
                    _ => "other",
                })
                .collect::<Vec<_>>()
        };
        // No group stands and the load is ready: no
        // section or caption stands over an empty run,
        // and the honest empty line stands instead of a
        // blank page over the exit row.
        let mut empty = community();
        empty.announcement = None;
        empty.groups = Vec::new();
        empty.other_groups = Vec::new();
        assert_eq!(kinds(&empty), ["empty", "exit"]);
        // Archived groups alone keep the section and the
        // expander, but archived rows are not shown in
        // the chat list, so the caption stays away.
        let mut archived_only = community();
        archived_only.announcement = None;
        archived_only.groups = vec![group("g4", true)];
        archived_only.other_groups = Vec::new();
        assert_eq!(kinds(&archived_only), ["section", "archive", "exit"]);
    }

    #[test]
    fn member_detail_only_under_a_resolved_name() {
        // Named, number-addressed: the number line.
        assert_eq!(
            member_detail("628123456789@s.whatsapp.net", "Emma").as_deref(),
            Some("+628123456789")
        );
        // A phone-shaped or masked label is not a name:
        // no full number beneath it.
        assert_eq!(member_detail("628123456789@s.whatsapp.net", "+628123456789"), None);
        assert_eq!(member_detail("628123456789@s.whatsapp.net", "\u{2026}6789"), None);
        assert_eq!(member_detail("628123456789@s.whatsapp.net", ""), None);
        // LID rows and implausible system addresses show
        // no number.
        assert_eq!(member_detail("123456789@lid", "Emma"), None);
        assert_eq!(member_detail("0@s.whatsapp.net", "WhatsApp"), None);
    }

    #[test]
    fn member_label_and_detail_both_paint() {
        let member = MemberRow {
            address: "628123456789@s.whatsapp.net".to_owned(),
            label: "Emma".to_owned(),
            detail: Some("+628123456789".to_owned()),
            admin: true,
            member_label: Some("Chair".to_owned()),
            photo: None,
        };
        // The label rides beside the name and the number
        // in the trailing column; neither replaces the
        // other. The accessible name follows paint order:
        // name, label, admin pill, number under it.
        assert_eq!(
            member_lines(&member, false, Locale::En),
            ("Emma".to_owned(), Some("Chair".to_owned()), Some("+628123456789".to_owned()))
        );
        assert_eq!(
            member_a11y_label(&member, false, Locale::En),
            "Emma, Chair, Group admin, +628123456789"
        );
        assert_eq!(member_lines(&member, true, Locale::En).0, "You");
    }

    #[test]
    fn member_trailing_is_pill_over_number() {
        // The egui right column whole: filled pill on
        // top, number under it, each alone when the
        // other fact is absent, nothing for a plain
        // member with no resolved number.
        assert_eq!(
            member_trailing(true, Some("+628123456789".to_owned())),
            [MemberTrailing::AdminPill, MemberTrailing::Number("+628123456789".to_owned()),]
        );
        assert_eq!(member_trailing(true, None), [MemberTrailing::AdminPill]);
        assert_eq!(
            member_trailing(false, Some("+628123456789".to_owned())),
            [MemberTrailing::Number("+628123456789".to_owned())]
        );
        assert!(member_trailing(false, None).is_empty());
        assert_eq!(MEMBER_ADMIN_PILL_H, 18.0, "the egui pill height");
        assert_eq!(MEMBER_ADMIN_PILL_H / 2.0, 9.0, "fully rounded, the egui chip radius");
        assert_eq!(MEMBER_ADMIN_PILL_TEXT, 10.0, "the egui micro text step");
    }

    #[test]
    fn admin_home_items_gate_management_and_kebab_identity() {
        let mut admin = community();
        admin.own_admin = true;
        admin.invite_link = Some("https://chat.whatsapp.com/x".to_owned());
        admin.members = vec![MemberRow {
            address: "628123456789@s.whatsapp.net".to_owned(),
            label: "Emma".to_owned(),
            detail: None,
            admin: false,
            member_label: None,
            photo: None,
        }];
        admin.link_candidates = vec![group("cand", false)];
        let state = CommunitiesState {
            archive_open_for: Some(admin.id.clone()),
            add_group_open_for: Some(admin.id.clone()),
            link_picker_open: true,
            ..CommunitiesState::default()
        };
        let load = LoadState::Ready;
        let props = CommunitiesProps {
            theme: Theme::dark(),
            locale: Locale::En,
            state: &state,
            communities: std::slice::from_ref(&admin),
            load: &load,
            own_addresses: &[],
            live_mode: true,
            create_photo: None,
        };
        let items = home_items(&props, &admin);
        let kinds: Vec<&str> = items
            .iter()
            .map(|item| match item {
                HomeItem::Description { .. } => "description",
                HomeItem::Section(_) => "section",
                HomeItem::Caption(_) => "caption",
                HomeItem::Group { trailing, .. } => match trailing {
                    GroupTrailing::Chat => "group-chat",
                    GroupTrailing::LinkPill => "group-link-pill",
                    GroupTrailing::Kebab => "group-kebab",
                    GroupTrailing::None => "group-joinable",
                },
                HomeItem::ArchiveToggle { .. } => "archive",
                HomeItem::GroupsEmpty(_) => "groups-empty",
                HomeItem::Member { own_admin, .. } => {
                    if *own_admin {
                        "member-admin-view"
                    } else {
                        "member"
                    }
                }
                HomeItem::AndMore(_) => "and-more",
                HomeItem::Exit => "exit",
                HomeItem::Invite { .. } => "invite",
                HomeItem::Settings { .. } => "settings",
                HomeItem::ManageHead => "manage",
                HomeItem::NoCandidates => "no-candidates",
                HomeItem::SubgroupForm { .. } => "subgroup-form",
                HomeItem::Danger => "danger",
            })
            .collect();
        // Admin order: joined groups with kebabs
        // (archived included), members, invite, the
        // parent group settings, manage with the link
        // candidate, subgroup form, danger, then the
        // joinable groups. No exit-only row stands in
        // for management.
        assert_eq!(
            kinds,
            [
                "section",
                "caption",
                "group-chat",
                "group-kebab",
                "group-kebab",
                "group-kebab",
                "archive",
                "group-kebab",
                "section",
                "member-admin-view",
                "invite",
                "settings",
                "manage",
                "group-link-pill",
                "subgroup-form",
                "danger",
                "section",
                "group-joinable",
            ]
        );
        // Archived kebabs never collide with active ones,
        // even though their a11y positions restart.
        let kebab_ids: Vec<usize> = items
            .iter()
            .filter_map(|item| match item {
                HomeItem::Group { id, trailing: GroupTrailing::Kebab, .. } => {
                    Some(group_kebab_id(*id).1)
                }
                _ => None,
            })
            .collect();
        let mut unique = kebab_ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(kebab_ids.len(), unique.len());

        // A plain member gets no invite, settings, manage
        // or danger section; the exit row stands instead.
        let member = community();
        let props = CommunitiesProps { communities: std::slice::from_ref(&member), ..props };
        let kinds: Vec<&str> = home_items(&props, &member)
            .iter()
            .filter_map(|item| match item {
                HomeItem::Invite { .. } => Some("invite"),
                HomeItem::Settings { .. } => Some("settings"),
                HomeItem::ManageHead => Some("manage"),
                HomeItem::Danger => Some("danger"),
                HomeItem::Exit => Some("exit"),
                _ => None,
            })
            .collect();
        assert_eq!(kinds, ["exit"]);
    }

    #[test]
    fn settings_section_waits_for_an_observed_record() {
        // No record, and a record of pure unknowns, both
        // stand the section down: the item carries no
        // permissions, so the unavailable line paints in
        // place of any standing choice. One observed
        // field stands the whole record up, its
        // unreported neighbours still unknown.
        let state = CommunitiesState::default();
        let load = LoadState::Ready;
        let settings_of = |community: &Community| {
            let props = CommunitiesProps {
                theme: Theme::dark(),
                locale: Locale::En,
                state: &state,
                communities: std::slice::from_ref(community),
                load: &load,
                own_addresses: &[],
                live_mode: true,
                create_photo: None,
            };
            home_items(&props, community).into_iter().find_map(|item| match item {
                HomeItem::Settings { permissions } => Some(permissions),
                _ => None,
            })
        };
        let mut admin = community();
        admin.own_admin = true;
        assert_eq!(settings_of(&admin), Some(None), "no record, unavailable line");
        admin.permissions = Some(CommunityPermissions::default());
        assert_eq!(settings_of(&admin), Some(None), "pure unknowns, unavailable line");
        let record = CommunityPermissions { announce: Some(true), ..Default::default() };
        admin.permissions = Some(record);
        assert_eq!(settings_of(&admin), Some(Some(record)));
        assert!(!CommunityPermissions::default().observed());
        assert!(record.observed());
        // A plain member never reaches the section, even
        // with a record standing.
        let mut member = community();
        member.permissions = Some(record);
        assert_eq!(settings_of(&member), None);
        // A settings choice is the caller's to run, with
        // the exact value the row promised.
        let mut state = CommunitiesState::default();
        assert!(!state.apply(CommunitiesAction::SetPermission(Permission::Announce, true)));
        assert!(!state.apply(CommunitiesAction::SetPermission(Permission::Approval, false)));
        // The overview snapshot drops the record with the
        // rest of the home-only data.
        assert_eq!(overview_snapshot(&admin).permissions, None);
    }

    #[test]
    fn a11y_nodes_carry_role_and_state() {
        let nodes = [
            a11y::button("New community"),
            a11y::disclosure_button("See archive", true),
            a11y::list_item("Weekend", false, 1, 3),
            a11y::menu_item("Unlink from community", false),
            a11y::dialog("Join group"),
            a11y::alert_dialog("Deactivate Weekend?"),
            a11y::text_input("Invite link", "", "Invite link"),
            a11y::link("See example communities"),
        ];
        for node in &nodes {
            assert!(node.validate().is_empty(), "{node:?}");
        }
        assert_eq!(nodes[1].expanded, Some(true));
        assert_eq!(nodes[2].position_in_set, Some(1));
        assert_eq!(nodes[2].size_of_set, Some(3));
    }
    #[test]
    fn overview_and_home_harvest_caches_replay_until_the_key_moves() {
        // The standing overview and home replay their
        // harvested stops frame after frame, the
        // snapshot and items identities answering first
        // and a fresh allocation over the same legs
        // replaying through the whole key; a preview
        // unread, a home item standing differently, and
        // the locale each rebuild once.
        let builds = std::cell::Cell::new(0usize);
        let mut block = community();
        block.id = "cache-community".to_owned();
        block.name = "Cache Weekend".to_owned();
        let harvest_overview = |locale: Locale, blocks: &std::rc::Rc<[Community]>| {
            collect_focus_stops(None, || {
                harvest_overview_stops(locale, blocks, |index| {
                    builds.set(builds.get() + 1);
                    let _ = register_focus_stop(
                        "communities-header-0",
                        &blocks[index].name,
                        CommunitiesAction::OpenHome(blocks[index].id.clone()),
                    );
                });
            })
            .1
        };
        let blocks: std::rc::Rc<[Community]> = vec![block.clone()].into();
        let first = harvest_overview(Locale::En, &blocks);
        assert_eq!(builds.get(), 1);
        assert_eq!(harvest_overview(Locale::En, &blocks), first);
        assert_eq!(builds.get(), 1);
        let fresh: std::rc::Rc<[Community]> = vec![block.clone()].into();
        assert_eq!(harvest_overview(Locale::En, &fresh), first);
        assert_eq!(builds.get(), 1);
        block.groups[0].unread = 9;
        let blocks: std::rc::Rc<[Community]> = vec![block].into();
        let _ = harvest_overview(Locale::En, &blocks);
        assert_eq!(builds.get(), 2);
        let _ = harvest_overview(Locale::Id, &blocks);
        assert_eq!(builds.get(), 3);

        let harvest_home = |locale: Locale, items: &std::rc::Rc<[HomeItem]>| {
            collect_focus_stops(None, || {
                harvest_home_stops(locale, items, |index| {
                    builds.set(builds.get() + 1);
                    if index == 2 {
                        let _ = register_focus_stop(
                            "communities-exit",
                            "Exit community",
                            CommunitiesAction::AskExit,
                        );
                    }
                });
            })
            .1
        };
        let items: std::rc::Rc<[HomeItem]> = vec![
            HomeItem::Section("Cache section".to_owned()),
            HomeItem::ArchiveToggle { open: false },
            HomeItem::Exit,
        ]
        .into();
        let first = harvest_home(Locale::En, &items);
        assert_eq!(builds.get(), 6, "one build per item on a miss");
        assert_eq!(harvest_home(Locale::En, &items), first);
        assert_eq!(builds.get(), 6);
        let fresh: std::rc::Rc<[HomeItem]> = vec![
            HomeItem::Section("Cache section".to_owned()),
            HomeItem::ArchiveToggle { open: false },
            HomeItem::Exit,
        ]
        .into();
        assert_eq!(harvest_home(Locale::En, &fresh), first);
        assert_eq!(builds.get(), 6);
        let items: std::rc::Rc<[HomeItem]> = vec![
            HomeItem::Section("Cache section".to_owned()),
            HomeItem::ArchiveToggle { open: true },
            HomeItem::Exit,
        ]
        .into();
        let _ = harvest_home(Locale::En, &items);
        assert_eq!(builds.get(), 9);
        let _ = harvest_home(Locale::Id, &items);
        assert_eq!(builds.get(), 12);
    }

    #[test]
    fn overview_and_home_snapshot_matches_answer_the_whole_key() {
        // The cheap pass never stands for the key: a
        // same length name or description move and a
        // scalar move both miss, the standing blocks
        // and home alone hit.
        let mut block = community();
        block.description = Some("Alpha".to_owned());
        let key = overview_snapshot_key(std::slice::from_ref(&block));
        assert!(overview_snapshot_matches(&key, std::slice::from_ref(&block)));
        block.name = "Weekene".to_owned();
        assert!(!overview_snapshot_matches(&key, std::slice::from_ref(&block)));
        block.name = "Weekend".to_owned();
        block.groups[0].unread += 1;
        assert!(!overview_snapshot_matches(&key, std::slice::from_ref(&block)));
        block.groups[0].unread -= 1;

        let state = CommunitiesState::default();
        let load = LoadState::Ready;
        let props = CommunitiesProps {
            theme: Theme::dark(),
            locale: Locale::En,
            state: &state,
            communities: &[],
            load: &load,
            own_addresses: &[],
            live_mode: true,
            create_photo: None,
        };
        let key = home_items_key(&props, &block);
        assert!(home_items_matches(&key, &props, &block));
        block.description = Some("Alphb".to_owned());
        assert!(!home_items_matches(&key, &props, &block));
    }

    #[test]
    fn overview_and_home_snapshot_caches_reuse_until_a_leg_moves() {
        // The standing overview and home reuse their
        // owned snapshot and flattened items frame after
        // frame; a preview leg or a home leg moving
        // rebuilds once, and one entry bounds each
        // cache, so another list evicts and coming back
        // rebuilds again.
        let mut block = community();
        block.id = "snapshot-community".to_owned();
        block.name = "Snapshot Weekend".to_owned();
        let blocks = vec![block.clone()];
        let snapshot = |blocks: &[Community]| {
            overview_snapshot_cached(blocks, || blocks.iter().map(overview_snapshot).collect())
        };
        let first = snapshot(&blocks);
        assert!(std::rc::Rc::ptr_eq(&first, &snapshot(&blocks)));
        block.groups[0].preview = Some("Moved preview".to_owned());
        let blocks = vec![block.clone()];
        let moved = snapshot(&blocks);
        assert!(!std::rc::Rc::ptr_eq(&first, &moved));
        assert_eq!(moved[0].groups[0].preview.as_deref(), Some("Moved preview"));
        let _ = snapshot(&[]);
        assert!(!std::rc::Rc::ptr_eq(&moved, &snapshot(&blocks)));

        let state = CommunitiesState::default();
        let load = LoadState::Ready;
        let props = || CommunitiesProps {
            theme: Theme::dark(),
            locale: Locale::En,
            state: &state,
            communities: &[],
            load: &load,
            own_addresses: &[],
            live_mode: true,
            create_photo: None,
        };
        let items = |community: &Community| {
            let props = props();
            home_items_cached(&props, community, || home_items(&props, community))
        };
        let first = items(&block);
        assert!(std::rc::Rc::ptr_eq(&first, &items(&block)));
        block.description = Some("Moved description".to_owned());
        let moved = items(&block);
        assert!(!std::rc::Rc::ptr_eq(&first, &moved));
        let other = community();
        let _ = items(&other);
        assert!(!std::rc::Rc::ptr_eq(&moved, &items(&block)));
    }
}

#[cfg(test)]
mod batch12_child_width_tests {
    use super::*;

    #[test]
    fn stray_panel_rests_empty() {
        assert_eq!(overview_child_width(f32::INFINITY, 16.0), 0.0);
        assert_eq!(overview_child_width(440.0, f32::NAN), 0.0);
        assert!(overview_child_width(440.0, 16.0) > 0.0);
    }

    #[test]
    fn standing_child_replays_stops_and_names_the_ring() {
        // Below the virtualization line each direct
        // child of the standing scroll builds once in
        // its own collection: its stops replay into the
        // standing collection in painted order, a stop
        // an earlier child already registered keeps its
        // first place, and the child holding the ring
        // names itself for the landing reveal. Outside
        // a collection the child builds directly, opens
        // no collection and rings nothing.
        let (built, ring) = standing_child(|| {
            assert!(!focus_collection_active());
            register_focus_stop("communities-standing-outside", "Outside", CommunitiesAction::Back)
        });
        assert!(!built && !ring);
        let (children, stops) = collect_focus_stops(Some("communities-standing-second"), || {
            (
                standing_child(|| {
                    register_focus_stop(
                        "communities-standing-first",
                        "First",
                        CommunitiesAction::Back,
                    )
                }),
                standing_child(|| {
                    [
                        register_focus_stop(
                            "communities-standing-second",
                            "Second",
                            CommunitiesAction::OpenCreate,
                        ),
                        register_focus_stop(
                            "communities-standing-first",
                            "Again",
                            CommunitiesAction::OpenCreate,
                        ),
                    ]
                }),
            )
        });
        assert_eq!(children.0, (false, false));
        assert_eq!(children.1, ([true, false], true));
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["communities-standing-first", "communities-standing-second"]);
        assert_eq!(&*stops[0].label, "First");
    }


    #[test]
    fn standing_piece_names_the_first_ringed_piece() {
        // A non-list page piece builds in its own
        // collection and appends direct in the panel
        // scroll: the first piece holding the ring
        // names the landing reveal, a later piece
        // registering the same stop keeps the first
        // piece's place, and the stops replay in
        // painted order once each.
        let (focused, stops) = collect_focus_stops(Some("communities-piece-second"), || {
            let mut children = Vec::new();
            let mut focused_child = None;
            push_standing_piece(&mut children, &mut focused_child, || {
                register_focus_stop("communities-piece-first", "First", CommunitiesAction::Back);
                div().into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                register_focus_stop("communities-piece-second", "Second", CommunitiesAction::SubmitCreate);
                div().into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                register_focus_stop("communities-piece-second", "Again", CommunitiesAction::Back);
                div().into_any_element()
            });
            assert_eq!(children.len(), 3);
            focused_child
        });
        assert_eq!(focused, Some(1));
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["communities-piece-first", "communities-piece-second"]);
        assert_eq!(&*stops[1].label, "Second");
    }

    #[test]
    fn focus_stops_collect_in_painted_order_once() {
        // Outside a collection registration paints no
        // ring and records nothing.
        assert!(!register_focus_stop("communities-outside", "Outside", CommunitiesAction::Back));
        let (rings, stops) = collect_focus_stops(Some("communities-second"), || {
            [
                register_focus_stop("communities-first", "First", CommunitiesAction::Back),
                register_focus_stop("communities-second", "Second", CommunitiesAction::OpenCreate),
                // A second registration under one id keeps
                // the first stop and its painted place.
                register_focus_stop("communities-first", "Again", CommunitiesAction::OpenCreate),
                register_focus_stop("communities-blank", "  ", CommunitiesAction::Back),
            ]
        });
        assert_eq!(rings, [false, true, false, false]);
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["communities-first", "communities-second", "communities-blank"]);
        assert_eq!(&*stops[0].label, "First");
        // A blank label falls back to the id, so the
        // registry never rejects the stop unnamed.
        assert_eq!(&*stops[2].label, "communities-blank");
    }

    #[test]
    fn virtual_row_stops_harvest_and_ring_in_the_closure() {
        // Past the virtualization line the row builds
        // inside a list closure after the shell
        // collection closes: the standing collection
        // harvests its stop in painted order first, and
        // the closure build answers only the captured
        // ring, registering nothing that outlives it.
        assert!(!focus_collection_active());
        let (focused_stop, stops) = collect_focus_stops(Some("communities-header-41"), || {
            assert!(focus_collection_active());
            assert!(register_focus_stop(
                "communities-header-41",
                "Row 41",
                CommunitiesAction::Back
            ));
            collecting_focused_stop()
        });
        assert_eq!(focused_stop.as_deref(), Some("communities-header-41"));
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["communities-header-41"]);
        assert!(!focus_collection_active());
        let ring = collect_closure_ring(focused_stop.as_deref(), || {
            register_focus_stop("communities-header-41", "Row 41", CommunitiesAction::Back)
        });
        assert!(ring);
        assert!(!focus_collection_active());
        // A closure paint with no ring captured rests
        // unringed, the overlay and screenshot rule.
        assert!(!collect_closure_ring(None, || {
            register_focus_stop("communities-header-41", "Row 41", CommunitiesAction::Back)
        }));
    }

    #[test]
    fn sheet_focus_stops_park_apart_and_drain() {
        // The sheet stops park apart from the panel
        // collection, so the shell traps Tab on the
        // sheet alone, and taking them drains the park:
        // a frame painting no sheet reads none instead
        // of the last sheet's rows.
        let _ = take_sheet_focus_stops();
        let (_, stops) = collect_focus_stops(Some("communities-sheet-close-0"), || {
            assert!(register_focus_stop(
                "communities-sheet-close-0",
                "Close",
                CommunitiesAction::CloseSheet
            ));
        });
        store_sheet_focus_stops(stops);
        let parked = take_sheet_focus_stops();
        assert_eq!(parked.len(), 1);
        assert_eq!(&*parked[0].id, "communities-sheet-close-0");
        assert!(take_sheet_focus_stops().is_empty());
    }
}
