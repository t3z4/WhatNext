//! The right info drawer: contact info and group info, sliced
//! 1:1 from the settled egui dock (`crates/app/src/profile/`)
//! in the WhatsApp native anatomy.
//!
//! Placement contract: this renders a fixed-width column, never
//! an overlay and never a modal. The caller puts it in the
//! shell's flex row as the third column, so opening it pushes
//! the conversation narrower (wrap), exactly the native drawer
//! behaviour; only a genuinely narrow window may overlay it,
//! and that decision stays with the shell. Sub-pages drill
//! inside the dock: the caller swaps [`InfoSubpage`] and the
//! header's left control becomes a back arrow, the native
//! placement for media, starred, notifications, disappearing
//! messages, encryption and chat lock. Nothing here opens a
//! popup.
//!
//! Stateless, like `primitives`: the caller entity owns the
//! chat, the current sub-page and every toggle, and receives
//! one [`InfoAction`] per click through a plain function
//! pointer wired with `Context::listener`. Rows whose data the
//! caller has not loaded render as empty states, never
//! invented members, media or security codes. Marks paint
//! through the `icons` facade paths.
//!
//! Anatomy ported from the egui dock, not reinvented: 408 pt
//! column (`DOCK_WIDTH`), 64 pt header with the close control
//! left of the title, 96 pt centred avatar, action circles,
//! 42 pt rows with the label on the 38 pt grid line, hairlines
//! inset to the label, and the native row order per kind.
//! Contact: the `@username` line under the identity when
//! the fetched public identity named one, media entry,
//! starred, mute, disappearing, chat lock, encryption,
//! the groups in common section when the backend holds
//! a shared member list, favorite, add to list, clear,
//! block, report, delete, remove contact.
//! Group: description, media entry, starred, notification
//! settings, encryption, disappearing, chat lock, members
//! (the Add member row leading, per-member admin and
//! remove controls for own admins), favorite, clear,
//! exit, the community section naming the community the
//! group belongs to with its sibling groups when the
//! backend holds that standing, then the management rows
//! (group settings,
//! invite link, reported messages for admins and
//! member requests under approval) drilling inside
//! the dock, the egui order. The member list carries
//! its search toggle, the 200-row cap with the See
//! all tail, and the self row's member-tag editor;
//! the invite page paints the link's QR over its text,
//! the egui page whole.
//! There is no group report row:
//! reports in this client are per message, matching the egui
//! dock's ruling.

use gpui::{
    div, img, prelude::*, px, AnyElement, Context, Div, FontWeight, ObjectFit, Stateful,
    StyledImage,
};

use crate::a11y::{self, A11y};
use crate::business::{self, ProfileLoad};
use crate::i18n::{self, Locale};
use crate::icons::{self, Icon};
use crate::model::{Chat, ChatId, ChatKind, Community, Message, MessageId, MessageKind};
use crate::theme::{Color, Theme, ON_SCRIM};

/// Drawer width in points, divider included. The widest panel
/// the three-column layout gives the info surface (egui
/// `DOCK_WIDTH`, widened from 360 by owner ruling).
pub const WIDTH: f32 = 408.0;
/// Simple row height (egui `DOCK_ROW_H`).
pub const ROW_H: f32 = 42.0;
/// Identity avatar diameter (egui profile header).
pub const AVATAR: f32 = 96.0;
/// Width of a dock row's icon seat, centred on the icon
/// axis; the label line stands one row gap past it.
const ROW_ICON_SEAT: f32 = 22.0;
/// Diameter of the Add member row's filled accent disc
/// (the egui row paints a circle of radius 15 on the
/// icon axis), wider than the seat it centres in.
const ADD_MEMBER_DISC: f32 = 30.0;
/// Height of the member row's filled admin pill (the
/// egui row allocates the pill 18 pt tall and rounds it
/// by half that, fully rounded).
const ADMIN_PILL_H: f32 = 18.0;
/// Text size inside the admin pill (the egui row paints
/// it medium at the micro step, under the caption step
/// the type ladder carries).
const ADMIN_PILL_TEXT: f32 = 10.0;

/// One media grid tile's side: three square tiles across
/// the drawer between its insets, gaps included. Fixed,
/// never flexed, so a lone photo stands as one grid cell
/// at the left instead of stretching into a caption card.
fn gallery_tile_size(theme: Theme) -> f32 {
    (WIDTH - 2.0 * theme.layout.drawer_inset_x - 2.0 * theme.spacing.s1) / 3.0
}

/// Height of the gallery tab strip (the egui gallery
/// allocates its tab row 34 pt).
const GALLERY_TAB_H: f32 = 34.0;
/// Height of the active gallery tab's accent underline
/// (the egui gallery strokes it 2 pt over the hairline).
const GALLERY_TAB_UNDERLINE_H: f32 = 2.0;

/// Diameter of a video tile's play disc (the egui cell
/// fills a circle of radius three quarters of the 20 pt
/// control glyph, so 30 pt across).
const GALLERY_VIDEO_DISC: f32 = 30.0;
/// Text size of a video tile's duration (the egui cell
/// paints it at the 10 pt micro step, white over the
/// frame at the cell's bottom right).
const GALLERY_DURATION_TEXT: f32 = 10.0;
/// Height of one links or docs gallery row (the egui
/// sections allocate each row 52 pt, whatever its text).
const GALLERY_ROW_H: f32 = 52.0;
/// Alpha of the wash a media tile wears under the
/// pointer (the egui cell crossfades the panel-alt rung
/// to 70 of 255 on hover, over the imagery).
const GALLERY_TILE_HOVER_ALPHA: u8 = 70;

/// Ink of one gallery tab label: the active tab reads in
/// the primary text colour, the rest secondary, the egui
/// gallery's tab paint. No chip fill and no count stand
/// on the strip; the counts live on the root entry row.
fn gallery_tab_ink(theme: Theme, active: bool) -> crate::theme::Color {
    if active {
        theme.colors.text_primary
    } else {
        theme.colors.text_secondary
    }
}

// ----------------------------------------------------------------
// Vocabulary
// ----------------------------------------------------------------

/// Which page the dock body shows. `Root` is the info body;
/// every other variant drills inside the dock and returns to
/// `Root` through the header back arrow. The caller owns the
/// current value; rows only ask for a change via
/// [`InfoAction::OpenSubpage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InfoSubpage {
    /// Contact info / group info body.
    #[default]
    Root,
    /// Media, links and docs gallery, on one tab.
    Media(MediaTab),
    /// This chat's starred messages.
    Starred,
    /// Notification settings (the mute toggle lives here for
    /// groups, the native placement).
    Notifications,
    /// Disappearing-messages duration picker.
    Disappearing,
    /// Encryption verification page.
    Encryption,
    /// Chat lock page.
    ChatLock,
    /// Group settings page: photo, name and description,
    /// add participant, invite link, approval, mode and
    /// permission choices, the egui card.
    GroupSettings,
    /// Group invite link page.
    GroupInvite,
    /// Add participant picker: roster contacts who are
    /// not members yet, a tap adds.
    AddParticipants,
    /// Member requests review, under approval.
    GroupRequests,
    /// Reported messages, admins only.
    GroupReported,
}

impl InfoSubpage {
    /// Header title in `locale`. The root title follows the
    /// chat kind, the native "Contact info" / "Group info"
    /// pair, through the core catalog.
    #[must_use]
    pub fn title(self, kind: ChatKind, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Root => match kind {
                    ChatKind::Direct => "profile.contact_info",
                    ChatKind::Group => "profile.group_info",
                    ChatKind::Channel => "channels.info",
                    ChatKind::Broadcast => "profile.broadcast_info",
                },
                Self::Media(_) => "profile.media",
                Self::Starred => "profile.starred_messages",
                Self::Notifications => "profile.notification_settings",
                Self::Disappearing => "profile.disappearing",
                Self::Encryption => "profile.verify_title",
                Self::ChatLock => "profile.chat_lock",
                Self::GroupSettings => "profile.group_settings",
                Self::GroupInvite => "profile.invite_link",
                Self::AddParticipants => "profile.add_participant",
                Self::GroupRequests => "profile.member_requests",
                Self::GroupReported => "profile.reported_messages",
            },
            locale,
        )
    }

    /// Where the header's left control leads: `None` at the
    /// root, where that control is the close X instead.
    #[must_use]
    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::Root => None,
            _ => Some(Self::Root),
        }
    }
}

/// One tab of the media gallery sub-page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MediaTab {
    /// Photos and videos grid.
    #[default]
    Media,
    /// Shared documents list.
    Docs,
    /// Shared links list.
    Links,
}

impl MediaTab {
    /// All tabs in native order.
    pub const ALL: [Self; 3] = [Self::Media, Self::Docs, Self::Links];

    /// Tab label in `locale`.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Media => "profile.counts_media",
                Self::Links => "profile.counts_links",
                Self::Docs => "profile.counts_docs",
            },
            locale,
        )
    }

    /// Empty-state pair (title, caption) for a tab with no
    /// loaded items, in the native wording for `locale`.
    #[must_use]
    pub fn empty(self, locale: Locale) -> (&'static str, &'static str) {
        let (title, caption) = match self {
            Self::Media => ("profile.gallery_media_empty", "profile.gallery_media_empty_body"),
            Self::Links => ("profile.gallery_links_empty", "profile.gallery_links_empty_body"),
            Self::Docs => ("profile.gallery_docs_empty", "profile.gallery_docs_empty_body"),
        };
        (i18n::t(title, locale), i18n::t(caption, locale))
    }
}

impl MediaTab {
    /// Whether a message belongs on this tab in this
    /// model. It overlaps the core gallery contract
    /// (`conversation_counts` and the `gallery_*`
    /// collectors the egui dock paints from) without
    /// matching it. A deleted message stands on no tab
    /// in both. Media here is the image, video and
    /// sticker kinds and docs the document kind, a
    /// view-once photo still standing as its
    /// placeholder tile, as in core, and a carousel
    /// standing as its blocks placeholder, as core
    /// counts and collects it as media. A link is an
    /// attached link preview or an http(s) href the
    /// bubble linkify finds in the painted text (the
    /// display body when one stands, else the body,
    /// which carries a media caption). That link rule
    /// is wider than core, whose `first_url` admits
    /// only an explicit http(s) scheme, in any case, in
    /// the body, an image or video caption, or carousel
    /// body and card text: a `www.` or bare-domain link
    /// stands here and not in core, while the bare word
    /// http stands in neither, the mailto and tel hrefs
    /// the bubble also linkifies are filtered out, and
    /// view-once content surfaces no link. The one
    /// predicate the counts and the gallery items
    /// share, so they can never disagree; the gallery
    /// bytes align by index with the slice that
    /// predicate built, not by reading it again.
    #[must_use]
    pub fn includes(self, message: &Message) -> bool {
        if message.deleted {
            return false;
        }
        match self {
            Self::Media => matches!(
                message.kind,
                MessageKind::Image
                    | MessageKind::Video
                    | MessageKind::Sticker
                    | MessageKind::Carousel
            ),
            Self::Links => !message.view_once && gallery_link_url(message).is_some(),
            Self::Docs => message.kind == MessageKind::Document,
        }
    }
}

/// The URL a Links row opens: the attached preview's own
/// URL, else the first http(s) href the bubble linkify
/// finds in the painted text (the display body when one
/// stands, else the body, which carries a media caption).
/// The one extraction [`MediaTab::includes`] and the tap
/// share, so a row never stands for a URL the tap cannot
/// open, nor opens one the row never stood for.
#[must_use]
pub fn gallery_link_url(message: &Message) -> Option<String> {
    if let Some(preview) = &message.link_preview {
        return Some(preview.url.clone());
    }
    let painted = message.display_body.as_deref().unwrap_or(&message.body);
    crate::rich_text::parse_cached(painted, &message.mention_spans)
        .links
        .iter()
        .find(|href| {
            href.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://"))
                || href.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        })
        .cloned()
}

/// The messages behind one gallery tab, newest first, the
/// egui gallery's paint order: the slice the caller builds
/// its gallery items from, filtered by the same rule the
/// counts use. The input stands in conversation order.
#[must_use]
pub fn gallery_messages<'a>(messages: &[&'a Message], tab: MediaTab) -> Vec<&'a Message> {
    messages.iter().copied().filter(|message| tab.includes(message)).rev().collect()
}

/// What tapping one gallery item asks for, resolved by
/// identity from the painted slice: a media tile opens
/// its own message in the viewer, a view-once tile
/// locates its message in the stream where its own
/// rules apply, a link row opens its URL through the
/// system opener, a document row downloads, the egui
/// gallery's paths. The index never re-enters a
/// differently ordered or differently filtered list, so
/// a deleted message or another tab's rows cannot shift
/// the tap onto a neighbour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GalleryTap {
    /// Open this message in the gallery viewer.
    Media(MessageId),
    /// Locate this view-once message in the stream.
    Locate(MessageId),
    /// Open this URL through the system opener.
    Link(String),
    /// Download this document message.
    Document(MessageId),
}

/// Resolve a tap on gallery item `index` of `tab` against
/// the same slice the dock painted; `None` past its end.
#[must_use]
pub fn gallery_tap(messages: &[&Message], tab: MediaTab, index: usize) -> Option<GalleryTap> {
    let message = gallery_messages(messages, tab).get(index).copied()?;
    match tab {
        // View-once content never opens in the viewer
        // from its placeholder tile, the egui cell rule
        // and the full gallery's open route alike: the
        // tap locates the message instead of dumping
        // the reader into the gallery with no viewer.
        MediaTab::Media if message.view_once || message.kind == MessageKind::Carousel => {
            Some(GalleryTap::Locate(message.id))
        }
        MediaTab::Media => Some(GalleryTap::Media(message.id)),
        MediaTab::Links => gallery_link_url(message).map(GalleryTap::Link),
        MediaTab::Docs => Some(GalleryTap::Document(message.id)),
    }
}

/// The model bytes for a gallery slice, index-aligned
/// with it: entry `i` is message `i`'s paintable media
/// bytes (the wire thumbnail, or the full pixels once
/// the fetch upgraded them), or `None` while unresolved
/// and always for view-once media. Feed the result to
/// [`InfoDockProps::gallery_photos`] beside items built
/// from the same slice, and the drawer tiles paint the
/// same bytes the conversation tile paints.
#[must_use]
pub fn gallery_photos<'a>(messages: &[&'a Message]) -> Vec<Option<&'a [u8]>> {
    messages
        .iter()
        .map(|message| {
            // A carousel cell is its blocks placeholder,
            // never card content, so its bytes stand
            // nowhere in the grid, the egui cell whole.
            if message.kind == MessageKind::Carousel {
                None
            } else {
                message.paintable_media_bytes().map(|bytes| &bytes[..])
            }
        })
        .collect()
}

/// Disappearing-messages duration, the native four-step set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Disappearing {
    /// Timer off.
    #[default]
    Off,
    /// 24 hours.
    Hours24,
    /// 7 days.
    Days7,
    /// 90 days.
    Days90,
}

impl Disappearing {
    /// All durations in native order.
    pub const ALL: [Self; 4] = [Self::Off, Self::Hours24, Self::Days7, Self::Days90];

    /// The wire timer in seconds this pick sends.
    #[must_use]
    pub const fn secs(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Hours24 => 86_400,
            Self::Days7 => 604_800,
            Self::Days90 => 7_776_000,
        }
    }

    /// The pick a wire timer reads as; a value outside
    /// the native four-step set reads as the nearest
    /// standing step the server reported, never a guess
    /// between steps.
    #[must_use]
    pub const fn from_secs(secs: u32) -> Self {
        match secs {
            0 => Self::Off,
            1..=86_400 => Self::Hours24,
            86_401..=604_800 => Self::Days7,
            _ => Self::Days90,
        }
    }

    /// Row label in `locale`, also the value under the
    /// root row.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(
            match self {
                Self::Off => "profile.off",
                Self::Hours24 => "profile.duration_24h",
                Self::Days7 => "profile.duration_7d",
                Self::Days90 => "profile.duration_90d",
            },
            locale,
        )
    }
}

/// Media / links / docs counts for the entry row's total,
/// computed by the caller from the loaded conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MediaCounts {
    /// Photos and videos.
    pub media: usize,
    /// Shared links.
    pub links: usize,
    /// Shared documents.
    pub docs: usize,
}

impl MediaCounts {
    /// Count one chat's loaded messages by gallery tab. The
    /// single rule every caller shares, so the entry row, the
    /// tab chips and the gallery items behind them can never
    /// disagree: [`MediaTab::includes`] alone decides,
    /// the dock rule above, which overlaps the core
    /// gallery contract without matching it.
    #[must_use]
    pub fn from_messages<'a>(messages: impl IntoIterator<Item = &'a Message>) -> Self {
        let mut counts = Self::default();
        for message in messages {
            for tab in MediaTab::ALL {
                if tab.includes(message) {
                    match tab {
                        MediaTab::Media => counts.media = counts.media.saturating_add(1),
                        MediaTab::Links => counts.links = counts.links.saturating_add(1),
                        MediaTab::Docs => counts.docs = counts.docs.saturating_add(1),
                    }
                }
            }
        }
        counts
    }

    /// The total the entry row prints.
    #[must_use]
    pub const fn total(self) -> usize {
        self.media.saturating_add(self.links).saturating_add(self.docs)
    }

    /// The count behind one gallery tab.
    #[must_use]
    pub const fn of(self, tab: MediaTab) -> usize {
        match tab {
            MediaTab::Media => self.media,
            MediaTab::Links => self.links,
            MediaTab::Docs => self.docs,
        }
    }
}

/// One group member row, caller-resolved. The picture
/// state and tint seed ride the row whole, resolved by
/// the caller from the member's wire identity (the
/// sender-avatar funnel) or its roster chat, so the row
/// paints the same photo and tint the chat list paints
/// for that person, never a name-seeded silhouette
/// standing in for a picture the funnel could fetch.
#[derive(Debug, Clone, PartialEq)]
pub struct Member<'a> {
    /// Index into the caller's full member slice, so a
    /// filtered or capped row still names its member.
    pub index: usize,
    /// Display name.
    pub name: &'a str,
    /// The member's self-chosen label in this group,
    /// riding beside the name; empty hides it.
    pub subtitle: &'a str,
    /// Carries the admin badge.
    pub admin: bool,
    /// This account's own row: no admin or remove
    /// controls stand on it.
    pub is_self: bool,
    /// The member's profile picture state whole:
    /// landed bytes, a fetch in flight, or known
    /// absent, the facade's three states.
    pub photo: crate::avatar::AvatarPhotoBytes,
    /// The identity tint seed, the chat row's seed for
    /// the same person.
    pub avatar_seed: u8,
}

/// One groups-in-common row, caller-resolved: the
/// group chat itself, so the row paints its own
/// avatar and title, the community it belongs to as
/// the caption above the name when it has one, and
/// the member-names line under the name. The row
/// carries no picture copy of its own: the avatar
/// state derives from `chat` alone at paint time, so
/// the chat record stays the one source of truth and
/// a caller can never hand the row a stale photo
/// beside a fresher chat.
#[derive(Debug, Clone, Copy)]
pub struct CommonGroup<'a> {
    pub chat: &'a Chat,
    pub caption: Option<&'a str>,
    pub members_line: &'a str,
}

impl CommonGroup<'_> {
    /// The group avatar's picture state, whole,
    /// derived from the chat record: landed bytes win
    /// over a stale loading flag, an empty photo with
    /// its fetch still in flight reads loading, and
    /// anything else reads known-absent, the facade's
    /// three states. The row paints it through
    /// `seeded_bytes_state`, so a loading group never
    /// folds into the default form standing in.
    fn avatar_photo(&self) -> crate::avatar::AvatarPhotoBytes {
        chat_avatar_photo(self.chat)
    }
}

/// The one derivation every dock avatar seat reads:
/// the picture state whole from the chat record
/// alone, landed bytes winning over a stale loading
/// flag, an empty photo with its fetch in flight
/// reading loading, and anything else known-absent,
/// the facade's three states. No seat carries a
/// picture copy of its own, so a caller can never
/// hand the dock a stale or foreign photo beside
/// the chat it names.
fn chat_avatar_photo(chat: &Chat) -> crate::avatar::AvatarPhotoBytes {
    crate::avatar::avatar_photo_state(chat.photo.as_ref(), chat.photo_loading)
}

/// The community a group belongs to, caller-resolved
/// through [`community_standing`]: its name, and the
/// sibling groups standing in it beside this one, in
/// roster order. A group in no known community carries
/// none of it and paints no section, the egui rule.
#[derive(Debug, Clone, Copy)]
pub struct CommunitySection<'a> {
    pub name: &'a str,
    pub siblings: &'a [&'a Chat],
}

/// Which community a group stands in, and which sibling
/// groups stand beside it: the egui panel rule over the
/// standings the backend already holds. The community
/// is the one whose joined groups or announcement group
/// name this chat; the siblings are its other joined
/// and announcement groups that still stand as roster
/// groups, in roster order, this chat never among
/// them. A direct chat, a group in no known community
/// and a blank community name resolve to nothing, so
/// the section never invents a community.
#[must_use]
pub fn community_standing(
    communities: &[Community],
    chats: &[Chat],
    chat_id: ChatId,
) -> Option<(String, Vec<ChatId>)> {
    let chat = chats.iter().find(|chat| chat.id == chat_id)?;
    if chat.kind != ChatKind::Group {
        return None;
    }
    let community = communities.iter().find(|community| {
        community.groups.contains(&chat_id) || community.announcement_chat == Some(chat_id)
    })?;
    if community.name.trim().is_empty() {
        return None;
    }
    let siblings = chats
        .iter()
        .filter(|standing| {
            standing.id != chat_id
                && standing.is_group()
                && (community.groups.contains(&standing.id)
                    || community.announcement_chat == Some(standing.id))
        })
        .map(|standing| standing.id)
        .collect();
    Some((community.name.clone(), siblings))
}

/// A group's permission standings as the settings page
/// paints them; `None` is unreported and paints no
/// standing choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroupPermissions {
    pub approval: Option<bool>,
    pub announce: Option<bool>,
    pub locked: Option<bool>,
    pub member_add_admins_only: Option<bool>,
    pub member_link_admins_only: Option<bool>,
    pub no_frequently_forwarded: Option<bool>,
    pub allow_admin_reports: Option<bool>,
    pub limit_sharing: Option<bool>,
}

/// Which boolean permission a settings switch writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupPermission {
    MemberAddAdminsOnly,
    MemberLinkAdminsOnly,
    NoFrequentlyForwarded,
    AllowAdminReports,
    LimitSharing,
}

/// The group settings page's painted fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupField {
    Subject,
    Description,
    MemberSearch,
    MemberLabel,
}

/// One pending membership request row, caller-resolved,
/// with the requester's picture state and identity tint
/// seed whole, the member row's rule: the address behind
/// the request fetches through the sender-avatar funnel
/// instead of painting a name-seeded silhouette forever.
#[derive(Debug, Clone, PartialEq)]
pub struct JoinRequest<'a> {
    pub name: &'a str,
    pub photo: crate::avatar::AvatarPhotoBytes,
    pub avatar_seed: u8,
}

/// One reported-message row, caller-resolved: the
/// archived sender and body when this device holds
/// the message, and the reporters joined for the
/// by-line (empty hides it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportedEntry<'a> {
    pub snippet: Option<(&'a str, &'a str)>,
    pub reporters: &'a str,
}

/// The group management data behind the dock: own role,
/// invite link, permissions, the info drafts and the
/// add-participant candidates. `None` on the props
/// hides every management row (broadcast lists).
#[derive(Debug, Clone, Copy)]
pub struct GroupDock<'a> {
    pub own_admin: bool,
    pub members_loaded: bool,
    pub member_count: usize,
    pub invite_link: Option<&'a str>,
    pub permissions: GroupPermissions,
    pub subject: &'a str,
    pub description_draft: &'a str,
    pub focused_field: Option<GroupField>,
    pub add_candidates: &'a [Member<'a>],
    /// A photo stands on the group, so Remove photo
    /// offers.
    pub has_photo: bool,
    /// Member search field standing and its query.
    pub member_search_open: bool,
    pub member_search: &'a str,
    /// Rows hidden past the painted cap; the See all
    /// tail names the count, `None` hides the tail.
    pub see_all_more: Option<usize>,
    /// The add-participant share-history switch.
    pub share_history: bool,
    /// A retryable history share stands, so the
    /// settings page offers its retry.
    pub history_retry: bool,
    /// Own member label draft and standing value; the
    /// editor saves only a changed draft, the egui
    /// gate, and stands open under the member list
    /// when the self row's tag action opened it.
    pub member_label_draft: &'a str,
    pub own_label: Option<&'a str>,
    pub member_label_open: bool,
    pub member_label_pending: bool,
    /// Pending requests; `None` until a fetch answered.
    pub join_requests: Option<&'a [JoinRequest<'a>]>,
    /// Reported messages; `None` until the fetch
    /// answered, with its failure line apart.
    pub reported: Option<&'a [ReportedEntry<'a>]>,
    pub reported_error: Option<&'a str>,
}

/// One starred-message row on the starred sub-page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarredEntry<'a> {
    /// Sender line ("You" for own messages, caller-resolved).
    pub sender: &'a str,
    /// Date label beside the sender.
    pub meta: &'a str,
    /// Message snippet, already redacted by the caller where
    /// the message kind demands it.
    pub snippet: &'a str,
}

/// One gallery item on the media sub-page: a tile caption for
/// media, a title/subtitle row for links and docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalleryItem<'a> {
    /// Caption or title.
    pub title: &'a str,
    /// Subtitle; empty hides it.
    pub subtitle: &'a str,
    /// Sealed media: its tile paints the lock
    /// placeholder, never content, the egui cell rule.
    pub view_once: bool,
    /// Stated length of a video tile in seconds, the
    /// play disc and duration the tile wears; `None`
    /// for a photo, a GIF and every links/docs row.
    /// A stated zero stands the disc alone, never an
    /// invented 0:00 under it.
    pub video_secs: Option<u32>,
    /// A GIF tile: it wears the GIF badge on the scrim
    /// chip instead of the play disc and duration, the
    /// global gallery's tile rule.
    pub gif: bool,
    /// A carousel tile: its blocks placeholder stands
    /// and its tap locates the message, the egui cell
    /// whole, never card content.
    pub carousel: bool,
}

/// The tile marks one message's gallery item carries:
/// a video's stated length, or the GIF flag, never
/// both and never for sealed media, whose tile is the
/// lock placeholder alone. The caller feeds the pair
/// into [`GalleryItem`] beside the slice it built, so
/// a tile can never wear another message's duration.
#[must_use]
pub fn gallery_tile_marks(message: &Message) -> (Option<u32>, bool) {
    if message.view_once || message.kind != MessageKind::Video {
        return (None, false);
    }
    if message.gif_playback {
        (None, true)
    } else {
        (Some(message.video_secs), false)
    }
}

/// Everything the dock can ask the caller to do. Confirmations
/// for the destructive tail (clear, block, report, delete,
/// exit) are the caller's dialogs; the dock only reports the
/// tap, in the native order those rows stand.
#[derive(Debug, Clone, PartialEq)]
pub enum InfoAction {
    /// Header X at the root: close the drawer.
    Close,
    /// Header back arrow on a sub-page: return to the root.
    Back,
    /// Drill into a sub-page inside the dock.
    OpenSubpage(InfoSubpage),
    /// Audio call action circle.
    AudioCall,
    /// Video call action circle.
    VideoCall,
    /// Search action circle: search inside this chat.
    SearchInChat,
    /// Mute toggle flipped (root row for contacts, the
    /// notifications page for groups).
    ToggleMute,
    /// Chat lock toggle flipped on its page.
    ToggleChatLock,
    /// A disappearing duration was picked.
    SetDisappearing(Disappearing),
    /// The disappearing page's Learn more link: open
    /// the Help Center article in the system browser,
    /// the egui page whole.
    OpenDisappearingHelp,
    /// The disappearing page footer's default-timer
    /// link: close the dock onto the default timer row
    /// in Settings, the egui footer whole.
    OpenDefaultTimerSettings,
    /// A starred entry was tapped: locate it in the
    /// conversation. Index into the caller's starred slice.
    OpenStarred(usize),
    /// A gallery item was tapped. Index into the caller's
    /// gallery slice for the open tab.
    OpenGalleryItem(usize),
    /// A member row was tapped. Index into the caller's
    /// member slice.
    OpenMember(usize),
    /// A groups-in-common row was tapped: open that
    /// group chat, the egui open-chat intent.
    OpenCommonGroup(ChatId),
    /// A community sibling row was tapped: open that
    /// group chat, the egui open-sibling intent.
    OpenSiblingGroup(ChatId),
    /// Favourite row: add or remove, caller reads the chat.
    ToggleFavorite,
    /// Add to list row, contacts only: open the label
    /// checklist for this chat at the tap point, the egui
    /// pointer anchor the picker clamps inside the window.
    /// The row spec carries the origin; the row's click
    /// fills in where the tap landed.
    OpenLabels(f32, f32),
    /// Clear chat row (danger).
    ClearChat,
    /// Block / unblock row, contacts only (danger).
    ToggleBlock,
    /// Report row, contacts only (danger).
    Report,
    /// Delete chat row, contacts only (danger tail).
    DeleteChat,
    /// Remove contact row, saved direct contacts only:
    /// stands after the delete row, the egui user body
    /// tail, and asks for its confirm before anything
    /// leaves the saved set.
    RemoveContact,
    /// Exit group row, groups only (danger tail).
    ExitGroup,
    /// A group settings field was tapped for editing.
    FocusGroupField(GroupField),
    /// Save group info button.
    SaveGroupInfo,
    /// Change photo button on the settings page.
    ChangeGroupPhoto,
    /// Remove photo button on the settings page.
    RemoveGroupPhoto,
    /// An add-participant candidate was tapped. Index
    /// into the caller's candidate slice.
    AddParticipant(usize),
    /// Make or remove admin on a member row. Index into
    /// the caller's member slice.
    ToggleMemberAdmin(usize),
    /// Remove a member row. Index into the caller's
    /// member slice; the caller confirms.
    RemoveMember(usize),
    /// Show link button on the invite page.
    FetchInviteLink,
    /// Copy link button on the invite page.
    CopyInviteLink,
    /// Reset link button on the invite page.
    ResetInviteLink,
    /// Approve new members switch.
    ToggleApproval,
    /// Who can send messages radio.
    SetAnnounce(bool),
    /// Who can edit group info radio.
    SetLocked(bool),
    /// A permission radio or switch.
    SetGroupPermission(GroupPermission, bool),
    /// Member header search toggle.
    ToggleMemberSearch,
    /// See all tail: lift the member cap.
    SeeAllMembers,
    /// Self row member-tag action: open the editor.
    OpenMemberLabelEditor,
    /// Save the member label draft.
    SaveMemberLabel,
    /// Share recent messages switch.
    ToggleShareHistory,
    /// Retry sharing button.
    RetryHistoryShare,
    /// Review button: fetch the pending requests.
    FetchJoinRequests,
    /// Approve or reject one request. Index into the
    /// caller's request slice.
    ReviewJoinRequest(usize, bool),
    /// Retry the reported fetch from its failure line.
    RetryReported,
    /// View catalog row in the business section: the caller
    /// opens this chat's catalog browsing.
    OpenBusinessCatalog,
    /// A business link line (website or mailto), already
    /// validated as an OS target by the business module.
    OpenBusinessLink(String),
    /// The business hours status row: expand or collapse
    /// the week's hours under it.
    ToggleBusinessHours,
    /// Retry the business profile fetch from its failed
    /// line in the dock.
    RetryBusinessProfile,
    /// The business identity Add circle: open the
    /// new-contact form prefilled with this business.
    AddBusinessContact,
    /// The business identity Share circle: copy the
    /// business name over its number.
    ShareBusinessProfile,
}

/// The trailing danger row each kind closes with.
#[must_use]
pub const fn trailing_danger(kind: ChatKind) -> InfoAction {
    match kind {
        ChatKind::Direct | ChatKind::Channel | ChatKind::Broadcast => InfoAction::DeleteChat,
        ChatKind::Group => InfoAction::ExitGroup,
    }
}

/// Callback into the caller entity, one action per tap. A
/// plain function pointer, like `primitives::PickHandler`, so
/// the dock stays stateless and ownership stays in one place.
pub type InfoHandler<T> = fn(&mut T, InfoAction, &mut Context<T>);

// ----------------------------------------------------------------
// Props
// ----------------------------------------------------------------

/// Everything one frame of the dock paints. Build with
/// [`InfoDockProps::new`] and set the fields the caller has
/// loaded; unloaded data stays at its empty default and
/// renders as the native empty state.
#[derive(Debug, Clone)]
pub struct InfoDockProps<'a> {
    /// Tokens for the active scheme; light and dark paint
    /// through the same code.
    pub theme: Theme,
    /// Interface locale every label, caption, empty state
    /// and accessible name in the drawer resolves through.
    pub locale: Locale,
    /// The chat whose info stands open. Name, subtitle, kind,
    /// mute and favorite read from here, and so does the
    /// identity hero's profile picture: the props carry no
    /// picture copy of their own, the hero state derives
    /// from this record alone at paint time (landed photo,
    /// fetch in flight as the plain tile disc, or known
    /// absent, the native header rule), so the chat stays
    /// the one source of truth for contact and group
    /// heroes alike.
    pub chat: &'a Chat,
    /// The account's own profile name, for the self
    /// chat's dock title (the own name plus the
    /// localized "(You)" suffix, the egui
    /// `display_chat_title`); empty or the placeholder
    /// default falls back to the stored title inside
    /// the shared rule.
    pub own_profile_name: &'a str,
    /// Current page inside the dock.
    pub subpage: InfoSubpage,
    /// Contact About override; `None` paints the chat
    /// record's own About, the one source the live
    /// adapter fills.
    pub about: Option<&'a str>,
    /// Group description; `None` prints the native
    /// "No description yet." line.
    pub description: Option<&'a str>,
    /// Entry-row counts.
    pub counts: MediaCounts,
    /// Gallery items for the open media tab.
    pub gallery_items: &'a [GalleryItem<'a>],
    /// Encoded photo bytes for the media tab's tiles,
    /// index-aligned with `gallery_items`: entry `i` is
    /// item `i`'s model media bytes, or `None` while
    /// they are unresolved. Build it with
    /// [`gallery_photos`] over the same slice the items
    /// came from. The slice may be shorter than
    /// `gallery_items` (missing entries paint the labelled
    /// placeholder tile); links and docs rows ignore it.
    pub gallery_photos: &'a [Option<&'a [u8]>],
    /// This chat's starred entries, newest first.
    pub starred: &'a [StarredEntry<'a>],
    /// Group members in display order; the caller truncates
    /// long lists the way native pages them.
    pub members: &'a [Member<'a>],
    /// The groups this contact belongs to, in roster
    /// order, direct chats alone; empty paints no
    /// groups-in-common section, the egui rule.
    pub common_groups: &'a [CommonGroup<'a>],
    /// The community this group belongs to, with its
    /// sibling groups; `None` paints no community
    /// section, the egui rule.
    pub community: Option<CommunitySection<'a>>,
    /// Current disappearing duration.
    pub disappearing: Disappearing,
    /// Chat lock state.
    pub locked: bool,
    /// Block state, contacts only; flips the row to Unblock.
    pub blocked: bool,
    /// Security code text for the encryption page, when the
    /// session has one. `None` prints the pending line and
    /// never a fabricated code.
    pub security_code: Option<&'a str>,
    /// Group management data; `None` hides the
    /// management rows and pages.
    pub group: Option<GroupDock<'a>>,
    /// The chat's business section, direct chats only;
    /// `None` (not asked, or not a direct chat) paints no
    /// section, and a fetched non-business paints none
    /// either, the egui dock rule.
    pub business: Option<BusinessSection<'a>>,
    /// Persistent scroll for the virtualized group root:
    /// past the virtualization line the flattened root
    /// (identity, rows, member window, tail rows) rides
    /// this variable list instead of painting every member
    /// into the dock scroller. `None` paints the standing
    /// root at any count (headless fixtures).
    pub root_scroll: Option<&'a crate::r#virtual::VariableScroll>,
    /// Persistent scroll for the standing drawer body
    /// below the virtualization line, keyed by chat and
    /// sub-page so another chat or page opens at the
    /// top. `None` paints the standing body on the
    /// element's own scroll state (headless fixtures).
    pub standing_scroll: Option<&'a crate::r#virtual::StandingScroll>,
}

/// The business section's caller-resolved data: where the
/// profile fetch stands, the local weekday and minute for
/// the open/closed row (`None` paints no status rather than
/// a guessed one), and whether the week's hours stand
/// expanded under it.
#[derive(Debug, Clone, Copy)]
pub struct BusinessSection<'a> {
    /// Where the business profile fetch stands.
    pub profile: &'a ProfileLoad,
    /// Local weekday and minute, for the status row.
    pub now: Option<(business::Weekday, u32)>,
    /// Whether the week's hours stand expanded.
    pub hours_expanded: bool,
}

impl<'a> InfoDockProps<'a> {
    /// Root page for `chat` with nothing else loaded yet.
    #[must_use]
    pub fn new(theme: Theme, chat: &'a Chat) -> Self {
        Self {
            theme,
            locale: Locale::default(),
            chat,
            own_profile_name: "",
            subpage: InfoSubpage::Root,
            about: None,
            description: None,
            counts: MediaCounts::default(),
            gallery_items: &[],
            gallery_photos: &[],
            starred: &[],
            members: &[],
            common_groups: &[],
            community: None,
            disappearing: Disappearing::Off,
            locked: false,
            blocked: false,
            security_code: None,
            group: None,
            business: None,
            root_scroll: None,
            standing_scroll: None,
        }
    }

    /// The identity hero's picture state, whole,
    /// derived from `chat` alone through
    /// [`chat_avatar_photo`], the one source every
    /// dock avatar seat reads.
    fn avatar_photo(&self) -> crate::avatar::AvatarPhotoBytes {
        chat_avatar_photo(self.chat)
    }
}

// ----------------------------------------------------------------
// Render
// ----------------------------------------------------------------

/// One catalog string in the drawer's locale.
fn tr(props: &InfoDockProps<'_>, key: &'static str) -> &'static str {
    i18n::t(key, props.locale)
}

/// The bell a mute row paints: the crossed bell only
/// while the chat stands muted, the plain bell while
/// it does not, the egui dock rule whole. A fixed
/// crossed bell beside an off switch read as muted
/// whatever the standing was.
fn mute_bell_icon(muted: bool) -> Icon {
    if muted {
        Icon::BellOff
    } else {
        Icon::Bell
    }
}

/// The explanation the notifications page paints above
/// its mute switch, the egui page whole.
fn notifications_explanation(locale: Locale) -> &'static str {
    i18n::t("profile.notifications_body", locale)
}

/// The explanation the chat lock page paints above its
/// switch, the egui page whole.
fn chat_lock_explanation(locale: Locale) -> &'static str {
    i18n::t("profile.chat_lock_body", locale)
}

/// The subtitle under the Encryption row: the contact
/// panel points at verifying the code, the group panel
/// at more info, the egui rows whole. A channel dock
/// borrowing the contact anatomy and a broadcast dock
/// borrowing the group anatomy read with their panel.
fn encryption_subtitle(locale: Locale, kind: ChatKind) -> &'static str {
    match kind {
        ChatKind::Direct | ChatKind::Channel => i18n::t("profile.encryption_verify", locale),
        ChatKind::Group | ChatKind::Broadcast => i18n::t("profile.encryption_more", locale),
    }
}

/// The Help Center article the disappearing page's
/// Learn more link opens, the egui page whole.
pub const DISAPPEARING_HELP_URL: &str = "https://faq.whatsapp.com/673193694148537";

/// The Learn more link word under the disappearing
/// explanation, the egui page whole.
fn disappearing_learn_more(locale: Locale) -> &'static str {
    i18n::t("profile.disappearing_learn_more", locale)
}

/// The disappearing page footer sentence in its three
/// painted segments: the prose before the link, the
/// default-timer link word itself and the prose after
/// it, the egui footer whole. Joined they read as the
/// one sentence the page closes with.
fn disappearing_footer(locale: Locale) -> (&'static str, &'static str, &'static str) {
    (
        i18n::t("profile.disappearing_footer_before", locale),
        i18n::t("profile.disappearing_footer_link", locale),
        i18n::t("profile.disappearing_footer_after", locale),
    )
}

/// The prose the encryption page paints under its disc
/// or code: the egui verify page whole, naming the chat
/// it verifies (or the account itself on the self chat)
/// and never pointing at a code that is not there while
/// the session holds none. A generic line read the same
/// over every chat and named neither.
fn encryption_prose(locale: Locale, own: bool, name: &str, has_code: bool) -> String {
    match (has_code, own) {
        (true, true) => i18n::t("profile.verify_self", locale).to_owned(),
        (true, false) => i18n::tf("profile.verify_other", locale, &[("name", name)]),
        (false, true) => i18n::t("profile.verify_self_pending", locale).to_owned(),
        (false, false) => i18n::tf("profile.verify_other_pending", locale, &[("name", name)]),
    }
}

/// Accessible node for a [`RowSpec`] row: a toggle row is a
/// switch carrying its on/off state (the `a11y::switch`
/// contract, so assistive technology never hears a bare
/// "switch"), every other row a button. The label is the
/// row's painted label, already in the drawer locale.
fn row_a11y(label: String, trailing: &Trailing) -> A11y {
    match trailing {
        Trailing::Toggle(on) => a11y::switch(label, *on),
        _ => a11y::button(label),
    }
}

/// Accessible node for a member row: the name, then the
/// painted subtitle and admin badge when they stand, so
/// the row announces everything it paints.
fn member_label(locale: Locale, name: &str, subtitle: &str, admin: bool) -> String {
    let mut label = name.to_owned();
    if !subtitle.is_empty() {
        label.push_str(", ");
        label.push_str(subtitle);
    }
    if admin {
        label.push_str(", ");
        label.push_str(admin_pill_label(locale));
    }
    label
}

fn member_a11y(locale: Locale, name: &str, subtitle: &str, admin: bool) -> A11y {
    a11y::button(member_label(locale, name, subtitle, admin))
}

/// One drawer control the shell registry tabs
/// to: the header control, the identity and
/// business circles, an entry or common-group
/// row, the member search toggle and field, a
/// member row with its tag chip and trailing
/// admin and remove controls, the See all tail,
/// the member label editor, or a sub-page
/// control (a gallery tab, tile or row, a
/// starred entry, a disappearing radio or link,
/// a group field, button or radio, an invite,
/// request or add-participant control), in
/// painted order behind the whole drawer stop.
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
    pub action: InfoAction,
}

thread_local! {
    static FOCUS_COLLECT: std::cell::RefCell<
        Option<(Option<String>, Vec<FocusStop>, crate::primitives::FocusIdIndex)>,
    > =
        const { std::cell::RefCell::new(None) };
}

/// Paint `render` while collecting the drawer focus
/// stops its controls register, in painted order, with
/// `focused_stop` naming the shell's standing ring
/// so the focused row paints its ring. Outside a
/// collection registration is a no-op and no ring
/// paints, so screenshot paints stay exact.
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

/// Register one drawer control as a focus stop and
/// answer whether the shell ring stands on it. A
/// second registration under one id keeps the first,
/// the settings registry rule.
fn register_focus_stop(id: &str, label: &str, action: InfoAction) -> bool {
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
    action: InfoAction,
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

/// Whether a focus collection stands open, so the
/// virtual root harvests its member stops only for
/// the shell registry.
fn focus_collection_active() -> bool {
    FOCUS_COLLECT.with(|slot| slot.borrow().is_some())
}

/// The shell ring the standing collection paints,
/// for a virtual root thunk to carry into its window
/// paint.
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

/// Build one virtualized root item inside a
/// ring-only collection naming the captured shell
/// ring, so the focused member row paints its ring
/// in the window paint. The stops it registers drop:
/// the standing collection already harvested every
/// member in painted order before the list closure
/// was built, off-screen members included.
fn collect_closure_ring<R>(focused_stop: Option<&str>, build: impl FnOnce() -> R) -> R {
    collect_focus_stops(focused_stop, build).0
}

/// Build one direct child of the standing drawer
/// scroll inside its own collection, replay its stops
/// into the standing collection in painted order, and
/// answer whether the shell ring stands on a stop
/// inside it, so the caller reveals that child once
/// per Tab landing. The child builds once and paints
/// its ring under the captured ring exactly as a
/// direct build does; a stop an earlier child already
/// registered keeps its first place through the one
/// registry rule. Outside a collection the child
/// builds directly and rings nothing, the headless
/// fixture rule.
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

/// Build one piece of the standing drawer body as a
/// direct child of the drawer scroll and append it,
/// so a Tab landing on a chrome or sub-page stop
/// inside it reveals that piece below the fold.
fn push_standing_piece(
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
    build: impl FnOnce() -> AnyElement,
) {
    let (child, ring) = standing_child(build);
    push_standing_child(children, focused_child, child, ring);
}

/// Register one member row's own stop, ahead of its
/// trailing controls in painted order, and answer
/// whether the ring stands on it. The action is the
/// row tap whole: open the member. The standing
/// paint and the virtual harvest register through
/// here, so a member stop reads the same at any
/// count.
fn register_member_row_stop(locale: Locale, member: &MemberOwned) -> bool {
    register_focus_stop(
        &format!("info-member-{}", member.index),
        &member_label(locale, &member.name, &member.subtitle, member.admin),
        InfoAction::OpenMember(member.index),
    )
}

/// The admin control's label, the row paint and
/// the harvest reading the one derivation.
fn member_admin_label(locale: Locale, admin: bool) -> String {
    i18n::t(if admin { "profile.remove_admin" } else { "profile.make_admin" }, locale).to_owned()
}

/// The remove control's label, naming who it removes.
fn member_remove_label(locale: Locale, name: &str) -> String {
    i18n::tf("common.remove_named", locale, &[("name", name)])
}

/// Register one member row's trailing control stops
/// in painted order, the harvest twin of the discs
/// the row paint builds through
/// [`member_control_weak`]: same ids, labels and
/// actions, no element built. Only an own admin
/// beside another member paints them, the row rule.
fn register_member_control_stops(locale: Locale, own_admin: bool, member: &MemberOwned) {
    if !own_admin || member.is_self {
        return;
    }
    register_focus_stop(
        &format!("info-member-admin-{}", member.index),
        &member_admin_label(locale, member.admin),
        InfoAction::ToggleMemberAdmin(member.index),
    );
    register_focus_stop(
        &format!("info-member-remove-{}", member.index),
        &member_remove_label(locale, &member.name),
        InfoAction::RemoveMember(member.index),
    );
}

/// Register the drawer header control as a focus
/// stop, ahead of every body stop in painted
/// order: Close on the root, Back on a sub-page,
/// the label and action its tap carries whole.
fn register_header_stop(label: &str, action: InfoAction) -> bool {
    register_focus_stop("info-dock-header-control", label, action)
}

/// Register one entry row as a focus stop and
/// answer whether the ring stands on it. The id
/// is the element id's flat spelling, repeated
/// rows carrying their index suffix, the label
/// the row's painted label and the action the
/// tap action whole. The standing paint and the
/// virtual root harvest register through here,
/// so an entry stop reads the same at any count.
fn register_row_stop(spec: &RowSpec) -> bool {
    let id = match spec.id_index {
        Some(index) => format!("{}-{index}", spec.id),
        None => spec.id.to_owned(),
    };
    register_focus_stop(&id, &spec.label, spec.action.clone())
}

/// Register the member search toggle as a focus
/// stop, ahead of the search field and the Add
/// member row in painted order. The id is the
/// toggle element id's flat spelling, the member
/// controls' rule.
fn register_member_search_toggle_stop(label: &str) -> bool {
    register_focus_stop(
        "info-member-search-toggle-0",
        label,
        InfoAction::ToggleMemberSearch,
    )
}

/// Register the member search field as a focus
/// stop, the toggle's door whole: Enter asks for
/// the field's focus, the tap action.
fn register_member_search_field_stop(label: &str) -> bool {
    register_focus_stop(
        "info-member-search",
        label,
        InfoAction::FocusGroupField(GroupField::MemberSearch),
    )
}

/// Register the See all tail as a focus stop,
/// behind the member rows it expands past. The
/// label is the painted count wording whole.
fn register_see_all_stop(label: &str) -> bool {
    register_focus_stop("info-members-see-all", label, InfoAction::SeeAllMembers)
}

/// The self row tag chip's label, the chip paint
/// and the virtual harvest reading the one
/// derivation.
fn member_tag_label(locale: Locale) -> &'static str {
    i18n::t("profile.add_member_tag", locale)
}

/// Register the self row's member-tag chip as a
/// focus stop, behind its row stop and ahead of
/// any trailing control. Only the self row with
/// no label set paints the chip, the row rule,
/// so any other member registers nothing and
/// answers no ring.
fn register_member_tag_stop(label: &str, member: &MemberOwned) -> bool {
    if !member.is_self || !member.subtitle.is_empty() {
        return false;
    }
    register_focus_stop(
        &format!("info-member-tag-{}", member.index),
        label,
        InfoAction::OpenMemberLabelEditor,
    )
}

/// Register one identity or business action
/// circle as a focus stop and answer whether
/// the ring stands on it. The id and label are
/// the circle element's own, the action its tap
/// whole, so the standing paint names the same
/// stop the virtual root harvest registers.
fn register_circle_stop(id: &str, label: &str, action: InfoAction) -> bool {
    register_focus_stop(id, label, action)
}

/// The identity circles in painted order: id,
/// label and tap action, the one derivation the
/// identity paint and the virtual root harvest
/// read, so a circle stop reads the same at any
/// member count.
fn identity_circles(locale: Locale) -> [(&'static str, &'static str, InfoAction); 3] {
    [
        ("info-action-audio", i18n::t("attach.audio", locale), InfoAction::AudioCall),
        ("info-action-video", i18n::t("message.video", locale), InfoAction::VideoCall),
        ("info-action-search", i18n::t("profile.search", locale), InfoAction::SearchInChat),
    ]
}

/// Harvest the identity circles' stops in
/// painted order and answer whether the ring
/// stands on any of them, so a Tab landing on
/// a circle reveals the circles item past the
/// virtualization line. Registration is data
/// only, no element builds off-screen.
fn register_identity_circle_stops(locale: Locale) -> bool {
    let mut focused = false;
    for (id, label, action) in identity_circles(locale) {
        focused = register_circle_stop(id, label, action) || focused;
    }
    focused
}

/// One common-group row's accessible label: the
/// community caption, the group name and the
/// member-names line, each painted line in
/// order, the row paint and its stop reading
/// the one derivation.
fn common_group_label(group: &CommonGroup<'_>) -> String {
    let mut label = String::new();
    if let Some(caption) = group.caption {
        label.push_str(caption);
        label.push_str(", ");
    }
    label.push_str(&group.chat.name);
    if !group.members_line.is_empty() {
        label.push_str(", ");
        label.push_str(group.members_line);
    }
    label
}

/// Register one common-group row as a focus
/// stop and answer whether the ring stands on
/// it. The id is the row element id's flat
/// spelling, the chat it opens naming it, and
/// the action the row tap whole.
fn register_common_group_stop(chat_id: ChatId, label: &str) -> bool {
    register_focus_stop(
        &format!("info-common-group-{}", chat_id.0),
        label,
        InfoAction::OpenCommonGroup(chat_id),
    )
}

/// One gallery tab's element id, the tab paint
/// and its stop reading the one spelling.
fn gallery_tab_id(tab: MediaTab) -> &'static str {
    match tab {
        MediaTab::Media => "info-tab-media",
        MediaTab::Links => "info-tab-links",
        MediaTab::Docs => "info-tab-docs",
    }
}

/// Register one gallery tab as a focus stop
/// ahead of the items under it and answer
/// whether the ring stands on it. The label is
/// the painted tab word, the action the tab
/// tap whole: open that tab in the dock.
fn register_gallery_tab_stop(tab: MediaTab, locale: Locale) -> bool {
    register_focus_stop(
        gallery_tab_id(tab),
        tab.label(locale),
        InfoAction::OpenSubpage(InfoSubpage::Media(tab)),
    )
}

/// Register one gallery item as a focus stop
/// and answer whether the ring stands on it:
/// a media tile, a link row or a document row
/// under its element id's flat spelling, the
/// label its accessible name whole and the
/// action the item tap.
fn register_gallery_item_stop(tab: MediaTab, index: usize, label: &str) -> bool {
    let id = match tab {
        MediaTab::Media => format!("info-gallery-tile-{index}"),
        MediaTab::Links => format!("info-gallery-link-row-{index}"),
        MediaTab::Docs => format!("info-gallery-row-{index}"),
    };
    register_focus_stop(&id, label, InfoAction::OpenGalleryItem(index))
}

/// One gallery link row's accessible label: the
/// title and the URL it opens, the row paint
/// and its stop reading the one derivation.
fn gallery_link_label(title: &str, url: &str) -> String {
    if url.is_empty() {
        title.to_owned()
    } else {
        format!("{title}, {url}")
    }
}

/// One gallery document row's accessible label:
/// the file name and its size and date meta,
/// the row paint and its stop reading the one
/// derivation.
fn gallery_doc_label(title: &str, subtitle: &str) -> String {
    if subtitle.is_empty() {
        title.to_owned()
    } else {
        format!("{title}, {subtitle}")
    }
}

/// One starred entry's accessible label: sender
/// and date, then the snippet, the two painted
/// lines as one name, the entry paint and its
/// stop reading the one derivation.
fn starred_label(sender: &str, meta: &str, snippet: &str) -> String {
    format!("{sender}  \u{b7}  {meta}: {snippet}")
}

/// Register one starred entry as a focus stop
/// and answer whether the ring stands on it.
/// The id is the entry element id's flat
/// spelling, the action the entry tap whole:
/// locate it in the conversation.
fn register_starred_stop(index: usize, label: &str) -> bool {
    register_focus_stop(
        &format!("info-starred-entry-{index}"),
        label,
        InfoAction::OpenStarred(index),
    )
}

/// Register one accent link word as a focus
/// stop and answer whether the ring stands on
/// it. The id and label are the link element's
/// own, the action its tap whole.
fn register_link_stop(id: &str, label: &str, action: InfoAction) -> bool {
    register_focus_stop(id, label, action)
}

/// Register one disappearing duration radio as
/// a focus stop and answer whether the ring
/// stands on it. The id is the radio element
/// id's flat spelling, the label the painted
/// duration word and the action the pick whole.
fn register_disappearing_option_stop(index: usize, duration: Disappearing, locale: Locale) -> bool {
    register_focus_stop(
        &format!("info-disappearing-option-{index}"),
        duration.label(locale),
        InfoAction::SetDisappearing(duration),
    )
}

/// Register one group field as a focus stop and
/// answer whether the ring stands on it. The
/// id and label are the field element's own;
/// Enter asks for the field's focus, the tap
/// action, and the shell claims nothing for it
/// while a field edit stands, so Space still
/// types there, the member search rule.
fn register_group_field_stop(id: &str, label: &str, field: GroupField) -> bool {
    register_focus_stop(id, label, InfoAction::FocusGroupField(field))
}

/// Register one group button as a focus stop
/// and answer whether the ring stands on it:
/// the settings, invite, request, reported and
/// member label save buttons under their
/// element ids, the label the painted word and
/// the action the tap whole.
fn register_group_button_stop(id: &str, label: &str, action: InfoAction) -> bool {
    register_focus_stop(id, label, action)
}

/// One Everyone / Only admins radio's
/// accessible label: the permission title
/// names which choice it is, then the painted
/// choice word, the radio paint and its stop
/// reading the one derivation.
fn permission_radio_label(title: &str, label: &str) -> String {
    format!("{title}: {label}")
}

/// Register one Everyone / Only admins radio
/// as a focus stop and answer whether the ring
/// stands on it. The id is the radio element
/// id's flat spelling, the label the title and
/// choice whole and the action the pick.
fn register_permission_radio_stop(
    id: &str,
    index: usize,
    title: &str,
    label: &str,
    action: InfoAction,
) -> bool {
    register_focus_stop(
        &format!("{id}-{index}"),
        &permission_radio_label(title, label),
        action,
    )
}

/// One named action's accessible label: the
/// catalog action word, then who it acts on,
/// so repeated rows never announce as
/// identical bare verbs, the paint and its stop
/// reading the one derivation.
fn named_label(action: &str, name: &str) -> String {
    format!("{action}: {name}")
}

/// Register one request review button as a
/// focus stop and answer whether the ring
/// stands on it. The id is the button element
/// id's flat spelling, the label the named
/// action whole and the action the review tap.
fn register_request_stop(index: usize, approve: bool, label: &str) -> bool {
    let id = if approve {
        format!("info-request-approve-{index}")
    } else {
        format!("info-request-reject-{index}")
    };
    register_focus_stop(&id, label, InfoAction::ReviewJoinRequest(index, approve))
}

/// Register one add-participant candidate as a
/// focus stop and answer whether the ring
/// stands on it. The id is the candidate
/// element id's flat spelling, the label the
/// named action whole and the action the tap:
/// add that contact.
fn register_add_candidate_stop(index: usize, label: &str) -> bool {
    register_focus_stop(
        &format!("info-add-candidate-{index}"),
        label,
        InfoAction::AddParticipant(index),
    )
}

/// Whether the member label editor's Save
/// stands armed: a changed draft with no save
/// in flight, the egui gate the editor paint
/// and the virtual root harvest read, so the
/// muted Save registers no stop at any count.
fn member_label_save_stands(draft: &str, own_label: Option<&str>, pending: bool) -> bool {
    draft.trim() != own_label.unwrap_or("") && !pending
}

/// The member label editor's control labels:
/// the field caption and the armed Save word,
/// the one derivation the editor paint and the
/// virtual root harvest read, so a stop label
/// never drifts from the control it names. The
/// muted Save paints text alone, no control,
/// and names its word at its own paint site.
fn member_label_editor_labels(locale: Locale) -> (&'static str, &'static str) {
    (
        i18n::t("profile.member_label", locale),
        i18n::t("common.save", locale),
    )
}

/// Harvest the member label editor's stops in
/// painted order and answer whether the ring
/// stands on any of them: the field, then the
/// Save button while it stands armed, so a Tab
/// landing on either reveals the editor item
/// past the virtualization line. Registration
/// is data only, no element builds off-screen.
fn register_member_label_editor_stops(
    locale: Locale,
    draft: &str,
    own_label: Option<&str>,
    pending: bool,
) -> bool {
    let (field_label, save_label) = member_label_editor_labels(locale);
    let field_focused =
        register_group_field_stop("info-member-label", field_label, GroupField::MemberLabel);
    let save_focused = member_label_save_stands(draft, own_label, pending)
        && register_group_button_stop(
            "info-member-label-save",
            save_label,
            InfoAction::SaveMemberLabel,
        );
    field_focused || save_focused
}

/// Harvest one flattened root item's focus stops
/// in painted order and answer whether the ring
/// stands on any of them, so a Tab landing
/// reveals that item. The identity circles,
/// entry rows, the member search toggle and
/// field, member rows with their chip and
/// trailing controls, the See all tail and the
/// member label editor register; labels, prose,
/// separators and the empty members state paint
/// no stop. Registration is data only, no
/// element builds off-screen.
fn register_root_item_stops(locale: Locale, chrome: &RootChrome, item: &RootItem) -> bool {
    match item {
        RootItem::Row(spec) => register_row_stop(spec),
        RootItem::MembersHeader(_) => {
            chrome.has_group && register_member_search_toggle_stop(&chrome.member_search_label)
        }
        RootItem::MemberSearch => register_member_search_field_stop(&chrome.member_search_label),
        RootItem::Member(member) => {
            let row_focused = register_member_row_stop(locale, member);
            let chip_focused = register_member_tag_stop(member_tag_label(locale), member);
            register_member_control_stops(locale, chrome.own_admin, member);
            row_focused
                || chip_focused
                || collecting_focused_stop().is_some_and(|stop| {
                    stop == format!("info-member-admin-{}", member.index)
                        || stop == format!("info-member-remove-{}", member.index)
                })
        }
        RootItem::SeeAll(_, label) => register_see_all_stop(label),
        RootItem::IdentityCircles => register_identity_circle_stops(locale),
        RootItem::MemberLabelEditor => register_member_label_editor_stops(
            locale,
            &chrome.member_label_draft,
            chrome.own_label.as_deref(),
            chrome.member_label_pending,
        ),
        RootItem::IdentityHead
        | RootItem::Label(_)
        | RootItem::Prose(_)
        | RootItem::Separator
        | RootItem::EmptyMembers => false,
    }
}

/// The drawer root harvest cache key: every input a
/// flattened root item's stops read, in flattened
/// order, so a hit replays exactly the stops the
/// standing root would register, each tagged with
/// its item index for the Tab landing reveal. An
/// entry row reads its id, id index, label and
/// action whole; the members header and the search
/// field read the chrome search label under the
/// has-group gate; a member reads its index, name,
/// subtitle, admin and self flags under the locale
/// and the own-admin gate; the See all tail reads
/// its label, the count already spelled inside it.
/// The identity circles item stands as its own
/// shape, its circles reading the locale alone,
/// the identity head above it a no-stop shape, and
/// the member label editor as its own shape carrying the one
/// leg its stops read past the locale: whether its
/// Save stands armed, derived from the chrome draft,
/// own label and pending flag through the standing
/// gate, so typing that leaves the gate standing
/// replays and arming or muting the Save rebuilds.
/// The stop-free items (labels, prose, separators,
/// the empty members state) stand as one no-stop
/// shape: their count and order move the reveal
/// indices, their words never move a stop, and
/// swapping one in for the identity or the editor
/// misses. Paint-only legs (row
/// icons, subtitles, trailing values, danger and
/// accent, the header count wording) never
/// invalidate. The key stands whole and compares
/// whole, never hashed. It answers the standing key
/// through a borrowed match, cheap legs first, and
/// builds its owned key only on a miss, only past
/// the virtualization line inside a collection, so
/// a repaint clones no string and a short root or a
/// sub-page paint clones nothing, the gallery
/// harvest's rule.
#[derive(Debug, Clone, PartialEq)]
struct RootHarvestKey {
    locale: Locale,
    has_group: bool,
    own_admin: bool,
    member_search_label: String,
    items: Vec<RootHarvestItem>,
}

/// One flattened root item as the harvest cache key
/// reads it, the stop legs alone.
#[derive(Debug, Clone, PartialEq)]
enum RootHarvestItem {
    NoStop,
    IdentityCircles,
    MemberLabelEditor {
        save_stands: bool,
    },
    MembersHeader,
    MemberSearch,
    Row {
        id: &'static str,
        id_index: Option<usize>,
        label: String,
        action: InfoAction,
    },
    Member {
        index: usize,
        name: String,
        subtitle: String,
        admin: bool,
        is_self: bool,
    },
    SeeAll {
        label: String,
    },
}

thread_local! {
    /// The last drawer root harvest: the standing
    /// root's key and its stops, so a frame that
    /// repaints the standing root (scroll, hover,
    /// ring move) replays the stops instead of
    /// deriving every member and row label again
    /// beside the window paint. One entry bounds it;
    /// a moved key leg evicts and rebuilds once.
    static ROOT_HARVEST: std::cell::RefCell<
        Option<(RootHarvestKey, std::rc::Rc<[(FocusStop, usize)]>)>,
    > = const { std::cell::RefCell::new(None) };
}

fn root_harvest_item(chrome: &RootChrome, item: &RootItem) -> RootHarvestItem {
    match item {
        RootItem::Row(spec) => RootHarvestItem::Row {
            id: spec.id,
            id_index: spec.id_index,
            label: spec.label.clone(),
            action: spec.action.clone(),
        },
        RootItem::MembersHeader(_) => RootHarvestItem::MembersHeader,
        RootItem::MemberSearch => RootHarvestItem::MemberSearch,
        RootItem::Member(member) => RootHarvestItem::Member {
            index: member.index,
            name: member.name.clone(),
            subtitle: member.subtitle.clone(),
            admin: member.admin,
            is_self: member.is_self,
        },
        RootItem::SeeAll(_, label) => RootHarvestItem::SeeAll { label: label.clone() },
        RootItem::IdentityCircles => RootHarvestItem::IdentityCircles,
        RootItem::MemberLabelEditor => RootHarvestItem::MemberLabelEditor {
            save_stands: member_label_save_stands(
                &chrome.member_label_draft,
                chrome.own_label.as_deref(),
                chrome.member_label_pending,
            ),
        },
        RootItem::IdentityHead
        | RootItem::Label(_)
        | RootItem::Prose(_)
        | RootItem::Separator
        | RootItem::EmptyMembers => RootHarvestItem::NoStop,
    }
}

fn root_harvest_key(locale: Locale, chrome: &RootChrome, items: &[RootItem]) -> RootHarvestKey {
    RootHarvestKey {
        locale,
        has_group: chrome.has_group,
        own_admin: chrome.own_admin,
        member_search_label: chrome.member_search_label.clone(),
        items: items.iter().map(|item| root_harvest_item(chrome, item)).collect(),
    }
}

/// The cheap legs of one root item's key match: the
/// shape, the scalar legs and the string lengths,
/// before any string content or the row action (a
/// business link action carries its url) compares.
fn root_harvest_item_cheap(
    chrome: &RootChrome,
    cached: &RootHarvestItem,
    item: &RootItem,
) -> bool {
    match (cached, item) {
        (
            RootHarvestItem::NoStop,
            RootItem::IdentityHead
            | RootItem::Label(_)
            | RootItem::Prose(_)
            | RootItem::Separator
            | RootItem::EmptyMembers,
        ) => true,
        (RootHarvestItem::IdentityCircles, RootItem::IdentityCircles) => true,
        (
            RootHarvestItem::MemberLabelEditor { save_stands },
            RootItem::MemberLabelEditor,
        ) => {
            *save_stands
                == member_label_save_stands(
                    &chrome.member_label_draft,
                    chrome.own_label.as_deref(),
                    chrome.member_label_pending,
                )
        }
        (RootHarvestItem::MembersHeader, RootItem::MembersHeader(_)) => true,
        (RootHarvestItem::MemberSearch, RootItem::MemberSearch) => true,
        (
            RootHarvestItem::Row { id, id_index, label, .. },
            RootItem::Row(spec),
        ) => *id == spec.id && *id_index == spec.id_index && label.len() == spec.label.len(),
        (
            RootHarvestItem::Member { index, name, subtitle, admin, is_self },
            RootItem::Member(member),
        ) => {
            *index == member.index
                && *admin == member.admin
                && *is_self == member.is_self
                && name.len() == member.name.len()
                && subtitle.len() == member.subtitle.len()
        }
        (RootHarvestItem::SeeAll { label }, RootItem::SeeAll(_, standing)) => {
            label.len() == standing.len()
        }
        _ => false,
    }
}

/// The content legs of one root item's key match,
/// answering only behind the cheap legs, so the
/// shape already stands: the label and action
/// strings compare whole, never hashed.
fn root_harvest_item_content(cached: &RootHarvestItem, item: &RootItem) -> bool {
    match (cached, item) {
        (RootHarvestItem::Row { label, action, .. }, RootItem::Row(spec)) => {
            *label == spec.label && *action == spec.action
        }
        (RootHarvestItem::Member { name, subtitle, .. }, RootItem::Member(member)) => {
            *name == member.name && *subtitle == member.subtitle
        }
        (RootHarvestItem::SeeAll { label }, RootItem::SeeAll(_, standing)) => {
            *label == *standing
        }
        _ => true,
    }
}

fn root_harvest_matches(
    key: &RootHarvestKey,
    locale: Locale,
    chrome: &RootChrome,
    items: &[RootItem],
) -> bool {
    // Cheap legs first, whole root: locale, the
    // group and own-admin gates, the search label
    // length, the item count and every item's cheap
    // legs answer before any string content, so a
    // moved member index misses without walking a
    // name.
    key.locale == locale
        && key.has_group == chrome.has_group
        && key.own_admin == chrome.own_admin
        && key.member_search_label.len() == chrome.member_search_label.len()
        && key.items.len() == items.len()
        && key
            .items
            .iter()
            .zip(items.iter())
            .all(|(cached, item)| root_harvest_item_cheap(chrome, cached, item))
        && key.member_search_label == chrome.member_search_label
        && key
            .items
            .iter()
            .zip(items.iter())
            .all(|(cached, item)| root_harvest_item_content(cached, item))
}

/// Harvest the virtualized root's stops into the
/// standing collection, building each of the
/// `items` items through `build` only when the
/// cache key moved, the gallery harvest whole:
/// `matches` answers the standing key against the
/// borrowed item legs, cheap legs first, so a
/// repaint builds no owned key and clones no
/// string; `key` builds the owned key only on a
/// miss. A miss harvests inside a nested
/// collection and replays, so the standing
/// collection sees the same sequence either way
/// and a stop the drawer chrome already registered
/// keeps its first place. Each stop carries its
/// root item index, so the caller reveals the item
/// a Tab landing rings however far off-screen it
/// stands.
fn harvest_root_stops(
    matches: impl Fn(&RootHarvestKey) -> bool,
    key: impl FnOnce() -> RootHarvestKey,
    items: usize,
    build: impl FnMut(usize),
) -> std::rc::Rc<[(FocusStop, usize)]> {
    let cached = ROOT_HARVEST.with(|slot| {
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
            ROOT_HARVEST.with(|slot| {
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

/// Accessible node for a starred entry: sender and date,
/// then the snippet, the two painted lines as one name.
fn starred_a11y(sender: &str, meta: &str, snippet: &str) -> A11y {
    a11y::button(starred_label(sender, meta, snippet))
}

/// Accessible node for a named action on one person (add
/// this candidate, approve or reject this request): the
/// catalog action word, then who it acts on, so repeated
/// rows never announce as identical bare verbs.
fn named_a11y(action: &str, name: &str) -> A11y {
    a11y::button(named_label(action, name))
}

/// Accessible node for one gallery tab: the painted
/// label alone, selected state and place in the tab set
/// carried as state, not spelled into the name, the egui
/// gallery's tab node.
fn gallery_tab_a11y(label: &str, active: bool, index: usize) -> A11y {
    a11y::tab(label.to_owned(), active, index + 1, MediaTab::ALL.len())
}

/// Accessible node for one Everyone / Only admins radio:
/// the permission title names which choice it is, the
/// checked state and place in the pair ride as state.
fn permission_radio_a11y(title: &str, label: &str, selected: bool, index: usize) -> A11y {
    a11y::radio(permission_radio_label(title, label), selected, index + 1, 2)
}

/// Render the drawer as a push column: hairline divider on
/// its left edge, header, then the scrolling page body. The
/// caller places it as a flex sibling of the conversation so
/// the conversation wraps narrower; this module never
/// positions itself absolutely.
pub fn render<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let theme = props.theme;
    // The header builds before the body so its
    // stop registers in painted order, ahead of
    // every entry and member stop under it.
    let header = header(props, cx, on_action);
    // The standing body stands as direct pieces in
    // the drawer scroll, each naming its landing, so
    // a Tab ring on a chrome or sub-page stop below
    // the fold reveals its piece; the virtualized
    // root alone stands as one list piece.
    let (body, focused_child, virtualized): (Vec<AnyElement>, Option<usize>, bool) =
        match props.subpage {
            InfoSubpage::Root => root_body(props, cx, on_action),
            InfoSubpage::Media(tab) => {
                let (pieces, focused) = media_body(props, tab, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::Starred => {
                let (pieces, focused) = starred_body(props, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::Notifications => {
                let (pieces, focused) = notifications_body(props, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::Disappearing => {
                let (pieces, focused) = disappearing_body(props, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::Encryption => {
                let (pieces, focused) = encryption_body(props);
                (pieces, focused, false)
            }
            InfoSubpage::ChatLock => {
                let (pieces, focused) = chat_lock_body(props, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::GroupSettings => {
                let (pieces, focused) = group_settings_body(props, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::GroupInvite => {
                let (pieces, focused) = group_invite_body(props, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::AddParticipants => {
                let (pieces, focused) = add_participants_body(props, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::GroupRequests => {
                let (pieces, focused) = group_requests_body(props, cx, on_action);
                (pieces, focused, false)
            }
            InfoSubpage::GroupReported => {
                let (pieces, focused) = group_reported_body(props, cx, on_action);
                (pieces, focused, false)
            }
        };
    // Record the drawer identity at any count, so a
    // root that virtualized still breaks the standing
    // key: coming back below the line to another chat
    // or sub-page opens at the top, never stale.
    if let Some(scroll) = props.standing_scroll {
        scroll.reset_for((props.chat.id.0, props.subpage));
        if !virtualized && focus_collection_active() {
            // Reveal the piece the ring stands on,
            // once per landing; a ring on the header
            // clears the landing, so tabbing back
            // into the body reveals again.
            scroll.reveal_focused_child_named(focused_child, collecting_focused_name());
        }
    }
    div()
        .w(px(WIDTH))
        .h_full()
        .flex()
        .bg(theme.colors.bg_panel.gpui())
        .text_color(theme.colors.text_primary.gpui())
        .child(div().w(px(1.0)).h_full().bg(theme.colors.border.gpui()))
        .child(div().flex_1().h_full().flex().flex_col().child(header).child(
            if virtualized {
                // The flattened root list owns the scroll;
                // no outer scroller nests around it.
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .pb(px(theme.spacing.s6))
                    .children(body)
                    .into_any_element()
            } else {
                // Below the line the standing paint
                // scrolls here on the keyed handle above.
                let mut scroller = div()
                    .id("info-dock-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .pb(px(theme.spacing.s6));
                if let Some(scroll) = props.standing_scroll {
                    scroller = scroller.track_scroll(scroll.handle());
                }
                scroller.children(body).into_any_element()
            },
        ))
}

/// Header: close X (root) or back arrow (sub-page) left of
/// the title, the native drawer header. No trailing control:
/// native keeps this header bare.
fn header<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let theme = props.theme;
    let (icon, action, label) = match props.subpage.parent() {
        None => (Icon::X, InfoAction::Close, tr(props, "common.close")),
        Some(_) => (Icon::ArrowBack, InfoAction::Back, tr(props, "common.back")),
    };
    let focused = register_header_stop(label, action.clone());
    div()
        .h(px(theme.layout.header))
        .px(px(theme.layout.drawer_inset_x))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .child(
            div()
                .id("info-dock-header-control")
                .size(px(theme.layout.hit_target_min))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .role(gpui::Role::Button)
                .aria_label(label)
                .when(focused, |disc| {
                    disc.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                .child(icons::element_resting(icon, icons::SIZE_MENU, theme.colors.text_primary))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, action.clone(), cx);
                })),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(px(theme.type_scale.heading))
                        .child(props.subpage.title(props.chat.kind, props.locale)),
                )
                // The encryption page header stands two
                // lines, the egui verify header whole: the
                // verify title over the chat it verifies.
                .when(props.subpage == InfoSubpage::Encryption, |block| {
                    block.child(
                        div()
                            .truncate()
                            .text_color(theme.colors.text_secondary.gpui())
                            .text_size(px(theme.type_scale.caption))
                            .child(crate::chat_list::display_title(
                                props.chat,
                                props.own_profile_name,
                                props.locale,
                            )),
                    )
                }),
        )
}

// ----------------------------------------------------------------
// Root body
// ----------------------------------------------------------------

/// Owned member row for the flattened root: the borrowed
/// [`Member`] with its strings owned, so a row thunk never
/// borrows the caller's slice.
#[derive(Debug, Clone, PartialEq)]
struct MemberOwned {
    index: usize,
    name: String,
    subtitle: String,
    admin: bool,
    is_self: bool,
    photo: crate::avatar::AvatarPhotoBytes,
    avatar_seed: u8,
}

/// Revision tag for the hero picture state, so the
/// virtual root repaints when a fetch lands or clears
/// even when nothing else in the root moved: the state
/// kind, and for a photo its byte identity.
fn avatar_photo_revision(state: &crate::avatar::AvatarPhotoBytes) -> (u8, usize, usize) {
    match state {
        crate::avatar::AvatarPhotoBytes::Photo(bytes) => (2, bytes.len(), bytes.as_ptr() as usize),
        crate::avatar::AvatarPhotoBytes::Loading => (1, 0, 0),
        crate::avatar::AvatarPhotoBytes::Absent => (0, 0, 0),
    }
}

/// The chrome facts the flattened group root rebuilds its
/// non-member items from, owned once per render and shared
/// by every item thunk. The owned chat clone carries its
/// photo as a shared refcount, so the identity hero's
/// picture state derives from that record alone in the
/// thunks, without a byte copy and without a second
/// picture field that could drift from the chat.
struct RootChrome {
    chat: Chat,
    own_profile_name: String,
    has_group: bool,
    own_admin: bool,
    member_search_open: bool,
    member_search: String,
    member_search_label: String,
    member_label_draft: String,
    own_label: Option<String>,
    member_label_pending: bool,
    focused_field: Option<GroupField>,
}

impl RootChrome {
    /// The identity hero's picture state, whole,
    /// derived from the owned chat clone alone
    /// through [`chat_avatar_photo`].
    fn avatar_photo(&self) -> crate::avatar::AvatarPhotoBytes {
        chat_avatar_photo(&self.chat)
    }
}

/// One flattened item of the group root past the
/// virtualization line, in the standing paint's order:
/// identity, description, entry rows, the members block
/// with its member window, then the tail rows. Only the
/// visible window builds, however many members stand
/// behind it.
enum RootItem {
    IdentityHead,
    IdentityCircles,
    Label(String),
    Prose(String),
    Row(RowSpec),
    Separator,
    MembersHeader(String),
    MemberSearch,
    EmptyMembers,
    Member(MemberOwned),
    SeeAll(usize, String),
    MemberLabelEditor,
}

/// Whether the members empty state may stand: only a
/// loaded list the caller counted at zero, with no
/// search standing, is known empty. A list not yet
/// loaded and a search that filtered every row out
/// paint no empty claim, the egui members section,
/// which stands no section at all before its live
/// list lands and no row under a fruitless search.
fn members_empty_stands(props: &InfoDockProps<'_>) -> bool {
    props.members.is_empty()
        && props.group.is_some_and(|group| {
            group.members_loaded && group.member_count == 0 && group.member_search.trim().is_empty()
        })
}

fn root_items(props: &InfoDockProps<'_>) -> Vec<RootItem> {
    let mut items = vec![
        RootItem::IdentityHead,
        RootItem::IdentityCircles,
        RootItem::Label(tr(props, "profile.description").to_owned()),
        RootItem::Prose(
            props.description.unwrap_or(tr(props, "profile.no_description")).to_owned(),
        ),
    ];
    let mut media = RowSpec::nav(
        "info-media",
        Icon::Image,
        tr(props, "profile.media"),
        InfoSubpage::Media(MediaTab::Media),
    );
    media.trailing = Trailing::ValueChevron(props.counts.total().to_string());
    items.push(RootItem::Row(media));
    items.push(RootItem::Separator);
    items.push(RootItem::Row(RowSpec::nav(
        "info-starred",
        Icon::Star,
        tr(props, "profile.starred_messages"),
        InfoSubpage::Starred,
    )));
    items.push(RootItem::Row(RowSpec::nav(
        "info-notifications",
        mute_bell_icon(props.chat.muted),
        tr(props, "profile.notification_settings"),
        InfoSubpage::Notifications,
    )));
    let mut encryption = RowSpec::nav(
        "info-encryption",
        Icon::Lock,
        tr(props, "profile.encryption"),
        InfoSubpage::Encryption,
    );
    encryption.subtitle = Some(encryption_subtitle(props.locale, props.chat.kind).to_string());
    items.push(RootItem::Row(encryption));
    let mut disappearing = RowSpec::nav(
        "info-disappearing",
        Icon::Timer,
        tr(props, "profile.disappearing"),
        InfoSubpage::Disappearing,
    );
    disappearing.subtitle = Some(props.disappearing.label(props.locale).to_string());
    items.push(RootItem::Row(disappearing));
    let mut lock = RowSpec::nav(
        "info-chat-lock",
        Icon::Shield,
        tr(props, "profile.chat_lock"),
        InfoSubpage::ChatLock,
    );
    lock.subtitle =
        Some(tr(props, if props.locked { "profile.on" } else { "profile.off" }).to_string());
    items.push(RootItem::Row(lock));
    items.push(RootItem::Separator);
    let label = match props.group {
        Some(group) if group.members_loaded => i18n::tf(
            "profile.members_count",
            props.locale,
            &[("count", &group.member_count.to_string())],
        ),
        _ => tr(props, "profile.members").to_owned(),
    };
    items.push(RootItem::MembersHeader(label));
    if let Some(group) = props.group {
        if group.member_search_open {
            items.push(RootItem::MemberSearch);
        }
        items.push(RootItem::Row(RowSpec::accent_nav(
            "info-add-member",
            Icon::GroupAdd,
            tr(props, "profile.add_member"),
            InfoSubpage::AddParticipants,
        )));
    }
    if members_empty_stands(props) {
        items.push(RootItem::EmptyMembers);
    }
    for member in props.members {
        items.push(RootItem::Member(MemberOwned {
            index: member.index,
            name: member.name.to_owned(),
            subtitle: member.subtitle.to_owned(),
            admin: member.admin,
            is_self: member.is_self,
            photo: member.photo.clone(),
            avatar_seed: member.avatar_seed,
        }));
    }
    if let Some(more) = props.group.and_then(|group| group.see_all_more) {
        let label = i18n::tf(
            "profile.see_all_more",
            props.locale,
            &[("count", &more.to_string())],
        );
        items.push(RootItem::SeeAll(more, label));
    }
    if props.group.is_some_and(|group| group.member_label_open) {
        items.push(RootItem::MemberLabelEditor);
    }
    items.push(RootItem::Separator);
    items.push(RootItem::Row(RowSpec::action(
        "info-favorite",
        Icon::Heart,
        tr(
            props,
            if props.chat.favorite { "profile.remove_favorite" } else { "profile.add_favorite" },
        ),
        InfoAction::ToggleFavorite,
    )));
    items.push(RootItem::Row(RowSpec::danger(
        "info-clear",
        Icon::Cancel,
        tr(props, "profile.clear_chat"),
        InfoAction::ClearChat,
    )));
    items.push(RootItem::Row(RowSpec::danger(
        "info-exit",
        Icon::LogOut,
        tr(props, "profile.exit_group"),
        InfoAction::ExitGroup,
    )));
    // The community section keeps its standing place
    // past the virtualization line too, between the
    // bottom action group and the management rows.
    if let Some((word, line)) = community_heading(props) {
        items.push(RootItem::Label(word.to_owned()));
        items.push(RootItem::Prose(line));
        for (index, spec) in community_sibling_specs(props).into_iter().enumerate() {
            if index > 0 {
                items.push(RootItem::Separator);
            }
            items.push(RootItem::Row(spec));
        }
    }
    if let Some(group) = props.group {
        items.push(RootItem::Separator);
        items.push(RootItem::Row(RowSpec::nav(
            "info-group-settings",
            Icon::Settings,
            tr(props, "profile.group_settings"),
            InfoSubpage::GroupSettings,
        )));
        items.push(RootItem::Row(RowSpec::nav(
            "info-group-invite",
            Icon::Link,
            tr(props, "profile.invite_link"),
            InfoSubpage::GroupInvite,
        )));
        if group.own_admin {
            items.push(RootItem::Row(RowSpec::nav(
                "info-group-reported",
                Icon::Shield,
                tr(props, "profile.reported_messages"),
                InfoSubpage::GroupReported,
            )));
        }
        if group.permissions.approval == Some(true) {
            items.push(RootItem::Row(RowSpec::nav(
                "info-group-requests",
                Icon::PersonAdd,
                tr(props, "profile.member_requests"),
                InfoSubpage::GroupRequests,
            )));
        }
    }
    items
}

fn root_item_paint<T: 'static>(
    theme: Theme,
    locale: Locale,
    chrome: &RootChrome,
    item: &RootItem,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    match item {
        RootItem::IdentityHead => identity_weak(
            theme,
            locale,
            &chrome.chat,
            &chrome.avatar_photo(),
            &chrome.own_profile_name,
        )
        .into_any_element(),
        RootItem::IdentityCircles => {
            identity_circles_weak(theme, locale, weak, on_action).into_any_element()
        }
        RootItem::Label(label) => section_label(theme, label).into_any_element(),
        RootItem::Prose(text) => prose(theme, text).into_any_element(),
        RootItem::Row(spec) => row_weak(theme, spec.clone(), weak, on_action),
        RootItem::Separator => separator(theme).into_any_element(),
        RootItem::MembersHeader(label) => {
            let mut header = div()
                .px(px(theme.layout.drawer_inset_x))
                .pt(px(theme.spacing.s4))
                .pb(px(theme.spacing.s2))
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_color(theme.colors.accent.gpui())
                        .text_size(px(theme.type_scale.body2))
                        .child(label.clone()),
                );
            if chrome.has_group {
                header = header.child(member_control_weak(
                    theme,
                    ("info-member-search-toggle", 0),
                    Icon::Search,
                    chrome.member_search_label.clone(),
                    chrome.member_search_open,
                    InfoAction::ToggleMemberSearch,
                    weak,
                    on_action,
                ));
            }
            header.into_any_element()
        }
        RootItem::MemberSearch => search_field_weak(
            theme,
            chrome.focused_field,
            "info-member-search",
            i18n::t("profile.search_members", locale),
            &chrome.member_search,
            GroupField::MemberSearch,
            weak,
            on_action,
        )
        .into_any_element(),
        RootItem::EmptyMembers => {
            empty_state(theme, i18n::t("profile.members_empty", locale), "").into_any_element()
        }
        RootItem::Member(member) => {
            member_row_weak(theme, locale, chrome.own_admin, member, weak, on_action)
        }
        RootItem::SeeAll(_, label) => {
            let focused = register_see_all_stop(label);
            let node = a11y::button(label.clone());
            node.apply(
                div()
                    .id("info-members-see-all")
                    .px(px(theme.layout.drawer_inset_x))
                    .py(px(theme.spacing.s2))
                    .when(focused, |tail| {
                        tail.border_2().border_color(theme.colors.focus_ring.gpui())
                    })
                    .cursor_pointer()
                    .text_color(theme.colors.accent.gpui())
                    .text_size(px(theme.type_scale.caption))
                    .child(label.clone())
                    .on_click(crate::r#virtual::dispatch(
                        weak,
                        on_action,
                        InfoAction::SeeAllMembers,
                        false,
                    )),
            )
            .into_any_element()
        }
        RootItem::MemberLabelEditor => member_label_editor_weak(
            theme,
            locale,
            &chrome.member_label_draft,
            chrome.own_label.as_deref(),
            chrome.member_label_pending,
            chrome.focused_field,
            weak,
            on_action,
        )
        .into_any_element(),
    }
}

fn root_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>, bool) {
    if let (Some(scroll), true) = (
        props.root_scroll,
        matches!(props.chat.kind, ChatKind::Group | ChatKind::Broadcast)
            && crate::r#virtual::virtualizes(props.members.len()),
    ) {
        let theme = props.theme;
        let locale = props.locale;
        let chrome = std::rc::Rc::new(RootChrome {
            chat: props.chat.clone(),
            own_profile_name: props.own_profile_name.to_owned(),
            has_group: props.group.is_some(),
            own_admin: props.group.is_some_and(|group| group.own_admin),
            member_search_open: props.group.is_some_and(|group| group.member_search_open),
            member_search: props.group.map_or(String::new(), |g| g.member_search.to_owned()),
            member_search_label: i18n::t("profile.search_members", locale).to_owned(),
            member_label_draft: props
                .group
                .map_or(String::new(), |g| g.member_label_draft.to_owned()),
            own_label: props.group.and_then(|g| g.own_label.map(str::to_owned)),
            member_label_pending: props.group.is_some_and(|g| g.member_label_pending),
            focused_field: props.group.and_then(|g| g.focused_field),
        });
        let root = root_items(props);
        // The list closure runs after the shell
        // collection closes, so harvest every root
        // item's stops here in flattened order,
        // entry rows, member search, off-screen
        // members and the See all tail included,
        // tagging each with its root item so a Tab
        // landing reveals that item. Registration
        // is data only, no row element builds
        // off-screen. The harvest cache replays the
        // standing root's stops, so a repaint
        // derives no label again.
        let mut focused_item = None;
        if focus_collection_active() {
            let stops = harvest_root_stops(
                |key| root_harvest_matches(key, locale, &chrome, &root),
                || root_harvest_key(locale, &chrome, &root),
                root.len(),
                |index| {
                    let _ = register_root_item_stops(locale, &chrome, &root[index]);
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
        let items: Vec<crate::r#virtual::RowThunk<T>> = root
            .into_iter()
            .map(|item| {
                let chrome = chrome.clone();
                let focused_stop = focused_stop.clone();
                let thunk: crate::r#virtual::RowThunk<T> = std::rc::Rc::new(move |weak| {
                    collect_closure_ring(focused_stop.as_deref(), || {
                        root_item_paint(theme, locale, &chrome, &item, weak, on_action)
                    })
                });
                thunk
            })
            .collect();
        let weak = cx.entity().downgrade();
        // Keyed by chat: another group opens at the top,
        // never mid-member-list; the revision covers the
        // same-length swaps (description, member search,
        // roster) whose heights move off-screen.
        let revision = (
            avatar_photo_revision(&props.avatar_photo()),
            props.description,
            props.group.map(|group| {
                (
                    group.member_search,
                    group.member_search_open,
                    group.member_label_open,
                    group.see_all_more,
                    group.own_admin,
                )
            }),
            props.counts.total(),
            props.community.map(|section| {
                (
                    section.name.to_owned(),
                    section.siblings.iter().map(|sibling| sibling.id).collect::<Vec<_>>(),
                )
            }),
            props
                .members
                .iter()
                .map(|member| {
                    (
                        member.index,
                        !member.subtitle.is_empty(),
                        avatar_photo_revision(&member.photo),
                        member.avatar_seed,
                    )
                })
                .collect::<Vec<_>>(),
        );
        let painted =
            crate::r#virtual::paint_items(scroll, items, weak, true, props.chat.id.0, revision);
        // Tab landing on a root item reveals it,
        // once per landing, after paint_items
        // syncs the scroll so the reveal answers for
        // the items about to paint.
        if focus_collection_active() {
            scroll.reveal_focused_named(focused_item, collecting_focused_name());
        }
        return (vec![painted], None, true);
    }
    let mut sections: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    // The identity head and its circles row stand
    // as their own pieces, so a Tab landing on a
    // circle reveals the circles row alone, not the
    // whole identity block above it.
    push_standing_piece(&mut sections, &mut focused_child, || {
        identity(props).into_any_element()
    });
    push_standing_piece(&mut sections, &mut focused_child, || {
        identity_circles_row(props, cx, on_action).into_any_element()
    });
    match props.chat.kind {
        // Channel and broadcast docks are not sliced yet;
        // they stand on the nearest existing anatomy
        // until their surface lane lands.
        ChatKind::Direct | ChatKind::Channel => {
            contact_sections(props, cx, on_action, &mut sections, &mut focused_child)
        }
        ChatKind::Group | ChatKind::Broadcast => {
            group_sections(props, cx, on_action, &mut sections, &mut focused_child)
        }
    }
    (sections, focused_child, false)
}

/// The contact dock's `@username` line, when the fetched
/// public identity named one: direct chats alone, the
/// stored value carrying no `@`, a blank one painting
/// nothing, the egui user body whole.
fn username_line(chat: &Chat) -> Option<String> {
    if chat.kind != ChatKind::Direct {
        return None;
    }
    chat.username
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| format!("@{name}"))
}

/// The contact dock's About line: the caller's override
/// when one stands, else the chat record's own About the
/// live adapter filled from ContactAbout, direct chats
/// alone and a blank one painting nothing, the egui user
/// body whole. Deriving from the chat keeps every caller
/// painting the fetched About; a props copy alone left
/// the shell drawer without the section while the record
/// already carried the text.
fn about_line<'a>(props: &InfoDockProps<'a>) -> Option<&'a str> {
    if props.chat.kind != ChatKind::Direct {
        return None;
    }
    props
        .about
        .or(props.chat.about.as_deref())
        .map(str::trim)
        .filter(|about| !about.is_empty())
}

/// Whether the verified badge stands beside the identity
/// name: the chat record's own verified standing whole,
/// the egui profile header read, which badges every kind
/// that carries the standing and no other.
fn identity_badge_stands(chat: &Chat) -> bool {
    chat.verified
}

/// Centred identity head: avatar, name and subtitle,
/// standing as its own piece above the circles row
/// piece, so a Tab landing on a circle reveals that
/// row alone and never scrolls the whole head into
/// view with it.
fn identity(props: &InfoDockProps<'_>) -> Div {
    identity_weak(
        props.theme,
        props.locale,
        props.chat,
        &props.avatar_photo(),
        props.own_profile_name,
    )
}

/// The Audio / Video / Search circles row under the
/// identity head, its own standing piece and its own
/// flattened root item past the virtualization line.
fn identity_circles_row<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> Div {
    identity_circles_weak(props.theme, props.locale, &cx.entity().downgrade(), on_action)
}

fn identity_weak(
    theme: Theme,
    locale: Locale,
    chat: &Chat,
    avatar_photo: &crate::avatar::AvatarPhotoBytes,
    own_profile_name: &str,
) -> Div {
    let title = crate::chat_list::display_title(chat, own_profile_name, locale);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s2))
        .px(px(theme.layout.drawer_inset_x))
        .pt(px(theme.spacing.s4))
        .child(crate::avatar::seeded_bytes_state(
            theme,
            &chat.name,
            crate::avatar::AvatarKind::for_chat(chat),
            avatar_photo,
            AVATAR,
            chat.avatar_seed,
        ))
        // The name and its verified badge centre as one
        // unit, the egui title group whole: the badge is
        // the 16 pt check disc in the badge fill one item
        // gap past the name, and the name truncates into
        // the width the badge leaves instead of painting
        // past the drawer edges. The name never wraps: a
        // long group or chat title ellipsizes on one line.
        .child(
            div()
                .pt(px(theme.spacing.s2))
                .max_w_full()
                .flex()
                .items_center()
                .gap(px(theme.spacing.s2))
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .whitespace_nowrap()
                        .text_size(px(theme.type_scale.heading))
                        .child(title),
                )
                .when(identity_badge_stands(chat), |row| {
                    row.child(div().flex_none().child(icons::element(
                        Icon::Verified,
                        16.0,
                        theme.colors.badge_bg,
                        true,
                    )))
                }),
        )
        // The subtitle line under the name, centred in
        // the secondary tone, ellipsizing on one line
        // inside the drawer like the name above it and
        // the username line below: a long group member
        // summary never wraps over the action circles
        // or paints past the drawer edges.
        .when(!chat.subtitle.is_empty(), |block| {
            block.child(
                div()
                    .max_w_full()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .truncate()
                    .whitespace_nowrap()
                    .text_color(theme.colors.text_secondary.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .child(chat.subtitle.clone()),
            )
        })
        // The `@username` line under the identity, centred
        // in the faint caption tone, truncating inside the
        // drawer instead of painting past its edges, the
        // egui line whole.
        .when_some(username_line(chat), |block, line| {
            block.child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_color(theme.colors.text_faint.gpui())
                    .text_size(px(theme.type_scale.caption))
                    .child(line),
            )
        })
}

/// The identity circles row alone: the head's column
/// gap and the row's own top pad fold into its top
/// pad and the drawer inset centres it, so the split
/// paints at the offsets the one identity block
/// painted. The circles paint from the one derivation
/// the virtual root harvest registers, in painted
/// order, each glyph beside its circle.
fn identity_circles_weak<T: 'static>(
    theme: Theme,
    locale: Locale,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let circles = identity_circles(locale);
    div()
        .flex()
        .justify_center()
        .gap(px(theme.spacing.s6))
        .px(px(theme.layout.drawer_inset_x))
        .pt(px(theme.spacing.s2 + theme.spacing.s4))
        .pb(px(theme.spacing.s2))
        .child(action_circle_weak(
            theme,
            circles[0].0,
            Icon::Phone,
            circles[0].1,
            circles[0].2.clone(),
            weak,
            on_action,
        ))
        .child(action_circle_weak(
            theme,
            circles[1].0,
            Icon::Videocam,
            circles[1].1,
            circles[1].2.clone(),
            weak,
            on_action,
        ))
        .child(action_circle_weak(
            theme,
            circles[2].0,
            Icon::Search,
            circles[2].1,
            circles[2].2.clone(),
            weak,
            on_action,
        ))
}

/// One action circle: accent icon on the chip rung, label
/// under it, the native identity-row anatomy.
#[allow(clippy::too_many_arguments)]
fn action_circle_weak<T: 'static>(
    theme: Theme,
    id: &'static str,
    icon: Icon,
    label: &'static str,
    action: InfoAction,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let focused = register_circle_stop(id, label, action.clone());
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s1_5))
        .child(
            div()
                .id(id)
                .size(px(48.0))
                .rounded_full()
                .when(focused, |disc| {
                    disc.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .bg(theme.colors.chip_active.gpui())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .role(gpui::Role::Button)
                .aria_label(label)
                .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                .child(icons::element_resting(icon, 24.0, theme.colors.accent))
                .on_click(crate::r#virtual::dispatch(weak, on_action, action, false)),
        )
        .child(div().text_size(px(theme.type_scale.body2)).child(label))
}

fn contact_sections<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
    sections: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    // The business section leads the contact body, before
    // About and the media row, the native order the egui
    // dock paints; a non-business contact gets none of it.
    if props.chat.kind == ChatKind::Direct {
        if let Some(section) = props.business {
            business_section(props, section, cx, on_action, sections, focused_child);
        }
    }
    if let Some(about) = about_line(props) {
        push_standing_piece(sections, focused_child, || {
            section_label(theme, tr(props, "profile.about")).into_any_element()
        });
        push_standing_piece(sections, focused_child, || prose(theme, about).into_any_element());
    }
    push_standing_piece(sections, focused_child, || {
        media_entry_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
    // Native contact order: starred, mute toggle,
    // disappearing, chat lock, encryption.
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::nav(
                "info-starred",
                Icon::Star,
                tr(props, "profile.starred_messages"),
                InfoSubpage::Starred,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::toggle(
                "info-mute",
                mute_bell_icon(props.chat.muted),
                tr(props, "profile.mute_notifications"),
                props.chat.muted,
                InfoAction::ToggleMute,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    push_standing_piece(sections, focused_child, || {
        disappearing_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, || {
        chat_lock_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, || {
        encryption_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
    // The groups in common stand between the settings
    // rows and the bottom action group, direct chats
    // alone, and only while the backend holds a shared
    // member list, the egui user body whole; a channel
    // dock borrowing this anatomy paints no section.
    if props.chat.kind == ChatKind::Direct && !props.common_groups.is_empty() {
        common_groups_section(props, cx, on_action, sections, focused_child);
    }
    push_standing_piece(sections, focused_child, || {
        favorite_row(props, cx, on_action).into_any_element()
    });
    // Add to list stands between favorite and the danger
    // rows on the contact panel alone, the egui bottom
    // group: a group, community or channel panel carries
    // no such row.
    if props.chat.kind == ChatKind::Direct {
        push_standing_piece(sections, focused_child, ||
            row(
                props,
                RowSpec::action(
                    "info-add-to-list",
                    Icon::Label,
                    tr(props, "profile.add_to_list"),
                    InfoAction::OpenLabels(0.0, 0.0),
                ),
                cx,
                on_action,
            )
            .into_any_element(),
        );
    }
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::danger(
                "info-clear",
                Icon::Cancel,
                tr(props, "profile.clear_chat"),
                InfoAction::ClearChat,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    let dock_title =
        crate::chat_list::display_title(props.chat, props.own_profile_name, props.locale);
    let block_label = i18n::tf(
        if props.blocked { "profile.unblock_named" } else { "profile.block_named" },
        props.locale,
        &[("name", &dock_title)],
    );
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::danger("info-block", Icon::Block, block_label, InfoAction::ToggleBlock),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::danger(
                "info-report",
                Icon::BackHand,
                i18n::tf("profile.report_named", props.locale, &[("name", &dock_title)]),
                InfoAction::Report,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::danger(
                "info-delete",
                Icon::Delete,
                tr(props, "profile.delete_chat"),
                InfoAction::DeleteChat,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    // The remove-contact row closes the contact body,
    // after the bottom danger group, and stands only
    // for a saved direct contact: removing the saved
    // entry is the other half of saving one, the egui
    // user body whole. A channel dock borrowing this
    // anatomy and an unsaved contact paint no row.
    if remove_contact_stands(props.chat) {
        push_standing_piece(sections, focused_child, ||
            row(
                props,
                RowSpec::danger(
                    "info-remove-contact",
                    Icon::PersonRemove,
                    tr(props, "profile.remove_contact"),
                    InfoAction::RemoveContact,
                ),
                cx,
                on_action,
            )
            .into_any_element(),
        );
    }
}

/// Whether the remove-contact row stands on this dock:
/// a direct chat whose person stands in the saved
/// contacts, the egui `is_saved_contact` gate over the
/// standing the saved-contacts report already stamps
/// on the chat.
fn remove_contact_stands(chat: &Chat) -> bool {
    chat.kind == ChatKind::Direct && chat.saved
}

/// The groups-in-common section: the count caption in
/// the secondary tone, then one row per shared group
/// with a hairline between rows, the egui section
/// whole.
fn common_groups_section<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
    sections: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    let caption = i18n::tf(
        "profile.groups_in_common",
        props.locale,
        &[("count", &props.common_groups.len().to_string())],
    );
    push_standing_piece(sections, focused_child, ||
        div()
            .px(px(theme.layout.drawer_inset_x))
            .pb(px(theme.spacing.s2))
            .text_color(theme.colors.text_secondary.gpui())
            .text_size(px(theme.type_scale.body2))
            .child(caption)
            .into_any_element(),
    );
    for (index, group) in props.common_groups.iter().enumerate() {
        if index > 0 {
            push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
        }
        push_standing_piece(sections, focused_child, || {
            common_group_row(props, group, cx, on_action)
        });
    }
    // The bottom action group follows after the egui
    // section space, with no hairline of its own.
    push_standing_piece(sections, focused_child, || {
        div().h(px(theme.spacing.s2)).into_any_element()
    });
}

/// One common-group row: the group's avatar disc, then
/// the community caption, name and member-names stack,
/// each truncating inside the drawer, at the egui row
/// heights (54, or 62 under a caption). A tap opens
/// the group chat.
fn common_group_row<T: 'static>(
    props: &InfoDockProps<'_>,
    group: &CommonGroup<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let label = common_group_label(group);
    let focused = register_common_group_stop(group.chat.id, &label);
    let node = a11y::button(label);
    let weak = cx.entity().downgrade();
    let avatar_photo = group.avatar_photo();
    let el = div()
        .id(("info-common-group", group.chat.id.0 as usize))
        .h(px(if group.caption.is_some() { 62.0 } else { 54.0 }))
        .px(px(theme.layout.drawer_inset_x))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .when(focused, |row_el| {
            row_el.border_2().border_color(theme.colors.focus_ring.gpui())
        })
        .cursor_pointer()
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .child(crate::avatar::seeded_bytes_state(
            theme,
            &group.chat.name,
            crate::avatar::AvatarKind::for_chat(group.chat),
            &avatar_photo,
            44.0,
            group.chat.avatar_seed,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .when_some(group.caption, |stack, caption| {
                    stack.child(
                        div()
                            .truncate()
                            .text_color(theme.colors.text_faint.gpui())
                            .text_size(px(theme.type_scale.caption))
                            .child(caption.to_owned()),
                    )
                })
                .child(
                    div()
                        .truncate()
                        .text_size(px(theme.type_scale.body))
                        .child(group.chat.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_color(theme.colors.text_secondary.gpui())
                        .text_size(px(theme.type_scale.body2))
                        .child(group.members_line.to_owned()),
                ),
        )
        .on_click(crate::r#virtual::dispatch(
            &weak,
            on_action,
            InfoAction::OpenCommonGroup(group.chat.id),
            false,
        ));
    node.apply(el).into_any_element()
}

/// One business identity circle of the dock: a filled
/// disc carrying its icon with its label under it, the
/// native Add / Share controls the business panel's
/// profile page paints in the same form.
fn business_circle<T: 'static>(
    theme: Theme,
    id: &'static str,
    icon: Icon,
    label: &'static str,
    action: InfoAction,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> Stateful<Div> {
    let weak = cx.entity().downgrade();
    let focused = register_circle_stop(id, label, action.clone());
    div()
        .id(id)
        .w(px(64.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s2))
        .cursor_pointer()
        .role(gpui::Role::Button)
        .aria_label(label)
        .child(
            div()
                .size(px(52.0))
                .rounded_full()
                .when(focused, |disc| {
                    disc.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .bg(theme.colors.panel_step().gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(icon, icons::SIZE_MENU, theme.colors.text_primary)),
        )
        .child(
            div()
                .text_size(px(theme.type_scale.caption))
                .text_color(theme.colors.text_primary.gpui())
                .child(label),
        )
        .on_click(crate::r#virtual::dispatch(&weak, on_action, action, false))
}

/// The business section: the identity lines under the
/// name (the category line and the open line centred,
/// then the Add and Share circles), the marker line, the
/// open/closed status row expanding to the week's hours,
/// description, email and website link lines, address,
/// and the row that opens the catalog, in the egui dock's
/// order. A fetch in flight paints loading prose and a
/// failure its retry, so neither reads as a plain
/// non-business contact.
fn business_section<T: 'static>(
    props: &InfoDockProps<'_>,
    section: BusinessSection<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
    sections: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    let profile = match section.profile {
        ProfileLoad::Loading => {
            push_standing_piece(sections, focused_child, || {
                prose(theme, tr(props, "profile.business_loading")).into_any_element()
            });
            push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
            return;
        }
        ProfileLoad::Failed(message) => {
            push_standing_piece(sections, focused_child, || {
                prose(theme, message).into_any_element()
            });
            push_standing_piece(sections, focused_child, || row(
                props,
                RowSpec::action(
                    "info-business-retry",
                    Icon::Storefront,
                    tr(props, "business.retry"),
                    InfoAction::RetryBusinessProfile,
                ),
                cx,
                on_action,
            ));
            push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
            return;
        }
        ProfileLoad::NotBusiness => return,
        ProfileLoad::Loaded(profile) => profile,
    };
    // The identity lines the egui dock paints under the
    // name before the section: the category line centred,
    // the open line in the accent while the business is
    // open now, then the Add and Share circles.
    if let Some(categories) = profile.category_line() {
        push_standing_piece(sections, focused_child, ||
            div()
                .flex()
                .justify_center()
                .px(px(theme.spacing.s4))
                .text_size(px(theme.type_scale.caption))
                .text_color(theme.colors.text_secondary.gpui())
                .child(categories)
                .into_any_element(),
        );
    }
    let status =
        section.now.and_then(|(day, minute)| profile.open_status_in(day, minute, props.locale));
    if let Some((true, summary)) = &status {
        push_standing_piece(sections, focused_child, ||
            div()
                .flex()
                .justify_center()
                .px(px(theme.spacing.s4))
                .text_size(px(theme.type_scale.caption))
                .text_color(theme.colors.accent.gpui())
                .child(summary.clone())
                .into_any_element(),
        );
    }
    push_standing_piece(sections, focused_child, ||
        div()
            .py(px(theme.spacing.s4))
            .flex()
            .justify_center()
            .gap(px(theme.spacing.s5))
            .child(business_circle(
                theme,
                "info-business-add",
                Icon::PersonAdd,
                tr(props, "business.add"),
                InfoAction::AddBusinessContact,
                cx,
                on_action,
            ))
            .child(business_circle(
                theme,
                "info-business-share",
                Icon::Share,
                tr(props, "business.share_profile"),
                InfoAction::ShareBusinessProfile,
                cx,
                on_action,
            ))
            .into_any_element(),
    );
    push_standing_piece(sections, focused_child, || {
        prose(theme, tr(props, "business.this_is_business")).into_any_element()
    });
    if let Some((open, summary)) = status {
        let mut spec = RowSpec::action(
            "info-business-hours",
            Icon::Schedule,
            if open { tr(props, "business.open_now") } else { tr(props, "business.closed_now") },
            InfoAction::ToggleBusinessHours,
        );
        spec.subtitle = Some(summary);
        spec.trailing = Trailing::Expand(section.hours_expanded);
        push_standing_piece(sections, focused_child, || row(props, spec, cx, on_action));
        if section.hours_expanded {
            let mut days: Vec<&business::DayHours> = profile.hours.iter().collect();
            days.sort_by_key(|day| day.day.order());
            for day in days {
                push_standing_piece(sections, focused_child, ||
                    prose(
                        theme,
                        &format!(
                            "{}  {}",
                            day.day.name_in(props.locale),
                            day.mode.text_in(props.locale)
                        ),
                    )
                    .into_any_element(),
                );
            }
        }
    }
    push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
    if !profile.description.trim().is_empty() {
        push_standing_piece(sections, focused_child, || {
            prose(theme, profile.description.trim()).into_any_element()
        });
    }
    let mut link_index = 0usize;
    let mut link_row =
        |sections: &mut Vec<AnyElement>, icon: Icon, text: &str, target: Option<String>| {
            match target {
                Some(target) => {
                    let mut spec = RowSpec::action(
                        "info-business-link",
                        icon,
                        text.to_owned(),
                        InfoAction::OpenBusinessLink(target),
                    );
                    spec.id_index = Some(link_index);
                    link_index = link_index.saturating_add(1);
                    push_standing_piece(sections, focused_child, || {
                        row(props, spec, cx, on_action)
                    });
                }
                None => push_standing_piece(sections, focused_child, || {
                    prose(theme, text).into_any_element()
                }),
            }
        };
    if let Some(email) = profile.email.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        link_row(sections, Icon::Mail, email, business::email_target(email));
    }
    for site in profile.websites.iter().map(|site| site.trim()).filter(|s| !s.is_empty()) {
        link_row(sections, Icon::Link, site, business::website_target(site));
    }
    if let Some(address) = profile.address.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        push_standing_piece(sections, focused_child, || prose(theme, address).into_any_element());
    }
    push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
    let mut spec = RowSpec::action(
        "info-business-catalog",
        Icon::Storefront,
        tr(props, "business.view_catalog"),
        InfoAction::OpenBusinessCatalog,
    );
    spec.trailing = Trailing::Chevron;
    push_standing_piece(sections, focused_child, || row(props, spec, cx, on_action));
    push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
}

/// The community section's heading pair: the section
/// word and the line under it naming the community,
/// the egui card whole. `None` for a chat that is no
/// group or stands in no known community.
fn community_heading(props: &InfoDockProps<'_>) -> Option<(&'static str, String)> {
    if props.chat.kind != ChatKind::Group {
        return None;
    }
    let section = props.community?;
    let word = tr(props, "profile.community");
    Some((word, format!("{word} \u{b7} {}", section.name)))
}

/// One sibling row per group standing beside this one
/// in its community, the egui rows whole: the group
/// mark, the title, the drill chevron, a tap opening
/// that group.
fn community_sibling_specs(props: &InfoDockProps<'_>) -> Vec<RowSpec> {
    if props.chat.kind != ChatKind::Group {
        return Vec::new();
    }
    let Some(section) = props.community else {
        return Vec::new();
    };
    section
        .siblings
        .iter()
        .map(|sibling| {
            let mut spec = RowSpec::action(
                "info-community-sibling",
                Icon::Group,
                sibling.name.clone(),
                InfoAction::OpenSiblingGroup(sibling.id),
            );
            spec.id_index = Some(sibling.id.0 as usize);
            spec.trailing = Trailing::Chevron;
            spec
        })
        .collect()
}

fn group_sections<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
    sections: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    push_standing_piece(sections, focused_child, || {
        section_label(theme, tr(props, "profile.description")).into_any_element()
    });
    push_standing_piece(sections, focused_child, ||
        prose(theme, props.description.unwrap_or(tr(props, "profile.no_description")))
            .into_any_element(),
    );
    push_standing_piece(sections, focused_child, || {
        media_entry_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
    // Native group order: starred, notification settings,
    // encryption, disappearing, chat lock.
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::nav(
                "info-starred",
                Icon::Star,
                tr(props, "profile.starred_messages"),
                InfoSubpage::Starred,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::nav(
                "info-notifications",
                mute_bell_icon(props.chat.muted),
                tr(props, "profile.notification_settings"),
                InfoSubpage::Notifications,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    push_standing_piece(sections, focused_child, || {
        encryption_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, || {
        disappearing_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, || {
        chat_lock_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
    members_section(props, cx, on_action, sections, focused_child);
    push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
    push_standing_piece(sections, focused_child, || {
        favorite_row(props, cx, on_action).into_any_element()
    });
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::danger(
                "info-clear",
                Icon::Cancel,
                tr(props, "profile.clear_chat"),
                InfoAction::ClearChat,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    push_standing_piece(sections, focused_child, ||
        row(
            props,
            RowSpec::danger(
                "info-exit",
                Icon::LogOut,
                tr(props, "profile.exit_group"),
                InfoAction::ExitGroup,
            ),
            cx,
            on_action,
        )
        .into_any_element(),
    );
    // The community section stands between the bottom
    // action group and the management rows, the egui
    // placement: the community word, the line naming
    // it, then one row per sibling group with a
    // hairline between rows.
    if let Some((word, line)) = community_heading(props) {
        push_standing_piece(sections, focused_child, || {
            section_label(theme, word).into_any_element()
        });
        push_standing_piece(sections, focused_child, || prose(theme, &line).into_any_element());
        for (index, spec) in community_sibling_specs(props).into_iter().enumerate() {
            if index > 0 {
                push_standing_piece(sections, focused_child, || {
                    separator(theme).into_any_element()
                });
            }
            push_standing_piece(sections, focused_child, || row(props, spec, cx, on_action));
        }
    }
    // Management rows drill inside the dock, the egui
    // placement after the bottom action group.
    if props.group.is_some() {
        push_standing_piece(sections, focused_child, || separator(theme).into_any_element());
        push_standing_piece(sections, focused_child, ||
            row(
                props,
                RowSpec::nav(
                    "info-group-settings",
                    Icon::Settings,
                    tr(props, "profile.group_settings"),
                    InfoSubpage::GroupSettings,
                ),
                cx,
                on_action,
            )
            .into_any_element(),
        );
        push_standing_piece(sections, focused_child, ||
            row(
                props,
                RowSpec::nav(
                    "info-group-invite",
                    Icon::Link,
                    tr(props, "profile.invite_link"),
                    InfoSubpage::GroupInvite,
                ),
                cx,
                on_action,
            )
            .into_any_element(),
        );
        // Reported stands for admins and requests
        // under approval, the egui gates; a standing
        // the backend never reported offers neither.
        if let Some(group) = props.group {
            if group.own_admin {
                push_standing_piece(sections, focused_child, ||
                    row(
                        props,
                        RowSpec::nav(
                            "info-group-reported",
                            Icon::Shield,
                            tr(props, "profile.reported_messages"),
                            InfoSubpage::GroupReported,
                        ),
                        cx,
                        on_action,
                    )
                    .into_any_element(),
                );
            }
            if group.permissions.approval == Some(true) {
                push_standing_piece(sections, focused_child, ||
                    row(
                        props,
                        RowSpec::nav(
                            "info-group-requests",
                            Icon::PersonAdd,
                            tr(props, "profile.member_requests"),
                            InfoSubpage::GroupRequests,
                        ),
                        cx,
                        on_action,
                    )
                    .into_any_element(),
                );
            }
        }
    }
}

/// The "Media, links and docs" entry: total count trailing,
/// drills into the gallery sub-page inside the dock.
fn media_entry_row<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let mut spec = RowSpec::nav(
        "info-media",
        Icon::Image,
        tr(props, "profile.media"),
        InfoSubpage::Media(MediaTab::Media),
    );
    spec.trailing = Trailing::ValueChevron(props.counts.total().to_string());
    row(props, spec, cx, on_action)
}

fn disappearing_row<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let mut spec = RowSpec::nav(
        "info-disappearing",
        Icon::Timer,
        tr(props, "profile.disappearing"),
        InfoSubpage::Disappearing,
    );
    spec.subtitle = Some(props.disappearing.label(props.locale).to_string());
    row(props, spec, cx, on_action)
}

fn chat_lock_row<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let mut spec = RowSpec::nav(
        "info-chat-lock",
        Icon::Shield,
        tr(props, "profile.chat_lock"),
        InfoSubpage::ChatLock,
    );
    spec.subtitle =
        Some(tr(props, if props.locked { "profile.on" } else { "profile.off" }).to_string());
    row(props, spec, cx, on_action)
}

fn encryption_row<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let mut spec = RowSpec::nav(
        "info-encryption",
        Icon::Lock,
        tr(props, "profile.encryption"),
        InfoSubpage::Encryption,
    );
    spec.subtitle = Some(encryption_subtitle(props.locale, props.chat.kind).to_string());
    row(props, spec, cx, on_action)
}

fn favorite_row<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let label = tr(
        props,
        if props.chat.favorite { "profile.remove_favorite" } else { "profile.add_favorite" },
    );
    row(
        props,
        RowSpec::action("info-favorite", Icon::Heart, label, InfoAction::ToggleFavorite),
        cx,
        on_action,
    )
}

/// Members block as standing pieces: section label
/// with the loaded count and its search toggle, the
/// search field while it stands, the Add member row,
/// then member rows on the same grid (avatar on the
/// icon axis, name on the label line, admin badge
/// trailing), the See all tail and the label editor,
/// each piece naming its landing so a Tab ring below
/// the fold reveals the row it stands on.
fn members_section<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
    sections: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    let label = match props.group {
        Some(group) if group.members_loaded => i18n::tf(
            "profile.members_count",
            props.locale,
            &[("count", &group.member_count.to_string())],
        ),
        _ => tr(props, "profile.members").to_owned(),
    };
    // Header with the search toggle at its trailing
    // edge, the egui member header.
    push_standing_piece(sections, focused_child, || {
        let mut header = div()
            .px(px(theme.layout.drawer_inset_x))
            .pt(px(theme.spacing.s4))
            .pb(px(theme.spacing.s2))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .text_color(theme.colors.accent.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .child(label),
            );
        if props.group.is_some() {
            header = header.child(member_control_weak(
                theme,
                ("info-member-search-toggle", 0),
                Icon::Search,
                tr(props, "profile.search_members").to_owned(),
                props.group.is_some_and(|group| group.member_search_open),
                InfoAction::ToggleMemberSearch,
                &cx.entity().downgrade(),
                on_action,
            ));
        }
        header.into_any_element()
    });
    if let Some(group) = props.group {
        if group.member_search_open {
            push_standing_piece(sections, focused_child, || {
                search_field(
                    props,
                    "info-member-search",
                    tr(props, "profile.search_members"),
                    group.member_search,
                    GroupField::MemberSearch,
                    cx,
                    on_action,
                )
                .into_any_element()
            });
        }
    }
    // The native Add member row leads the list, on its
    // filled accent disc with the accent label, the
    // egui row whole; no chevron promises a drill the
    // row does not paint.
    if props.group.is_some() {
        push_standing_piece(sections, focused_child, || {
            row(
                props,
                RowSpec::accent_nav(
                    "info-add-member",
                    Icon::GroupAdd,
                    tr(props, "profile.add_member"),
                    InfoSubpage::AddParticipants,
                ),
                cx,
                on_action,
            )
        });
    }
    if members_empty_stands(props) {
        push_standing_piece(sections, focused_child, || {
            empty_state(theme, tr(props, "profile.members_empty"), "").into_any_element()
        });
    }
    for member in props.members {
        push_standing_piece(sections, focused_child, || {
            member_row(props, member, cx, on_action).into_any_element()
        });
    }
    if let Some(more) = props.group.and_then(|group| group.see_all_more) {
        // The native "See all (N more)": a real action
        // that expands the full list in place.
        push_standing_piece(sections, focused_child, || {
            let label =
                i18n::tf("profile.see_all_more", props.locale, &[("count", &more.to_string())]);
            let focused = register_see_all_stop(&label);
            let node = a11y::button(label.clone());
            node.apply(
                div()
                    .id("info-members-see-all")
                    .px(px(theme.layout.drawer_inset_x))
                    .py(px(theme.spacing.s2))
                    .when(focused, |tail| {
                        tail.border_2().border_color(theme.colors.focus_ring.gpui())
                    })
                    .cursor_pointer()
                    .text_color(theme.colors.accent.gpui())
                    .text_size(px(theme.type_scale.caption))
                    .child(label)
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, InfoAction::SeeAllMembers, cx);
                    })),
            )
            .into_any_element()
        });
    }
    // The self row's member-label editor, opened by
    // its tag action: the same draft and save path
    // the group settings page uses.
    if props.group.is_some_and(|group| group.member_label_open) {
        member_label_editor_pieces(props, cx, on_action, sections, focused_child);
    }
}

/// A captionless painted field (the member search):
/// the placeholder names it while empty, a tap asks
/// the caller for focus.
fn search_field<T: 'static>(
    props: &InfoDockProps<'_>,
    id: &'static str,
    placeholder: &'static str,
    value: &str,
    field: GroupField,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> Div {
    search_field_weak(
        props.theme,
        props.group.and_then(|group| group.focused_field),
        id,
        placeholder,
        value,
        field,
        &cx.entity().downgrade(),
        on_action,
    )
}

#[allow(clippy::too_many_arguments)]
fn search_field_weak<T: 'static>(
    theme: Theme,
    focused_field: Option<GroupField>,
    id: &'static str,
    placeholder: &'static str,
    value: &str,
    field: GroupField,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let focused = focused_field == Some(field);
    let ring_focused =
        register_focus_stop(id, placeholder, InfoAction::FocusGroupField(field));
    let empty = value.is_empty();
    let node = a11y::search_input(placeholder, value, placeholder);
    div().px(px(theme.layout.drawer_inset_x)).pb(px(theme.spacing.s2)).child(
        node.apply(
            div()
                .id(id)
                .min_h(px(theme.layout.search_pill))
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s2_5))
                .flex()
                .items_center()
                .rounded(px(theme.radius.small))
                .bg(theme.colors.bg_search.gpui())
                .border_1()
                .border_color(
                    if focused { theme.colors.accent } else { theme.colors.bg_search }.gpui(),
                )
                .when(ring_focused, |field_el| {
                    field_el.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_size(px(theme.type_scale.body2))
                        .text_color(
                            if empty {
                                theme.colors.text_secondary
                            } else {
                                theme.colors.text_primary
                            }
                            .gpui(),
                        )
                        .child(if empty { placeholder.to_owned() } else { value.to_owned() }),
                )
                .on_click(crate::r#virtual::dispatch(
                    weak,
                    on_action,
                    InfoAction::FocusGroupField(field),
                    false,
                )),
        ),
    )
}

/// The own member label editor: field plus Save,
/// Save standing muted while the draft is unchanged
/// or a save is in flight, the egui gate.
#[allow(clippy::too_many_arguments)]
fn member_label_editor_weak<T: 'static>(
    theme: Theme,
    locale: Locale,
    draft: &str,
    own_label: Option<&str>,
    pending: bool,
    focused_field: Option<GroupField>,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let (field_label, _save_label) = member_label_editor_labels(locale);
    div()
        .flex()
        .flex_col()
        .child(group_field_weak(
            theme,
            focused_field,
            "info-member-label",
            field_label,
            draft,
            GroupField::MemberLabel,
            weak,
            on_action,
        ))
        .child(member_label_save_weak(
            theme, locale, draft, own_label, pending, weak, on_action,
        ))
}

/// The editor's Save seat: muted while the draft is
/// unchanged or a save stands in flight, the armed
/// button otherwise, the one derivation the flattened
/// root item and the standing pieces share.
#[allow(clippy::too_many_arguments)]
fn member_label_save_weak<T: 'static>(
    theme: Theme,
    locale: Locale,
    draft: &str,
    own_label: Option<&str>,
    pending: bool,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let (_field_label, save_label) = member_label_editor_labels(locale);
    if !member_label_save_stands(draft, own_label, pending) {
        div().px(px(theme.layout.drawer_inset_x)).pt(px(theme.spacing.s3)).child(
            div()
                .h(px(theme.layout.search_pill))
                .px(px(theme.spacing.s4))
                .rounded_full()
                .bg(theme.colors.bg_search.gpui())
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.colors.text_faint.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(i18n::t("common.save", locale)),
        )
    } else {
        group_button_weak(
            theme,
            "info-member-label-save",
            save_label,
            InfoAction::SaveMemberLabel,
            weak,
            on_action,
        )
    }
}

/// The editor as standing pieces, field then Save, so
/// a Tab landing on either reveals its own piece
/// below the fold instead of the editor's top.
fn member_label_editor_pieces<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
    sections: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let Some(group) = props.group else {
        push_standing_piece(sections, focused_child, || div().into_any_element());
        return;
    };
    let (field_label, _save_label) = member_label_editor_labels(props.locale);
    push_standing_piece(sections, focused_child, || {
        group_field(
            props,
            "info-member-label",
            field_label,
            group.member_label_draft,
            GroupField::MemberLabel,
            cx,
            on_action,
        )
        .into_any_element()
    });
    push_standing_piece(sections, focused_child, || {
        member_label_save_weak(
            props.theme,
            props.locale,
            group.member_label_draft,
            group.own_label,
            group.member_label_pending,
            &cx.entity().downgrade(),
            on_action,
        )
        .into_any_element()
    });
}

/// The admin pill's wording, the egui row's own: the
/// key lives in the communities table, the one table
/// that copied it, so the pill and the row's accessible
/// name resolve through it and never paint the raw key.
fn admin_pill_label(locale: Locale) -> &'static str {
    crate::communities::s("profile.group_admin", locale)
}

/// The member row's admin pill, the egui anatomy whole:
/// a filled accent pill, fully rounded at half its
/// height, the label medium at the micro step in the
/// on-accent ink, its side padding the 9 pt the egui
/// row adds past the measured text.
fn admin_pill(theme: Theme, locale: Locale) -> Div {
    div()
        .flex_none()
        .h(px(ADMIN_PILL_H))
        .px(px(ADMIN_PILL_H / 2.0))
        .rounded(px(ADMIN_PILL_H / 2.0))
        .bg(theme.colors.accent.gpui())
        .flex()
        .items_center()
        .text_color(theme.colors.on_accent.gpui())
        .text_size(px(ADMIN_PILL_TEXT))
        .font_weight(FontWeight::MEDIUM)
        .child(admin_pill_label(locale))
}

fn member_row<T: 'static>(
    props: &InfoDockProps<'_>,
    member: &Member<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let owned = MemberOwned {
        index: member.index,
        name: member.name.to_owned(),
        subtitle: member.subtitle.to_owned(),
        admin: member.admin,
        is_self: member.is_self,
        photo: member.photo.clone(),
        avatar_seed: member.avatar_seed,
    };
    member_row_weak(
        props.theme,
        props.locale,
        props.group.is_some_and(|group| group.own_admin),
        &owned,
        &cx.entity().downgrade(),
        on_action,
    )
}

fn member_row_weak<T: 'static>(
    theme: Theme,
    locale: Locale,
    own_admin: bool,
    member: &MemberOwned,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let index = member.index;
    let focused = register_member_row_stop(locale, member);
    let node = member_a11y(locale, &member.name, &member.subtitle, member.admin);
    let el = div()
        .min_h(px(56.0))
        .px(px(theme.layout.drawer_inset_x))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .cursor_pointer()
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .when(focused, |row_el| {
            row_el.border_2().border_color(theme.colors.focus_ring.gpui())
        })
        .child(crate::avatar::seeded_bytes_state(
            theme,
            &member.name,
            if member.is_self {
                crate::avatar::AvatarKind::Own
            } else {
                crate::avatar::AvatarKind::Person
            },
            &member.photo,
            theme.layout.avatar_header,
            member.avatar_seed,
        ))
        .child(
            // The name with the member's own label
            // beside it, the native row: the label in
            // the accent at the caption step, never a
            // secondary line under the name. The budget
            // matches the communities member row: the
            // name takes the free width and truncates,
            // the label holds its own width capped at
            // 140 so a long peer-set label truncates
            // instead of driving the name out of the
            // row or painting over the admin pill and
            // controls.
            div()
                .flex_1()
                .min_w(px(0.0))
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
                        .text_size(px(theme.type_scale.body))
                        .child(member.name.to_string()),
                )
                .when(!member.subtitle.is_empty(), |block| {
                    block.child(
                        div()
                            .flex_none()
                            .max_w(px(140.0))
                            .overflow_hidden()
                            .truncate()
                            .whitespace_nowrap()
                            .text_size(px(theme.type_scale.caption))
                            .text_color(theme.colors.accent.gpui())
                            .child(member.subtitle.to_string()),
                    )
                }),
        )
        .when(member.is_self && member.subtitle.is_empty(), |row_el| {
            // The native member-tag action while no
            // label is set; its tap opens the editor
            // under the list, never the row's open.
            let chip_label = member_tag_label(locale);
            let chip_focused = register_member_tag_stop(chip_label, member);
            let chip_node = a11y::button(chip_label);
            row_el.child(
                chip_node.apply(
                    div()
                        .id(("info-member-tag", index))
                        .px(px(theme.spacing.s2))
                        .py(px(theme.spacing.half))
                        .rounded(px(theme.radius.tiny))
                        .when(chip_focused, |chip| {
                            chip.border_2().border_color(theme.colors.focus_ring.gpui())
                        })
                        .bg(theme.colors.chip_active.gpui())
                        .text_color(theme.colors.accent.gpui())
                        .text_size(px(theme.type_scale.caption))
                        .cursor_pointer()
                        .child(i18n::t("profile.add_member_tag", locale))
                        .on_click(crate::r#virtual::dispatch(
                            weak,
                            on_action,
                            InfoAction::OpenMemberLabelEditor,
                            true,
                        )),
                ),
            )
        })
        .when(member.admin, |row_el| row_el.child(admin_pill(theme, locale)))
        .when(own_admin && !member.is_self, |row_el| {
            row_el
                .child(member_control_weak(
                    theme,
                    ("info-member-admin", index),
                    Icon::Shield,
                    member_admin_label(locale, member.admin),
                    member.admin,
                    InfoAction::ToggleMemberAdmin(index),
                    weak,
                    on_action,
                ))
                .child(member_control_weak(
                    theme,
                    ("info-member-remove", index),
                    Icon::Delete,
                    member_remove_label(locale, &member.name),
                    false,
                    InfoAction::RemoveMember(index),
                    weak,
                    on_action,
                ))
        })
        .id(("info-member", index))
        .on_click(crate::r#virtual::dispatch(
            weak,
            on_action,
            InfoAction::OpenMember(index),
            false,
        ));
    node.apply(el).into_any_element()
}

// ----------------------------------------------------------------
// Sub-page bodies
// ----------------------------------------------------------------

/// The model photo bytes for gallery tile `index`, when
/// the caller resolved them: index-aligned with the items,
/// and a short or missing slice reads as unresolved.
fn gallery_photo_bytes<'a>(photos: &[Option<&'a [u8]>], index: usize) -> Option<&'a [u8]> {
    photos.get(index).copied().flatten()
}

/// One media tile's content at the fixed grid measure:
/// resolved bytes cover-cropped into the square (loading
/// and failed decode stand on the tile rung, so the grid
/// never shifts), else the vector image mark centred on
/// the tile rung. Bytes no known format claims paint the
/// mark, never a broken image. A view-once tile paints
/// the lock mark and no bytes whatever resolved, the
/// egui placeholder cell: sealed content is never
/// painted here, and the generic image mark read as a
/// photo still loading. A video or GIF tile with no
/// poster stands on the plain tile rung under its own
/// marks, the conversation tile's rule: no image mark
/// clashing under the play disc, and no fake frame.
fn gallery_tile_content(theme: Theme, photo: Option<&[u8]>, item: &GalleryItem<'_>) -> AnyElement {
    let size = gallery_tile_size(theme);
    if item.view_once {
        return gallery_tile_placeholder(theme, Icon::Lock).into_any_element();
    }
    if item.carousel {
        return gallery_tile_placeholder(theme, Icon::Blocks).into_any_element();
    }
    let moving = item.video_secs.is_some() || item.gif;
    match photo.and_then(crate::avatar::media_source) {
        Some(source) => {
            let loading = theme;
            let fallback = theme;
            img(source)
                .w(px(size))
                .h(px(size))
                .object_fit(ObjectFit::Cover)
                .with_loading(move || {
                    div().size(px(size)).bg(loading.colors.bg_tile.gpui()).into_any_element()
                })
                .with_fallback(move || {
                    if moving {
                        div().size(px(size)).bg(fallback.colors.bg_tile.gpui()).into_any_element()
                    } else {
                        gallery_tile_placeholder(fallback, Icon::Image).into_any_element()
                    }
                })
                .into_any_element()
        }
        None if moving => div().size(px(size)).bg(theme.colors.bg_tile.gpui()).into_any_element(),
        None => gallery_tile_placeholder(theme, Icon::Image).into_any_element(),
    }
}

/// Accessible label of one media tile: the item's own
/// title over its clock, the egui cell label, falling
/// back to the kind word (photo, video or GIF) when
/// the caller named no title, so a video tile never
/// announces as a photo.
fn gallery_tile_label(item: &GalleryItem<'_>, locale: Locale) -> String {
    let title = if item.title.is_empty() {
        i18n::t(
            if item.carousel {
                "message.carousel"
            } else if item.gif {
                "message.gif"
            } else if item.video_secs.is_some() {
                "profile.gallery_video"
            } else {
                "profile.gallery_photo"
            },
            locale,
        )
        .to_string()
    } else {
        item.title.to_string()
    };
    if item.subtitle.is_empty() {
        title
    } else {
        format!("{title}, {}", item.subtitle)
    }
}

/// The labelled placeholder a drawer tile stands on until
/// pixels resolve, or for good when the media is sealed.
fn gallery_tile_placeholder(theme: Theme, icon: Icon) -> Div {
    div()
        .size(px(gallery_tile_size(theme)))
        .bg(theme.colors.bg_tile.gpui())
        .flex()
        .items_center()
        .justify_center()
        .child(icons::element_resting(icon, icons::SIZE_LARGE, theme.colors.text_faint))
}

/// Gallery: tab chips over a media grid or a links/docs
/// list. Items come from the caller; an unloaded tab shows
/// the native empty state, never placeholder tiles.
fn media_body<T: 'static>(
    props: &InfoDockProps<'_>,
    tab: MediaTab,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    // The native tab strip, the egui gallery whole: three
    // equal-width labels over a hairline, the active one
    // in primary ink with the accent underline, the rest
    // secondary. No chip pills and no counts on the strip.
    push_standing_piece(&mut children, &mut focused_child, || {
        let tabs: Vec<AnyElement> = MediaTab::ALL
        .into_iter()
        .enumerate()
        .map(|(index, candidate)| {
            let active = candidate == tab;
            let focused = register_gallery_tab_stop(candidate, props.locale);
            let node = gallery_tab_a11y(candidate.label(props.locale), active, index);
            node.apply(
                div()
                    .id(gallery_tab_id(candidate))
                    .when(focused, |tab_el| {
                        tab_el.border_2().border_color(theme.colors.focus_ring.gpui())
                    })
                    .relative()
                    .flex_1()
                    .h(px(GALLERY_TAB_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(gallery_tab_ink(theme, active).gpui())
                    .text_size(px(theme.type_scale.body2))
                    .cursor_pointer()
                    .child(candidate.label(props.locale))
                    .when(active, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .left(px(0.0))
                                .right(px(0.0))
                                .bottom(px(0.0))
                                .h(px(GALLERY_TAB_UNDERLINE_H))
                                .bg(theme.colors.accent.gpui()),
                        )
                    })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, InfoAction::OpenSubpage(InfoSubpage::Media(candidate)), cx);
                    })),
            )
            .into_any_element()
        })
        .collect();
        div()
            .flex()
            .w_full()
            .border_b_1()
            .border_color(theme.colors.border.gpui())
            .children(tabs)
            .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        div().h(px(theme.spacing.s2_5)).into_any_element()
    });
    if props.gallery_items.is_empty() {
        let (title, caption) = tab.empty(props.locale);
        push_standing_piece(&mut children, &mut focused_child, || {
            gallery_empty_state(theme, title, caption).into_any_element()
        });
        return (children, focused_child);
    }
    match tab {
        MediaTab::Media => {
            // Three tiles per row, the native gallery grid.
            for (row_index, chunk) in props.gallery_items.chunks(3).enumerate() {
                push_standing_piece(&mut children, &mut focused_child, || {
                    let tiles: Vec<AnyElement> = chunk
                    .iter()
                    .enumerate()
                    .map(|(offset, item)| {
                        let index = row_index * 3 + offset;
                        // A grid thumbnail cell: square, fixed
                        // measure, no caption text inside.
                        // Resolved model bytes paint
                        // cover-cropped into the cell; until
                        // they resolve the cell is the honest
                        // tile rung with the vector image
                        // mark, and a view-once cell stands
                        // on the lock mark instead. A video
                        // cell wears the play disc at its
                        // centre and its stated duration at
                        // the bottom right, a GIF cell the
                        // GIF badge on the scrim chip, the
                        // egui cell and the global gallery
                        // between them; sealed media wears
                        // neither. The caption rides only in
                        // the accessible label either way.
                        let size = gallery_tile_size(theme);
                        let tile_label = gallery_tile_label(item, props.locale);
                        let focused =
                            register_gallery_item_stop(MediaTab::Media, index, &tile_label);
                        let mut tile = div()
                            .id(("info-gallery-tile", index))
                            .relative()
                            .size(px(size))
                            .flex_none()
                            .rounded(px(theme.radius.micro))
                            .overflow_hidden()
                            .when(focused, |tile_el| {
                                tile_el.border_2().border_color(theme.colors.focus_ring.gpui())
                            })
                            .bg(theme.colors.bg_tile.gpui())
                            .cursor_pointer()
                            .role(gpui::Role::Button)
                            .aria_label(tile_label)
                            .child(gallery_tile_content(
                                theme,
                                gallery_photo_bytes(props.gallery_photos, index),
                                item,
                            ));
                        if let Some(secs) = item.video_secs.filter(|_| !item.view_once) {
                            tile = tile.child(
                                div()
                                    .absolute()
                                    .left(px((size - GALLERY_VIDEO_DISC) / 2.0))
                                    .top(px((size - GALLERY_VIDEO_DISC) / 2.0))
                                    .size(px(GALLERY_VIDEO_DISC))
                                    .rounded_full()
                                    .bg(theme.colors.modal_backdrop.gpui())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icons::element_selected(
                                        Icon::Play,
                                        icons::SIZE_CONTROL,
                                        ON_SCRIM,
                                    )),
                            );
                            if secs > 0 {
                                tile = tile.child(
                                    div()
                                        .absolute()
                                        .right(px(5.0))
                                        .bottom(px(5.0))
                                        .text_color(ON_SCRIM.gpui())
                                        .text_size(px(GALLERY_DURATION_TEXT))
                                        .child(crate::model::voice_duration_label(secs)),
                                );
                            }
                        }
                        if item.gif && !item.view_once {
                            tile = tile.child(
                                div()
                                    .absolute()
                                    .right(px(theme.spacing.s1_5))
                                    .bottom(px(theme.spacing.s1))
                                    .px(px(theme.spacing.s1_5))
                                    .py(px(theme.spacing.half))
                                    .rounded(px(theme.radius.tiny))
                                    .bg(theme.colors.modal_backdrop.gpui())
                                    .text_color(ON_SCRIM.gpui())
                                    .text_size(px(theme.type_scale.caption))
                                    .child(tr(props, "message.gif")),
                            );
                        }
                        // Pointer feedback over whatever
                        // the cell holds, the egui wash:
                        // the overlay itself answers the
                        // hover, so the wash lies over the
                        // imagery and the marks alike, and
                        // the tap still lands on the tile.
                        tile.child(div().absolute().inset_0().hover(|style| {
                            style.bg(Color::with_alpha(
                                theme.colors.bg_panel_alt.hex,
                                GALLERY_TILE_HOVER_ALPHA,
                            )
                            .gpui())
                        }))
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            on_action(this, InfoAction::OpenGalleryItem(index), cx);
                        }))
                        .into_any_element()
                    })
                    .collect();
                    div()
                        .flex()
                        .gap(px(theme.spacing.s1))
                        .px(px(theme.layout.drawer_inset_x))
                        .pb(px(theme.spacing.s1))
                        .children(tiles)
                        .into_any_element()
                });
            }
        }
        MediaTab::Links => {
            for (index, item) in props.gallery_items.iter().enumerate() {
                push_standing_piece(&mut children, &mut focused_child, || {
                    gallery_link_row(props, item, index, cx, on_action)
                });
                push_standing_piece(&mut children, &mut focused_child, || {
                    div().h(px(theme.spacing.half)).into_any_element()
                });
            }
        }
        MediaTab::Docs => {
            for (index, item) in props.gallery_items.iter().enumerate() {
                push_standing_piece(&mut children, &mut focused_child, || {
                    gallery_doc_row(props, item, index, cx, on_action)
                });
                push_standing_piece(&mut children, &mut focused_child, || {
                    div().h(px(theme.spacing.half)).into_any_element()
                });
            }
        }
    }
    (children, focused_child)
}

/// Accessible node for a gallery link row: the title and
/// the URL it opens, announced as a link, the egui
/// links section whole.
fn gallery_link_a11y(title: &str, url: &str) -> A11y {
    a11y::link(gallery_link_label(title, url))
}

/// One shared-link row on the media sub-page, the egui
/// links section whole: no leading icon seat, the
/// preview title or host in medium primary ink over
/// the URL in caption accent ink, both ellipsized to
/// the row, at the section's 52 pt measure. The
/// generic dock row painted a link glyph and a
/// secondary subtitle that wrapped, so a long URL
/// grew the row and read as plain text instead of
/// the link it opens.
fn gallery_link_row<T: 'static>(
    props: &InfoDockProps<'_>,
    item: &GalleryItem<'_>,
    index: usize,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let focused = register_gallery_item_stop(
        MediaTab::Links,
        index,
        &gallery_link_label(item.title, item.subtitle),
    );
    gallery_link_a11y(item.title, item.subtitle)
        .apply(
            div()
                .id(("info-gallery-link-row", index))
                .when(focused, |row_el| {
                    row_el.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .h(px(GALLERY_ROW_H))
                .px(px(theme.layout.drawer_inset_x))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(theme.spacing.half))
                .cursor_pointer()
                .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                .child(
                    div()
                        .max_w_full()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .truncate()
                        .whitespace_nowrap()
                        .text_color(theme.colors.text_primary.gpui())
                        .text_size(px(theme.type_scale.dialog_body))
                        .font_weight(FontWeight::MEDIUM)
                        .child(item.title.to_string()),
                )
                .when(!item.subtitle.is_empty(), |block| {
                    block.child(
                        div()
                            .max_w_full()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .truncate()
                            .whitespace_nowrap()
                            .text_color(theme.colors.accent.gpui())
                            .text_size(px(theme.type_scale.caption))
                            .child(item.subtitle.to_string()),
                    )
                })
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, InfoAction::OpenGalleryItem(index), cx);
                })),
        )
        .into_any_element()
}

/// The native empty state of one gallery tab, the egui
/// gallery whole: a centred title in primary ink over
/// its explanation in secondary, nothing else, the
/// block centred in the space under the tabs (in the
/// native reference its centre sits at half the region
/// below the tab strip). The generic dock empty state
/// stood at the top in secondary and faint ink, so an
/// empty tab read as a caption under the tabs instead
/// of the native centred block.
fn gallery_empty_state(theme: Theme, title: &str, caption: &str) -> Div {
    div()
        .flex_1()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme.spacing.s1))
        .px(px(theme.layout.drawer_inset_x))
        .py(px(theme.spacing.s6))
        .child(
            div()
                .max_w_full()
                .text_center()
                .text_color(theme.colors.text_primary.gpui())
                .text_size(px(theme.type_scale.body))
                .child(title.to_string()),
        )
        .when(!caption.is_empty(), |block| {
            block.child(
                div()
                    .max_w_full()
                    .text_center()
                    .text_color(theme.colors.text_secondary.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .line_height(px(theme.type_scale.leading_body2))
                    .child(caption.to_string()),
            )
        })
}

/// Accessible node for a gallery document row: the
/// file name and its size and date meta, announced as
/// a button, the egui docs section whole.
fn gallery_doc_a11y(title: &str, subtitle: &str) -> A11y {
    a11y::button(gallery_doc_label(title, subtitle))
}

/// One shared-document row on the media sub-page, the
/// egui docs section whole: the document glyph on the
/// drawer icon seat, the file name in medium primary
/// ink over the size and date meta in caption
/// secondary ink, both ellipsized to the row, at the
/// section's 52 pt measure. The generic dock row let
/// a long file name wrap and grow the row, and stood
/// its meta a type step too large.
fn gallery_doc_row<T: 'static>(
    props: &InfoDockProps<'_>,
    item: &GalleryItem<'_>,
    index: usize,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let theme = props.theme;
    let focused = register_gallery_item_stop(
        MediaTab::Docs,
        index,
        &gallery_doc_label(item.title, item.subtitle),
    );
    gallery_doc_a11y(item.title, item.subtitle)
        .apply(
            div()
                .id(("info-gallery-row", index))
                .when(focused, |row_el| {
                    row_el.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .h(px(GALLERY_ROW_H))
                .px(px(theme.layout.drawer_inset_x))
                .flex()
                .items_center()
                .gap(px(theme.spacing.s4))
                .cursor_pointer()
                .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                .child(div().w(px(ROW_ICON_SEAT)).flex_none().flex().justify_center().child(
                    icons::element_resting(
                        Icon::Document,
                        icons::SIZE_MENU,
                        theme.colors.text_secondary,
                    ),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(theme.spacing.half))
                        .child(
                            div()
                                .max_w_full()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .truncate()
                                .whitespace_nowrap()
                                .text_color(theme.colors.text_primary.gpui())
                                .text_size(px(theme.type_scale.dialog_body))
                                .font_weight(FontWeight::MEDIUM)
                                .child(item.title.to_string()),
                        )
                        .when(!item.subtitle.is_empty(), |block| {
                            block.child(
                                div()
                                    .max_w_full()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .truncate()
                                    .whitespace_nowrap()
                                    .text_color(theme.colors.text_secondary.gpui())
                                    .text_size(px(theme.type_scale.caption))
                                    .child(item.subtitle.to_string()),
                            )
                        }),
                )
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, InfoAction::OpenGalleryItem(index), cx);
                })),
        )
        .into_any_element()
}

/// Starred entries of this chat only, newest first.
fn starred_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    if props.starred.is_empty() {
        push_standing_piece(&mut children, &mut focused_child, || {
            empty_state(
                theme,
                tr(props, "profile.starred_empty_title"),
                tr(props, "profile.starred_empty_caption"),
            )
            .into_any_element()
        });
        return (children, focused_child);
    }
    push_standing_piece(&mut children, &mut focused_child, || {
        div().h(px(theme.spacing.s2)).into_any_element()
    });
    for (index, entry) in props.starred.iter().enumerate() {
        if index > 0 {
            push_standing_piece(&mut children, &mut focused_child, || {
                separator(theme).into_any_element()
            });
        }
        push_standing_piece(&mut children, &mut focused_child, || {
            let focused = register_starred_stop(
                index,
                &starred_label(entry.sender, entry.meta, entry.snippet),
            );
            let node = starred_a11y(entry.sender, entry.meta, entry.snippet);
            node.apply(
                div()
                    .id(("info-starred-entry", index))
                    .when(focused, |row_el| {
                        row_el.border_2().border_color(theme.colors.focus_ring.gpui())
                    })
                    .min_h(px(58.0))
                    .px(px(theme.layout.drawer_inset_x))
                    .py(px(theme.spacing.s2))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(theme.spacing.half))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                    .child(
                        div()
                            .text_color(theme.colors.text_secondary.gpui())
                            .text_size(px(theme.type_scale.caption))
                            .child(format!("{}  \u{b7}  {}", entry.sender, entry.meta)),
                    )
                    .child(
                        div()
                            .text_size(px(theme.type_scale.body2))
                            .child(entry.snippet.to_string()),
                    )
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, InfoAction::OpenStarred(index), cx);
                    })),
            )
            .into_any_element()
        });
    }
    (children, focused_child)
}

/// Notification settings page: what muting does, then
/// the mute toggle, the group placement and the egui
/// page whole. Contacts carry the same toggle on the
/// root.
fn notifications_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        prose(theme, notifications_explanation(props.locale)).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        row(
            props,
            RowSpec::toggle(
                "info-mute",
                mute_bell_icon(props.chat.muted),
                tr(props, "profile.mute_notifications"),
                props.chat.muted,
                InfoAction::ToggleMute,
            ),
            cx,
            on_action,
        )
    });
    (children, focused_child)
}

/// One accent link word inside the disappearing page:
/// the tap target is the word itself, announced as a
/// button under its painted label, the egui inline
/// link whole.
fn disappearing_link<T: 'static>(
    theme: Theme,
    id: &'static str,
    label: &'static str,
    action: InfoAction,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let focused = register_link_stop(id, label, action.clone());
    a11y::button(label)
        .apply(
            div()
                .id(id)
                .when(focused, |link_el| {
                    link_el.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .cursor_pointer()
                .text_color(theme.colors.accent.gpui())
                .text_size(px(theme.type_scale.body2))
                .child(label)
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, action.clone(), cx);
                })),
        )
        .into_any_element()
}

/// Disappearing picker: native heading and body prose
/// with its Learn more link, the four radio durations,
/// then the footer sentence whose default-timer link
/// leads to Settings, the egui page whole.
fn disappearing_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        section_label(theme, tr(props, "profile.disappearing_heading")).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        prose(theme, tr(props, "profile.disappearing_body")).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        div()
            .px(px(theme.layout.drawer_inset_x))
            .pt(px(theme.spacing.s1))
            .child(disappearing_link(
                theme,
                "info-disappearing-learn-more",
                disappearing_learn_more(props.locale),
                InfoAction::OpenDisappearingHelp,
                cx,
                on_action,
            ))
            .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    for (index, duration) in Disappearing::ALL.into_iter().enumerate() {
        push_standing_piece(&mut children, &mut focused_child, || {
            let selected = duration == props.disappearing;
            let focused = register_disappearing_option_stop(index, duration, props.locale);
            let node = a11y::radio(
                duration.label(props.locale),
                selected,
                index + 1,
                Disappearing::ALL.len(),
            );
            node.apply(
                div()
                    .id(("info-disappearing-option", index))
                    .when(focused, |row_el| {
                        row_el.border_2().border_color(theme.colors.focus_ring.gpui())
                    })
                    .min_h(px(ROW_H))
                    .px(px(theme.layout.drawer_inset_x))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                    .child(radio(theme, selected))
                    .child(
                        div()
                            .text_size(px(theme.type_scale.body))
                            .child(duration.label(props.locale)),
                    )
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, InfoAction::SetDisappearing(duration), cx);
                    })),
            )
            .into_any_element()
        });
    }
    // The footer sentence closes the page: prose, the
    // default-timer link word and prose again on one
    // wrapping line, the segments trimmed so the row
    // gap stands where the catalog spaces stood.
    let (before, link, after) = disappearing_footer(props.locale);
    push_standing_piece(&mut children, &mut focused_child, || {
        div().h(px(theme.spacing.s4)).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        div()
            .px(px(theme.layout.drawer_inset_x))
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(px(4.0))
            .text_color(theme.colors.text_secondary.gpui())
            .text_size(px(theme.type_scale.body2))
            .child(div().child(before.trim_end().to_owned()))
            .child(disappearing_link(
                theme,
                "info-disappearing-default-timer",
                link,
                InfoAction::OpenDefaultTimerSettings,
                cx,
                on_action,
            ))
            .child(div().child(after.trim_start().to_owned()))
            .into_any_element()
    });
    (children, focused_child)
}

/// Encryption page: the security code when the session
/// actually has one, else the lock disc at the egui
/// pending measure, then the verify prose naming this
/// chat, the egui page whole. No heading stands over
/// it: the header already names the page and the chat.
fn encryption_body(props: &InfoDockProps<'_>) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let name = crate::chat_list::display_title(props.chat, props.own_profile_name, props.locale);
    let text = encryption_prose(props.locale, props.chat.own, &name, props.security_code.is_some());
    let body =
        div().flex().flex_col().items_center().gap(px(theme.spacing.s3)).pt(px(theme.spacing.s4));
    let body = match props.security_code {
        Some(code) => body.child(
            div()
                .px(px(theme.spacing.s4))
                .py(px(theme.spacing.s3))
                .rounded(px(theme.radius.small))
                .bg(theme.colors.bg_search.gpui())
                .text_size(px(theme.type_scale.body))
                .child(code.to_string()),
        ),
        None => body.child(
            div()
                .size(px(96.0))
                .rounded_full()
                .bg(theme.colors.bg_search.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(
                    Icon::Lock,
                    icons::SIZE_LARGE,
                    theme.colors.text_secondary,
                )),
        ),
    };
    // No control stands on this page, so the whole
    // centred block stands as one piece with no
    // landing to reveal.
    (vec![body.child(prose(theme, &text)).into_any_element()], None)
}

/// Chat lock page: what the lock does, then the switch
/// row under the shield the root row carries, the egui
/// page whole.
fn chat_lock_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        prose(theme, chat_lock_explanation(props.locale)).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        div().h(px(theme.spacing.s3)).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        row(
            props,
            RowSpec::toggle(
                "info-chat-lock-toggle",
                Icon::Shield,
                tr(props, "profile.chat_lock"),
                props.locked,
                InfoAction::ToggleChatLock,
            ),
            cx,
            on_action,
        )
    });
    (children, focused_child)
}

/// One per-member trailing control (make/remove admin,
/// remove): a small disc that stops its tap reaching
/// the row's open action.
#[allow(clippy::too_many_arguments)]
fn member_control_weak<T: 'static>(
    theme: Theme,
    id: (&'static str, usize),
    icon: Icon,
    label: String,
    active: bool,
    action: InfoAction,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    // The member controls register their stop
    // under the element id's flat spelling, the
    // harvest twin's id whole: the trailing admin
    // and remove discs and the member search
    // toggle alike, so the virtual harvest and
    // the standing paint name the same stops.
    let focused = register_focus_stop(&format!("{}-{}", id.0, id.1), &label, action.clone());
    div()
        .id(id)
        .size(px(theme.layout.hit_target_min))
        .rounded_full()
        .when(focused, |disc| {
            disc.border_2().border_color(theme.colors.focus_ring.gpui())
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .role(gpui::Role::Button)
        .aria_label(label)
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .child(icons::element_resting(
            icon,
            icons::SIZE_ROW,
            if active { theme.colors.accent } else { theme.colors.text_secondary },
        ))
        .on_click(crate::r#virtual::dispatch(weak, on_action, action, true))
        .into_any_element()
}

/// A labeled painted field on the group settings page:
/// caption, then the value or placeholder in the search
/// rung; a tap asks the caller for focus, the
/// communities field anatomy.
fn group_field<T: 'static>(
    props: &InfoDockProps<'_>,
    id: &'static str,
    label: &'static str,
    value: &str,
    field: GroupField,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> Div {
    group_field_weak(
        props.theme,
        props.group.and_then(|group| group.focused_field),
        id,
        label,
        value,
        field,
        &cx.entity().downgrade(),
        on_action,
    )
}

#[allow(clippy::too_many_arguments)]
fn group_field_weak<T: 'static>(
    theme: Theme,
    focused_field: Option<GroupField>,
    id: &'static str,
    label: &'static str,
    value: &str,
    field: GroupField,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let focused = focused_field == Some(field);
    let ring_focused = register_group_field_stop(id, label, field);
    let empty = value.is_empty();
    let node = a11y::text_input(label, value, label);
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.s1_5))
        .px(px(theme.layout.drawer_inset_x))
        .pt(px(theme.spacing.s3))
        .child(
            div()
                .text_size(px(theme.type_scale.caption))
                .text_color(theme.colors.text_secondary.gpui())
                .child(label),
        )
        .child(
            node.apply(
                div()
                    .id(id)
                    .min_h(px(theme.layout.search_pill))
                    .px(px(theme.spacing.s4))
                    .py(px(theme.spacing.s2_5))
                    .flex()
                    .items_center()
                    .rounded(px(theme.radius.small))
                    .bg(theme.colors.bg_search.gpui())
                    .border_1()
                    .border_color(
                        if focused { theme.colors.accent } else { theme.colors.bg_search }.gpui(),
                    )
                    .when(ring_focused, |field_el| {
                        field_el.border_2().border_color(theme.colors.focus_ring.gpui())
                    })
                    .cursor_pointer()
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(theme.type_scale.body2))
                            .text_color(
                                if empty {
                                    theme.colors.text_secondary
                                } else {
                                    theme.colors.text_primary
                                }
                                .gpui(),
                            )
                            .child(if empty { label.to_owned() } else { value.to_owned() }),
                    )
                    .on_click(crate::r#virtual::dispatch(
                        weak,
                        on_action,
                        InfoAction::FocusGroupField(field),
                        false,
                    )),
            ),
        )
}

/// A secondary button row on the group pages.
fn group_button<T: 'static>(
    props: &InfoDockProps<'_>,
    id: &'static str,
    label: &'static str,
    action: InfoAction,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> Div {
    group_button_weak(props.theme, id, label, action, &cx.entity().downgrade(), on_action)
}

fn group_button_weak<T: 'static>(
    theme: Theme,
    id: &'static str,
    label: &'static str,
    action: InfoAction,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> Div {
    let focused = register_group_button_stop(id, label, action.clone());
    let node = a11y::button(label);
    div().px(px(theme.layout.drawer_inset_x)).pt(px(theme.spacing.s3)).child(
        node.apply(
            div()
                .id(id)
                .when(focused, |button_el| {
                    button_el.border_2().border_color(theme.colors.focus_ring.gpui())
                })
                .h(px(theme.layout.search_pill))
                .px(px(theme.spacing.s4))
                .rounded_full()
                .bg(theme.colors.bg_search.gpui())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|style| style.bg(theme.colors.bg_tile.gpui()))
                .text_size(px(theme.type_scale.body2))
                .child(label)
                .on_click(crate::r#virtual::dispatch(weak, on_action, action, false)),
        ),
    )
}

/// One Everyone / Only admins radio pair under its
/// title, the egui permission anatomy. An unreported
/// standing selects neither.
fn admins_only_radios<T: 'static>(
    props: &InfoDockProps<'_>,
    id: &'static str,
    title: &'static str,
    current: Option<bool>,
    action: fn(bool) -> InfoAction,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
    children: &mut Vec<AnyElement>,
    focused_child: &mut Option<usize>,
) {
    let theme = props.theme;
    push_standing_piece(children, focused_child, || {
        section_label(theme, title).into_any_element()
    });
    for (index, (label, admins_only)) in
        [(tr(props, "profile.everyone"), false), (tr(props, "profile.only_admins"), true)]
            .into_iter()
            .enumerate()
    {
        push_standing_piece(children, focused_child, || {
            let selected = current == Some(admins_only);
            let focused =
                register_permission_radio_stop(id, index, title, label, action(admins_only));
            let node = permission_radio_a11y(title, label, selected, index);
            node.apply(
                div()
                    .id((id, index))
                    .when(focused, |row_el| {
                        row_el.border_2().border_color(theme.colors.focus_ring.gpui())
                    })
                    .min_h(px(ROW_H))
                    .px(px(theme.layout.drawer_inset_x))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                    .child(radio(theme, selected))
                    .child(div().text_size(px(theme.type_scale.body)).child(label))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, action(admins_only), cx);
                    })),
            )
            .into_any_element()
        });
    }
}

/// Group settings page, the egui card order: photo,
/// name and description, add participant, invite link,
/// approval, mode radios, and the admin-only
/// permission choices. Every control stands as its
/// own piece in the drawer scroll, so its Tab landing
/// reveals it below the fold.
fn group_settings_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    let Some(group) = props.group else {
        push_standing_piece(&mut children, &mut focused_child, || {
            empty_state(theme, tr(props, "profile.group_settings_empty"), "").into_any_element()
        });
        return (children, focused_child);
    };
    let permissions = group.permissions;
    push_standing_piece(&mut children, &mut focused_child, || {
        section_label(theme, tr(props, "profile.group_photo")).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        group_button(
            props,
            "info-group-change-photo",
            tr(props, "profile.change_photo"),
            InfoAction::ChangeGroupPhoto,
            cx,
            on_action,
        )
        .into_any_element()
    });
    if group.has_photo {
        push_standing_piece(&mut children, &mut focused_child, || {
            group_button(
                props,
                "info-group-remove-photo",
                tr(props, "profile.remove_photo"),
                InfoAction::RemoveGroupPhoto,
                cx,
                on_action,
            )
            .into_any_element()
        });
    }
    push_standing_piece(&mut children, &mut focused_child, || {
        group_field(
            props,
            "info-group-subject",
            tr(props, "profile.name_label"),
            group.subject,
            GroupField::Subject,
            cx,
            on_action,
        )
        .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        group_field(
            props,
            "info-group-description",
            tr(props, "profile.description"),
            group.description_draft,
            GroupField::Description,
            cx,
            on_action,
        )
        .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        prose(theme, tr(props, "profile.description_empty_hint")).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        group_button(
            props,
            "info-group-save",
            tr(props, "profile.save_group_info"),
            InfoAction::SaveGroupInfo,
            cx,
            on_action,
        )
        .into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        separator(theme).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        row(
            props,
            RowSpec::nav(
                "info-group-add",
                Icon::PersonAdd,
                tr(props, "profile.add_participant"),
                InfoSubpage::AddParticipants,
            ),
            cx,
            on_action,
        )
    });
    // Share recent messages arms the add above;
    // the records ride the add command itself.
    push_standing_piece(&mut children, &mut focused_child, || {
        row(
            props,
            RowSpec::toggle(
                "info-group-share-history",
                Icon::History,
                tr(props, "profile.share_history"),
                group.share_history,
                InfoAction::ToggleShareHistory,
            ),
            cx,
            on_action,
        )
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        prose(theme, tr(props, "profile.share_history_caption")).into_any_element()
    });
    if group.history_retry {
        push_standing_piece(&mut children, &mut focused_child, || {
            prose(theme, tr(props, "profile.history_failed")).into_any_element()
        });
        push_standing_piece(&mut children, &mut focused_child, || {
            group_button(
                props,
                "info-group-history-retry",
                tr(props, "profile.history_retry"),
                InfoAction::RetryHistoryShare,
                cx,
                on_action,
            )
            .into_any_element()
        });
    }
    push_standing_piece(&mut children, &mut focused_child, || {
        row(
            props,
            RowSpec::nav(
                "info-group-invite-row",
                Icon::Link,
                tr(props, "profile.invite_link"),
                InfoSubpage::GroupInvite,
            ),
            cx,
            on_action,
        )
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        separator(theme).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        row(
            props,
            RowSpec::toggle(
                "info-group-approval",
                Icon::PersonAdd,
                tr(props, "profile.approve_members"),
                permissions.approval.unwrap_or(false),
                InfoAction::ToggleApproval,
            ),
            cx,
            on_action,
        )
    });
    admins_only_radios(
        props,
        "info-group-announce",
        tr(props, "profile.send_messages_permission"),
        permissions.announce,
        InfoAction::SetAnnounce,
        cx,
        on_action,
        &mut children,
        &mut focused_child,
    );
    admins_only_radios(
        props,
        "info-group-locked",
        tr(props, "profile.edit_group_info_permission"),
        permissions.locked,
        InfoAction::SetLocked,
        cx,
        on_action,
        &mut children,
        &mut focused_child,
    );
    // Permission choices stand for admins only, the egui
    // gate; a non-admin is never offered a choice the
    // server would reject.
    if group.own_admin {
        admins_only_radios(
            props,
            "info-group-add-mode",
            tr(props, "profile.add_members_permission"),
            permissions.member_add_admins_only,
            |admins_only| {
                InfoAction::SetGroupPermission(GroupPermission::MemberAddAdminsOnly, admins_only)
            },
            cx,
            on_action,
            &mut children,
            &mut focused_child,
        );
        admins_only_radios(
            props,
            "info-group-link-mode",
            tr(props, "profile.share_link_permission"),
            permissions.member_link_admins_only,
            |admins_only| {
                InfoAction::SetGroupPermission(GroupPermission::MemberLinkAdminsOnly, admins_only)
            },
            cx,
            on_action,
            &mut children,
            &mut focused_child,
        );
        for (id, label, value, permission) in [
            (
                "info-group-no-forwarded",
                tr(props, "profile.no_frequently_forwarded"),
                permissions.no_frequently_forwarded,
                GroupPermission::NoFrequentlyForwarded,
            ),
            (
                "info-group-admin-reports",
                tr(props, "profile.admin_reports"),
                permissions.allow_admin_reports,
                GroupPermission::AllowAdminReports,
            ),
            (
                "info-group-limit-sharing",
                tr(props, "profile.limit_sharing"),
                permissions.limit_sharing,
                GroupPermission::LimitSharing,
            ),
        ] {
            push_standing_piece(&mut children, &mut focused_child, || {
                row(
                    props,
                    RowSpec::toggle(
                        id,
                        Icon::Shield,
                        label,
                        value.unwrap_or(false),
                        InfoAction::SetGroupPermission(permission, !value.unwrap_or(false)),
                    ),
                    cx,
                    on_action,
                )
            });
        }
    }
    // Your label in this group closes the card, the
    // egui order; saving an empty field clears it.
    push_standing_piece(&mut children, &mut focused_child, || {
        separator(theme).into_any_element()
    });
    member_label_editor_pieces(props, cx, on_action, &mut children, &mut focused_child);
    (children, focused_child)
}

/// Invite link page: the link as a QR code and as
/// text with copy and reset, or the Show link fetch
/// while none stands, the egui page whole. The QR
/// encodes locally from the fetched link through the
/// connect encoder; a link that cannot encode paints
/// its text alone, never a broken code.
fn group_invite_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    // A blank link is no link: it paints the Show link
    // fetch, never an empty QR page with copy and reset
    // armed over nothing.
    let link = props
        .group
        .and_then(|group| group.invite_link)
        .map(str::trim)
        .filter(|link| !link.is_empty());
    push_standing_piece(&mut children, &mut focused_child, || {
        section_label(theme, tr(props, "profile.invite_link")).into_any_element()
    });
    match link {
        Some(link) => {
            if let Some(matrix) = crate::connect::qr_matrix_for_payload(link) {
                push_standing_piece(&mut children, &mut focused_child, || {
                    div()
                        .flex()
                        .justify_center()
                        .py(px(theme.spacing.s3))
                        .child(invite_qr(theme, &matrix))
                        .into_any_element()
                });
                push_standing_piece(&mut children, &mut focused_child, || {
                    div().h(px(theme.spacing.s2)).into_any_element()
                });
            }
            push_standing_piece(&mut children, &mut focused_child, || {
                prose(theme, link).into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                group_button(
                    props,
                    "info-group-copy-link",
                    tr(props, "profile.copy_link"),
                    InfoAction::CopyInviteLink,
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                group_button(
                    props,
                    "info-group-reset-link",
                    tr(props, "profile.reset_link"),
                    InfoAction::ResetInviteLink,
                    cx,
                    on_action,
                )
                .into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                div().h(px(theme.spacing.s3)).into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                prose(theme, tr(props, "profile.invite_link_caption")).into_any_element()
            });
        }
        None => {
            push_standing_piece(&mut children, &mut focused_child, || {
                group_button(
                    props,
                    "info-group-show-link",
                    tr(props, "profile.show_link"),
                    InfoAction::FetchInviteLink,
                    cx,
                    on_action,
                )
                .into_any_element()
            });
        }
    }
    (children, focused_child)
}

/// The invite QR at the egui 208 pt measure: white
/// ground in both schemes, the four-module quiet
/// zone, runs merged per row, and the centre disc
/// the native code carries.
fn invite_qr(theme: Theme, matrix: &crate::connect::QrMatrix) -> Div {
    const SIDE: f32 = 208.0;
    let modules = matrix.width.saturating_add(8).max(1);
    let cell = SIDE / modules as f32;
    let ink = crate::theme::Color::opaque(0x19_3234);
    let mut rows = div().flex().flex_col().size(px(SIDE)).pt(px(cell * 4.0));
    for row in 0..matrix.width.min(256) {
        let mut line = div().flex().h(px(cell)).w(px(SIDE)).pl(px(cell * 4.0));
        let mut cursor = 0usize;
        for (start, length) in matrix.row_runs(row) {
            if start > cursor {
                line = line.child(div().w(px(cell * (start - cursor) as f32)).h(px(cell)));
            }
            line = line.child(div().w(px(cell * length as f32)).h(px(cell)).bg(ink.gpui()));
            cursor = start.saturating_add(length);
        }
        rows = rows.child(line);
    }
    div()
        .size(px(SIDE))
        .relative()
        .overflow_hidden()
        .rounded(px(theme.radius.small))
        .bg(crate::theme::Color::opaque(0xffffff).gpui())
        .child(rows)
        .child(
            div()
                .absolute()
                .left(px(SIDE / 2.0 - 22.0))
                .top(px(SIDE / 2.0 - 22.0))
                .size(px(44.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(crate::theme::Color::opaque(0xffffff).gpui())
                .child(icons::element_resting(
                    Icon::ChatLines,
                    icons::SIZE_MENU,
                    theme.colors.accent,
                )),
        )
}

/// Member requests page: the Review fetch, then each
/// pending request with its Approve and Reject, the
/// egui page. An unasked page paints the fetch alone,
/// never an empty queue it has not loaded.
fn group_requests_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        section_label(theme, tr(props, "profile.member_requests")).into_any_element()
    });
    push_standing_piece(&mut children, &mut focused_child, || {
        group_button(
            props,
            "info-group-review-requests",
            tr(props, "profile.review_requests"),
            InfoAction::FetchJoinRequests,
            cx,
            on_action,
        )
        .into_any_element()
    });
    if let Some(requests) = props.group.and_then(|group| group.join_requests) {
        if requests.is_empty() {
            push_standing_piece(&mut children, &mut focused_child, || {
                empty_state(theme, tr(props, "profile.no_requests"), "").into_any_element()
            });
        }
        for (index, request) in requests.iter().enumerate() {
            push_standing_piece(&mut children, &mut focused_child, || {
                div()
                    .min_h(px(56.0))
                    .px(px(theme.layout.drawer_inset_x))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .child(crate::avatar::seeded_bytes_state(
                        theme,
                        request.name,
                        crate::avatar::AvatarKind::Person,
                        &request.photo,
                        theme.layout.avatar_header,
                        request.avatar_seed,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(theme.type_scale.body))
                            .child(request.name.to_string()),
                    )
                    .child(request_button(
                        theme,
                        ("info-request-approve", index),
                        tr(props, "profile.approve"),
                        request.name,
                        true,
                        InfoAction::ReviewJoinRequest(index, true),
                        cx,
                        on_action,
                    ))
                    .child(request_button(
                        theme,
                        ("info-request-reject", index),
                        tr(props, "profile.reject"),
                        request.name,
                        false,
                        InfoAction::ReviewJoinRequest(index, false),
                        cx,
                        on_action,
                    ))
                    .into_any_element()
            });
        }
    }
    (children, focused_child)
}

/// One request review button: Approve filled accent,
/// Reject on the search rung, the egui pair.
#[allow(clippy::too_many_arguments)]
fn request_button<T: 'static>(
    theme: Theme,
    id: (&'static str, usize),
    label: &'static str,
    name: &str,
    primary: bool,
    action: InfoAction,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    // The primary button is the Approve door,
    // the secondary the Reject, the pair the
    // caller paints in that order; the stop
    // names the same review the tap dispatches.
    let focused = register_request_stop(id.1, primary, &named_label(label, name));
    let node = named_a11y(label, name);
    node.apply(
        div()
            .id(id)
            .when(focused, |button_el| {
                button_el.border_2().border_color(theme.colors.focus_ring.gpui())
            })
            .px(px(theme.spacing.s3))
            .py(px(theme.spacing.s1_5))
            .rounded_full()
            .bg(if primary { theme.colors.accent } else { theme.colors.bg_search }.gpui())
            .text_color(
                if primary { theme.colors.on_accent } else { theme.colors.text_primary }.gpui(),
            )
            .text_size(px(theme.type_scale.body2))
            .cursor_pointer()
            .child(label)
            .on_click(cx.listener(move |this, _event, _window, cx| {
                on_action(this, action.clone(), cx);
            })),
    )
    .into_any_element()
}

/// Reported messages page, admins only: the failure
/// line with its retry, the empty state, or each
/// report's archived snippet and by-line, the egui
/// card. An unloaded page paints its loading line.
fn group_reported_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let group = props.group;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        section_label(theme, tr(props, "profile.reported_messages")).into_any_element()
    });
    if let Some(message) = group.and_then(|group| group.reported_error) {
        push_standing_piece(&mut children, &mut focused_child, || {
            prose(theme, message).into_any_element()
        });
        push_standing_piece(&mut children, &mut focused_child, || {
            group_button(
                props,
                "info-group-reported-retry",
                tr(props, "profile.reported_retry"),
                InfoAction::RetryReported,
                cx,
                on_action,
            )
            .into_any_element()
        });
        return (children, focused_child);
    }
    match group.and_then(|group| group.reported) {
        None => {
            push_standing_piece(&mut children, &mut focused_child, || {
                prose(theme, tr(props, "profile.reported_loading")).into_any_element()
            });
        }
        Some([]) => {
            push_standing_piece(&mut children, &mut focused_child, || {
                empty_state(theme, tr(props, "profile.reported_empty"), "").into_any_element()
            });
        }
        Some(rows) => {
            for row in rows {
                match row.snippet {
                    Some((sender, text)) => {
                        push_standing_piece(&mut children, &mut focused_child, || {
                            prose(theme, &format!("{sender}: {text}")).into_any_element()
                        });
                    }
                    None => {
                        push_standing_piece(&mut children, &mut focused_child, || {
                            prose(theme, tr(props, "profile.reported_not_on_device"))
                                .into_any_element()
                        });
                    }
                }
                if !row.reporters.is_empty() {
                    push_standing_piece(&mut children, &mut focused_child, || {
                        prose(
                            theme,
                            &i18n::tf(
                                "profile.reported_by",
                                props.locale,
                                &[("names", row.reporters)],
                            ),
                        )
                        .into_any_element()
                    });
                    push_standing_piece(&mut children, &mut focused_child, || {
                        div().h(px(theme.spacing.s2)).into_any_element()
                    });
                }
            }
        }
    }
    (children, focused_child)
}

/// Add participant page: roster contacts who are not
/// members yet; a tap adds that contact.
fn add_participants_body<T: 'static>(
    props: &InfoDockProps<'_>,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> (Vec<AnyElement>, Option<usize>) {
    let theme = props.theme;
    let candidates = props.group.map_or(&[][..], |group| group.add_candidates);
    let mut children: Vec<AnyElement> = Vec::new();
    let mut focused_child = None;
    push_standing_piece(&mut children, &mut focused_child, || {
        section_label(theme, tr(props, "profile.add_participant")).into_any_element()
    });
    if candidates.is_empty() {
        push_standing_piece(&mut children, &mut focused_child, || {
            empty_state(theme, tr(props, "profile.no_contacts_to_add"), "").into_any_element()
        });
    }
    for (index, candidate) in candidates.iter().enumerate() {
        push_standing_piece(&mut children, &mut focused_child, || {
            let add_label = tr(props, "profile.add_participant");
            let focused =
                register_add_candidate_stop(index, &named_label(add_label, candidate.name));
            let node = named_a11y(add_label, candidate.name);
            node.apply(
                div()
                    .id(("info-add-candidate", index))
                    .when(focused, |row_el| {
                        row_el.border_2().border_color(theme.colors.focus_ring.gpui())
                    })
                    .min_h(px(56.0))
                    .px(px(theme.layout.drawer_inset_x))
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.s3))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.colors.bg_search.gpui()))
                    .child(crate::avatar::seeded_bytes_state(
                        theme,
                        candidate.name,
                        crate::avatar::AvatarKind::Person,
                        &candidate.photo,
                        theme.layout.avatar_header,
                        candidate.avatar_seed,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(theme.type_scale.body))
                            .child(candidate.name.to_string()),
                    )
                    .child(icons::element_resting(
                        Icon::PersonAdd,
                        icons::SIZE_MENU,
                        theme.colors.accent,
                    ))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        on_action(this, InfoAction::AddParticipant(index), cx);
                    })),
            )
            .into_any_element()
        });
    }
    (children, focused_child)
}

// ----------------------------------------------------------------
// Row primitives
// ----------------------------------------------------------------

/// What stands at a row's trailing edge.
#[derive(Clone)]
enum Trailing {
    /// Nothing.
    None,
    /// Drill chevron.
    Chevron,
    /// Value text, then chevron.
    ValueChevron(String),
    /// Switch in this state.
    Toggle(bool),
    /// Expander chevron: down while the row's list
    /// stands hidden, up while it shows, the egui
    /// hours row's pair.
    Expand(bool),
}

/// One dock row's content. Build through the named
/// constructors so call sites read as the native anatomy.
#[derive(Clone)]
struct RowSpec {
    id: &'static str,
    /// Suffix for repeated rows (gallery list), keeping ids
    /// unique without leaking a string per row.
    id_index: Option<usize>,
    icon: Icon,
    label: String,
    subtitle: Option<String>,
    trailing: Trailing,
    danger: bool,
    /// The Add member anatomy: the glyph on a filled
    /// accent disc and the label medium in the accent,
    /// the one dock row the egui panel paints that way.
    accent: bool,
    action: InfoAction,
}

impl RowSpec {
    fn action(id: &'static str, icon: Icon, label: impl Into<String>, action: InfoAction) -> Self {
        Self {
            id,
            id_index: None,
            icon,
            label: label.into(),
            subtitle: None,
            trailing: Trailing::None,
            danger: false,
            accent: false,
            action,
        }
    }

    fn nav(id: &'static str, icon: Icon, label: impl Into<String>, page: InfoSubpage) -> Self {
        Self {
            trailing: Trailing::Chevron,
            ..Self::action(id, icon, label, InfoAction::OpenSubpage(page))
        }
    }

    /// The accent-disc drill: it opens its page like a
    /// nav row, but paints no chevron, the egui Add
    /// member row whole.
    fn accent_nav(
        id: &'static str,
        icon: Icon,
        label: impl Into<String>,
        page: InfoSubpage,
    ) -> Self {
        Self { accent: true, ..Self::action(id, icon, label, InfoAction::OpenSubpage(page)) }
    }

    fn toggle(
        id: &'static str,
        icon: Icon,
        label: impl Into<String>,
        on: bool,
        action: InfoAction,
    ) -> Self {
        Self { trailing: Trailing::Toggle(on), ..Self::action(id, icon, label, action) }
    }

    fn danger(id: &'static str, icon: Icon, label: impl Into<String>, action: InfoAction) -> Self {
        Self { danger: true, ..Self::action(id, icon, label, action) }
    }
}

/// One 42 pt row on the dock grid: icon axis at the inset,
/// label on the 38 pt line, subtitle under the label, hover
/// wash stepping from the panel fill the row rests on.
fn row<T: 'static>(
    props: &InfoDockProps<'_>,
    spec: RowSpec,
    cx: &mut Context<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    row_weak(props.theme, spec, &cx.entity().downgrade(), on_action)
}

fn row_weak<T: 'static>(
    theme: Theme,
    spec: RowSpec,
    weak: &gpui::WeakEntity<T>,
    on_action: InfoHandler<T>,
) -> AnyElement {
    let focused = register_row_stop(&spec);
    let node = row_a11y(spec.label.clone(), &spec.trailing);
    let ink = if spec.danger {
        theme.colors.danger
    } else if spec.accent {
        theme.colors.accent
    } else {
        theme.colors.text_primary
    };
    let icon_ink = if spec.danger { theme.colors.danger } else { theme.colors.text_secondary };
    // The accent row's glyph stands on its filled disc
    // at the egui measures: the 30 pt disc centred in
    // the 22 pt seat, its overhang taken back in
    // negative side margins so the label line stands
    // where every row puts it, and the glyph at 18 pt
    // in the on-accent ink.
    let seat = if spec.accent {
        div().w(px(ROW_ICON_SEAT)).flex().justify_center().child(
            div()
                .size(px(ADD_MEMBER_DISC))
                .mx(px(-(ADD_MEMBER_DISC - ROW_ICON_SEAT) / 2.0))
                .flex_none()
                .rounded_full()
                .bg(theme.colors.accent.gpui())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::element_resting(spec.icon, 18.0, theme.colors.on_accent)),
        )
    } else {
        div().w(px(ROW_ICON_SEAT)).flex().justify_center().child(icons::element_resting(
            spec.icon,
            icons::SIZE_MENU,
            icon_ink,
        ))
    };
    let action = spec.action;
    let mut el = div()
        .min_h(px(ROW_H))
        .px(px(theme.layout.drawer_inset_x))
        .py(px(theme.spacing.s1_5))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s4))
        .cursor_pointer()
        .hover(|style| style.bg(theme.colors.bg_search.gpui()))
        .when(focused, |row_el| {
            row_el.border_2().border_color(theme.colors.focus_ring.gpui())
        })
        .child(seat)
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.half))
                .child(
                    div()
                        .text_color(ink.gpui())
                        .text_size(px(theme.type_scale.body))
                        .when(spec.accent, |label| label.font_weight(FontWeight::MEDIUM))
                        .child(spec.label),
                )
                .when_some(spec.subtitle, |block, subtitle| {
                    block.child(
                        div()
                            .text_color(theme.colors.text_secondary.gpui())
                            .text_size(px(theme.type_scale.body2))
                            .child(subtitle),
                    )
                }),
        );
    el = match spec.trailing {
        Trailing::None => el,
        Trailing::Chevron => el.child(chevron(theme)),
        Trailing::ValueChevron(value) => el
            .child(
                div()
                    .text_color(theme.colors.text_secondary.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .child(value),
            )
            .child(chevron(theme)),
        Trailing::Toggle(on) => el.child(switch(theme, on)),
        Trailing::Expand(expanded) => el.child(div().child(icons::element_resting(
            if expanded { Icon::ChevronUp } else { Icon::ChevronDown },
            icons::SIZE_ROW,
            theme.colors.text_faint,
        ))),
    };
    // Ids must be unique per element; repeated rows carry an
    // index suffix, singletons their stable name. The id
    // lands first because role and aria live on the
    // stateful element it makes.
    let el = match spec.id_index {
        Some(index) => el.id((spec.id, index)),
        None => el.id(spec.id),
    };
    let el = node.apply(el);
    // The label checklist anchors at the tap, the egui
    // pointer anchor, so its row's click carries the
    // point it landed at; every other row dispatches
    // its standing action whole.
    if matches!(action, InfoAction::OpenLabels(..)) {
        let weak = weak.clone();
        el.on_click(move |event: &gpui::ClickEvent, _window, app| {
            let position = event.position();
            let action = InfoAction::OpenLabels(f32::from(position.x), f32::from(position.y));
            let _ = weak.update(app, |this, cx| on_action(this, action, cx));
        })
        .into_any_element()
    } else {
        el.on_click(crate::r#virtual::dispatch(weak, on_action, action, false)).into_any_element()
    }
}

fn chevron(theme: Theme) -> Div {
    div().child(icons::element_resting(
        Icon::ChevronRight,
        icons::SIZE_ROW,
        theme.colors.text_faint,
    ))
}

/// The native switch: accent track when on, search-rung
/// track when off, panel knob riding the active end.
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

/// Radio ring for the disappearing picker, accent-filled
/// with a panel dot when selected.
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

/// Accent section label, the settings-page voice.
fn section_label(theme: Theme, label: &str) -> Div {
    div()
        .px(px(theme.layout.drawer_inset_x))
        .pt(px(theme.spacing.s4))
        .pb(px(theme.spacing.s2))
        .text_color(theme.colors.accent.gpui())
        .text_size(px(theme.type_scale.body2))
        .child(label.to_string())
}

/// Body prose at the drawer inset, secondary ink.
fn prose(theme: Theme, text: &str) -> Div {
    div()
        .px(px(theme.layout.drawer_inset_x))
        .text_color(theme.colors.text_secondary.gpui())
        .text_size(px(theme.type_scale.body2))
        .child(text.to_string())
}

/// Hairline inset to the label line, so it runs under the
/// row text and never at full border contrast.
fn separator(theme: Theme) -> Div {
    div()
        .pl(px(theme.layout.drawer_inset_x + 38.0))
        .py(px(theme.spacing.s2))
        .child(div().h(px(1.0)).w_full().bg(theme.colors.border.gpui()))
}

/// Centred empty state: title, then caption when present.
fn empty_state(theme: Theme, title: &str, caption: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.spacing.s1))
        .px(px(theme.layout.drawer_inset_x))
        .py(px(theme.spacing.s6))
        .child(
            div()
                .text_color(theme.colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.body))
                .child(title.to_string()),
        )
        .when(!caption.is_empty(), |block| {
            block.child(
                div()
                    .text_color(theme.colors.text_faint.gpui())
                    .text_size(px(theme.type_scale.body2))
                    .child(caption.to_string()),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The identity hero derives its picture state
    /// whole from the chat record alone, contact and
    /// group alike: the props carry no picture copy a
    /// caller could set foreign or let drift, landed
    /// bytes read as photo (bytes win over a stale
    /// loading flag, shared, not copied), an empty
    /// photo with its fetch in flight reads loading
    /// (never folded into absent, which would paint
    /// the default form standing in), an empty settled
    /// photo reads known-absent, the virtual root's
    /// owned chat clone derives the same state, and
    /// the revision tag keeps the three states and
    /// photo identities apart.
    #[test]
    fn identity_avatar_photo_carries_the_three_states() {
        use crate::avatar::AvatarPhotoBytes;
        use crate::model::PhotoBytes;
        let model = crate::model::DemoModel::demo();
        for id in [1_u32, 2] {
            let mut chat = model.chat(ChatId(id)).expect("demo chat").clone();
            chat.photo = Some(PhotoBytes::from(crate::model::DEMO_PHOTO_PNG));
            chat.photo_loading = true;
            let props = InfoDockProps::new(Theme::dark(), &chat);
            assert!(matches!(&props.avatar_photo(), AvatarPhotoBytes::Photo(bytes)
                if std::sync::Arc::ptr_eq(bytes, chat.photo.as_ref().unwrap())));
            chat.photo = None;
            let props = InfoDockProps::new(Theme::dark(), &chat);
            assert!(matches!(props.avatar_photo(), AvatarPhotoBytes::Loading));
            chat.photo_loading = false;
            let props = InfoDockProps::new(Theme::dark(), &chat);
            assert!(matches!(props.avatar_photo(), AvatarPhotoBytes::Absent));
            // The virtual root's owned copy derives from
            // its chat clone alone: the same shared
            // allocation at every step, never a byte copy
            // and never a second picture field.
            chat.photo = Some(PhotoBytes::from(crate::model::DEMO_PHOTO_PNG));
            let chrome = RootChrome {
                chat: chat.clone(),
                own_profile_name: String::new(),
                has_group: false,
                own_admin: false,
                member_search_open: false,
                member_search: String::new(),
                member_search_label: String::new(),
                member_label_draft: String::new(),
                own_label: None,
                member_label_pending: false,
                focused_field: None,
            };
            assert!(matches!(&chrome.avatar_photo(), AvatarPhotoBytes::Photo(bytes)
                if std::sync::Arc::ptr_eq(bytes, chat.photo.as_ref().unwrap())));
            // Revisions tell the states apart, and two
            // photos apart even at equal bytes.
            let other: PhotoBytes = PhotoBytes::from(crate::model::DEMO_PHOTO_PNG);
            assert_ne!(
                avatar_photo_revision(&AvatarPhotoBytes::Loading),
                avatar_photo_revision(&AvatarPhotoBytes::Absent)
            );
            assert_ne!(
                avatar_photo_revision(&AvatarPhotoBytes::Photo(other.clone())),
                avatar_photo_revision(&AvatarPhotoBytes::Loading)
            );
            assert_ne!(
                avatar_photo_revision(&AvatarPhotoBytes::Photo(other)),
                avatar_photo_revision(&AvatarPhotoBytes::Photo(
                    chat.photo.as_ref().unwrap().clone()
                ))
            );
        }
    }

    /// The common-group row derives its picture state
    /// whole from the chat record alone, never an
    /// option that folds loading into absent and never
    /// a second copy a caller could let drift from the
    /// chat: landed bytes read as photo (bytes win over
    /// a stale loading flag, shared, not copied), an
    /// empty photo with its fetch in flight reads
    /// loading, and an empty settled photo reads
    /// known-absent. The row record itself holds only
    /// the chat beside its caption and member line.
    #[test]
    fn common_group_avatar_photo_carries_the_three_states() {
        use crate::avatar::AvatarPhotoBytes;
        use crate::model::PhotoBytes;
        let model = crate::model::DemoModel::demo();
        let mut chat = model.chat(ChatId(2)).expect("demo group chat").clone();
        fn row(chat: &Chat) -> CommonGroup<'_> {
            CommonGroup { chat, caption: Some("Computer Science 26"), members_line: "Emma, Liam" }
        }
        chat.photo = Some(PhotoBytes::from(crate::model::DEMO_PHOTO_PNG));
        chat.photo_loading = true;
        assert!(matches!(row(&chat).avatar_photo(), AvatarPhotoBytes::Photo(bytes)
            if std::sync::Arc::ptr_eq(&bytes, chat.photo.as_ref().unwrap())));
        chat.photo = None;
        assert!(matches!(row(&chat).avatar_photo(), AvatarPhotoBytes::Loading));
        chat.photo_loading = false;
        assert!(matches!(row(&chat).avatar_photo(), AvatarPhotoBytes::Absent));
        chat.photo_loading = true;
        let group = row(&chat);
        assert!(matches!(group.avatar_photo(), AvatarPhotoBytes::Loading));
        assert_eq!(group.chat.id, ChatId(2));
        assert_eq!(group.caption, Some("Computer Science 26"));
        assert_eq!(group.members_line, "Emma, Liam");
    }

    /// The `@username` line stands for a direct chat
    /// whose fetched identity named one, in the display
    /// form; an unknown, blank or group username paints
    /// nothing, the egui user body whole.
    #[test]
    fn username_line_paints_for_direct_chats_alone() {
        let model = crate::model::DemoModel::demo();
        let mut chat = model
            .chats()
            .iter()
            .find(|chat| chat.kind == ChatKind::Direct)
            .expect("demo model carries a direct chat")
            .clone();
        chat.username = Some("sarah_miller".to_owned());
        assert_eq!(username_line(&chat).as_deref(), Some("@sarah_miller"));
        chat.username = None;
        assert_eq!(username_line(&chat), None, "unknown paints nothing");
        chat.username = Some("  ".to_owned());
        assert_eq!(username_line(&chat), None, "blank paints nothing");
        chat.kind = ChatKind::Group;
        chat.username = Some("sarah_miller".to_owned());
        assert_eq!(username_line(&chat), None, "a group dock carries no line");
    }

    /// The About line paints from the chat record the
    /// live adapter fills, with no caller copy standing:
    /// a fetched About shows, an unknown or blank one
    /// paints nothing, a group or channel dock borrowing
    /// the contact anatomy carries no line, and a caller
    /// override still wins for fixtures.
    #[test]
    fn about_line_paints_from_the_chat_record() {
        let model = crate::model::DemoModel::demo();
        let mut chat = model
            .chats()
            .iter()
            .find(|chat| chat.kind == ChatKind::Direct)
            .expect("demo model carries a direct chat")
            .clone();
        chat.about = Some("Coffee first, then the garden.".to_owned());
        let props = InfoDockProps::new(Theme::dark(), &chat);
        assert_eq!(about_line(&props), Some("Coffee first, then the garden."));
        chat.about = None;
        let props = InfoDockProps::new(Theme::dark(), &chat);
        assert_eq!(about_line(&props), None, "unknown paints nothing");
        chat.about = Some("  ".to_owned());
        let props = InfoDockProps::new(Theme::dark(), &chat);
        assert_eq!(about_line(&props), None, "blank paints nothing");
        chat.about = Some("Coffee first, then the garden.".to_owned());
        let mut props = InfoDockProps::new(Theme::dark(), &chat);
        props.about = Some("Fixture override");
        assert_eq!(about_line(&props), Some("Fixture override"));
        for kind in [ChatKind::Group, ChatKind::Channel, ChatKind::Broadcast] {
            chat.kind = kind;
            let props = InfoDockProps::new(Theme::dark(), &chat);
            assert_eq!(about_line(&props), None, "a {kind:?} dock carries no line");
        }
    }

    /// The verified badge stands beside the identity
    /// name from the chat's own verified standing alone,
    /// on every kind that carries it, the egui profile
    /// header whole: a verified contact, group or
    /// channel badges, an unverified one never does.
    #[test]
    fn identity_badge_stands_from_the_chat_verified_standing() {
        let model = crate::model::DemoModel::demo();
        let mut chat = model
            .chats()
            .iter()
            .find(|chat| chat.kind == ChatKind::Direct)
            .expect("demo model carries a direct chat")
            .clone();
        chat.verified = true;
        assert!(identity_badge_stands(&chat), "a verified contact badges");
        chat.verified = false;
        assert!(!identity_badge_stands(&chat), "an unverified contact paints no badge");
        for kind in [ChatKind::Group, ChatKind::Channel, ChatKind::Broadcast] {
            chat.kind = kind;
            chat.verified = true;
            assert!(identity_badge_stands(&chat), "a verified {kind:?} badges");
            chat.verified = false;
            assert!(!identity_badge_stands(&chat), "an unverified {kind:?} paints no badge");
        }
    }

    #[test]
    fn identity_title_ellipsizes_on_one_line() {
        // A long group or chat title never wraps to a
        // second line over the drawer: the identity seat
        // carries the one-line ellipsis pattern whole.
        let source = include_str!(concat!("info_dock", ".rs"));
        let identity = source
            .split("fn identity_weak(")
            .nth(1)
            .and_then(|rest| rest.split("fn action_circle_weak").next())
            .expect("the identity block stands in this file");
        let nowrap_at = identity.find(".whitespace_nowrap()").expect("the title never wraps");
        let title_at = identity.find(".child(title),").expect("the title text stands");
        assert!(nowrap_at < title_at, "nowrap stands on the title seat");
        let compact: String = identity.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            compact.contains(".min_w(px(0.0)).overflow_hidden().truncate().whitespace_nowrap()"),
            "the title seat carries the one-line ellipsis pattern whole"
        );
    }

    #[test]
    fn identity_subtitle_ellipsizes_on_one_line() {
        // A long group member summary under the name
        // never wraps over the action circles: the
        // subtitle seat carries the same one-line
        // ellipsis pattern as the title seat, capped
        // at the drawer width.
        let source = include_str!(concat!("info_dock", ".rs"));
        let identity = source
            .split("fn identity_weak(")
            .nth(1)
            .and_then(|rest| rest.split("fn action_circle_weak").next())
            .expect("the identity block stands in this file");
        let compact: String = identity.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            compact.contains(
                ".max_w_full().min_w(px(0.0)).overflow_hidden().truncate()\
                 .whitespace_nowrap().text_color(theme.colors.text_secondary.gpui())\
                 .text_size(px(theme.type_scale.body2)).child(chat.subtitle.clone())"
            ),
            "the subtitle seat carries the one-line ellipsis pattern whole"
        );
    }

    #[test]
    fn remove_contact_stands_for_saved_direct_contacts_alone() {
        let model = crate::model::DemoModel::demo();
        let mut chat = model
            .chats()
            .iter()
            .find(|chat| chat.kind == ChatKind::Direct)
            .expect("demo model carries a direct chat")
            .clone();
        chat.saved = true;
        assert!(remove_contact_stands(&chat), "a saved contact carries the row");
        chat.saved = false;
        assert!(!remove_contact_stands(&chat), "an unsaved contact paints no row");
        chat.saved = true;
        chat.kind = ChatKind::Channel;
        assert!(!remove_contact_stands(&chat), "a channel dock carries no row");
        chat.kind = ChatKind::Group;
        assert!(!remove_contact_stands(&chat), "a group dock carries no row");
    }

    /// The mute bell follows the muted standing on
    /// every dock row that paints it, and the
    /// notifications page explanation resolves in both
    /// locales, the egui dock whole: an unmuted chat
    /// never paints the crossed bell beside its off
    /// switch or its notification settings row.
    #[test]
    fn mute_bell_and_notifications_explanation_follow_the_standing() {
        assert_eq!(mute_bell_icon(true), Icon::BellOff);
        assert_eq!(mute_bell_icon(false), Icon::Bell);
        assert_eq!(
            notifications_explanation(Locale::En),
            "When notifications are muted, new messages in this group arrive without an alert."
        );
        assert_eq!(
            notifications_explanation(Locale::Id),
            "Saat notifikasi dibisukan, pesan baru di grup ini masuk tanpa peringatan."
        );
        // The virtual group root carries the same bell:
        // the notification settings row flips with the
        // standing past the virtualization line too.
        let model = crate::model::DemoModel::demo();
        let mut chat = model.chat(ChatId(2)).expect("demo group").clone();
        for (muted, icon) in [(false, Icon::Bell), (true, Icon::BellOff)] {
            chat.muted = muted;
            let props = InfoDockProps::new(Theme::dark(), &chat);
            let row = root_items(&props)
                .into_iter()
                .find_map(|item| match item {
                    RootItem::Row(spec) if spec.id == "info-notifications" => Some(spec),
                    _ => None,
                })
                .expect("notification settings row");
            assert_eq!(row.icon, icon, "muted {muted}");
        }
    }

    /// The disappearing page carries its two links in
    /// both locales: the Learn more word under the
    /// explanation, opening the Help Center article the
    /// egui page names, and the footer sentence whose
    /// middle segment is the default-timer link, joined
    /// reading as the one sentence the page closes
    /// with, the egui page whole.
    #[test]
    fn disappearing_page_links_resolve_in_both_locales() {
        assert_eq!(disappearing_learn_more(Locale::En), "Learn more");
        assert_eq!(disappearing_learn_more(Locale::Id), "Pelajari selengkapnya");
        assert_eq!(DISAPPEARING_HELP_URL, "https://faq.whatsapp.com/673193694148537");
        let (before, link, after) = disappearing_footer(Locale::En);
        assert_eq!(
            format!("{before}{link}{after}"),
            "Update your default message timer in Settings"
        );
        let (before, link, after) = disappearing_footer(Locale::Id);
        assert_eq!(
            format!("{before}{link}{after}"),
            "Perbarui pengatur waktu pesan default di Pengaturan"
        );
    }

    /// The encryption page prose names the chat it
    /// verifies in both locales, the self chat reads as
    /// messages to yourself, and the pending wording
    /// never points at a code that is not there, the
    /// egui verify page whole. The header title is the
    /// verify title, not the row label that opened it.
    #[test]
    fn encryption_prose_names_the_chat_and_the_pending_state() {
        assert_eq!(
            InfoSubpage::Encryption.title(ChatKind::Direct, Locale::En),
            "Verify security code"
        );
        assert_eq!(
            InfoSubpage::Encryption.title(ChatKind::Direct, Locale::Id),
            "Verifikasi kode keamanan"
        );
        assert_eq!(
            encryption_prose(Locale::En, false, "Sara", false),
            "Messages with Sara are end-to-end encrypted. The security code for this chat is not available on this device yet: it appears here once the end-to-end session with this contact has been established, and then you can compare it with the code on their device."
        );
        assert_eq!(
            encryption_prose(Locale::En, true, "Sara", false),
            "Messages to yourself are end-to-end encrypted. The security code for this chat is not available on this device yet: it appears here once the end-to-end session has been established, and then you can compare it with the code on your other device."
        );
        assert_eq!(
            encryption_prose(Locale::En, false, "Sara", true),
            "To verify that messages with Sara are end-to-end encrypted, scan or upload this code on their device. You can also compare the numbers above directly."
        );
        assert_eq!(
            encryption_prose(Locale::Id, false, "Sara", false),
            "Pesan dengan Sara terenkripsi end-to-end. Kode keamanan untuk chat ini belum tersedia di perangkat ini: kode akan muncul di sini setelah sesi end-to-end dengan kontak ini dibuat, lalu Anda dapat membandingkannya dengan kode di perangkat mereka."
        );
        assert_eq!(
            encryption_prose(Locale::Id, true, "Sara", true),
            "Untuk memverifikasi bahwa pesan ke diri Anda sendiri terenkripsi secara end-to-end, pindai atau unggah kode ini di perangkat lain Anda. Anda juga dapat membandingkan angka di atas secara langsung."
        );
    }

    /// The Encryption row carries the lock and the
    /// subtitle its panel names, verify on the contact
    /// panel and more info on the group panel, the Chat
    /// lock row and its page switch carry the shield,
    /// and the page explanation says what the lock does
    /// in both locales, the egui rows and page whole.
    #[test]
    fn lock_and_encryption_rows_carry_the_egui_marks() {
        assert_eq!(
            encryption_subtitle(Locale::En, ChatKind::Direct),
            "Messages are end-to-end encrypted. Click to verify."
        );
        assert_eq!(
            encryption_subtitle(Locale::Id, ChatKind::Direct),
            "Pesan terenkripsi secara end-to-end. Klik untuk memverifikasi."
        );
        assert_eq!(
            encryption_subtitle(Locale::En, ChatKind::Group),
            "Messages are end-to-end encrypted. Click for more info."
        );
        assert_eq!(
            encryption_subtitle(Locale::Id, ChatKind::Group),
            "Pesan terenkripsi end-to-end. Klik untuk info selengkapnya."
        );
        assert_eq!(
            chat_lock_explanation(Locale::En),
            "When chat lock is on, this chat asks for your chat lock code before it opens."
        );
        assert_eq!(
            chat_lock_explanation(Locale::Id),
            "Saat kunci chat aktif, chat ini akan meminta kode kunci chat Anda sebelum dibuka."
        );
        // The virtual group root carries the same marks
        // past the virtualization line.
        let model = crate::model::DemoModel::demo();
        let chat = model.chat(ChatId(2)).expect("demo group");
        let props = InfoDockProps::new(Theme::dark(), chat);
        let items = root_items(&props);
        let row = |id: &'static str| {
            items
                .iter()
                .find_map(|item| match item {
                    RootItem::Row(spec) if spec.id == id => Some(spec),
                    _ => None,
                })
                .expect("settings row")
        };
        assert_eq!(row("info-chat-lock").icon, Icon::Shield);
        let encryption = row("info-encryption");
        assert_eq!(encryption.icon, Icon::Lock);
        assert_eq!(
            encryption.subtitle.as_deref(),
            Some("Messages are end-to-end encrypted. Click for more info.")
        );
    }

    /// The Add member row paints the egui anatomy, not
    /// the generic nav row: the group-add glyph on the
    /// filled accent disc with the accent label and no
    /// chevron, in the painted body and past the
    /// virtualization line alike. The disc overhangs
    /// its seat by the same measure on both sides, so
    /// the label line stands where every row puts it.
    #[test]
    fn member_stops_register_ahead_of_trailing_controls() {
        let member = MemberOwned {
            index: 7,
            name: "Sofia".to_owned(),
            subtitle: String::new(),
            admin: false,
            is_self: false,
            photo: crate::avatar::AvatarPhotoBytes::Absent,
            avatar_seed: crate::avatar::seed_for("Sofia"),
        };
        let (ring, stops) = collect_focus_stops(Some("info-member-remove-7"), || {
            let row = register_member_row_stop(Locale::En, &member);
            register_member_control_stops(Locale::En, true, &member);
            row
        });
        assert!(!ring, "the ring stands on the remove disc");
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["info-member-7", "info-member-admin-7", "info-member-remove-7"]);
        assert_eq!(&*stops[0].label, "Sofia");
        assert_eq!(stops[0].action, InfoAction::OpenMember(7));
        assert_eq!(stops[1].action, InfoAction::ToggleMemberAdmin(7));
        assert_eq!(stops[2].action, InfoAction::RemoveMember(7));
        // No own admin, or the self row: the trailing
        // controls paint nothing and register nothing.
        let (_, stops) = collect_focus_stops(None, || {
            register_member_control_stops(Locale::En, false, &member);
            let mut own = member.clone();
            own.is_self = true;
            register_member_control_stops(Locale::En, true, &own);
        });
        assert!(stops.is_empty());
        assert!(!register_member_row_stop(Locale::En, &member), "no collection");
    }

    #[test]
    fn root_harvest_cache_replays_until_the_key_moves() {
        // The standing root replays its harvested
        // stops frame after frame, paint-only moves
        // included; swapping a no-stop item in for
        // the identity, arming or muting the editor
        // Save, a moved member name, gate or locale
        // each rebuild once, and a replay into a
        // collection that already holds a row id
        // keeps the first stop, the direct harvest's
        // rule.
        let builds = std::cell::Cell::new(0usize);
        let model = crate::model::DemoModel::demo();
        let chat = model.chat(ChatId(2)).expect("demo group").clone();
        let mut chrome = RootChrome {
            chat,
            own_profile_name: String::new(),
            has_group: true,
            own_admin: true,
            member_search_open: false,
            member_search: String::new(),
            member_search_label: "Search members".to_owned(),
            member_label_draft: String::new(),
            own_label: None,
            member_label_pending: false,
            focused_field: None,
        };
        let mut media = RowSpec::nav(
            "info-media",
            Icon::Image,
            "Media, links and docs",
            InfoSubpage::Media(MediaTab::Media),
        );
        media.trailing = Trailing::ValueChevron("12".to_owned());
        let mut items = vec![
            RootItem::IdentityHead,
            RootItem::IdentityCircles,
            RootItem::Row(media),
            RootItem::MembersHeader("Members".to_owned()),
            RootItem::MemberSearch,
            RootItem::Member(MemberOwned {
                index: 7,
                name: "Sofia".to_owned(),
                subtitle: String::new(),
                admin: false,
                is_self: false,
                photo: crate::avatar::AvatarPhotoBytes::Absent,
                avatar_seed: crate::avatar::seed_for("Sofia"),
            }),
            RootItem::SeeAll(12, "See all (12 more)".to_owned()),
            RootItem::MemberLabelEditor,
            RootItem::Separator,
        ];
        let harvest = |chrome: &RootChrome, items: &[RootItem], locale: Locale| {
            collect_focus_stops(None, || {
                harvest_root_stops(
                    |key| root_harvest_matches(key, locale, chrome, items),
                    || root_harvest_key(locale, chrome, items),
                    items.len(),
                    |index| {
                        builds.set(builds.get() + 1);
                        let _ = register_root_item_stops(locale, chrome, &items[index]);
                    },
                )
            })
            .0
        };
        let first = harvest(&chrome, &items, Locale::En);
        assert_eq!(builds.get(), 9, "one build per root item on a miss");
        // The circles tag the circles item, not the
        // identity head above it, so their Tab
        // landing reveals the row alone.
        assert!(first[..3].iter().all(|(_, item)| *item == 1));
        assert_eq!(first[3].1, 2);
        let ids: Vec<&str> = first.iter().map(|(stop, _)| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "info-action-audio",
                "info-action-video",
                "info-action-search",
                "info-media",
                "info-member-search-toggle-0",
                "info-member-search",
                "info-member-7",
                "info-member-admin-7",
                "info-member-remove-7",
                "info-members-see-all",
                "info-member-label",
            ]
        );
        assert_eq!(harvest(&chrome, &items, Locale::En), first);
        assert_eq!(builds.get(), 9);
        // Paint-only legs move no stop: a separator
        // swapping for a section label, the row
        // subtitle and trailing value, the header
        // count wording and the See all count behind
        // its standing label all replay.
        items[8] = RootItem::Label("Description".to_owned());
        if let RootItem::Row(spec) = &mut items[2] {
            spec.subtitle = Some("Photos and videos".to_owned());
            spec.trailing = Trailing::ValueChevron("13".to_owned());
        }
        items[3] = RootItem::MembersHeader("Members (9)".to_owned());
        items[6] = RootItem::SeeAll(13, "See all (12 more)".to_owned());
        assert_eq!(harvest(&chrome, &items, Locale::En), first);
        assert_eq!(builds.get(), 9);
        // The identity circles stand as their own
        // shape beside the no-stop head: swapping a
        // no-stop label in for them misses
        // and the circles leave, and swapping it
        // back rebuilds to the standing stops.
        items[1] = RootItem::Label("Description".to_owned());
        let swapped = harvest(&chrome, &items, Locale::En);
        assert_eq!(builds.get(), 18);
        assert_eq!(swapped.len(), first.len() - 3, "the circles leave");
        assert_eq!(&*swapped[0].0.id, "info-media");
        items[1] = RootItem::IdentityCircles;
        assert_eq!(harvest(&chrome, &items, Locale::En), first);
        assert_eq!(builds.get(), 27);
        // The editor leg is whether its Save stands
        // armed, from the draft, own label and
        // pending flag: a changed draft arms it and
        // rebuilds with the Save stop, a save in
        // flight mutes it and rebuilds without, and
        // clearing the draft behind the muted gate
        // leaves the leg standing, so it replays.
        chrome.member_label_draft = "Captain".to_owned();
        let armed = harvest(&chrome, &items, Locale::En);
        assert_eq!(builds.get(), 36);
        assert_eq!(armed.len(), first.len() + 1, "the Save stop stands");
        assert_eq!(&*armed[armed.len() - 1].0.id, "info-member-label-save");
        chrome.member_label_pending = true;
        assert_eq!(harvest(&chrome, &items, Locale::En), first);
        assert_eq!(builds.get(), 45);
        chrome.member_label_draft = String::new();
        chrome.member_label_pending = false;
        assert_eq!(harvest(&chrome, &items, Locale::En), first);
        assert_eq!(builds.get(), 45);
        if let RootItem::Member(member) = &mut items[5] {
            member.name = "Sofie".to_owned();
        }
        let moved = harvest(&chrome, &items, Locale::En);
        assert_eq!(builds.get(), 54);
        assert_ne!(moved[6].0.label, first[6].0.label);
        let (_, deduped) = collect_focus_stops(None, || {
            let _ = register_focus_stop("info-media", "Chrome first", InfoAction::Close);
            harvest_root_stops(
                |key| root_harvest_matches(key, Locale::En, &chrome, &items),
                || root_harvest_key(Locale::En, &chrome, &items),
                items.len(),
                |_| builds.set(builds.get() + 1),
            );
        });
        assert_eq!(builds.get(), 54);
        assert_eq!(deduped.len(), moved.len());
        assert_eq!(&*deduped[0].label, "Chrome first");
        chrome.own_admin = false;
        let gated = harvest(&chrome, &items, Locale::En);
        assert_eq!(builds.get(), 63);
        assert_eq!(gated.len(), moved.len() - 2, "the trailing controls leave");
        chrome.has_group = false;
        let ungated = harvest(&chrome, &items, Locale::En);
        assert_eq!(builds.get(), 72);
        assert_eq!(ungated.len(), gated.len() - 1, "the search toggle leaves");
        let _ = harvest(&chrome, &items, Locale::Id);
        assert_eq!(builds.get(), 81);
        // The key answers its own legs whole: the row
        // action, the member subtitle and the search
        // label each miss at the standing shape.
        let key = root_harvest_key(Locale::En, &chrome, &items);
        assert!(root_harvest_matches(&key, Locale::En, &chrome, &items));
        if let RootItem::Row(spec) = &mut items[2] {
            spec.action = InfoAction::OpenSubpage(InfoSubpage::Starred);
        }
        assert!(!root_harvest_matches(&key, Locale::En, &chrome, &items));
        if let RootItem::Row(spec) = &mut items[2] {
            spec.action = InfoAction::OpenSubpage(InfoSubpage::Media(MediaTab::Media));
        }
        if let RootItem::Member(member) = &mut items[5] {
            member.subtitle = "Captain".to_owned();
        }
        assert!(!root_harvest_matches(&key, Locale::En, &chrome, &items));
        if let RootItem::Member(member) = &mut items[5] {
            member.subtitle = String::new();
        }
        chrome.member_search_label = "Search member".to_owned();
        assert!(!root_harvest_matches(&key, Locale::En, &chrome, &items));
        chrome.member_search_label = "Search members".to_owned();
        assert!(root_harvest_matches(&key, Locale::En, &chrome, &items));
        chrome.member_label_draft = "Captain".to_owned();
        assert!(!root_harvest_matches(&key, Locale::En, &chrome, &items));
    }

    #[test]
    fn drawer_chrome_stops_register_in_painted_order() {
        let media = RowSpec::nav(
            "info-media",
            Icon::Image,
            "Media, links and docs",
            InfoSubpage::Media(MediaTab::Media),
        );
        let add = RowSpec::accent_nav(
            "info-add-member",
            Icon::GroupAdd,
            "Add member",
            InfoSubpage::AddParticipants,
        );
        let mut sibling = RowSpec::action(
            "info-community-sibling",
            Icon::Group,
            "Sibling",
            InfoAction::ToggleFavorite,
        );
        sibling.id_index = Some(9);
        let own = MemberOwned {
            index: 3,
            name: "You".to_owned(),
            subtitle: String::new(),
            admin: false,
            is_self: true,
            photo: crate::avatar::AvatarPhotoBytes::Absent,
            avatar_seed: 0,
        };
        let (rings, stops) = collect_focus_stops(Some("info-member-tag-3"), || {
            [
                register_header_stop("Close", InfoAction::Close),
                register_row_stop(&media),
                register_member_search_toggle_stop("Search members"),
                register_member_search_field_stop("Search members"),
                register_row_stop(&add),
                register_member_row_stop(Locale::En, &own),
                register_member_tag_stop("Add member tag", &own),
                register_see_all_stop("See all (12 more)"),
                register_row_stop(&sibling),
            ]
        });
        assert_eq!(
            rings,
            [false, false, false, false, false, false, true, false, false]
        );
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "info-dock-header-control",
                "info-media",
                "info-member-search-toggle-0",
                "info-member-search",
                "info-add-member",
                "info-member-3",
                "info-member-tag-3",
                "info-members-see-all",
                "info-community-sibling-9",
            ]
        );
        assert_eq!(stops[0].action, InfoAction::Close);
        assert_eq!(
            stops[1].action,
            InfoAction::OpenSubpage(InfoSubpage::Media(MediaTab::Media))
        );
        assert_eq!(stops[2].action, InfoAction::ToggleMemberSearch);
        assert_eq!(
            stops[3].action,
            InfoAction::FocusGroupField(GroupField::MemberSearch)
        );
        assert_eq!(
            stops[4].action,
            InfoAction::OpenSubpage(InfoSubpage::AddParticipants)
        );
        assert_eq!(stops[6].action, InfoAction::OpenMemberLabelEditor);
        assert_eq!(stops[7].action, InfoAction::SeeAllMembers);
        assert!(stops[7].label.contains("12"), "{}", stops[7].label);
        // The tag chip stands only on the self row
        // with no label set.
        let (_, stops) = collect_focus_stops(None, || {
            let mut labelled = own.clone();
            labelled.subtitle = "Captain".to_owned();
            assert!(!register_member_tag_stop("Add member tag", &labelled));
            let mut other = own.clone();
            other.is_self = false;
            assert!(!register_member_tag_stop("Add member tag", &other));
        });
        assert!(stops.is_empty());
        assert!(!register_header_stop("Close", InfoAction::Close), "no collection");
    }

    /// The identity circles, business circles and
    /// common-group rows register in painted
    /// order: the identity harvest names the
    /// three circles the paint builds from the
    /// one derivation, a business circle carries
    /// its element id, label and tap whole, and a
    /// common-group row names the chat it opens
    /// under its caption, name and member line.
    #[test]
    fn drawer_circle_and_common_group_stops_register() {
        let (ring, stops) = collect_focus_stops(Some("info-action-video"), || {
            let identity = register_identity_circle_stops(Locale::En);
            let add = register_circle_stop(
                "info-business-add",
                "Add",
                InfoAction::AddBusinessContact,
            );
            let share = register_circle_stop(
                "info-business-share",
                "Share profile",
                InfoAction::ShareBusinessProfile,
            );
            let group = register_common_group_stop(
                ChatId(9),
                "Computer Science 26, Study group, Emma, Liam",
            );
            [identity, add, share, group]
        });
        assert_eq!(ring, [true, false, false, false]);
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "info-action-audio",
                "info-action-video",
                "info-action-search",
                "info-business-add",
                "info-business-share",
                "info-common-group-9",
            ]
        );
        let labels: Vec<&str> = stops.iter().map(|stop| &*stop.label).collect();
        assert_eq!(
            labels,
            [
                "Audio",
                "Video",
                "Search",
                "Add",
                "Share profile",
                "Computer Science 26, Study group, Emma, Liam",
            ]
        );
        assert_eq!(stops[0].action, InfoAction::AudioCall);
        assert_eq!(stops[1].action, InfoAction::VideoCall);
        assert_eq!(stops[2].action, InfoAction::SearchInChat);
        assert_eq!(stops[3].action, InfoAction::AddBusinessContact);
        assert_eq!(stops[4].action, InfoAction::ShareBusinessProfile);
        assert_eq!(stops[5].action, InfoAction::OpenCommonGroup(ChatId(9)));
        // The common-group label derivation joins
        // the painted lines and drops the absent
        // ones, never a bare separator.
        let model = crate::model::DemoModel::demo();
        let chat = model.chat(ChatId(2)).expect("demo group chat");
        let full = CommonGroup {
            chat,
            caption: Some("Computer Science 26"),
            members_line: "Emma, Liam",
        };
        assert_eq!(
            common_group_label(&full),
            format!("Computer Science 26, {}, Emma, Liam", chat.name)
        );
        let bare = CommonGroup { chat, caption: None, members_line: "" };
        assert_eq!(common_group_label(&bare), chat.name);
        assert!(!register_identity_circle_stops(Locale::En), "no collection");
    }

    /// The drawer sub-page controls register in
    /// painted order past the header and entry
    /// rows: gallery tabs ahead of their tiles
    /// and rows, starred entries, the
    /// disappearing links around its radios, and
    /// the group fields, buttons and radios with
    /// the invite, request and add-participant
    /// controls, each under its element id's flat
    /// spelling with its accessible label and tap
    /// action whole. The member label editor
    /// registers its field and, only while armed,
    /// its Save.
    #[test]
    fn drawer_subpage_stops_register_in_painted_order() {
        let (rings, stops) = collect_focus_stops(Some("info-group-announce-1"), || {
            [
                register_gallery_tab_stop(MediaTab::Media, Locale::En),
                register_gallery_tab_stop(MediaTab::Docs, Locale::En),
                register_gallery_tab_stop(MediaTab::Links, Locale::En),
                register_gallery_item_stop(MediaTab::Media, 4, "Photo, 09:41"),
                register_gallery_item_stop(MediaTab::Links, 2, "Example, https://example.com"),
                register_gallery_item_stop(MediaTab::Docs, 1, "notes.pdf, 12 KB"),
                register_starred_stop(3, &starred_label("Emma", "12 Dec", "See you there")),
                register_link_stop(
                    "info-disappearing-learn-more",
                    "Learn more",
                    InfoAction::OpenDisappearingHelp,
                ),
                register_disappearing_option_stop(0, Disappearing::Off, Locale::En),
                register_disappearing_option_stop(1, Disappearing::Hours24, Locale::En),
                register_link_stop(
                    "info-disappearing-default-timer",
                    "default message timer",
                    InfoAction::OpenDefaultTimerSettings,
                ),
                register_group_field_stop(
                    "info-group-subject",
                    "Group name",
                    GroupField::Subject,
                ),
                register_group_button_stop(
                    "info-group-save",
                    "Save group info",
                    InfoAction::SaveGroupInfo,
                ),
                register_permission_radio_stop(
                    "info-group-announce",
                    0,
                    "Who can send messages",
                    "Everyone",
                    InfoAction::SetAnnounce(false),
                ),
                register_permission_radio_stop(
                    "info-group-announce",
                    1,
                    "Who can send messages",
                    "Only admins",
                    InfoAction::SetAnnounce(true),
                ),
                register_group_button_stop(
                    "info-group-copy-link",
                    "Copy link",
                    InfoAction::CopyInviteLink,
                ),
                register_request_stop(2, true, &named_label("Approve", "Emma")),
                register_request_stop(2, false, &named_label("Reject", "Emma")),
                register_add_candidate_stop(5, &named_label("Add participant", "Liam")),
                register_member_label_editor_stops(Locale::En, "Captain", None, false),
            ]
        });
        assert_eq!(
            rings,
            [
                false, false, false, false, false, false, false, false, false, false, false,
                false, false, false, true, false, false, false, false, false,
            ]
        );
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(
            ids,
            [
                "info-tab-media",
                "info-tab-docs",
                "info-tab-links",
                "info-gallery-tile-4",
                "info-gallery-link-row-2",
                "info-gallery-row-1",
                "info-starred-entry-3",
                "info-disappearing-learn-more",
                "info-disappearing-option-0",
                "info-disappearing-option-1",
                "info-disappearing-default-timer",
                "info-group-subject",
                "info-group-save",
                "info-group-announce-0",
                "info-group-announce-1",
                "info-group-copy-link",
                "info-request-approve-2",
                "info-request-reject-2",
                "info-add-candidate-5",
                "info-member-label",
                "info-member-label-save",
            ]
        );
        assert_eq!(&*stops[0].label, "Media");
        assert_eq!(
            stops[0].action,
            InfoAction::OpenSubpage(InfoSubpage::Media(MediaTab::Media))
        );
        assert_eq!(stops[3].action, InfoAction::OpenGalleryItem(4));
        assert_eq!(&*stops[6].label, "Emma  \u{b7}  12 Dec: See you there");
        assert_eq!(stops[6].action, InfoAction::OpenStarred(3));
        assert_eq!(&*stops[8].label, "Off");
        assert_eq!(stops[8].action, InfoAction::SetDisappearing(Disappearing::Off));
        assert_eq!(&*stops[9].label, "24 hours");
        assert_eq!(
            stops[11].action,
            InfoAction::FocusGroupField(GroupField::Subject)
        );
        assert_eq!(&*stops[13].label, "Who can send messages: Everyone");
        assert_eq!(stops[14].action, InfoAction::SetAnnounce(true));
        assert_eq!(&*stops[16].label, "Approve: Emma");
        assert_eq!(stops[16].action, InfoAction::ReviewJoinRequest(2, true));
        assert_eq!(stops[17].action, InfoAction::ReviewJoinRequest(2, false));
        assert_eq!(&*stops[18].label, "Add participant: Liam");
        assert_eq!(stops[18].action, InfoAction::AddParticipant(5));
        assert_eq!(&*stops[19].label, "Your label in this group");
        assert_eq!(
            stops[19].action,
            InfoAction::FocusGroupField(GroupField::MemberLabel)
        );
        assert_eq!(&*stops[20].label, "Save");
        assert_eq!(stops[20].action, InfoAction::SaveMemberLabel);
        // A muted Save paints no tap and registers
        // no stop: an unchanged draft, or a save
        // already in flight, leaves the field alone.
        for (draft, own, pending) in
            [("", None, false), ("Captain", Some("Captain"), false), ("Captain", None, true)]
        {
            let (_, stops) = collect_focus_stops(None, || {
                register_member_label_editor_stops(Locale::En, draft, own, pending)
            });
            let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
            assert_eq!(ids, ["info-member-label"], "{draft:?} {own:?} {pending}");
        }
        assert!(
            !register_gallery_tab_stop(MediaTab::Media, Locale::En),
            "no collection"
        );
    }

    #[test]
    fn add_member_row_carries_the_accent_disc() {
        assert_eq!(ADD_MEMBER_DISC, 30.0, "the egui circle of radius 15");
        assert_eq!((ADD_MEMBER_DISC - ROW_ICON_SEAT) / 2.0, 4.0, "overhang a side");
        let model = crate::model::DemoModel::demo();
        let chat = model.chat(ChatId(2)).expect("demo group");
        let mut props = InfoDockProps::new(Theme::dark(), chat);
        props.group = Some(GroupDock {
            own_admin: false,
            members_loaded: true,
            member_count: 0,
            invite_link: None,
            permissions: GroupPermissions::default(),
            subject: "",
            description_draft: "",
            focused_field: None,
            add_candidates: &[],
            has_photo: false,
            member_search_open: false,
            member_search: "",
            see_all_more: None,
            share_history: false,
            history_retry: false,
            member_label_draft: "",
            own_label: None,
            member_label_open: false,
            member_label_pending: false,
            join_requests: None,
            reported: None,
            reported_error: None,
        });
        let row = root_items(&props)
            .into_iter()
            .find_map(|item| match item {
                RootItem::Row(spec) if spec.id == "info-add-member" => Some(spec),
                _ => None,
            })
            .expect("add member row");
        assert_eq!(row.icon, Icon::GroupAdd);
        assert!(row.accent, "the disc and accent label stand");
        assert!(matches!(row.trailing, Trailing::None), "no chevron");
        assert_eq!(row.label, "Add member");
        assert_eq!(row.action, InfoAction::OpenSubpage(InfoSubpage::AddParticipants));
        assert!(!row.danger);
    }

    /// The members empty state stands only for a list
    /// known empty: loaded, counted at zero, and no
    /// search standing. Before the caller loads the
    /// list, under a search that filtered every row
    /// out, and with no group record at all, the root
    /// paints no empty claim, the egui section.
    #[test]
    fn members_empty_state_stands_for_a_known_empty_list_alone() {
        let model = crate::model::DemoModel::demo();
        let chat = model.chat(ChatId(2)).expect("demo group");
        let mut props = InfoDockProps::new(Theme::dark(), chat);
        let empty_stands = |props: &InfoDockProps<'_>| {
            root_items(props).iter().any(|item| matches!(item, RootItem::EmptyMembers))
        };
        assert!(!empty_stands(&props), "no group record paints no claim");
        props.group = Some(GroupDock {
            own_admin: false,
            members_loaded: false,
            member_count: 0,
            invite_link: None,
            permissions: GroupPermissions::default(),
            subject: "",
            description_draft: "",
            focused_field: None,
            add_candidates: &[],
            has_photo: false,
            member_search_open: false,
            member_search: "",
            see_all_more: None,
            share_history: false,
            history_retry: false,
            member_label_draft: "",
            own_label: None,
            member_label_open: false,
            member_label_pending: false,
            join_requests: None,
            reported: None,
            reported_error: None,
        });
        assert!(!empty_stands(&props), "an unloaded list paints no claim");
        let group = props.group.as_mut().expect("group record");
        group.members_loaded = true;
        assert!(empty_stands(&props), "a loaded empty list stands the state");
        let group = props.group.as_mut().expect("group record");
        group.member_search = "sara";
        assert!(!empty_stands(&props), "a fruitless search paints no claim");
        let group = props.group.as_mut().expect("group record");
        group.member_search = "  ";
        group.member_count = 3;
        assert!(!empty_stands(&props), "a counted list paints no claim");
    }

    /// The member row's admin pill paints the egui
    /// anatomy, not a tinted chip: the filled accent
    /// pill at its 18 pt height, fully rounded, the
    /// micro text step, and the egui wording in both
    /// locales, which the row's accessible name repeats
    /// whole. The painted body and the virtual root
    /// share the one member row, so the pill stands the
    /// same past the virtualization line.
    #[test]
    fn admin_pill_carries_the_egui_anatomy() {
        assert_eq!(ADMIN_PILL_H, 18.0, "the egui pill height");
        assert_eq!(ADMIN_PILL_H / 2.0, 9.0, "fully rounded, the egui chip radius");
        assert_eq!(ADMIN_PILL_TEXT, 10.0, "the egui micro text step");
        assert_eq!(admin_pill_label(Locale::En), "Group admin");
        assert_eq!(admin_pill_label(Locale::Id), "Admin grup");
        let node = member_a11y(Locale::En, "Sara", "", true);
        assert_eq!(node.label.as_deref(), Some("Sara, Group admin"));
        let plain = member_a11y(Locale::En, "Sara", "", false);
        assert_eq!(plain.label.as_deref(), Some("Sara"), "no pill, no badge word");
    }

    #[test]
    fn member_label_rides_beside_the_name() {
        // The member's self-chosen label stands beside
        // the name in the accent at the caption step,
        // the egui row, never as a secondary line
        // under the name. The seats carry the
        // communities member row budget whole, not
        // just the paint: the name flexes into the
        // free width and truncates, the label holds
        // its own width capped at 140 and truncates,
        // the two split by the s2 gap, so a long
        // label truncates before the admin pill
        // instead of driving the name out.
        let source = include_str!(concat!("info_dock", ".rs"));
        let row = source
            .split("fn member_row_weak<")
            .nth(1)
            .and_then(|rest| rest.split("fn gallery_photo_bytes").next())
            .expect("the member row stands in this file");
        let compact: String = row.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            compact.contains(
                ".flex_1().min_w(px(0.0)).flex().items_center()\
                 .gap(px(theme.spacing.s2))"
            ),
            "the name line stands in the s2 gap seat"
        );
        let name_at = compact
            .find(
                ".flex_1().min_w(px(0.0)).overflow_hidden().truncate()\
                 .whitespace_nowrap().text_size(px(theme.type_scale.body))\
                 .child(member.name.to_string())",
            )
            .expect("the name seat flexes, floors at zero, and truncates whole");
        let label_at = compact
            .find(
                ".flex_none().max_w(px(140.0)).overflow_hidden().truncate()\
                 .whitespace_nowrap().text_size(px(theme.type_scale.caption))\
                 .text_color(theme.colors.accent.gpui())\
                 .child(member.subtitle.to_string())",
            )
            .expect("the label seat holds its capped width and truncates whole");
        assert!(name_at < label_at, "the label rides after the name, beside it");
        assert_eq!(
            compact.matches(".max_w(px(140.0))").count(),
            1,
            "the 140 cap stands on the label seat alone"
        );
        assert!(
            !compact.contains(
                ".min_w(px(0.0)).overflow_hidden().truncate()\
                 .whitespace_nowrap().text_size(px(theme.type_scale.caption))"
            ),
            "the label never takes the shrinkable uncapped seat"
        );
        assert!(
            !compact.contains("text_secondary.gpui()).text_size(px(theme.type_scale.body2))"),
            "no secondary body2 line stands under the member name"
        );
    }

    /// The community standing resolves from the model
    /// the backend holds: the demo group in Outdoor Club
    /// names it with no sibling beside it, a sibling
    /// and the announcement group stand in roster order
    /// with this chat never among them, and a direct
    /// chat, an unknown group and a blank name resolve
    /// to nothing.
    #[test]
    fn community_standing_reads_the_model_groups() {
        let model = crate::model::DemoModel::demo();
        let (name, siblings) = community_standing(model.communities(), model.chats(), ChatId(2))
            .expect("demo standing");
        assert_eq!(name, "Outdoor Club");
        assert!(siblings.is_empty(), "the only joined group has no sibling");
        // A synthetic roster: this group, the announcement
        // group and two more joined groups stand in roster
        // order whatever order the community lists them
        // in, and this chat never stands among its own
        // siblings.
        let base = model.chat(ChatId(2)).expect("demo group").clone();
        let group = |id: u32| {
            let mut chat = base.clone();
            chat.id = ChatId(id);
            chat
        };
        let mut direct = base.clone();
        direct.id = ChatId(904);
        direct.kind = ChatKind::Direct;
        let chats = vec![group(2), group(901), group(902), group(903), direct];
        let mut communities = model.communities().to_vec();
        communities[0].groups = vec![ChatId(903), ChatId(2), ChatId(902)];
        communities[0].announcement_chat = Some(ChatId(901));
        let (_, siblings) =
            community_standing(&communities, &chats, ChatId(2)).expect("standing with siblings");
        assert_eq!(siblings, vec![ChatId(901), ChatId(902), ChatId(903)]);
        // The announcement group itself stands in the
        // same community, its siblings the joined ones.
        let (_, siblings) =
            community_standing(&communities, &chats, ChatId(901)).expect("announcement standing");
        assert_eq!(siblings, vec![ChatId(2), ChatId(902), ChatId(903)]);
        assert_eq!(community_standing(&communities, &chats, ChatId(904)), None);
        assert_eq!(community_standing(&communities, &chats, ChatId(999_999)), None);
        communities[0].name = "  ".to_owned();
        assert_eq!(community_standing(&communities, &chats, ChatId(2)), None, "blank names none");
    }

    /// The community section keeps the egui place past
    /// the virtualization line: after the exit row and
    /// before the management rows, the word, the line
    /// naming the community, then the sibling rows; a
    /// group with no standing paints none of it.
    #[test]
    fn community_section_stands_after_exit_in_the_virtual_root() {
        let model = crate::model::DemoModel::demo();
        let chat = model.chat(ChatId(2)).expect("demo group");
        let sibling = model
            .chats()
            .iter()
            .find(|standing| standing.is_group() && standing.id != chat.id)
            .expect("another demo group");
        let siblings = [sibling];
        let mut props = InfoDockProps::new(Theme::dark(), chat);
        props.community =
            Some(CommunitySection { name: "Outdoor Club", siblings: &siblings });
        let labels: Vec<String> = root_items(&props)
            .iter()
            .filter_map(|item| match item {
                RootItem::Label(label) | RootItem::Prose(label) => Some(label.clone()),
                RootItem::Row(spec) => Some(spec.label.clone()),
                _ => None,
            })
            .collect();
        let at = |label: &str| labels.iter().position(|standing| standing == label);
        let exit = at("Exit group").expect("exit row");
        let word = at("Community").expect("community word");
        let line = at("Community \u{b7} Outdoor Club").expect("community line");
        let row = at(&sibling.name).expect("sibling row");
        assert!(exit < word && word < line && line < row, "{labels:?}");
        props.community = None;
        assert!(
            root_items(&props).iter().all(|item| !matches!(
                item,
                RootItem::Label(label) if label == "Community"
            )),
            "no standing paints no section"
        );
    }

    #[test]
    fn root_title_follows_kind_and_subpages_drill_home() {
        assert_eq!(InfoSubpage::Root.title(ChatKind::Direct, Locale::En), "Contact info");
        assert_eq!(InfoSubpage::Root.title(ChatKind::Group, Locale::En), "Group info");
        assert_eq!(InfoSubpage::Root.parent(), None);
        assert_eq!(InfoSubpage::GroupSettings.title(ChatKind::Group, Locale::En), "Group settings");
        assert_eq!(InfoSubpage::GroupInvite.title(ChatKind::Group, Locale::En), "Invite link");
        assert_eq!(
            InfoSubpage::AddParticipants.title(ChatKind::Group, Locale::En),
            "Add participant"
        );
        assert_eq!(
            InfoSubpage::GroupRequests.title(ChatKind::Group, Locale::En),
            "Member requests"
        );
        assert_eq!(
            InfoSubpage::GroupReported.title(ChatKind::Group, Locale::En),
            "Reported messages"
        );
        for page in [
            InfoSubpage::Media(MediaTab::Links),
            InfoSubpage::Starred,
            InfoSubpage::Notifications,
            InfoSubpage::Disappearing,
            InfoSubpage::Encryption,
            InfoSubpage::ChatLock,
            InfoSubpage::GroupSettings,
            InfoSubpage::GroupInvite,
            InfoSubpage::AddParticipants,
            InfoSubpage::GroupRequests,
            InfoSubpage::GroupReported,
        ] {
            assert_eq!(page.parent(), Some(InfoSubpage::Root));
        }
    }

    #[test]
    fn danger_tail_is_delete_for_contacts_and_exit_for_groups() {
        assert_eq!(trailing_danger(ChatKind::Direct), InfoAction::DeleteChat);
        assert_eq!(trailing_danger(ChatKind::Group), InfoAction::ExitGroup);
    }

    #[test]
    fn counts_come_from_the_same_messages_as_the_gallery() {
        let model = crate::model::DemoModel::demo();
        let chat = model
            .chats()
            .iter()
            .find(|chat| {
                model.messages_for(chat.id).iter().any(|message| message.kind == MessageKind::Image)
            })
            .expect("demo model carries a photo chat");
        let messages = model.messages_for(chat.id);
        let counts = MediaCounts::from_messages(messages.iter().copied());
        let media = messages
            .iter()
            .filter(|message| matches!(message.kind, MessageKind::Image | MessageKind::Video))
            .count();
        assert_eq!(counts.media, media);
        assert!(counts.total() >= 1, "root count matches the media sub-page");
    }

    #[test]
    fn counts_total_and_tab_views_agree() {
        let counts = MediaCounts { media: 3, links: 2, docs: 1 };
        assert_eq!(counts.total(), 6);
        assert_eq!(counts.of(MediaTab::Media), 3);
        assert_eq!(counts.of(MediaTab::Links), 2);
        assert_eq!(counts.of(MediaTab::Docs), 1);
    }

    #[test]
    fn gallery_tiles_are_fixed_grid_cells() {
        // 408 drawer, 16 insets, 4 gaps: three square cells
        // fill the row exactly, and one cell alone keeps the
        // same measure instead of stretching full width.
        let tile = gallery_tile_size(Theme::dark());
        assert!((tile - 122.666_67).abs() < 0.01);
        assert!((3.0 * tile + 2.0 * 4.0 + 2.0 * 16.0 - WIDTH).abs() < 0.01);
        assert_eq!(tile, gallery_tile_size(Theme::light()));
    }

    #[test]
    fn gallery_tabs_are_the_native_equal_width_strip() {
        // The strip the egui gallery paints: 34 pt tall,
        // the active label in primary ink under a 2 pt
        // accent underline, the rest secondary, and the
        // painted label alone with no count, in the demo
        // locale and the drawer locale alike.
        assert_eq!(GALLERY_TAB_H, 34.0);
        assert_eq!(GALLERY_TAB_UNDERLINE_H, 2.0);
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(gallery_tab_ink(theme, true), theme.colors.text_primary);
            assert_eq!(gallery_tab_ink(theme, false), theme.colors.text_secondary);
        }
        let labels: Vec<&str> =
            MediaTab::ALL.into_iter().map(|tab| tab.label(Locale::En)).collect();
        assert_eq!(labels, ["Media", "Docs", "Links"]);
        for (index, tab) in MediaTab::ALL.into_iter().enumerate() {
            let node = gallery_tab_a11y(tab.label(Locale::En), index == 0, index);
            assert_eq!(node.label.as_deref(), Some(labels[index]));
            assert_eq!(node.selected, Some(index == 0));
            assert_eq!(node.position_in_set, Some(index + 1));
            assert_eq!(node.size_of_set, Some(3));
        }
    }

    #[test]
    fn gallery_tile_marks_name_the_moving_kind_alone() {
        // The disc, duration and GIF badge a tile wears
        // come from its own message: a video states its
        // length, a GIF flags itself instead, a photo
        // and sealed media wear neither mark.
        let model = crate::model::DemoModel::demo();
        let mut message = model.messages_for(crate::model::ChatId(1))[0].clone();
        message.kind = MessageKind::Video;
        message.video_secs = 65;
        message.gif_playback = false;
        message.view_once = false;
        assert_eq!(gallery_tile_marks(&message), (Some(65), false));
        assert_eq!(crate::model::voice_duration_label(65), "1:05");
        message.gif_playback = true;
        assert_eq!(gallery_tile_marks(&message), (None, true));
        message.view_once = true;
        assert_eq!(gallery_tile_marks(&message), (None, false), "sealed media leaks no mark");
        message.kind = MessageKind::Image;
        message.view_once = false;
        message.gif_playback = false;
        assert_eq!(gallery_tile_marks(&message), (None, false));
        // The egui cell measures the marks stand on.
        assert_eq!(GALLERY_VIDEO_DISC, 30.0);
        assert_eq!(GALLERY_DURATION_TEXT, 10.0);
        assert_eq!(GALLERY_ROW_H, 52.0);
    }

    #[test]
    fn gallery_tile_label_names_kind_and_clock() {
        // A titled tile announces its title over its
        // clock, the egui cell label; an untitled tile
        // falls back to its kind word, so a video or
        // GIF tile never announces as a photo.
        let item = |title, subtitle, video_secs, gif| GalleryItem {
            title,
            subtitle,
            view_once: false,
            video_secs,
            gif,
            carousel: false,
        };
        assert_eq!(
            gallery_tile_label(&item("Photo", "12:30", None, false), Locale::En),
            "Photo, 12:30"
        );
        assert_eq!(gallery_tile_label(&item("", "", None, false), Locale::En), "Photo");
        assert_eq!(
            gallery_tile_label(&item("", "12:30", Some(65), false), Locale::En),
            "Video, 12:30"
        );
        assert_eq!(gallery_tile_label(&item("", "", None, true), Locale::En), "GIF");
        assert_eq!(gallery_tile_label(&item("", "", Some(0), false), Locale::Id), "Video");
        // The docs row node names the file over its meta.
        let node = gallery_doc_a11y("report.pdf", "1.2 MB, Today, 12:30");
        assert_eq!(node.role, Some(gpui::Role::Button));
        assert_eq!(node.label.as_deref(), Some("report.pdf, 1.2 MB, Today, 12:30"));
        assert_eq!(gallery_doc_a11y("report.pdf", "").label.as_deref(), Some("report.pdf"));
    }

    #[test]
    fn gallery_photo_bytes_are_index_aligned_and_optional() {
        let png = crate::model::DEMO_PHOTO_PNG;
        let photos: [Option<&[u8]>; 2] = [Some(png), None];
        // Tile 0 paints the resolved bytes; the sniffer
        // claims them, so the tile is pixels, not the mark.
        let resolved = gallery_photo_bytes(&photos, 0).expect("tile 0 resolved");
        assert!(crate::avatar::photo_source(resolved).is_some());
        // An unresolved entry and an index past a short
        // slice both read as the placeholder tile.
        assert!(gallery_photo_bytes(&photos, 1).is_none());
        assert!(gallery_photo_bytes(&photos, 7).is_none());
        assert!(gallery_photo_bytes(&[], 0).is_none());
    }

    #[test]
    fn gallery_slice_and_photos_stay_aligned_with_the_counts() {
        let model = crate::model::DemoModel::demo();
        let messages = model.messages_for(crate::model::ChatId(1));
        let counts = MediaCounts::from_messages(messages.iter().copied());
        for tab in MediaTab::ALL {
            let slice = gallery_messages(&messages, tab);
            assert_eq!(slice.len(), counts.of(tab), "{tab:?} slice matches its count");
            assert_eq!(gallery_photos(&slice).len(), slice.len());
        }
        // The carousel stands among the demo media as
        // core counts it, and its placeholder tile
        // carries no bytes into the grid.
        let slice = gallery_messages(&messages, MediaTab::Media);
        assert_eq!(slice.len(), 2);
        let photos = gallery_photos(&slice);
        assert_eq!(photos.len(), slice.len());
        for (message, photo) in slice.iter().zip(&photos) {
            if message.kind == MessageKind::Carousel {
                assert!(photo.is_none(), "the carousel cell paints no card content");
            } else {
                assert!(photo.is_some(), "the photo tile paints its bytes");
            }
        }
        // View-once never hands bytes to a drawer tile,
        // even with bytes on the message by mistake.
        let mut once = slice[0].clone();
        once.view_once = true;
        once.media_bytes = Some(std::sync::Arc::from(crate::model::DEMO_PHOTO_PNG));
        assert_eq!(gallery_photos(&[&once]), vec![None]);
    }

    #[test]
    fn gallery_membership_follows_the_dock_link_rule() {
        let model = crate::model::DemoModel::demo();
        let base = model.messages_for(crate::model::ChatId(1))[0].clone();
        let case = |kind: MessageKind, body: &str| {
            let mut message = base.clone();
            message.kind = kind;
            message.body = body.to_owned();
            message.display_body = None;
            message.mention_spans = Vec::new();
            message.deleted = false;
            message.view_once = false;
            message.link_preview = None;
            message
        };
        // A web link stands however WhatsApp linkifies it:
        // scheme in any case, www. and bare domains, and a
        // caption URL on a photo, which then stands on the
        // media tab beside the links tab. The www. and
        // bare-domain cases stand wider than core, whose
        // first_url admits only an explicit scheme.
        for body in [
            "see https://example.com/a",
            "see HTTPS://EXAMPLE.COM/A",
            "see www.example.com/a",
            "see example.com/a",
        ] {
            assert!(MediaTab::Links.includes(&case(MessageKind::Text, body)), "{body}");
        }
        let captioned = case(MessageKind::Image, "the guide is at www.example.com/a");
        assert!(MediaTab::Media.includes(&captioned));
        assert!(MediaTab::Links.includes(&captioned));
        // An attached preview is a link even when the body
        // carries no URL of its own.
        let mut previewed = case(MessageKind::Text, "read this");
        previewed.link_preview = Some(crate::model::LinkPreview {
            title: "Guide".to_owned(),
            description: String::new(),
            url: "https://example.com/a".to_owned(),
            thumbnail: None,
        });
        assert!(MediaTab::Links.includes(&previewed));
        // The bare word linkifies nowhere, and an email
        // address and a phone number linkify in the
        // bubble as mailto and tel hrefs, which the
        // http(s) filter keeps off this tab.
        for body in ["the http spec", "mail alex@example.co.id", "call +44 20 7946 0958"] {
            assert!(!MediaTab::Links.includes(&case(MessageKind::Text, body)), "{body}");
        }
        // Deleted content stands on no tab and view-once
        // surfaces no link, while its placeholder tile
        // still stands on the media tab.
        for (kind, tab) in [
            (MessageKind::Image, MediaTab::Media),
            (MessageKind::Document, MediaTab::Docs),
            (MessageKind::Text, MediaTab::Links),
        ] {
            let mut deleted = case(kind, "see www.example.com/a");
            deleted.deleted = true;
            assert!(!tab.includes(&deleted), "{kind:?} deleted stands nowhere");
        }
        let mut once = case(MessageKind::Image, "see www.example.com/a");
        once.view_once = true;
        assert!(MediaTab::Media.includes(&once));
        assert!(!MediaTab::Links.includes(&once));
        // The counts read the same membership, so the
        // entry row total can never promise a row the
        // gallery does not paint.
        let rows = [
            case(MessageKind::Text, "see www.example.com/a"),
            captioned,
            case(MessageKind::Document, ""),
        ];
        let counts = MediaCounts::from_messages(rows.iter());
        assert_eq!((counts.media, counts.links, counts.docs), (1, 2, 1));
        for tab in MediaTab::ALL {
            assert_eq!(
                gallery_messages(&rows.iter().collect::<Vec<_>>(), tab).len(),
                counts.of(tab)
            );
        }
    }

    #[test]
    fn a_carousel_stands_on_the_media_tab_and_locates() {
        let model = crate::model::DemoModel::demo();
        let carousel = model
            .messages_for(crate::model::ChatId(2))
            .into_iter()
            .find(|message| message.kind == MessageKind::Carousel)
            .expect("demo dataset carries a carousel")
            .clone();
        assert!(MediaTab::Media.includes(&carousel));
        let counts = MediaCounts::from_messages([&carousel].into_iter());
        assert_eq!(counts.media, 1);
        let messages: Vec<&Message> = vec![&carousel];
        assert_eq!(
            gallery_tap(&messages, MediaTab::Media, 0),
            Some(GalleryTap::Locate(carousel.id))
        );
        assert!(gallery_photos(&messages)[0].is_none(), "the placeholder tile paints no card content");
    }

    #[test]
    fn gallery_paints_newest_first_and_taps_resolve_by_identity() {
        let model = crate::model::DemoModel::demo();
        let base = model.messages_for(crate::model::ChatId(1))[0].clone();
        let case = |id: u64, kind: MessageKind, body: &str| {
            let mut message = base.clone();
            message.id = MessageId(id);
            message.kind = kind;
            message.body = body.to_owned();
            message.display_body = None;
            message.mention_spans = Vec::new();
            message.deleted = false;
            message.view_once = false;
            message.link_preview = None;
            message
        };
        // Conversation order, oldest first, with a deleted
        // photo between the live ones: the painted slice
        // is newest first without it, and each tap names
        // the message its tile or row painted, on its own
        // tab's path, never a neighbour from another list.
        let mut deleted = case(3, MessageKind::Image, "");
        deleted.deleted = true;
        let rows = [
            case(1, MessageKind::Image, ""),
            case(2, MessageKind::Text, "see https://example.com/old"),
            deleted,
            case(4, MessageKind::Document, ""),
            case(5, MessageKind::Video, ""),
            case(6, MessageKind::Text, "see https://example.com/new"),
        ];
        let messages: Vec<&Message> = rows.iter().collect();
        let media: Vec<MessageId> =
            gallery_messages(&messages, MediaTab::Media).iter().map(|m| m.id).collect();
        assert_eq!(media, [MessageId(5), MessageId(1)], "newest first, deleted stands nowhere");
        assert_eq!(
            gallery_tap(&messages, MediaTab::Media, 0),
            Some(GalleryTap::Media(MessageId(5)))
        );
        assert_eq!(
            gallery_tap(&messages, MediaTab::Media, 1),
            Some(GalleryTap::Media(MessageId(1)))
        );
        assert_eq!(gallery_tap(&messages, MediaTab::Media, 2), None);
        assert_eq!(
            gallery_tap(&messages, MediaTab::Links, 0),
            Some(GalleryTap::Link("https://example.com/new".to_owned()))
        );
        assert_eq!(
            gallery_tap(&messages, MediaTab::Links, 1),
            Some(GalleryTap::Link("https://example.com/old".to_owned()))
        );
        assert_eq!(
            gallery_tap(&messages, MediaTab::Docs, 0),
            Some(GalleryTap::Document(MessageId(4)))
        );
        // A view-once tile locates its message in the
        // stream, never the viewer, the egui placeholder
        // cell rule; the plain photo beside it still
        // opens the viewer, each by its own identity.
        let mut once = case(7, MessageKind::Video, "");
        once.view_once = true;
        let sealed = [once, case(8, MessageKind::Image, "")];
        let sealed: Vec<&Message> = sealed.iter().collect();
        assert_eq!(gallery_tap(&sealed, MediaTab::Media, 0), Some(GalleryTap::Media(MessageId(8))));
        assert_eq!(
            gallery_tap(&sealed, MediaTab::Media, 1),
            Some(GalleryTap::Locate(MessageId(7)))
        );
        // A carousel stands on the media tab as core
        // counts it, and its placeholder tile locates
        // the message, never the viewer.
        let carousel = [case(9, MessageKind::Carousel, "")];
        let carousel: Vec<&Message> = carousel.iter().collect();
        assert!(MediaTab::Media.includes(carousel[0]));
        assert_eq!(
            gallery_tap(&carousel, MediaTab::Media, 0),
            Some(GalleryTap::Locate(MessageId(9)))
        );
        assert_eq!(MediaCounts::from_messages(carousel.iter().copied()).media, 1);
    }

    #[test]
    fn disappearing_labels_are_the_native_set() {
        let labels: Vec<&str> = Disappearing::ALL.iter().map(|d| d.label(Locale::En)).collect();
        assert_eq!(labels, ["Off", "24 hours", "7 days", "90 days"]);
        assert_eq!(Disappearing::default(), Disappearing::Off);
    }

    #[test]
    fn drawer_strings_paint_indonesian_for_every_main_state() {
        // Root titles per kind: direct, group, channel and
        // broadcast all leave English behind in Indonesian.
        assert_eq!(InfoSubpage::Root.title(ChatKind::Direct, Locale::Id), "Info kontak");
        assert_eq!(InfoSubpage::Root.title(ChatKind::Group, Locale::Id), "Info grup");
        assert_eq!(InfoSubpage::Root.title(ChatKind::Channel, Locale::Id), "Info saluran");
        assert_eq!(InfoSubpage::Root.title(ChatKind::Broadcast, Locale::Id), "Info daftar siaran");
        // Every drill-in sub-page title differs from its
        // English pair, so no sub-page falls back silently.
        for page in [
            InfoSubpage::Media(MediaTab::Media),
            InfoSubpage::Starred,
            InfoSubpage::Notifications,
            InfoSubpage::Disappearing,
            InfoSubpage::Encryption,
            InfoSubpage::ChatLock,
            InfoSubpage::GroupSettings,
            InfoSubpage::GroupInvite,
            InfoSubpage::AddParticipants,
            InfoSubpage::GroupRequests,
            InfoSubpage::GroupReported,
        ] {
            assert_ne!(
                page.title(ChatKind::Group, Locale::En),
                page.title(ChatKind::Group, Locale::Id),
                "{page:?} title did not localize"
            );
        }
        // Gallery tabs and empty states, the disappearing
        // durations: Indonesian wording, not the English
        // paint. Media itself is spelled the same.
        assert_eq!(MediaTab::Links.label(Locale::Id), "Tautan");
        assert_eq!(MediaTab::Docs.label(Locale::Id), "Dokumen");
        for tab in MediaTab::ALL {
            let (en_title, en_caption) = tab.empty(Locale::En);
            let (id_title, id_caption) = tab.empty(Locale::Id);
            assert_ne!(en_title, id_title, "{tab:?} empty title did not localize");
            assert_ne!(en_caption, id_caption, "{tab:?} empty caption did not localize");
        }
        let durations: Vec<&str> = Disappearing::ALL.iter().map(|d| d.label(Locale::Id)).collect();
        assert_eq!(durations, ["Mati", "24 jam", "7 hari", "90 hari"]);
        // The root rows of both main states resolve through
        // the catalog to Indonesian, never the raw key.
        for key in [
            "profile.media",
            "profile.starred_messages",
            "profile.mute_notifications",
            "profile.disappearing",
            "profile.chat_lock",
            "profile.encryption",
            "profile.clear_chat",
            "profile.delete_chat",
            "profile.exit_group",
            "profile.notification_settings",
            "profile.group_settings",
            "profile.invite_link",
            "profile.members",
            "profile.add_member",
        ] {
            let id = i18n::t(key, Locale::Id);
            assert_ne!(id, key, "{key} resolves to itself");
            assert_ne!(id, i18n::t(key, Locale::En), "{key} did not localize");
        }
        assert_eq!(i18n::tf("profile.block_named", Locale::Id, &[("name", "Sara")]), "Blokir Sara");
        assert_eq!(i18n::tf("profile.members_count", Locale::Id, &[("count", "12")]), "12 peserta");
    }

    #[test]
    fn switch_rows_and_custom_rows_carry_labelled_a11y_nodes() {
        use crate::a11y::TriState;
        // Toggle rows are switches with their state, on and
        // off; a plain row is a button with no toggled state.
        let on = row_a11y("Mute notifications".to_owned(), &Trailing::Toggle(true));
        assert_eq!(on.role, Some(gpui::Role::Switch));
        assert_eq!(on.toggled, Some(TriState::On));
        let off = row_a11y("Mute notifications".to_owned(), &Trailing::Toggle(false));
        assert_eq!(off.role, Some(gpui::Role::Switch));
        assert_eq!(off.toggled, Some(TriState::Off));
        let plain = row_a11y("Starred messages".to_owned(), &Trailing::Chevron);
        assert_eq!(plain.role, Some(gpui::Role::Button));
        assert_eq!(plain.toggled, None);
        // Every custom row and control outside RowSpec, with
        // its catalog label in the drawer locale: see-all,
        // member row and tag chip, gallery tab, starred
        // entry, disappearing and permission radios, search
        // and label fields, group and request buttons, and
        // the add-participant candidate.
        let tab = gallery_tab_a11y(MediaTab::Links.label(Locale::Id), true, 1);
        assert_eq!(tab.role, Some(gpui::Role::Tab));
        assert_eq!(tab.label.as_deref(), Some("Tautan"));
        assert_eq!(tab.selected, Some(true));
        assert_eq!(tab.position_in_set, Some(2));
        assert_eq!(tab.size_of_set, Some(3));
        let radio_node = permission_radio_a11y(
            i18n::t("profile.send_messages_permission", Locale::Id),
            i18n::t("profile.only_admins", Locale::Id),
            true,
            1,
        );
        assert_eq!(radio_node.role, Some(gpui::Role::RadioButton));
        assert_eq!(radio_node.toggled, Some(TriState::On));
        assert_eq!(
            radio_node.label.as_deref(),
            Some("Siapa yang bisa mengirim pesan: Hanya admin")
        );
        let nodes = [
            on,
            off,
            plain,
            a11y::button(i18n::tf("profile.see_all_more", Locale::Id, &[("count", "3")])),
            member_a11y(Locale::Id, "Sara", "", true),
            member_a11y(Locale::Id, "Liam", "+62 812", false),
            a11y::button(i18n::t("profile.add_member_tag", Locale::Id)),
            tab,
            starred_a11y("Sara", "12.30", "hello"),
            a11y::radio(Disappearing::Days7.label(Locale::Id), true, 3, 4),
            a11y::search_input(
                i18n::t("profile.search_members", Locale::Id),
                "sar",
                i18n::t("profile.search_members", Locale::Id),
            ),
            a11y::text_input(
                i18n::t("profile.member_label", Locale::Id),
                "ketua",
                i18n::t("profile.member_label", Locale::Id),
            ),
            a11y::button(i18n::t("common.save", Locale::Id)),
            radio_node,
            named_a11y(i18n::t("profile.approve", Locale::Id), "Sara"),
            named_a11y(i18n::t("profile.add_participant", Locale::Id), "Liam"),
            gallery_link_a11y("Example", "https://example.com/a/long/path"),
        ];
        for node in &nodes {
            assert!(node.validate().is_empty(), "{node:?} fails its own audit");
            assert!(
                node.label.as_deref().is_some_and(|label| !label.trim().is_empty()),
                "{node:?} has no accessible name"
            );
        }
        assert_eq!(nodes[4].label.as_deref(), Some("Sara, Admin grup"));
        assert_eq!(nodes[14].label.as_deref(), Some("Setujui: Sara"));
        assert_eq!(nodes[15].label.as_deref(), Some("Tambah peserta: Liam"));
        assert_eq!(nodes[10].value.as_deref(), Some("sar"));
        assert_eq!(nodes[11].value.as_deref(), Some("ketua"));
        assert_eq!(nodes[16].role, Some(gpui::Role::Link));
        assert_eq!(
            nodes[16].label.as_deref(),
            Some("Example, https://example.com/a/long/path")
        );
    }

    #[test]
    fn row_pieces_reveal_per_circle_and_request_pill() {
        // The identity head and circles row stand as
        // separate pieces in both paints, and a member
        // request row stands as its own piece, so a Tab
        // landing on a circle or an Approve / Reject
        // pill reveals that row alone, the latch naming
        // the stop inside it per landing.
        let source = include_str!(concat!("info_dock", ".rs"));
        let slice = |start: &str, end: &str| {
            source
                .split(start)
                .nth(1)
                .and_then(|rest| rest.split(end).next())
                .unwrap_or_else(|| panic!("{start} stands in this file"))
        };
        let root = slice("fn root_body<", "fn username_line(");
        let head_at = root.find("identity(props)").expect("the head piece stands");
        let circles_at = root
            .find("identity_circles_row(props, cx, on_action)")
            .expect("the circles piece stands");
        assert!(head_at < circles_at, "the head paints above its circles");
        assert_eq!(
            root.matches("push_standing_piece(&mut sections").count(),
            2,
            "head and circles are two pieces, not one block"
        );
        let items = slice("fn root_items(", "fn root_item_paint<");
        assert!(
            items.contains("RootItem::IdentityHead,\n        RootItem::IdentityCircles,"),
            "the flattened root splits head and circles the same way"
        );
        let requests = slice("fn group_requests_body<", "fn request_button<");
        assert!(
            requests.contains("push_standing_piece(&mut children, &mut focused_child, || {"),
            "each request row is its own piece"
        );
        assert!(requests.contains("\"info-request-approve\""));
        assert!(requests.contains("\"info-request-reject\""));
    }

    #[test]
    fn standing_piece_names_the_first_ringed_piece() {
        // A standing drawer piece builds in its own
        // collection and appends direct in the drawer
        // scroll: the first piece holding the ring
        // names the landing reveal, a later piece
        // registering the same stop keeps the first
        // piece's place, and the stops replay in
        // painted order once each. Outside a
        // collection the piece builds directly and
        // rings nothing.
        let (built, ring) = standing_child(|| {
            assert!(!focus_collection_active());
            register_focus_stop("info-standing-outside", "Outside", InfoAction::Close)
        });
        assert!(!built && !ring);
        let (focused, stops) = collect_focus_stops(Some("info-standing-second"), || {
            let mut children = Vec::new();
            let mut focused_child = None;
            push_standing_piece(&mut children, &mut focused_child, || {
                register_focus_stop("info-standing-first", "First", InfoAction::Close);
                div().into_any_element()
            });
            push_standing_piece(&mut children, &mut focused_child, || {
                register_focus_stop("info-standing-second", "Second", InfoAction::Close);
                register_focus_stop("info-standing-first", "Again", InfoAction::Close);
                div().into_any_element()
            });
            assert_eq!(children.len(), 2);
            focused_child
        });
        assert_eq!(focused, Some(1));
        let ids: Vec<&str> = stops.iter().map(|stop| &*stop.id).collect();
        assert_eq!(ids, ["info-standing-first", "info-standing-second"]);
        assert_eq!(&*stops[0].label, "First");
    }
}
