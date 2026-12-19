//! Deterministic demo model for the GPUI spike.
//!
//! This module owns state and state transitions only. It has no GPUI,
//! backend, or persistence dependency, so every surface (chat list,
//! conversation, status, channels, communities, calls, settings) can be
//! sliced and tested against the same contract before real data is wired in.
//!
//! Time is modelled as whole minutes on a wall-clock grid: the demo
//! dataset counts from a fixed demo epoch, and the live adapter maps
//! wire timestamps onto the device's local wall clock, so clock and
//! day labels read local time. The demo clock only moves when a
//! message is sent or received, which keeps ordering, previews, and
//! tests fully deterministic.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

pub const MAX_PINNED_CHATS: usize = 3;
const MINUTES_PER_DAY: i64 = 24 * 60;
/// Day 3 of the demo epoch, 18:42.
const DEMO_NOW_MINUTES: i64 = 3 * MINUTES_PER_DAY + 18 * 60 + 42;

/// Generated 48x48 PNG bytes (not a real person's
/// picture) for tests and the editor shot, so they can
/// exercise the same encoded-bytes photo path live
/// `AvatarBytes` answers take. The image is a coarse
/// cream disc, so it never stands in for a profile
/// photo: a photo-less demo contact paints the native
/// silhouette disc through the avatar fallback instead.
pub const DEMO_PHOTO_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 48, 0, 0, 0, 48, 8, 6,
    0, 0, 0, 87, 2, 249, 135, 0, 0, 0, 136, 73, 68, 65, 84, 120, 156, 237, 215, 177, 17, 128, 32,
    20, 4, 81, 106, 160, 3, 59, 50, 38, 181, 49, 75, 49, 180, 28, 59, 144, 18, 16, 254, 141, 135,
    206, 6, 23, 10, 251, 50, 76, 185, 172, 247, 151, 151, 220, 1, 0, 220, 1, 0, 220, 1, 0, 220, 1,
    0, 220, 1, 0, 212, 7, 94, 231, 222, 220, 180, 128, 39, 241, 106, 132, 4, 208, 19, 174, 134, 0,
    136, 196, 43, 16, 33, 128, 34, 62, 138, 0, 0, 0, 0, 0, 0, 0, 134, 63, 86, 33, 34, 247, 243, 22,
    250, 5, 96, 4, 162, 186, 147, 63, 50, 247, 0, 184, 215, 5, 88, 142, 237, 181, 1, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 48, 63, 160, 2, 123, 2, 86, 19, 214, 225, 31, 188, 0, 0, 0, 0, 73, 69, 78, 68,
    174, 66, 96, 130,
];

/// Procedurally generated 600x400 JPEG thumbnail for
/// the labelled demo photo message: a soft golden-hour
/// lake scene, no real place and no real person's
/// picture. It rides the message in the same
/// `media_bytes` field a live wire thumbnail lands in,
/// so the demo bubble, drawer gallery and media
/// gallery paint a photo tile the native way instead
/// of standing on the undownloaded placeholder. The
/// softness is deliberate: a wire thumbnail is a small
/// blurred preview, and the fixture reads as one at
/// tile measure.
pub const DEMO_MEDIA_PHOTO_JPEG: &[u8] = include_bytes!("../assets/demo-photo.jpg");

/// Procedurally generated 600x400 JPEG poster for the
/// labelled demo video message: a soft morning coast
/// scene, distinct from the demo photo so the two
/// tiles never read as one picture twice. It rides
/// the message in the same `media_bytes` poster field
/// a live wire thumbnail lands in, under the native
/// play disc and duration chip. No video bytes stand
/// behind it; the demo fetch still refuses in test
/// mode instead of faking playback.
pub const DEMO_MEDIA_VIDEO_POSTER_JPEG: &[u8] = include_bytes!("../assets/demo-video-poster.jpg");

// ---------------------------------------------------------------------------
// Identifiers
// ---------------------------------------------------------------------------

macro_rules! id_type {
    ($name:ident, $inner:ty) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub $inner);
    };
}

id_type!(ChatId, u32);
id_type!(MessageId, u64);
id_type!(StatusId, u32);
id_type!(ChannelId, u32);
id_type!(CommunityId, u32);
id_type!(CallId, u32);

// ---------------------------------------------------------------------------
// Chats and messages
// ---------------------------------------------------------------------------

/// Which kind of conversation a chat is, the wire
/// `LiveChatKind` vocabulary whole: a channel roster row
/// and a broadcast list are their own kinds, never
/// relabelled direct or group. (Core's `ChatKind` folds
/// broadcast into its direct shape; the port model keeps
/// the wire distinction so surfaces can slice the native
/// broadcast row instead of guessing from the address.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    Direct,
    Group,
    /// A channel / newsletter (`@newsletter`).
    Channel,
    /// A broadcast list (`<id>@broadcast`, never the
    /// status address): one-to-many, sent by this
    /// account, its preview naming the author.
    Broadcast,
}

/// Encoded profile-photo bytes (JPEG as the server serves
/// them) shared by reference: snapshots clone chats every
/// frame, so the bytes ride behind an `Arc` and a clone is
/// a refcount, never a copy of the picture.
pub type PhotoBytes = Arc<[u8]>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chat {
    pub id: ChatId,
    pub name: String,
    pub kind: ChatKind,
    /// Presence line for direct chats, member summary for groups.
    pub subtitle: String,
    /// Last-message preview text as the roster row states
    /// it, the egui core `Chat.preview`: the row paints it
    /// when no cached message stands behind the chat yet,
    /// and the chat-list search matches it. Empty when the
    /// roster states none; a cached last message paints
    /// and matches through its own preview instead.
    pub preview: String,
    /// Who sent the preview message (groups), as the
    /// roster row states it, the egui core
    /// `Chat.preview_sender`: the row prefixes it on a
    /// group preview line and the chat-list search
    /// matches it. `None` for an own or unnamed preview.
    pub preview_sender: Option<String>,
    /// Delivery rung of the preview message when it is
    /// this account's own, the egui core
    /// `Chat.preview_delivery`: the row paints its ticks
    /// from this when no cached last message stands
    /// behind the chat (a roster-only row after a
    /// restart, or a preview the adapter filed from a
    /// send echo). `None` for an incoming preview or a
    /// roster preview whose rung the wire never stated;
    /// a cached last message, when one stands, paints
    /// through its own status instead.
    pub preview_delivery: Option<MessageStatus>,
    /// Someone is typing in this chat right now, from the
    /// live typing event. Its own fact, never folded into
    /// `subtitle`: the chat row and the conversation header
    /// paint the localized typing line over the preview and
    /// the presence line, and the presence survives under it.
    pub typing: bool,
    /// The contact's About (text status), when a backend
    /// answer carried one. `None` means unknown or unset:
    /// presence in `subtitle` is never relabelled as About.
    pub about: Option<String>,
    /// The contact's Meta username without the `@`, when a
    /// fetched public identity (`FetchContactInfo`) named
    /// one. `None` means unknown or none reserved: the
    /// contact dock paints no `@username` line, the egui
    /// dock rule.
    pub username: Option<String>,
    /// Avatar tint seed, the core model's `avatar_seed`
    /// space (0..251). The wire `LiveChat` carries no seed;
    /// the live adapter derives it from the JID exactly as
    /// the egui app does, and the demo data seeds by id.
    pub avatar_seed: u8,
    /// Encoded profile photo bytes (JPEG as served), when
    /// the backend delivered a picture. Shared, so snapshot
    /// clones never copy the bytes.
    pub photo: Option<PhotoBytes>,
    /// A profile-photo fetch is in flight for this chat:
    /// the live adapter set it when the avatar ask really
    /// left and clears it when the answer lands, so the
    /// drawer hero can paint its loading disc instead of
    /// the default form, the egui `avatar_state` rule.
    /// `photo` stays `None` while this stands. `false`
    /// covers every settled state: photo landed, picture
    /// known absent, fetch failed and retryable, or the
    /// fetch was never asked.
    pub photo_loading: bool,
    /// The Meta AI bot chat. Set from the chat address
    /// alone by the live adapter ([`is_meta_ai_jid`]: a
    /// `@bot` address or the classic assistant number, the
    /// egui `is_bot_chat` rule), never guessed from the
    /// display name: a contact merely named "Meta AI" on a
    /// phone-number address is not the bot. The demo
    /// dataset carries one labelled fixture with the flag
    /// set so the flower row and header paint through the
    /// same path a live bot chat takes.
    pub meta_ai: bool,
    /// The verified badge beside the name: the envelope's
    /// asserted top tier for a business identity, the
    /// channel record's server flag for a channel, and the
    /// bot flag for Meta AI, the egui `chat.verified`
    /// sources whole. A certified business name alone
    /// never sets it.
    pub verified: bool,
    pub unread_count: u32,
    /// Unread messages in the tail that mention the
    /// account, the core model's `mentions`: the row
    /// paints the native @ circle beside the count pill
    /// while this stands. Never past `unread_count`;
    /// [`Chat::set_unread_count`] keeps the cap, so a
    /// read clears the circle with the count.
    pub mention_count: u32,
    pub pinned: bool,
    pub archived: bool,
    pub muted: bool,
    pub favorite: bool,
    /// In the locked-chats folder: hidden from every
    /// ordinary list until the folder gate opens.
    pub locked: bool,
    /// Blocked on the account: the wire `Blocklist` seed and
    /// `BlockContact` writes own this, never shell-local state.
    pub blocked: bool,
    /// In the account's saved contacts: the identity book's
    /// saved-contacts report owns this, read under the chat's
    /// own address form or its canonical form, the egui
    /// safety-card read. A verified business name or a roster
    /// title never stands in for it. The demo dataset labels
    /// its named direct partners saved except the demo
    /// business chat, the fake backend's saved-set rule.
    pub saved: bool,
    /// The account's own self chat: a direct chat addressed
    /// to the account itself, under either address form
    /// (phone JID or LID, device part ignored), the egui
    /// `is_self_chat` address rule. Stamped by the live
    /// adapter from the own-profile read-back, never
    /// guessed from the display name: a contact saved
    /// under the account's own name never sets it, and
    /// before any read-back lands it stays false. The row
    /// paints the own name with the localized "(You)"
    /// suffix and the neutral own avatar form.
    pub own: bool,
    /// Disappearing-messages timer in seconds, 0 is off: the
    /// roster row's `ephemeral_secs`, moved by
    /// `SetDisappearingTimer` and its `DisappearingChanged`
    /// echo.
    pub disappearing_secs: u32,
    /// Minutes since the demo epoch; drives list ordering.
    pub last_activity: i64,
}

impl Chat {
    fn new(id: u32, name: &str, kind: ChatKind, subtitle: &str, last_activity: i64) -> Self {
        Self {
            id: ChatId(id),
            name: name.to_owned(),
            kind,
            subtitle: subtitle.to_owned(),
            preview: String::new(),
            preview_sender: None,
            preview_delivery: None,
            typing: false,
            about: None,
            username: None,
            avatar_seed: ((id.wrapping_mul(53)) % 251) as u8,
            photo: None,
            photo_loading: false,
            meta_ai: false,
            verified: false,
            unread_count: 0,
            mention_count: 0,
            pinned: false,
            archived: false,
            muted: false,
            favorite: false,
            locked: false,
            blocked: false,
            saved: false,
            own: false,
            disappearing_secs: 0,
            last_activity,
        }
    }

    /// Sets the unread count and caps the mention
    /// count at it: the mention circle counts a share
    /// of the unread tail, so an adopted smaller tail
    /// (a read on another device) cannot leave the
    /// circle counting messages no longer unread, the
    /// egui read-change rule.
    pub fn set_unread_count(&mut self, unread: u32) {
        self.unread_count = unread;
        self.mention_count = self.mention_count.min(unread);
    }

    #[must_use]
    pub fn is_group(&self) -> bool {
        self.kind == ChatKind::Group
    }

    #[must_use]
    pub fn is_channel(&self) -> bool {
        self.kind == ChatKind::Channel
    }

    #[must_use]
    pub fn is_broadcast(&self) -> bool {
        self.kind == ChatKind::Broadcast
    }

    /// A phantom direct row: a history record for
    /// someone never messaged, whose preview is only
    /// the encryption notice or nothing at all, the
    /// egui `ChatFilter::matches` guard (owner report
    /// 9 Dec 2026). Unread, pinned, favorite and Meta
    /// AI rows are real by those signals, and archived
    /// and locked rows keep their folders, so none of
    /// them is a phantom. The list seats hide a
    /// phantom unless a cached message stands behind
    /// it ([`DemoModel::is_phantom_chat`]); the row
    /// itself stays in the roster, so opening it from
    /// a contact still works and a real message moves
    /// the preview and returns it on its own.
    #[must_use]
    pub fn is_phantom(&self) -> bool {
        self.kind == ChatKind::Direct
            && !self.meta_ai
            && !self.archived
            && !self.locked
            && self.unread_count == 0
            && !self.pinned
            && !self.favorite
            && matches!(
                self.preview.trim(),
                "" | "Messages and calls are end-to-end encrypted."
                    | "Messages and calls are now end-to-end encrypted."
            )
    }
}

/// The assistant's legacy phone-number address, the egui
/// `META_AI_CLASSIC_JID`: a Meta AI conversation created
/// before the bot JID migration lives under it, and native
/// clients treat the number and the bot address as the
/// same contact.
pub const META_AI_CLASSIC_JID: &str = "13135550002@s.whatsapp.net";

/// Whether a chat address is the Meta AI bot: a bot-server
/// (`@bot`) address or the classic assistant address. The
/// flag comes from the address alone, the egui
/// `is_bot_chat` rule: the backend only ever surfaces bots
/// the server's directory offers this account, so a `@bot`
/// chat in the roster is the assistant, never a lookalike
/// contact merely named "Meta AI".
#[must_use]
pub fn is_meta_ai_jid(jid: &str) -> bool {
    jid.ends_with("@bot") || jid == META_AI_CLASSIC_JID
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sender {
    Me,
    Other(String),
}

/// Delivery rung of an outgoing message, core
/// `Delivery` whole. `Sending` is the pending echo
/// before the server confirms: surfaces paint the
/// native clock there, never a sent tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageStatus {
    Sending,
    Sent,
    Delivered,
    Read,
    Failed,
}

/// One receipt event against an outgoing message, the
/// wire `ReceiptKind` whole: the Message info panel's
/// per-person sections derive from these, never from the
/// aggregate [`MessageStatus`] alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptKind {
    /// Server accepted the message (single tick).
    Sent,
    /// Delivered to the recipient's device.
    Delivered,
    /// Read by the recipient.
    Read,
    /// Voice or video message played.
    Played,
    /// Read by the account holder on another device.
    ReadSelf,
    /// Played by the account holder on another device.
    PlayedSelf,
}

/// One entry of a message's receipt history as the port
/// answers it: the kind, when it landed on the model's
/// wall-minute grid (the `sent_at` unit), and the actor's
/// display label when the receipt named one. The live
/// adapter resolves the wire actor address to a label at
/// this boundary, never a raw JID; `None` is an actor-less
/// receipt, which only a direct chat may name after its
/// one other person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageReceipt {
    pub kind: ReceiptKind,
    pub at_minutes: i64,
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    Text,
    Image,
    /// A video clip (or a GIF, `gif_playback` on the
    /// message): the poster frame rides `media_bytes`,
    /// the moving picture stands in `video_source` once
    /// its fetch lands.
    Video,
    Voice,
    /// An audio file (a song or a recording sent as a
    /// file, the wire audio payload without the
    /// voice-note flag): a file card with a duration,
    /// never the voice-note bubble, the core `Audio`
    /// kind whole. The format label rides `body`, a
    /// known file name rides `document_name`, the
    /// announced size rides `document_size_bytes` and
    /// the length rides `voice_secs`.
    Audio,
    Document,
    /// A sticker: bare artwork at sticker size, never
    /// a photo card, the core `Sticker` kind whole.
    /// Its still or fetched bytes ride `media_bytes`;
    /// the body stays empty, a sticker carries no
    /// caption, and previews name it a sticker.
    Sticker,
    Location,
    /// A shared contact card; the standing rides
    /// [`Message::contact`].
    Contact,
    /// A poll; the standing rides [`Message::poll`].
    Poll,
    /// An event invitation; the standing rides
    /// [`Message::event`].
    Event,
    /// An order placed with a business; the standing
    /// rides [`Message::order`], the core `Order` kind
    /// whole. The card opens the order details, the
    /// egui order bubble.
    Order,
    /// A standalone product message; the standing
    /// rides [`Message::product`], the core `Product`
    /// kind whole. The body carries the title for
    /// previews, quotes and search.
    Product,
    /// A quick-reply buttons message; the standing
    /// rides [`Message::interactive`], the core
    /// `Buttons` kind whole. A received message's
    /// plain buttons answer by wire id.
    Buttons,
    /// An interactive list message; the standing
    /// rides [`Message::interactive`], the core
    /// `ListMsg` kind whole. A received message's
    /// rows answer by wire id.
    ListMsg,
    /// A carousel template message; the standing
    /// rides [`Message::interactive`], the core
    /// `Carousel` kind whole. Its card buttons carry
    /// labels only, no wire id, so a tap falls back
    /// to sending the label as text.
    Carousel,
    /// A message whose content this client cannot
    /// render (a live location share above all): one
    /// quiet centered system line carrying the
    /// not-supported notice, never a participant
    /// bubble, the core `Unsupported` kind whole. The
    /// body holds the payload kind's label for
    /// previews, search and export.
    Unsupported,
    /// A message whose content could not be decrypted:
    /// a placeholder, not content, the core
    /// `Unavailable` kind whole. The body stays empty
    /// by construction; the bubble paints the standard
    /// undecryptable sentence from the kind, and no
    /// surface quotes, copies, forwards or searches it
    /// as content.
    Unavailable,
    /// An official notice the service placed in the
    /// conversation; which one rides [`Message::notice`]
    /// and the body carries its own text. Never a
    /// participant bubble, the core `Notice` kind whole.
    Notice,
    /// A typed summary the wire stated instead of
    /// content (a pin or unpin, an album header, a
    /// channel comment with no readable inner body, a
    /// group invite): the body carries its label and
    /// the stream paints one centered system chip,
    /// never a participant bubble, the core `System`
    /// kind whole.
    System,
}

/// Which official notice a [`MessageKind::Notice`]
/// message carries: the card tone and icon follow the
/// kind, the core `NoticeKind` set whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    /// The end-to-end encryption notice: the
    /// yellow-toned card with the padlock.
    Encryption,
    /// The business-platform disclosure: the
    /// mint-toned card.
    Business,
    /// The Meta AI disclosure: the neutral system
    /// card with the AI glyph.
    MetaAi,
    /// The one-time passcode notice: an
    /// incoming-shaped bubble with the key glyph and
    /// italic text, not a centred card.
    OneTimeCode,
}

/// A link preview the sender's client attached to a
/// text message, the wire `LivePreview` whole: the
/// card paints above the body and a tap opens `url`
/// through the external allowlist. The thumbnail is
/// the picture the sender embedded; this client
/// never fetches one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPreview {
    /// Page title.
    pub title: String,
    /// Page description (may be empty).
    pub description: String,
    /// The URL the preview describes.
    pub url: String,
    /// The embedded preview picture bytes, when the
    /// wire carried any.
    pub thumbnail: Option<PhotoBytes>,
}

/// One person's answer to an event invitation, core
/// `EventRsvp` whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventRsvp {
    Going,
    Maybe,
    NotGoing,
}

/// One other voter's latest ballot, the row the View
/// votes expansion paints. The label is resolved where
/// the ballot lands (the adapter's person label, the
/// demo fixture's name), never a raw address, and the
/// wire identity rides beside it: the avatar tint seeds
/// from the address, the chat list tint for that
/// identity, and the shell fetches the picture through
/// the sender-avatar funnel while the expansion stands
/// open. A voter with no wire identity (the demo
/// fixture) carries no address, seeds from the name and
/// claims no fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollVoter {
    /// Display label, never a raw address.
    pub label: String,
    /// Option indices this voter picked.
    pub picks: Vec<usize>,
    /// The voter's wire address, when the ballot stated
    /// one.
    pub address: Option<String>,
    /// Avatar tint seed: the identity seed behind
    /// `address`, the name seed only without one.
    pub avatar_seed: u8,
    /// Landed profile photo bytes, stamped by the shell
    /// from the sender-avatar funnel; the adapter files
    /// none, so a standing poll never carries a stale
    /// picture of its own.
    pub photo: Option<PhotoBytes>,
    /// The picture fetch stands in flight, stamped with
    /// `photo` whole.
    pub photo_loading: bool,
}

/// A poll message's standing, the wire
/// `LiveMessageKind::Poll` whole plus the voter rows the
/// View votes expansion paints. `voters` is every other
/// voter's latest ballot in first-seen order; my own
/// ballot lives in `my_votes` alone, the egui split,
/// and the surface builds my row from it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PollMessage {
    pub question: String,
    /// (label, votes) pairs, in poll order.
    pub options: Vec<(String, u32)>,
    /// Whether several options may be selected.
    pub multiple: bool,
    /// Indices I voted for.
    pub my_votes: Vec<usize>,
    /// Quiz: the correct option index, when known.
    pub correct: Option<usize>,
    /// Other voters' latest ballots; empty when no
    /// ballot was exposed, in which case the expanded
    /// View votes area invents no rows.
    pub voters: Vec<PollVoter>,
}

impl PollMessage {
    /// Total votes across options, widened: the backend
    /// clamps each option count to `u32::MAX` on its
    /// own, so a plain u32 sum could overflow.
    #[must_use]
    pub fn total_votes(&self) -> u64 {
        self.options
            .iter()
            .fold(0_u64, |total, (_, votes)| total.saturating_add(u64::from(*votes)))
    }

    /// Whether a quiz's correct answer is revealed to
    /// this viewer: the creator always sees it, everyone
    /// else only after voting, the egui `quiz_reveal`.
    #[must_use]
    pub fn quiz_revealed(&self, mine: bool) -> bool {
        self.correct.is_some() && (mine || !self.my_votes.is_empty())
    }
}

/// A shared contact card's standing, the wire
/// `LiveMessageKind::Contact` whole: the display name
/// the card paints (also the message body, for
/// previews, quotes and search) and the phone label
/// under it, which the card's Message and Add rows
/// act on. The core `Contact { name, phone }` kind
/// whole.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContactMessage {
    pub name: String,
    pub phone: String,
}

/// An event message's standing, the wire
/// `LiveMessageKind::Event` whole. Start and end ride
/// twice: the unix instants the wire stated (0 end when
/// the event has none, 0 start when the payload stated
/// none) and the same instants on the model's wall-clock
/// minute grid, which the card's when line, calendar
/// tile and edit form read. Keeping the unix pair lets
/// an untouched edit dispatch the exact instant back,
/// the egui fold-hour rule.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventMessage {
    pub name: String,
    pub description: String,
    /// Start, unix seconds (0 when none was stated).
    pub start_time: i64,
    /// End, unix seconds (0 when the event has no end).
    pub end_time: i64,
    /// Start on the wall-minute grid.
    pub start_wall_minutes: i64,
    /// End on the wall-minute grid; meaningful only
    /// while `end_time` stands.
    pub end_wall_minutes: i64,
    /// Place label the payload states (may be empty).
    pub location: String,
    /// Join/call link (may be empty).
    pub join_link: String,
    /// The event is a scheduled call.
    pub scheduled_call: bool,
    /// Extra guests are allowed.
    pub extra_guests: bool,
    /// The organizer cancelled the event.
    pub canceled: bool,
    /// My current response, when I have answered.
    pub my_rsvp: Option<EventRsvp>,
    /// Extra guests I am bringing, the stepper's count.
    pub my_guests: i32,
    /// Responses counted Going.
    pub going: u32,
    /// Responses counted Maybe.
    pub maybe: u32,
    /// Responses counted Not going.
    pub not_going: u32,
}

impl EventMessage {
    /// Whether the card shows the guest stepper: the
    /// event allows extra guests, I am going, and it is
    /// not canceled, the egui `event_show_guests`.
    #[must_use]
    pub fn shows_guests(&self) -> bool {
        self.extra_guests && self.my_rsvp == Some(EventRsvp::Going) && !self.canceled
    }
}

/// An order message's standing, the wire
/// `LiveMessageKind::Order` whole minus its token: the
/// token is the details fetch's capability and stays in
/// the live adapter's orders table, never on the model
/// surfaces paint. The body carries the order summary
/// text the payload stated, for previews and search.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrderMessage {
    /// Order id from the payload.
    pub order_id: String,
    /// Number of items the payload states.
    pub item_count: u32,
    /// Total in thousandths of the currency unit.
    pub total_amount_1000: i64,
    /// ISO 4217 currency code of the total.
    pub currency: String,
    /// Order status, wire spelling; empty when unstated.
    pub status: String,
}


/// A standalone product message's standing, the wire
/// `LiveMessageKind::Product` whole: the snapshot a
/// business sent into the chat. The thumbnail is the
/// picture the sender embedded; a product without one
/// stands on its labelled tile, nothing is fetched to
/// fill it. The body carries the title for previews,
/// quotes and search.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProductMessage {
    pub title: String,
    pub description: String,
    /// Price in thousandths of the currency unit.
    pub price_amount_1000: Option<i64>,
    pub currency: String,
    pub retailer_id: String,
    pub url: String,
    pub catalog_title: String,
    pub footer: String,
    pub thumbnail: Option<PhotoBytes>,
}

/// Which wire family a [`MessageKind::Buttons`]
/// message arrived as, the core `ButtonsFlavor`
/// whole: the answer proto differs per family, so
/// the flavor travels with the message to the send
/// path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonsFlavor {
    /// A `buttonsMessage`: answered with a buttons response.
    #[default]
    Buttons,
    /// A hydrated template message: answered with a
    /// template button reply naming the button index.
    Template,
    /// An `interactiveMessage` native-flow button
    /// set: answered with an interactive response.
    Interactive,
}

/// What activating an [`InteractiveButton`] does
/// when it is more than a quick reply, the core
/// `ButtonAction` whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ButtonAction {
    /// Open this URL with the system handler.
    Url(String),
    /// Hand this phone number to the system handler.
    Call(String),
    /// Copy this code to the clipboard.
    CopyCode(String),
}

/// One button of a [`MessageKind::Buttons`]
/// message, the wire `LiveButton` whole: the id an
/// answer names, the label, the wire index a
/// template answer names, and the action payload
/// when the button carries one instead of a plain
/// quick reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveButton {
    pub id: String,
    pub text: String,
    pub index: u32,
    pub action: Option<ButtonAction>,
}

/// One pickable row of a list section: the wire id
/// an answer names, its title and description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveListRow {
    pub id: String,
    pub title: String,
    pub description: String,
}

/// One section of a [`MessageKind::ListMsg`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveListSection {
    pub title: String,
    pub rows: Vec<InteractiveListRow>,
}

/// One card of a [`MessageKind::Carousel`]. Its
/// buttons are labels only: the wire card carries
/// no button id, so no answer proto can name one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractiveCard {
    pub title: String,
    pub body: String,
    pub image: Option<String>,
    /// The header media's own thumbnail bytes, the
    /// wire `LiveCard` thumbnail whole: the tile
    /// paints this picture when it stands, and the
    /// image label's placeholder when it does not. A
    /// fetched header picture lands in this same
    /// field, upgrading the placeholder whole.
    pub thumbnail: Option<PhotoBytes>,
    /// The header picture can be fetched: the wire
    /// card carried a complete download reference, or
    /// the demo card stands behind the demo fetch.
    /// A card with neither bytes nor a fetch stands
    /// on its label alone and is never asked about.
    pub image_fetchable: bool,
    pub buttons: Vec<String>,
}

/// An interactive message's standing, the wire
/// buttons, list and carousel kinds whole. The
/// message body carries the buttons body, the list
/// title or the carousel body, for previews,
/// quotes and search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractiveMessage {
    Buttons {
        footer: String,
        flavor: ButtonsFlavor,
        buttons: Vec<InteractiveButton>,
    },
    List {
        description: String,
        button_label: String,
        footer: String,
        sections: Vec<InteractiveListSection>,
    },
    Carousel {
        cards: Vec<InteractiveCard>,
    },
}

impl InteractiveMessage {
    /// The choice a tap on button or row `choice`
    /// (a flat index across buttons, or across list
    /// rows in section order) names: whether it is a
    /// list row, its wire id, its label, the buttons
    /// flavor and the wire button index. `None` when
    /// the index names no choice, and for a carousel,
    /// whose labels carry no id to answer with.
    #[must_use]
    pub fn choice(&self, choice: usize) -> Option<(bool, &str, &str, ButtonsFlavor, u32)> {
        match self {
            Self::Buttons { flavor, buttons, .. } => buttons
                .get(choice)
                .map(|button| {
                    (false, button.id.as_str(), button.text.as_str(), *flavor, button.index)
                }),
            Self::List { sections, .. } => sections
                .iter()
                .flat_map(|section| &section.rows)
                .nth(choice)
                .map(|row| (true, row.id.as_str(), row.title.as_str(), ButtonsFlavor::Buttons, 0)),
            Self::Carousel { .. } => None,
        }
    }
}

/// One resolved mention standing in a display body: the
/// exact text and the byte range it occupies there. The
/// range is what makes the paint occurrence-aware: only
/// that occurrence paints, never a typed lookalike.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MentionSpan {
    pub text: String,
    pub range: std::ops::Range<usize>,
}

impl MentionSpan {
    pub fn new(text: String, range: std::ops::Range<usize>) -> Self {
        Self { text, range }
    }

    /// The same span after `offset` bytes of label were
    /// prefixed to the body it stands in.
    #[must_use]
    pub fn shifted(&self, offset: usize) -> Self {
        Self {
            text: self.text.clone(),
            range: self.range.start.saturating_add(offset)..self.range.end.saturating_add(offset),
        }
    }
}

/// The forwarding score at which WhatsApp labels a
/// message forwarded many times, the backend
/// `FORWARDED_MANY_TIMES_THRESHOLD` whole.
pub const FORWARDED_MANY_TIMES_THRESHOLD: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: MessageId,
    pub chat_id: ChatId,
    pub sender: Sender,
    /// The author's wire address, the `LiveMessage`
    /// `sender_jid` whole: the identity key a group
    /// sender seat fetches its avatar by, the egui
    /// `sender_jids` map carried on the message itself.
    /// `None` when the source stated none (the demo
    /// fixtures, own echoes, an archive row filed
    /// before the address was kept); surfaces then fall
    /// back to the sender display name, never a JID
    /// invented from the name or a shown number.
    pub sender_jid: Option<String>,
    pub kind: MessageKind,
    pub body: String,
    /// The body as WhatsApp paints it when the wire's
    /// mentioned JIDs resolve to display names: `@628...`
    /// in `body` reads `@Alex Example` here, and
    /// `mention_spans` carries the exact substituted texts.
    /// `None` when the message mentions nobody, so surfaces
    /// paint `body` itself. Copy and search keep reading
    /// the raw `body`.
    pub display_body: Option<String>,
    /// The resolved mentions standing in `display_body`,
    /// each at its exact byte range. Only those occurrences
    /// paint as mentions; a bare `@word` or a typed
    /// lookalike is plain ink.
    pub mention_spans: Vec<MentionSpan>,
    /// A document message's file name, apart from its
    /// caption in `body`, so the tile paints the name and
    /// the caption paints rich under it. `None` for every
    /// other kind and for a document the wire did not name.
    pub document_name: Option<String>,
    /// A document message's announced size in bytes,
    /// the wire media size; 0 when the wire stated
    /// none or the kind is not a document. The card's
    /// sub-line states it honestly instead of the
    /// kind label alone, the egui document card.
    pub document_size_bytes: u64,
    /// A document message's page count when the
    /// sender's client stated one (the wire
    /// `document_page_count`); `None` states no
    /// count rather than an invented one.
    pub document_page_count: Option<u32>,
    pub sent_at: i64,
    /// Only meaningful for outgoing messages; incoming ones stay `Read`
    /// once seen and `Delivered` before that.
    pub status: MessageStatus,
    pub starred: bool,
    /// Kept in the chat: a disappearing message exempt
    /// from its chat's timer, the wire keep-in-chat
    /// standing (core `Message.kept`, the archive
    /// `FLAG_KEPT` bit). Only meaningful with
    /// `expires_at` set; the bubble meta carries the
    /// bookmark mark while it stands.
    pub kept: bool,
    /// Unix second at which this message disappears,
    /// the wire `LiveMessage.expires_at` whole; `0`
    /// never expires. A kept message stands past it.
    pub expires_at: i64,
    /// Pinned in the chat by someone, the wire
    /// `LiveMessage.pinned` / core `Message.pinned`.
    pub pinned: bool,
    /// The message arrived as a forward, the wire
    /// `LiveMessage.forwarded` / core `Message.forwarded`:
    /// the bubble head carries the forwarded line.
    pub forwarded: bool,
    /// How many chats the message was forwarded through
    /// before it arrived, the wire `forwarding_score`.
    /// At [`FORWARDED_MANY_TIMES_THRESHOLD`] and above
    /// the head line reads forwarded many times, the
    /// backend threshold whole. `0` for a message that
    /// is not a forward.
    pub forwarding_score: u32,
    /// Deleted for everyone: the tombstone stands, the
    /// body and media are gone, the core `deleted` flag.
    pub deleted: bool,
    pub reply_to: Option<MessageId>,
    /// For a community announcement comment: the post
    /// this message comments on, in the same chat, the
    /// core `Message.comment_parent` whole (the wire
    /// `LiveMessage.comment_parent_id` resolved into
    /// this chat's message id space, the `reply_to`
    /// resolution). A comment is threaded under its
    /// post, not a free-standing chat message and not
    /// a quote: `reply_to` stays `None` for it, and
    /// any quote header a surface paints is borrowed
    /// display, never this linkage. `None` for every
    /// message that is not a comment.
    pub comment_parent: Option<MessageId>,
    /// Quoted sender display name as the wire stated it
    /// (`quoted_sender`); `None` when the quote names
    /// nobody or there is no quote. Surfaces resolve the
    /// loaded original first and fall back to this pair,
    /// so a quote whose original left the window still
    /// paints its real excerpt instead of a placeholder.
    pub quoted_sender: Option<String>,
    /// Quoted excerpt as the wire stated it
    /// (`quoted_body`), filtered at the backend boundary:
    /// a view-once or revoke payload in the quoted slot
    /// carries no excerpt here, and the live adapter
    /// drops the excerpt when the loaded original stands
    /// deleted or view-once. A quote whose original was
    /// deleted elsewhere and never loaded here can still
    /// state its old excerpt, the egui fallback rule.
    pub quoted_body: Option<String>,
    /// (emoji, count) reaction summary, core
    /// `Message.reactions` whole: every actor's standing
    /// reaction counts here, not only mine.
    pub reactions: Vec<(String, u32)>,
    /// My own standing reaction, when I reacted.
    pub my_reaction: Option<String>,
    /// Encoded media preview bytes the message itself
    /// carries: the wire thumbnail for an image (photo,
    /// video poster frame, or sticker still), document,
    /// or location map snapshot, upgraded in place to the
    /// fetched full photo pixels when that fetch lands.
    /// Shared behind an `Arc`, so snapshot clones are a
    /// refcount, never a copy of the picture. `None` for
    /// text and voice, for media whose payload carried no
    /// thumbnail, and always for view-once media, whose
    /// bytes are never stored on this model.
    pub media_bytes: Option<PhotoBytes>,
    /// View-once media. Its bytes are never stored,
    /// fetched, or painted from this model; surfaces show
    /// the labelled tile only.
    pub view_once: bool,
    /// The opened receipt for a view-once message has
    /// landed: the wire `played` or `played-self` receipt
    /// naming it, which is how the phone reports a
    /// view-once view to the sender and to the account's
    /// own linked devices. Only meaningful with
    /// `view_once`; the sealed row paints the faint
    /// opened receipt instead of the phone sentence, and
    /// no bytes ever stand behind either state.
    pub view_once_opened: bool,
    /// The sender edited this message; the bubble meta
    /// carries the native edited mark beside the time.
    pub edited: bool,
    /// Voice-note or audio-file length in whole
    /// seconds; 0 when the wire stated none. Only
    /// meaningful for [`MessageKind::Voice`] and
    /// [`MessageKind::Audio`].
    pub voice_secs: u32,
    /// Voice-note waveform preview bytes as the wire
    /// carried them (one level per bar), or the levels a
    /// local recording measured. `None` paints flat bars;
    /// a waveform is never invented for a note that
    /// carried none.
    pub voice_waveform: Option<Arc<[u8]>>,
    /// An incoming voice note already played in this
    /// client: the unplayed dot leaves and the waveform
    /// fills, the egui played record.
    pub voice_played: bool,
    /// Video length in whole seconds; 0 when the wire
    /// stated none. Only meaningful for
    /// [`MessageKind::Video`].
    pub video_secs: u32,
    /// Video announced size in bytes, the wire media
    /// size; 0 when the wire stated none. Only
    /// meaningful for [`MessageKind::Video`]. The tile
    /// chip states it beside the length, the native
    /// undownloaded tile.
    pub video_size_bytes: u64,
    /// The sender marked the clip as a GIF: it loops
    /// and wears the GIF badge, the wire `gifPlayback`.
    pub gif_playback: bool,
    /// The clip arrived as a round video note (the wire
    /// `ptvMessage` slot): the bubble is the round tile
    /// with no caption, and previews name it a video
    /// note, never an ordinary video.
    pub video_note: bool,
    /// Where the video's moving picture stands once its
    /// fetch lands; `None` while the poster is all the
    /// tile holds. Always `None` for view-once video,
    /// whose bytes a linked device is never served.
    pub video_source: Option<FetchedVideoSource>,
    /// Where the video fetch stands, for the viewer's
    /// loading and retry states.
    pub video_fetch: StatusMediaFetch,
    /// The poll standing; `Some` exactly for
    /// [`MessageKind::Poll`], whose body carries the
    /// question for previews, quotes and search.
    pub poll: Option<PollMessage>,
    /// The contact standing; `Some` exactly for
    /// [`MessageKind::Contact`], whose body carries
    /// the name for previews, quotes and search.
    pub contact: Option<ContactMessage>,
    /// The event standing; `Some` exactly for
    /// [`MessageKind::Event`], whose body carries the
    /// name for previews, quotes and search.
    pub event: Option<EventMessage>,
    /// The order standing; `Some` exactly for
    /// [`MessageKind::Order`].
    pub order: Option<OrderMessage>,
    /// The product standing; `Some` exactly for
    /// [`MessageKind::Product`].
    pub product: Option<ProductMessage>,
    /// The interactive standing; `Some` exactly for
    /// [`MessageKind::Buttons`], [`MessageKind::ListMsg`]
    /// and [`MessageKind::Carousel`].
    pub interactive: Option<InteractiveMessage>,
    /// The link preview the sender attached, when
    /// the wire carried one; `None` paints the body
    /// alone and nothing is fetched to fill it.
    pub link_preview: Option<LinkPreview>,
    /// Which official notice this is; `Some` exactly
    /// for [`MessageKind::Notice`].
    pub notice: Option<NoticeKind>,
}

impl Message {
    pub(crate) fn outgoing(id: u64, chat_id: u32, body: &str, sent_at: i64) -> Self {
        Self {
            id: MessageId(id),
            chat_id: ChatId(chat_id),
            sender: Sender::Me,
            sender_jid: None,
            kind: MessageKind::Text,
            body: body.to_owned(),
            display_body: None,
            mention_spans: Vec::new(),
            document_name: None,
            document_size_bytes: 0,
            document_page_count: None,
            sent_at,
            status: MessageStatus::Read,
            starred: false,
            kept: false,
            expires_at: 0,
            pinned: false,
            forwarded: false,
            forwarding_score: 0,
            deleted: false,
            reply_to: None,
            comment_parent: None,
            quoted_sender: None,
            quoted_body: None,
            reactions: Vec::new(),
            my_reaction: None,
            media_bytes: None,
            view_once: false,
            view_once_opened: false,
            edited: false,
            voice_secs: 0,
            voice_waveform: None,
            voice_played: false,
            video_secs: 0,
            video_size_bytes: 0,
            gif_playback: false,
            video_note: false,
            video_source: None,
            video_fetch: StatusMediaFetch::Ready,
            poll: None,
            contact: None,
            event: None,
            order: None,
            product: None,
            interactive: None,
            link_preview: None,
            notice: None,
        }
    }

    fn incoming(id: u64, chat_id: u32, sender: &str, body: &str, sent_at: i64) -> Self {
        Self {
            sender: Sender::Other(sender.to_owned()),
            status: MessageStatus::Delivered,
            ..Self::outgoing(id, chat_id, body, sent_at)
        }
    }

    #[must_use]
    pub fn is_outgoing(&self) -> bool {
        // A system row or an official notice is nobody's
        // outgoing message, even when the pin that
        // raised it was mine, the core `is_mine` rule.
        self.sender == Sender::Me && !matches!(self.kind, MessageKind::System | MessageKind::Notice)
    }

    /// Whether this message's disappearing timer has
    /// run out at `now` (unix seconds), the core
    /// `Message::is_expired` rule whole: a kept
    /// message stands past its timer, and a message
    /// with no timer (`expires_at` zero or negative,
    /// the corrupt-row shape) never expires. The
    /// expiry second itself is due, so a sweep at
    /// exactly `expires_at` takes the message.
    #[must_use]
    pub fn is_expired(&self, now: i64) -> bool {
        !self.kept && self.expires_at > 0 && self.expires_at <= now
    }

    /// The forwarded line the bubble head carries, and
    /// whether it is the many-times variant: driven by
    /// the message's own forward metadata, the plain
    /// label for a forwarded message and the many-times
    /// label once the forwarding score reaches the
    /// threshold, the egui `forwarded_label`. `None`
    /// when the message was not forwarded.
    #[must_use]
    pub fn forwarded_label(&self, locale: crate::i18n::Locale) -> Option<(&'static str, bool)> {
        if !self.forwarded {
            return None;
        }
        if self.forwarding_score >= FORWARDED_MANY_TIMES_THRESHOLD {
            Some((crate::i18n::t("message.forwarded_many", locale), true))
        } else {
            Some((crate::i18n::t("message.forwarded", locale), false))
        }
    }

    /// The text surfaces paint: the mention-resolved
    /// display body when one stands, else the raw body.
    #[must_use]
    pub fn display_text(&self) -> &str {
        self.display_body.as_deref().unwrap_or(&self.body)
    }

    /// The text a message search may match, the egui
    /// `visible_text` rule the archive index stores: a
    /// text body, a photo or video caption, a document's
    /// file name, or an unsupported message's payload
    /// label. Every other kind carries its name or
    /// question in the body for previews and quotes
    /// alone, and a deleted or view-once message matches
    /// nothing, so the loaded window, the session cache
    /// and the archive never disagree about a match.
    #[must_use]
    pub fn search_text(&self) -> Option<&str> {
        if self.deleted || self.view_once {
            return None;
        }
        match self.kind {
            MessageKind::Text
            | MessageKind::Image
            | MessageKind::Video
            | MessageKind::Buttons
            | MessageKind::ListMsg
            | MessageKind::Carousel
            | MessageKind::Product
            | MessageKind::Unsupported => Some(&self.body),
            MessageKind::Document => self.document_name.as_deref().filter(|name| !name.is_empty()),
            // An audio file searches by its file name
            // when one stands, else by the format label
            // its body carries.
            MessageKind::Audio => self
                .document_name
                .as_deref()
                .filter(|name| !name.is_empty())
                .or_else(|| (!self.body.is_empty()).then_some(self.body.as_str())),
            MessageKind::Voice
            | MessageKind::Sticker
            | MessageKind::Location
            | MessageKind::Contact
            | MessageKind::Poll
            | MessageKind::Event
            | MessageKind::Order
            | MessageKind::Unavailable
            | MessageKind::Notice
            | MessageKind::System => None,
        }
    }

    /// Whether the search text contains the trimmed,
    /// lowercased needle, the core matcher whole.
    #[must_use]
    pub fn matches_search(&self, needle: &str) -> bool {
        !needle.is_empty()
            && self.search_text().is_some_and(|text| field_matches_token(text, needle))
    }

    /// The media bytes a surface may paint for this
    /// message, or `None` when it must stand on its
    /// labelled tile. View-once media never paints from
    /// the model, even if bytes were attached by mistake:
    /// this is the one gate every tile reads through.
    #[must_use]
    pub fn paintable_media_bytes(&self) -> Option<&PhotoBytes> {
        if self.view_once {
            None
        } else {
            self.media_bytes.as_ref()
        }
    }

    /// The localized system chip label for a typed
    /// summary whose body is one of the backend
    /// classifier's fixed English labels, resolved
    /// through the catalog in `locale`: the batch 138
    /// pin, unpin, album and channel comment labels and
    /// every other fixed summary the classifier states
    /// (poll results, a sticker pack, a channel invite
    /// or update, the encrypted labels and the rest of
    /// the unhandled set). `None` for every other
    /// message and for a summary carrying its own
    /// words (a group invite's group name above all),
    /// whose body paints as stated.
    #[must_use]
    pub fn system_chip_label(&self, locale: crate::i18n::Locale) -> Option<&'static str> {
        if self.kind != MessageKind::System {
            return None;
        }
        self.typed_summary_key().map(|key| crate::i18n::t(key, locale))
    }

    /// The one door every typed summary localizes
    /// through: when this message's body is only the
    /// backend classifier's fixed English summary for
    /// its kind (a product with no title, a poll with
    /// no question, an event with no name, a GIF, a
    /// sticker, an audio format label, a carousel,
    /// buttons or a list with no words of their own, a
    /// system chip, an unsupported payload's kind
    /// label, an official notice sentence), the same
    /// summary in `locale`, resolved through the
    /// catalog. `None` when the body carries its own
    /// words (a caption, a question, a title, a group
    /// name), which paint as stated in every locale;
    /// the demo fixture's English words are its own and
    /// stand the same way. Standing fields decide
    /// where they can, so a poll whose question is
    /// literally the kind word keeps its question.
    #[must_use]
    pub fn typed_summary_label(&self, locale: crate::i18n::Locale) -> Option<String> {
        // The two summaries carrying a value inside the
        // label: an audio file's format and a business
        // notice naming the business.
        if self.kind == MessageKind::Audio && self.document_name.as_deref().is_none_or(str::is_empty) {
            if let Some(format) = self.body.strip_suffix(" audio file") {
                if matches!(format, "MP3" | "M4A" | "OGG" | "WAV" | "FLAC" | "AAC" | "WebM") {
                    return Some(crate::i18n::tf(
                        "conversation.summary_audio_format",
                        locale,
                        &[("format", format)],
                    ));
                }
            }
        }
        if self.kind == MessageKind::Notice {
            for (prefix, suffix, key) in [
                (
                    "This chat is with ",
                    "'s verified account. Click for more info.",
                    "conversation.summary_notice_biz_intro_verified",
                ),
                (
                    "",
                    " is no longer registered as a business account.",
                    "conversation.summary_notice_biz_no_longer",
                ),
                (
                    "",
                    " now uses Facebook and other companies to manage its WhatsApp \
                     conversations. Click to learn how this changes privacy in this chat.",
                    "conversation.summary_notice_biz_now_fb",
                ),
                (
                    "",
                    " now uses Facebook to manage its WhatsApp conversations. Click to learn \
                     how this changes privacy in this chat.",
                    "conversation.summary_notice_biz_now_self",
                ),
            ] {
                if let Some(name) = self
                    .body
                    .strip_prefix(prefix)
                    .and_then(|rest| rest.strip_suffix(suffix))
                    .filter(|name| !name.trim().is_empty())
                {
                    return Some(crate::i18n::tf(key, locale, &[("name", name)]));
                }
            }
        }
        // A labelled summary carries its fixed label
        // beside the words the sender stated (an
        // invite's name and caption, a live location
        // share's caption; the backend composition):
        // the label localizes and the own words stand
        // as stated, the audio format rule whole.
        if matches!(self.kind, MessageKind::System | MessageKind::Unsupported) {
            for (prefix, key) in [
                ("Group invite: ", "conversation.summary_group_invite"),
                ("Channel invite: ", "conversation.summary_channel_invite"),
                ("Live location: ", "conversation.summary_live_location"),
            ] {
                if let Some(words) =
                    self.body.strip_prefix(prefix).filter(|words| !words.trim().is_empty())
                {
                    return Some(format!("{}: {words}", crate::i18n::t(key, locale)));
                }
            }
        }
        self.typed_summary_key().map(|key| crate::i18n::t(key, locale).to_owned())
    }

    /// The contact card's detail line when it is a
    /// fixed summary instead of a number: the neutral
    /// card label, or the count a multi-contact share
    /// states, in `locale`. A real number stands as
    /// stated.
    #[must_use]
    pub fn contact_detail_label(&self, locale: crate::i18n::Locale) -> Option<String> {
        let phone = &self.contact.as_ref()?.phone;
        if phone == "Contact card" {
            return Some(crate::i18n::t("conversation.summary_contact_card", locale).to_owned());
        }
        let count = phone.strip_suffix(" contacts")?;
        count
            .parse::<u32>()
            .ok()
            .map(|_| crate::i18n::tf("business.contacts_many", locale, &[("count", count)]))
    }

    /// The catalog key of this message's fixed typed
    /// summary, the match [`Message::typed_summary_label`]
    /// and [`Message::system_chip_label`] share.
    fn typed_summary_key(&self) -> Option<&'static str> {
        let body = self.body.as_str();
        let key = match self.kind {
            // The classifier's fixed labels whole: the
            // typed summaries, the unhandled set an
            // unsupported payload names itself by, and
            // the invite and update fallbacks. A label
            // carrying its own words (a group or channel
            // name) matches nothing and stands.
            MessageKind::System | MessageKind::Unsupported => match body {
                "Pinned a message" => "conversation.system_pinned_message",
                "Unpinned a message" => "conversation.system_unpinned_message",
                "Album" => "conversation.system_album",
                "Channel comment" => "conversation.system_channel_comment",
                "Channel invite" => "conversation.summary_channel_invite",
                "Channel update" => "conversation.summary_channel_update",
                "Sticker pack" => "conversation.summary_sticker_pack",
                "Poll results" => "conversation.summary_poll_results",
                "Poll option added" => "conversation.summary_poll_option_added",
                "Scheduled call" => "conversation.summary_scheduled_call",
                "Scheduled call edited" => "conversation.summary_scheduled_call_edited",
                "Music" => "conversation.summary_music",
                "Group invite" => "conversation.summary_group_invite",
                "Deleted update" => "conversation.summary_deleted_update",
                "Live location" => "conversation.summary_live_location",
                "Encrypted message" => "conversation.summary_encrypted_message",
                "Encrypted reaction" => "conversation.summary_encrypted_reaction",
                "Encrypted response" => "conversation.summary_encrypted_response",
                "Unavailable message" => "conversation.summary_unavailable_message",
                "Reply" => "conversation.summary_reply",
                "Template message" => "conversation.summary_template_message",
                "Phone number request" => "conversation.summary_phone_number_request",
                "Location request" => "conversation.summary_location_request",
                "Payment" => "conversation.summary_payment",
                "Payment request" => "conversation.summary_payment_request",
                "Payment request cancelled" => "conversation.summary_payment_request_cancelled",
                "Payment request declined" => "conversation.summary_payment_request_declined",
                "Payment invite" => "conversation.summary_payment_invite",
                "Payment reminder" => "conversation.summary_payment_reminder",
                "Invoice" => "conversation.summary_invoice",
                "Conditionally revealed message" => {
                    "conversation.summary_conditionally_revealed"
                }
                "Status mention" => "conversation.summary_status_mention",
                "Group status" => "conversation.summary_group_status",
                "Question" => "conversation.summary_question",
                "Question answer" => "conversation.summary_question_answer",
                "Shared chat history" => "conversation.summary_shared_chat_history",
                "AI response" => "conversation.summary_ai_response",
                "Call" => "conversation.summary_call",
                "Message" => "conversation.summary_message",
                _ => return None,
            },
            MessageKind::Poll
                if body.is_empty()
                    || (body == "Poll"
                        && self.poll.as_ref().is_none_or(|poll| poll.question.is_empty())) =>
            {
                "starred.kind_poll"
            }
            MessageKind::Event if body == "Event canceled" => "event.canceled",
            MessageKind::Event
                if body.is_empty()
                    || (body == "Event"
                        && self.event.as_ref().is_none_or(|event| event.name.is_empty())) =>
            {
                "starred.kind_event"
            }
            MessageKind::Product
                if (body.is_empty() || body == "Product")
                    && self.product.as_ref().is_none_or(|product| product.title.is_empty()) =>
            {
                "business.product"
            }
            MessageKind::Order if body.is_empty() || body == "Order" => "business.order",
            MessageKind::Buttons if body.is_empty() || body == "Buttons" => {
                "conversation.summary_buttons"
            }
            MessageKind::ListMsg if body.is_empty() || body == "List" => {
                "conversation.summary_list"
            }
            MessageKind::Carousel if body.is_empty() || body == "Carousel" => "message.carousel",
            MessageKind::Contact
                if (body.is_empty() || body == "Contact card")
                    && self.contact.as_ref().is_none_or(|contact| contact.name.is_empty()) =>
            {
                "attach.contact"
            }
            MessageKind::Location if body == "Shared location" => {
                "conversation.summary_shared_location"
            }
            MessageKind::Location if body.is_empty() => "attach.location",
            MessageKind::Audio
                if self.document_name.as_deref().is_none_or(str::is_empty)
                    && ((body.is_empty() && self.voice_secs == 0) || body == "Audio" || body == "Audio file") =>
            {
                "message.audio_file"
            }
            MessageKind::Image if body == "Photo" => "message.photo",
            MessageKind::Video if body == "GIF" || (body == "Video" && self.gif_playback) => {
                "message.gif"
            }
            MessageKind::Video if body == "Video" && self.video_note => "message.video_note",
            MessageKind::Video if body == "Video" => "message.video",
            MessageKind::Voice if body == "Voice message" && self.voice_secs == 0 => {
                "voice.record_label"
            }
            MessageKind::Document
                if body == "Document"
                    && self.document_name.as_deref().is_none_or(str::is_empty) =>
            {
                "message.document"
            }
            MessageKind::Sticker if body.is_empty() || body == "Sticker" => "stickers.sticker",
            MessageKind::Notice => match body {
                "Notice" => "conversation.summary_notice",
                "You received a one-time passcode. For added security, you can only see it \
                 on your primary device for WhatsApp. Learn more" => {
                    "conversation.summary_otp_notice"
                }
                "Messages and calls are end-to-end encrypted." => {
                    "conversation.summary_notice_encryption"
                }
                "Messages and calls are now end-to-end encrypted." => {
                    "conversation.summary_notice_encryption_now"
                }
                "AI from Meta receives messages to improve AI quality and generate messages \
                 for this business. Click to learn more" => {
                    "conversation.summary_notice_meta_ai_1p"
                }
                "This AI is from a third-party developer. Meta receives your AI chats to \
                 improve its AI quality. Tap to learn more" => {
                    "conversation.summary_notice_meta_ai_3p"
                }
                "This business uses a secure service from Meta to manage this chat. Click to \
                 learn more." => "conversation.summary_notice_biz_platform_fb",
                "This business works with other companies to manage this chat. Click to learn \
                 more." => "conversation.summary_notice_biz_platform_bsp",
                "This business is now using a secure service from Meta to manage this chat. \
                 Click to learn more." => "conversation.summary_notice_biz_platform_now_fb",
                "This business is now working with other companies to manage this chat. Click \
                 to learn more." => "conversation.summary_notice_biz_platform_now_bsp",
                "This chat is with a business account. Click for more info." => {
                    "conversation.summary_notice_biz_intro"
                }
                "This chat is with a business account that uses Facebook and other companies \
                 to manage its WhatsApp conversations. Click to learn more about privacy in \
                 this chat." => "conversation.summary_notice_biz_unverified_fb",
                "This chat is with a business account. Click to learn more about privacy in \
                 this chat." => "conversation.summary_notice_biz_unverified",
                "This chat is with a business account that uses Facebook to manage its \
                 WhatsApp conversations. Click to learn more about privacy in this chat." => {
                    "conversation.summary_notice_biz_unverified_self"
                }
                _ => return None,
            },
            _ => return None,
        };
        Some(key)
    }

    /// One-line preview used by the chat list, with a media label when the
    /// body alone would not describe the message. Kind labels read in
    /// `locale`; surfaces with a locale call this, internal excerpts
    /// keep the source-locale [`Message::preview`].
    #[must_use]
    pub fn preview_in(&self, locale: crate::i18n::Locale) -> String {
        let label = |key: &'static str| -> &'static str { crate::i18n::t(key, locale) };
        if self.deleted {
            return label("message.deleted").to_owned();
        }
        if self.kind == MessageKind::Unavailable {
            // The placeholder sentence is the whole
            // preview, the core preview rule: the body
            // is empty and nothing else may stand for
            // content that never decrypted.
            return label("message.undecryptable").to_owned();
        }
        if self.view_once {
            // Sealed media previews by kind alone: the
            // caption is sealed content and never rides a
            // chat-list row, a quote or a search snippet.
            return match self.kind {
                MessageKind::Image => label("message.photo").to_owned(),
                MessageKind::Video if self.video_note => label("message.video_note").to_owned(),
                // A GIF rides the wire as a video with
                // gif playback and previews as a GIF,
                // the gallery kind whole, never as an
                // ordinary video.
                MessageKind::Video if self.gif_playback => label("message.gif").to_owned(),
                MessageKind::Video => label("message.video").to_owned(),
                MessageKind::Voice => label("voice.record_label").to_owned(),
                MessageKind::Audio => label("message.audio_file").to_owned(),
                MessageKind::Document => label("message.document").to_owned(),
                MessageKind::Sticker => label("stickers.sticker").to_owned(),
                MessageKind::Text
                | MessageKind::Location
                | MessageKind::Contact
                | MessageKind::Unsupported
                | MessageKind::Poll
                | MessageKind::Event
                | MessageKind::Order
                | MessageKind::Product
                | MessageKind::Buttons
                | MessageKind::ListMsg
                | MessageKind::Carousel
                | MessageKind::Unavailable
                | MessageKind::Notice
                | MessageKind::System => label("view_once.label").to_owned(),
            };
        }
        // A typed summary previews as its localized
        // label alone, the one door every surface
        // reads: no kind prefix repeating the label
        // (Product: Product) and no backend English on
        // an Indonesian row. A body carrying its own
        // words falls through to the painted rules.
        if let Some(summary) = self.typed_summary_label(locale) {
            return summary;
        }
        // Previews read the painted text: mention display
        // names in place of wire numbers, rich markers
        // dropped the way WhatsApp drops them in a snippet.
        let painted = crate::rich_text::plain_text(self.display_text(), &self.mention_spans);
        match self.kind {
            MessageKind::Text => painted,
            MessageKind::Image => labelled(label("message.photo"), &painted),
            MessageKind::Video if self.video_note => {
                labelled(label("message.video_note"), &painted)
            }
            MessageKind::Video if self.gif_playback => labelled(label("message.gif"), &painted),
            MessageKind::Video => labelled(label("message.video"), &painted),
            MessageKind::Voice => {
                if self.voice_secs > 0 {
                    labelled(label("voice.record_label"), &voice_duration_label(self.voice_secs))
                } else {
                    labelled(label("voice.record_label"), &painted)
                }
            }
            MessageKind::Audio => {
                let detail = if let Some(name) =
                    self.document_name.as_deref().filter(|name| !name.is_empty())
                {
                    name.to_owned()
                } else if !painted.is_empty() {
                    painted.clone()
                } else if self.voice_secs > 0 {
                    voice_duration_label(self.voice_secs)
                } else {
                    String::new()
                };
                labelled(label("message.audio_file"), &detail)
            }
            MessageKind::Document => labelled(
                label("message.document"),
                if painted.is_empty() {
                    self.document_name.as_deref().unwrap_or("")
                } else {
                    &painted
                },
            ),
            // A sticker previews by its kind alone: it
            // carries no caption for a snippet to state,
            // the core PreviewMedia sticker label whole.
            MessageKind::Sticker => label("stickers.sticker").to_owned(),
            MessageKind::Location => labelled(label("attach.location"), &painted),
            // A poll and an event preview under their
            // kind label beside the question and the
            // name the body carries, the core
            // PreviewMedia poll and event labels whole:
            // bare, the question reads as a text the
            // sender typed. A canceled event previews
            // as canceled, the egui body rule, never
            // under the name of a gathering that will
            // not happen.
            MessageKind::Poll => labelled(label("starred.kind_poll"), &painted),
            MessageKind::Event if self.event.as_ref().is_some_and(|event| event.canceled) => {
                label("event.canceled").to_owned()
            }
            MessageKind::Event => labelled(label("starred.kind_event"), &painted),
            MessageKind::Product => labelled(label("business.product"), &painted),
            MessageKind::Contact
            | MessageKind::Unsupported
            | MessageKind::Order
            | MessageKind::Buttons
            | MessageKind::ListMsg
            | MessageKind::Carousel
            | MessageKind::Unavailable
            | MessageKind::Notice => painted,
            // A typed summary previews under the same
            // localized label its chip paints; a summary
            // carrying its own words keeps them.
            MessageKind::System => self
                .system_chip_label(locale)
                .map_or(painted, str::to_owned),
        }
    }

    /// [`Message::preview_in`] in the source locale, for
    /// internal excerpts that never paint as UI text.
    #[must_use]
    pub fn preview(&self) -> String {
        self.preview_in(crate::i18n::Locale::En)
    }
}

/// A voice note's length the way the bubble states it:
/// minutes, then two-digit seconds.
#[must_use]
pub fn voice_duration_label(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// How long a pin lasts, the wire `PinDuration` set the
/// native pin sheet offers, in sheet order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinDuration {
    Hours24,
    Days7,
    Days30,
}

/// The six quick reactions at the message menu's top, the
/// native strip set the egui `QUICK_REACTIONS` carries.
pub const QUICK_REACTIONS: [&str; 6] =
    ["\u{1f44d}", "\u{2764}\u{fe0f}", "\u{1f602}", "\u{1f62e}", "\u{1f622}", "\u{1f64f}"];

/// Whether two reaction glyphs are the one reaction:
/// the variation selector (U+FE0F) is presentation,
/// not identity, so the bare heart some clients send
/// (U+2764) and the emoji-presentation heart the quick
/// strip sends (U+2764 U+FE0F) toggle, highlight and
/// tally as one, the fold the tally paint already
/// applies. A glyph of selectors alone names no
/// reaction and matches nothing.
#[must_use]
pub fn same_reaction(a: &str, b: &str) -> bool {
    a.chars().any(|c| c != '\u{fe0f}')
        && a.chars()
            .filter(|c| *c != '\u{fe0f}')
            .eq(b.chars().filter(|c| *c != '\u{fe0f}'))
}

fn adjust_tally(out: &mut Vec<(String, u32)>, emoji: &str, delta: i64) {
    if let Some(entry) = out.iter_mut().find(|(e, _)| same_reaction(e, emoji)) {
        entry.1 = i64::from(entry.1).saturating_add(delta).clamp(0, i64::from(u32::MAX)) as u32;
    } else if delta > 0 {
        out.push((emoji.to_owned(), delta.min(i64::from(u32::MAX)) as u32));
    }
    out.retain(|(_, n)| *n > 0);
}

/// My tap on a reaction against the standing tally, the
/// core `rich::apply_my_reaction` rule: tapping my
/// standing emoji clears it, tapping another moves my
/// count. Returns the new tally and my new standing.
#[must_use]
pub fn apply_my_reaction(
    reactions: &[(String, u32)],
    current_mine: Option<&str>,
    tapped: &str,
) -> (Vec<(String, u32)>, Option<String>) {
    let mut out: Vec<(String, u32)> = reactions.to_vec();
    if current_mine.is_some_and(|mine| same_reaction(mine, tapped)) {
        adjust_tally(&mut out, tapped, -1);
        return (out, None);
    }
    if let Some(old) = current_mine {
        adjust_tally(&mut out, old, -1);
    }
    adjust_tally(&mut out, tapped, 1);
    (out, Some(tapped.to_owned()))
}

/// One other actor's reaction change against the tally:
/// their previous standing (when this session knows it)
/// leaves, the new one (empty clears) joins. An actor
/// whose previous standing is unknown only adds, which
/// is the history-snapshot boundary the egui accounting
/// shares: the snapshot tally already counts them, so a
/// first-seen change from a known tally can over-count
/// until the next upsert re-states it.
#[must_use]
pub fn apply_actor_reaction(
    reactions: &[(String, u32)],
    previous: Option<&str>,
    next: &str,
) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = reactions.to_vec();
    if previous.is_some_and(|old| same_reaction(old, next)) {
        return out;
    }
    if let Some(old) = previous {
        adjust_tally(&mut out, old, -1);
    }
    if !next.is_empty() {
        adjust_tally(&mut out, next, 1);
    }
    out
}

fn labelled(label: &str, body: &str) -> String {
    if body.is_empty() {
        label.to_owned()
    } else {
        format!("{label}: {body}")
    }
}

/// Chat list filter chips, mirroring the native set plus the archive view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatFilter {
    #[default]
    All,
    Unread,
    Favorites,
    Groups,
    Archived,
}

impl ChatFilter {
    #[must_use]
    pub fn matches(self, chat: &Chat) -> bool {
        // Locked chats stand in no ordinary list, the
        // egui folder rule; the folder itself lists them
        // through its own gate, never a filter chip.
        if chat.locked {
            return false;
        }
        // Channels live in the Channels list, not in the
        // chat lists, the egui filter rule: a channel
        // passes only the Archived destination, where an
        // archived channel lands in its state folder.
        if chat.is_channel() {
            return self == Self::Archived && chat.archived;
        }
        match self {
            Self::All => !chat.archived,
            Self::Unread => !chat.archived && chat.unread_count > 0,
            Self::Favorites => !chat.archived && chat.favorite,
            Self::Groups => !chat.archived && chat.is_group(),
            Self::Archived => chat.archived,
        }
    }

    /// Whether a chat stands in this filter's list under
    /// a chat-list search: [`ChatFilter::matches`], plus
    /// the WA Web rule the egui `filter_chats` carries. A
    /// typed query on the plain (All) list also matches
    /// an archived chat, because the Archived panel
    /// carries no search control and the plain search is
    /// the one path that finds an archived chat by
    /// title; the unsearched list still hides it and a
    /// kind-filtered search still does. Locked chats
    /// and channels never surface here: locked chats
    /// live behind the lock code, and channels live
    /// under their own preset.
    #[must_use]
    pub(crate) fn matches_search(self, chat: &Chat, searching: bool) -> bool {
        self.matches(chat)
            || (self == Self::All
                && searching
                && chat.archived
                && !chat.locked
                && !chat.is_channel())
    }
}

/// The words of one chat-list search query, lowercased:
/// the egui `filter_chats` token rule, a multi-word
/// query matching word by word in any order, each word
/// against any searchable field, so "johnson mike" and
/// a name plus a word from the preview both find the
/// chat the way the native search does.
#[must_use]
pub(crate) fn search_tokens(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Whether `field` contains the already-lowercased
/// `token`, case-insensitively, with the exact answer
/// `field.to_lowercase().contains(token)` gives and
/// none of its allocation on the common paths: an
/// exact hit answers at once, an ASCII field folds by
/// byte comparison in place, and only a non-ASCII
/// field that missed exactly pays for the folded copy.
/// Search runs this over every cached body on the
/// render path, so folding each body first stood a
/// full copy of the message cache in front of every
/// frame a query was standing.
#[must_use]
pub(crate) fn field_matches_token(field: &str, token: &str) -> bool {
    if field.contains(token) {
        return true;
    }
    if field.is_ascii() {
        if !token.is_ascii() || token.is_empty() || field.len() < token.len() {
            return false;
        }
        // Fold into a stack buffer and let the string
        // search run its memchr prefilter over the
        // folded bytes: the heap fold this replaced
        // measured faster than any per-position walk,
        // and the buffer keeps its speed without its
        // allocation. A field past the buffer folds on
        // the heap, the rare long body.
        let mut buffer = [0_u8; 512];
        if field.len() <= buffer.len() {
            buffer[..field.len()].copy_from_slice(field.as_bytes());
            buffer[..field.len()].make_ascii_lowercase();
            return std::str::from_utf8(&buffer[..field.len()])
                .is_ok_and(|folded| folded.contains(token));
        }
        return field.to_ascii_lowercase().contains(token);
    }
    field.to_lowercase().contains(token)
}

/// The mask of `tokens` standing in `text`, folded
/// into `standing`: bit `i` answers token `i`. Only
/// the tokens not already standing are searched, so
/// a chat whose first body carries the whole query
/// never rescans its remaining bodies for it. Callers
/// keep `tokens` at 64 or fewer; past that the mask
/// cannot name every token and the field-list rule
/// answers instead.
#[must_use]
pub(crate) fn token_mask_for_text(text: &str, tokens: &[String], standing: u64) -> u64 {
    let mut mask = standing;
    for (index, token) in tokens.iter().enumerate() {
        if mask & (1_u64 << index) == 0 && field_matches_token(text, token) {
            mask |= 1_u64 << index;
        }
    }
    mask
}

/// Every token standing, the full mask for `tokens`
/// at 64 or fewer.
#[must_use]
pub(crate) fn full_token_mask(tokens: &[String]) -> u64 {
    if tokens.len() >= 64 {
        u64::MAX
    } else {
        (1_u64 << tokens.len()) - 1
    }
}

/// Whether one chat answers a tokenised search whose
/// body half already stands as `body_mask`: the title,
/// the roster preview and its sender, and the cached
/// last message's preview in both catalog locales and
/// its sender answer the rest, the
/// `DemoModel::chat_matches_search` field rule whole.
/// The roster preview stands only while it can still
/// name the newest activity: no cached message behind
/// it, the cached last message's own preview, or an
/// activity past the cache. A preview an edit, revoke
/// or delete left behind matches nothing, so sealed
/// or gone text never surfaces a row. Fields are read
/// borrowed and the search stops the moment every
/// token stands, so the owned previews are built only
/// for a chat the cheap fields left undecided.
#[must_use]
pub(crate) fn chat_matches_search_masked(
    chat: &Chat,
    tokens: &[String],
    last: Option<&Message>,
    body_mask: u64,
) -> bool {
    let full = full_token_mask(tokens);
    let mut mask = token_mask_for_text(&chat.name, tokens, body_mask);
    if mask == full {
        return true;
    }
    // The last preview builds once and answers both
    // the stale-preview gate and its own field: per
    // chat it stood built three times on the search
    // path, an allocation each.
    let last_preview = last.map(Message::preview);
    let preview_stands = match (last, &last_preview) {
        (Some(message), Some(preview)) => {
            chat.preview == *preview || chat.last_activity > message.sent_at
        }
        _ => true,
    };
    if preview_stands {
        mask = token_mask_for_text(&chat.preview, tokens, mask);
        if let Some(sender) = &chat.preview_sender {
            mask = token_mask_for_text(sender, tokens, mask);
        }
        if mask == full {
            return true;
        }
    }
    if let Some(last) = last {
        if let Some(preview) = &last_preview {
            mask = token_mask_for_text(preview, tokens, mask);
        }
        if mask != full {
            mask = token_mask_for_text(&last.preview_in(crate::i18n::Locale::Id), tokens, mask);
        }
        if mask != full {
            if let Sender::Other(sender) = &last.sender {
                mask = token_mask_for_text(sender, tokens, mask);
            }
        }
    }
    mask == full
}

// ---------------------------------------------------------------------------
// Status, channels, communities, calls
// ---------------------------------------------------------------------------

/// What one status update carries, the wire
/// `LiveStatus.kind` facts the status surfaces paint:
/// text on its picked background, photo and video with
/// their caption in [`StatusUpdate::caption`], voice by
/// length, anything else by its typed label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusKind {
    Text {
        /// The stage background the author picked, as an
        /// ARGB word; `None` rests on the accent.
        background_argb: Option<u32>,
        /// Protocol font value; the wire status carries
        /// none back, so a received text status rests at
        /// the default font and only a post made here
        /// states its pick.
        font: u8,
    },
    Photo,
    Video {
        /// Recorded length in seconds; 0 unknown.
        seconds: u32,
    },
    Voice {
        /// Recorded length in seconds; 0 unknown.
        seconds: u32,
    },
    /// A payload the viewer cannot present, by the typed
    /// label the backend recorded.
    Other(String),
}

impl Default for StatusKind {
    fn default() -> Self {
        Self::Text { background_argb: None, font: 0 }
    }
}

/// Where one status update's media bytes stand, so the
/// viewer paints loading, the picture, or the failure
/// with its retry, never a fabricated image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusMediaFetch {
    /// Bytes are here, or the kind carries none.
    #[default]
    Ready,
    /// No bytes yet and no fetch asked: a shown item
    /// asks once.
    Idle,
    /// The fetch is in flight.
    Loading,
    /// The fetch failed; only the retry gesture re-asks.
    Failed,
}

/// Who can see my status: the four native audiences, in
/// the account record's own spellings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StatusAudienceMode {
    /// Every saved contact.
    #[default]
    Contacts,
    /// My contacts except the list.
    Except,
    /// Only the list.
    ShareWith,
    /// Close friends: the list, its own native row.
    CloseFriends,
}

impl StatusAudienceMode {
    /// The account record's spelling (`SetStatusPrivacy`).
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Contacts => "contacts",
            Self::Except => "except",
            Self::ShareWith => "share_with",
            Self::CloseFriends => "close_friends",
        }
    }

    /// Parses the record's spelling; unknown rests at
    /// contacts, the protocol default.
    #[must_use]
    pub fn from_wire(value: &str) -> Self {
        match value {
            "except" => Self::Except,
            "share_with" => Self::ShareWith,
            "close_friends" => Self::CloseFriends,
            _ => Self::Contacts,
        }
    }

    /// The per-post privacy spelling the library takes.
    /// It has no close-friends value: the allow list is
    /// its faithful form, because the recipient list
    /// already names exactly the close friends.
    #[must_use]
    pub const fn post_privacy(self) -> &'static str {
        match self {
            Self::Contacts => "contacts",
            Self::Except => "denylist",
            Self::ShareWith | Self::CloseFriends => "allowlist",
        }
    }
}

/// The account's status-privacy record: audience, its
/// list of contact addresses, and the cross-post flags.
/// The same record the phone edits; a post's recipient
/// list is computed from it at post time.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatusAudience {
    pub mode: StatusAudienceMode,
    /// The list audience's contact addresses.
    pub list: Vec<String>,
    /// Also share to Facebook.
    pub share_facebook: bool,
    /// Also share to Instagram.
    pub share_instagram: bool,
}

impl StatusAudience {
    /// How many people the list names. The standing list
    /// can carry one person twice once adoption resolves
    /// each recorded form to the canonical contact, and
    /// the recipient list already drops the repeat, so a
    /// count surface reads people, never entries.
    #[must_use]
    pub fn list_count(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        self.list.iter().filter(|id| seen.insert(id.as_str())).count()
    }

    /// The recipient list this audience computes from the
    /// account's status contacts: contacts takes everyone,
    /// except takes everyone minus the list, share-with
    /// and close friends take exactly the list in its own
    /// order with duplicates dropped. The egui
    /// `status_audience` rule whole.
    #[must_use]
    pub fn recipients(&self, contacts: &[String]) -> Vec<String> {
        match self.mode {
            StatusAudienceMode::Except => {
                contacts.iter().filter(|id| !self.list.contains(id)).cloned().collect()
            }
            StatusAudienceMode::ShareWith | StatusAudienceMode::CloseFriends => {
                let mut out: Vec<String> = Vec::new();
                for id in &self.list {
                    if !out.contains(id) {
                        out.push(id.clone());
                    }
                }
                out
            }
            StatusAudienceMode::Contacts => contacts.to_vec(),
        }
    }
}

/// One viewer of one of my own status updates, from the
/// read receipt the broadcast carried: the viewer's
/// address identity (the wire JID live, the demo roster
/// name in demo) and when they viewed it, in the model's
/// minute clock like [`StatusUpdate::posted_at`]. The
/// surface resolves the display name; the raw address
/// never paints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusViewer {
    pub address: String,
    pub viewed_at: i64,
}

/// Where a video's moving picture stands once its fetch
/// lands: the cache file a regular video streams to, or
/// memory for bytes that never touch disk. The shell
/// hands it to the shared video player as-is. A status
/// update and a conversation message carry the same
/// shape, so they share the type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchedVideoSource {
    /// A fetched cache file.
    File(std::path::PathBuf),
    /// Bytes held in memory.
    Bytes(PhotoBytes),
}

/// The status surface's name for [`FetchedVideoSource`].
pub type StatusVideoSource = FetchedVideoSource;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusUpdate {
    pub id: StatusId,
    pub author: String,
    /// The author's address identity: the wire JID live,
    /// the demo roster name in demo. Grouping, muting and
    /// the audience list key on it, never the display
    /// name alone.
    pub author_address: String,
    /// What the update carries.
    pub kind: StatusKind,
    /// The text body, or a media caption; empty when the
    /// post carries no words.
    pub caption: String,
    /// Fetched media bytes (a photo's pixels, an own
    /// post's local copy), shared like message media.
    pub media_bytes: Option<PhotoBytes>,
    /// The embedded preview (a photo at preview fidelity,
    /// a video's poster frame), painted until the full
    /// bytes land.
    pub thumbnail: Option<PhotoBytes>,
    /// Where the media bytes stand.
    pub media_fetch: StatusMediaFetch,
    /// A video status's fetched source, once it lands;
    /// `None` while the poster is all the stage holds.
    pub video_source: Option<StatusVideoSource>,
    /// Reaction tallies on an own update, emoji and count.
    pub reactions: Vec<(String, u32)>,
    /// Who viewed an own update, oldest view first, from
    /// broadcast read receipts. Feed updates carry none:
    /// only the author is told.
    pub viewers: Vec<StatusViewer>,
    pub posted_at: i64,
    pub seen: bool,
    pub author_muted: bool,
    /// This account posted it. Own updates live apart
    /// from the feed (`DemoModel::own_statuses`, the
    /// native My status row), never inside it: they carry
    /// no seen state of their own and never count toward
    /// the unseen badge.
    pub own: bool,
    /// My reaction on this update, when one stands. The
    /// wire `LiveStatus.my_reaction`, first glyph; the
    /// viewer's heart paints active from it.
    pub my_reaction: Option<char>,
}

/// This account's standing in one channel, the wire
/// `LiveChannelRole` whole. Guest is the only unfollowed
/// standing; admin and owner keep the admin surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChannelRole {
    #[default]
    Guest,
    Follower,
    Admin,
    Owner,
}

impl ChannelRole {
    #[must_use]
    pub const fn can_post(self) -> bool {
        matches!(self, Self::Admin | Self::Owner)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub id: ChannelId,
    pub name: String,
    pub description: String,
    /// Whether this account follows the channel, kept in
    /// step with `role` (guest is the only unfollowed
    /// standing) for the roster readers.
    pub following: bool,
    pub role: ChannelRole,
    pub followers: u64,
    pub verified: bool,
    pub unread_count: u32,
    pub muted: bool,
    /// Follower-activity notifications muted (admins and
    /// owners only, the wire `follower_muted`).
    pub follower_muted: bool,
    /// Favorite on the account: the roster chat row's
    /// favorite flag, which `FavoritesSync` seeds and the
    /// `ChatAction` favorite write moves, the egui rule.
    pub favorite: bool,
    /// Blocked on the account: the same `Blocklist` set the
    /// contact rows read, keyed by the newsletter JID.
    pub blocked: bool,
    /// Archived on the account: the roster chat row's
    /// archive flag, which the live snapshot merges in
    /// like `favorite`. Archived channels stand in the
    /// archive folder, off the followed list and out of
    /// its unread badge, the egui rule.
    pub archived: bool,
    /// The invite code (`whatsapp.com/channel/<code>`),
    /// when the server reports one; sharing copies the
    /// link built from it and invents none without it.
    pub invite_code: Option<String>,
    /// The roster chat row carrying this channel's posts,
    /// when the backend has filed one. The channel and
    /// chat id spaces are separate, so the link is data,
    /// never an id equality guess.
    pub chat_id: Option<ChatId>,
    /// Wall minutes the channel was created, on the
    /// model's local grid like `last_activity`; 0 while
    /// the server has not reported one, and the info
    /// page then paints no creation row (the egui dock
    /// rule).
    pub created_at: i64,
    pub last_post: String,
    pub last_activity: i64,
}

/// One channel's info-fetch payload beyond the plain
/// metadata: the facts the wire `FetchChannelInfo`
/// answers for the info page, the port spelling of the
/// backend's `LiveChannelInfo` tail. Only admins and
/// owners are answered either fact; everyone else keeps
/// the empty record and the page paints neither row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChannelInfo {
    /// How many admins the channel has, when answered.
    pub admin_count: Option<u32>,
    /// A sample of follower display names, one bounded
    /// server page; blank names ride along and the
    /// surface skips them, the egui dock rule.
    pub follower_names: Vec<String>,
}

/// What one channel post carries, the port vocabulary
/// behind the channels stream. Poll posts carry their
/// standing in [`ChannelPost::poll`]; media posts carry
/// preview bytes when the backend holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChannelPostKind {
    #[default]
    Text,
    Image,
    Video,
    Voice,
    Document,
    /// A sticker update: bare artwork at sticker
    /// size, never a photo tile.
    Sticker,
    Poll,
    Unsupported,
}

/// One poll option's standing on a channel poll post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelPollOption {
    pub label: String,
    pub votes: u32,
    pub selected: bool,
}

/// A channel poll post's standing, caller-resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelPoll {
    pub question: String,
    pub options: Vec<ChannelPollOption>,
    pub multiple: bool,
}

/// One channel update as the port reports it. The id is
/// opaque to surfaces: the demo backend names its one
/// standing post, the live adapter names the interned
/// message, and only the backend that minted it resolves
/// it back for a vote or a revoke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelPost {
    pub id: String,
    pub kind: ChannelPostKind,
    pub body: String,
    pub sent_at: i64,
    pub media_bytes: Option<PhotoBytes>,
    /// Video or voice length in whole seconds; 0 when the
    /// wire stated none or the kind carries no duration.
    /// The stream tile states it like the egui bubble.
    pub duration_secs: u32,
    /// A document post's file name, apart from its caption
    /// in `body`; `None` for other kinds and unnamed files.
    pub document_name: Option<String>,
    pub reactions: Vec<(String, u32)>,
    pub my_reaction: Option<String>,
    pub poll: Option<ChannelPoll>,
    pub views: Option<u64>,
    /// The post was edited after posting.
    pub edited: bool,
}

/// One member of a community's parent group, as the
/// linked-participants report (or the parent member list
/// fallback) carries them: address, display label, admin
/// flag and the member's own label. The egui `MemberRow`
/// shape minus photo and detail, which the port does not
/// carry yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityMember {
    pub address: String,
    pub label: String,
    pub admin: bool,
    pub member_label: Option<String>,
}

/// A subgroup of a community this account has not joined:
/// no roster chat stands behind it, so the row carries
/// its own title and reported member count. Its id is
/// interned like a chat id so joining files the roster
/// row under the same identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityOtherGroup {
    pub id: ChatId,
    pub name: String,
    pub member_count: Option<u32>,
    /// The subgroup's avatar tint seed, derived from
    /// its wire identity where one stands so the row
    /// wears the tint its roster chat will wear once
    /// joined; the seeded demo row, which states no
    /// identity, keeps its name seed.
    pub avatar_seed: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Community {
    pub id: CommunityId,
    pub name: String,
    /// The community description, when reported. Never
    /// the announcement preview relabelled.
    pub description: Option<String>,
    pub member_count: u32,
    pub unread_count: u32,
    /// The announcement group's latest preview text, empty
    /// when none is known.
    pub announcement: String,
    /// The announcement (parent) group's chat, when the
    /// roster carries it. `None` in the seeded demo data,
    /// whose announcement row has no chat behind it.
    pub announcement_chat: Option<ChatId>,
    /// Joined subgroups, as roster chat ids.
    pub groups: Vec<ChatId>,
    /// Subgroups this account can still join.
    pub other_groups: Vec<CommunityOtherGroup>,
    /// The parent group's members; empty until fetched
    /// (and in surfaces that never asked).
    pub members: Vec<CommunityMember>,
    /// Whether this account admins the community. Gates
    /// every management control, the egui rule.
    pub own_admin: bool,
    /// The community invite link, once fetched. A reset
    /// dispatch clears it at once so a revoked link never
    /// stays copyable.
    pub invite_link: Option<String>,
    /// Groups that could be linked in: own-admin groups
    /// carrying no community of their own.
    pub link_candidates: Vec<ChatId>,
    pub last_activity: i64,
}

impl Community {
    /// A community with no structure learned yet: the
    /// shape a fresh overview or a demo create starts
    /// from, filled in as answers land.
    #[must_use]
    pub fn bare(id: CommunityId, name: String) -> Self {
        Self {
            id,
            name,
            description: None,
            member_count: 0,
            unread_count: 0,
            announcement: String::new(),
            announcement_chat: None,
            groups: Vec::new(),
            other_groups: Vec::new(),
            members: Vec::new(),
            own_admin: false,
            invite_link: None,
            link_candidates: Vec::new(),
            last_activity: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallKind {
    Audio,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallDirection {
    Incoming,
    Outgoing,
    Missed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub id: CallId,
    pub peer: String,
    pub kind: CallKind,
    pub direction: CallDirection,
    pub started_at: i64,
    /// `None` for missed calls.
    pub duration_seconds: Option<u32>,
}

/// One label definition with the chats and messages
/// carrying it, the wire `LiveLabel` plus its associations
/// folded into one row: labels are synced account state
/// keyed by an opaque id, the color is the synced palette
/// index, and `chat_ids` names only chats the roster knows.
/// `predefined_id` and `list_type` are the wire
/// classification the sync carried (`LabelEdited`), kept
/// whole so the filter dropdown can tell a custom list
/// from a built-in kind or a predefined business label,
/// the egui `is_custom_list` rule; neither is ever guessed
/// from the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub id: String,
    pub name: String,
    pub color: i32,
    pub chat_ids: Vec<ChatId>,
    /// Messages carrying this label, for the bubble tag
    /// strip (the egui `message_tags` rule).
    pub message_ids: Vec<MessageId>,
    pub predefined_id: Option<i32>,
    pub list_type: Option<i32>,
}

impl Label {
    /// Whether this label is a custom list: the protocol's
    /// own classification, the egui `is_custom_list` rule
    /// whole. A modern custom list carries `list_type` 5, a
    /// legacy one omits the kind and has no predefined id,
    /// and every other kind is a built-in or predefined
    /// business label, never a list the user made. The
    /// Meta AI system list is never custom either, the
    /// whatsapp-rust `ChatLabel::is_custom` rule, matching
    /// the store predicate over the one shared
    /// [`core::model::META_AI_LIST_ID`].
    #[must_use]
    pub fn is_custom_list(&self) -> bool {
        self.id != core::model::META_AI_LIST_ID
            && match self.list_type {
                Some(5) => true,
                None | Some(0) => self.predefined_id.is_none(),
                Some(_) => false,
            }
    }
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    Light,
    #[default]
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privacy {
    Everyone,
    MyContacts,
    Nobody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub profile_name: String,
    pub about: String,
    /// Emoji riding the About, empty for none. The wire
    /// `UpdateOwnProfile` carries it beside the About
    /// text; the read-back carries neither it nor the
    /// duration, so the live adapter persists both in
    /// the slot settings document under the egui
    /// `my_about_emoji` / `my_about_expiry_secs` keys.
    pub about_emoji: String,
    /// About lifetime in seconds from the save; `None`
    /// is "until I change it", the native last choice.
    pub about_expiry_secs: Option<u64>,
    /// The own account's encoded profile photo bytes, when
    /// the backend read one back (`OwnProfile.photo`).
    pub own_photo: Option<PhotoBytes>,
    /// The account's own @username without the `@`,
    /// as the backend read it back (`OwnProfile.username`).
    /// Read-only in this client: the backend contract
    /// carries no username edit command, so the profile
    /// page displays it and never offers to change it.
    pub username: Option<String>,
    /// Whether that handle stands reserved, as the
    /// backend read it back
    /// (`OwnProfile.username_reserved`). The profile
    /// page labels the row reserved only on this proof.
    pub username_reserved: bool,
    pub theme: Theme,
    /// The granular local notification switches
    /// (Settings > Notifications), the egui
    /// `notify_messages` family. Local app preferences:
    /// no wire command carries them, the live adapter
    /// persists them beside the session (see live.rs).
    pub notify_messages: bool,
    pub notify_groups: bool,
    pub notify_status: bool,
    pub notify_calls: bool,
    /// Report a contact's security code change in
    /// WhatNext (Settings > Account). A local preference
    /// only: the phone's own switch never syncs to a
    /// linked device, so this rests off until the user
    /// asks here, and flipping it changes nothing on
    /// the phone.
    pub security_notifications: bool,
    pub notification_sound: bool,
    pub message_preview_in_notifications: bool,
    pub enter_to_send: bool,
    /// Play animated images (GIFs) on sight and loop
    /// them, in the tile and the viewer (egui
    /// `animated_autoplay`, default on). Local
    /// preference: no wire command carries it, the live
    /// adapter persists it beside the session.
    pub animated_autoplay: bool,
    pub keep_chats_archived: bool,
    pub read_receipts: bool,
    pub last_seen_privacy: Privacy,
    /// Unix seconds of the last completed update check,
    /// 0 when none completed yet. Local preference: the
    /// live adapter persists it in the slot settings
    /// document under the egui `update_last_check` key,
    /// stamped only on a completed check so a failure
    /// never suppresses the next daily auto-check.
    pub update_last_check: u64,
    /// Whether the silent once-a-day update check runs
    /// on launch (egui `update_auto_check`, default on).
    pub update_auto_check: bool,
    /// Keep WhatNext in the system tray: closing the
    /// window hides it to the tray instead of quitting,
    /// while a tray host is running (egui
    /// `tray_residence`, on by default). Local preference:
    /// the live adapter persists it in the slot settings
    /// document.
    pub tray_residence: bool,
    /// Start at login (egui `autostart`, off by default:
    /// autostart is opt-in, unlike tray residence). The
    /// stored half only; the OS registration is written by
    /// `desktop::sync_autostart` when the switch flips and
    /// reconciled at startup.
    pub autostart: bool,
    /// App lock standing state. Only counts with a
    /// verifier below: enabled with no code is no gate,
    /// the egui loader rule.
    pub app_lock_enabled: bool,
    /// The local lock code verifier (salted iterated
    /// digest, `core::lockcode`): gates the window when
    /// app lock is on and the locked-chats folder
    /// always. The code itself is never stored; the
    /// live adapter persists only salt and digest in
    /// the slot settings document.
    pub lock_code: Option<core::lockcode::LockCode>,
    /// When shown photos fetch their full bytes on their
    /// own (Settings > Storage and data). Local
    /// preference: no wire command carries it, the live
    /// adapter persists it beside the session.
    pub auto_download_photos: MediaAutoDownload,
    /// Auto-download choices for the other media kinds
    /// (Settings > Storage and data), persisted beside
    /// the photos choice. Audio prefetches voice bytes
    /// and videos fetch posters on sight when allowed;
    /// documents have no bytes cache in this shell and
    /// download on the tap that saves them, which the
    /// page states instead of offering a dead choice.
    pub auto_download_audio: MediaAutoDownload,
    pub auto_download_videos: MediaAutoDownload,
    pub auto_download_documents: MediaAutoDownload,
    /// Generate link previews for outgoing messages
    /// (egui `link_previews`, default on; the Privacy
    /// page paints the inverse switch). Wire-owned:
    /// `SetLinkPreviews` carries changes and the
    /// account sync adopts remote ones.
    pub link_previews: bool,
    /// Account-wide default disappearing timer in
    /// seconds, 0 off (egui `default_ephemeral_secs`).
    /// Wire-owned like link previews.
    pub default_ephemeral_secs: u32,
    /// Paint the WhatsApp doodle tile behind messages
    /// (egui `chat_doodle`, default on).
    pub chat_doodle: bool,
    /// Chat font size step in points, 14, 16 or 18
    /// (the native Small, Medium and Large; persisted
    /// as `font_size`). Scales conversation body text.
    pub font_size_points: u32,
    /// Replace completed emoticons with emoji while
    /// typing (egui `replace_emoticons`, default on).
    pub replace_emoticons: bool,
    /// Underline misspellings in the composer (egui
    /// `spell_check`, default on) over the shared
    /// English and Indonesian dictionaries.
    pub spell_check: bool,
    /// The user's personal dictionary words (egui
    /// `spell_personal`), never flagged.
    pub spell_personal: Vec<String>,
    /// Play the sent-message chirp when a send settles
    /// (egui `notify_outgoing_sound`, default off).
    pub notify_outgoing_sound: bool,
    /// App language choice: `None` follows the system
    /// locale (egui `language`, null for system).
    pub language: Option<crate::i18n::Locale>,
    /// Theme follows the system appearance. The
    /// standing scheme in `theme` is the resolved
    /// value; this records the choice itself so the
    /// picker and the document (`theme: "Auto"`, the
    /// egui spelling) round-trip it.
    pub theme_system: bool,
    /// Interface scale percent, 75, 90, 100, 110, 125
    /// or 150 (egui `advanced_render_scale`).
    pub advanced_render_scale: u32,
    /// Frame rate cap, 0, 30, 60 or 120 (egui
    /// `advanced_frame_cap`; 0 is unlimited).
    pub advanced_frame_cap: u32,
    /// Interface motion choice (egui
    /// `advanced_animations`). `None` follows the
    /// system reduced-motion setting; an explicit
    /// choice always wins over the system, in both
    /// directions.
    pub advanced_animations: Option<bool>,
    /// Increase contrast choice, the Accessibility
    /// door's first promise: secondary and faint ink,
    /// borders and the focus ring step toward primary
    /// over the native tokens. GPUI-only document key
    /// `advanced_high_contrast`. `None` follows the
    /// system high-contrast setting, so the resting
    /// paint stays the native table until the user or
    /// the system asks for more.
    pub advanced_high_contrast: Option<bool>,
    /// Verbose local logs on the next launch (egui
    /// `advanced_debug`, default off).
    pub advanced_debug: bool,
    /// Display photo ceiling in pixels, 512, 1024 or
    /// 2048 (egui `advanced_media_cap`).
    pub advanced_media_cap: u32,
    /// Image cache size percent, 50, 100, 200 or 400
    /// (egui `advanced_cache_scale`).
    pub advanced_cache_scale: u32,
    /// The WhatNext custom theme choice (accent, gradient
    /// stops, radius), the egui `custom_theme` document
    /// value. Local preference: no wire command carries
    /// it, the live adapter persists it beside the
    /// session and the shell overlays its accent on the
    /// native tokens while it stands enabled.
    pub custom_theme: core::theme::CustomTheme,
    /// Chat wallpaper ground choice, by its stable key
    /// (`default`, `solid_panel`, `solid_raised`,
    /// `accent_wash`, `bubble_wash`, `photo`). Local
    /// preference persisted beside the session; the
    /// settings page owns the typed choice.
    pub chat_wallpaper: String,
    /// The picked wallpaper photo's encoded JPEG bytes,
    /// when the wallpaper choice is `photo`. The live
    /// adapter keeps them in a file beside the slot
    /// settings document, never inside it.
    pub wallpaper_photo: Option<PhotoBytes>,
}

/// When media downloads itself. Desktop cannot tell
/// Wi-Fi from a metered link, so the two allowing
/// choices behave alike here; the distinction is kept
/// because the native page offers it and the stored
/// value must round-trip honestly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MediaAutoDownload {
    /// Never download automatically.
    Never,
    /// On Wi-Fi only.
    #[default]
    Wifi,
    /// On Wi-Fi and mobile data.
    WifiAndMobile,
}

impl MediaAutoDownload {
    /// Whether this choice lets media fetch itself on
    /// sight on this device, which cannot tell Wi-Fi
    /// from a metered link: both allowing choices do.
    #[must_use]
    pub const fn allows(self) -> bool {
        !matches!(self, Self::Never)
    }

    /// The settings document spelling.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Wifi => "wifi",
            Self::WifiAndMobile => "wifi_and_mobile",
        }
    }

    /// The choice a document spelling names; anything
    /// else is the Wi-Fi default, the loader fallback.
    #[must_use]
    pub fn from_key(key: Option<&str>) -> Self {
        match key {
            Some("never") => Self::Never,
            Some("wifi_and_mobile") => Self::WifiAndMobile,
            _ => Self::Wifi,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // No identity stands until the own profile
            // lands: a default taken on the live path (a
            // fresh backend, an empty stand-in) paints the
            // honest unnamed placeholders, never a sample
            // name or About as the account's. The labelled
            // demo dataset seeds its own identity in
            // [`DemoModel::demo`].
            profile_name: String::new(),
            about: String::new(),
            about_emoji: String::new(),
            about_expiry_secs: None,
            own_photo: None,
            username: None,
            username_reserved: false,
            theme: Theme::Dark,
            notify_messages: true,
            notify_groups: true,
            notify_status: false,
            notify_calls: true,
            security_notifications: false,
            notification_sound: true,
            // The egui defaults: message text in OS
            // notifications is the privacy-sensitive
            // behaviour, so preview rests off, and chats
            // stay archived under the native rule.
            message_preview_in_notifications: false,
            enter_to_send: true,
            animated_autoplay: true,
            keep_chats_archived: true,
            read_receipts: true,
            last_seen_privacy: Privacy::Everyone,
            update_last_check: 0,
            update_auto_check: true,
            tray_residence: true,
            autostart: false,
            app_lock_enabled: false,
            lock_code: None,
            auto_download_photos: MediaAutoDownload::default(),
            auto_download_audio: MediaAutoDownload::default(),
            auto_download_videos: MediaAutoDownload::Never,
            auto_download_documents: MediaAutoDownload::default(),
            link_previews: true,
            default_ephemeral_secs: 0,
            chat_doodle: true,
            font_size_points: 16,
            replace_emoticons: true,
            spell_check: true,
            spell_personal: Vec::new(),
            notify_outgoing_sound: false,
            language: None,
            theme_system: true,
            advanced_render_scale: 100,
            advanced_frame_cap: 0,
            advanced_animations: None,
            advanced_high_contrast: None,
            advanced_debug: false,
            advanced_media_cap: 1024,
            advanced_cache_scale: 100,
            custom_theme: core::theme::CustomTheme::default(),
            chat_wallpaper: "default".to_owned(),
            wallpaper_photo: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DemoModel {
    /// The roster stamp: minted fresh where a
    /// model stands up and where a chat edit,
    /// landing or leaving moves the counts or
    /// the selection tally eligibility below,
    /// copied whole where a model clones, so a
    /// standing tally cache keyed by the stamp
    /// answers across generations while the
    /// counts stand, and never answers for counts that
    /// moved, two clones that move apart
    /// minting stamps of their own. An edit
    /// moving no count, a rename, a mute, a
    /// preview or an unread move inside its
    /// standing side of zero, mints nothing.
    /// The stamp names no content, so equality
    /// leaves it out whole.
    roster_stamp: u64,
    /// The four filter chip counts in chip
    /// order and the Archived count, maintained
    /// beside the chats: read in the one pass
    /// where a model stands up, a snapshot
    /// assembled fresh included, then settled
    /// by the one chat an edit, landing or
    /// leaving moves, so no paint or registry
    /// phase pays a counts pass over the roster
    /// and a roster edit moving no count pays
    /// no pass behind it either. Equality
    /// leaves them out: the chats name them.
    chip_counts: [usize; 4],
    archived_total: usize,
    /// The heavy collections stand behind shared
    /// ownership: a model clone, the snapshot a
    /// refresh takes, bumps counts instead of
    /// deep-copying every chat and cached message
    /// (53 ms at 2,000 chats and 120,000 messages,
    /// batch 127 load fixture), and the first edit
    /// behind a shared collection copies that one
    /// collection whole through `Rc::make_mut`, so
    /// a snapshot never moves under the surface
    /// painting it and an edit never leaks into a
    /// standing snapshot.
    chats: Rc<Vec<Chat>>,
    /// The detached slot: a chat the conversation can
    /// open while the roster never renders it, the egui
    /// `detached_chat`. The offered Meta AI chat never
    /// opened stands here until its first messages land
    /// it in the roster; the chat list, its counts, the
    /// badge and search read `chats` alone, so the slot
    /// paints in none of them.
    detached_chat: Option<Chat>,
    /// The Meta AI chat the rail entry opens and reads
    /// selected against, the egui `meta_ai_chat_id`:
    /// the bot the directory offered this account, or a
    /// bot chat already standing in the roster. `None`
    /// when neither stands, and the flower's click is
    /// then a no-op.
    meta_ai_chat_id: Option<ChatId>,
    messages: Rc<Vec<Message>>,
    statuses: Rc<Vec<StatusUpdate>>,
    own_statuses: Rc<Vec<StatusUpdate>>,
    status_audience: StatusAudience,
    channels: Rc<Vec<Channel>>,
    communities: Rc<Vec<Community>>,
    calls: Rc<Vec<Call>>,
    labels: Rc<Vec<Label>>,
    pub settings: Settings,
    selected_chat: Option<ChatId>,
    search_query: String,
    filter: ChatFilter,
    label_filter: Option<String>,
    drafts: Rc<BTreeMap<ChatId, String>>,
    now_minutes: i64,
    next_message_id: u64,
}

/// The next roster stamp to mint.
static ROSTER_STAMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn mint_roster_stamp() -> u64 {
    ROSTER_STAMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The counts one chat stands in: the four
/// chips in chip order and the Archived
/// destination, the [`ChatFilter::matches`]
/// gates whole. A locked chat stands in
/// none, an archived chat in the Archived
/// count alone, a channel among them, and
/// an unarchived channel in none.
fn chat_count_seats(chat: &Chat) -> ([bool; 4], bool) {
    if chat.locked {
        return ([false; 4], false);
    }
    if chat.archived {
        return ([false; 4], true);
    }
    if chat.is_channel() {
        return ([false; 4], false);
    }
    (
        [true, chat.unread_count > 0, chat.favorite, chat.is_group()],
        false,
    )
}

/// The chip and Archived counts over a
/// roster whole, the one pass a model
/// standing up pays beside the rows it
/// already owns.
fn roster_counts(chats: &[Chat]) -> ([usize; 4], usize) {
    let mut counts = [0usize; 4];
    let mut archived = 0usize;
    for chat in chats {
        let (seats, archived_seat) = chat_count_seats(chat);
        for (count, seat) in counts.iter_mut().zip(seats) {
            *count += usize::from(seat);
        }
        archived += usize::from(archived_seat);
    }
    (counts, archived)
}

impl PartialEq for DemoModel {
    fn eq(&self, other: &Self) -> bool {
        (Rc::ptr_eq(&self.chats, &other.chats) || self.chats == other.chats)
            && (Rc::ptr_eq(&self.messages, &other.messages) || self.messages == other.messages)
            && self.statuses == other.statuses
            && self.own_statuses == other.own_statuses
            && self.status_audience == other.status_audience
            && self.channels == other.channels
            && self.communities == other.communities
            && self.calls == other.calls
            && self.labels == other.labels
            && self.detached_chat == other.detached_chat
            && self.meta_ai_chat_id == other.meta_ai_chat_id
            && self.settings == other.settings
            && self.selected_chat == other.selected_chat
            && self.search_query == other.search_query
            && self.filter == other.filter
            && self.label_filter == other.label_filter
            && self.drafts == other.drafts
            && self.now_minutes == other.now_minutes
            && self.next_message_id == other.next_message_id
    }
}

impl Eq for DemoModel {}

impl Default for DemoModel {
    /// The empty model, never the demo dataset: a
    /// default taken on the live path (a stand-in, a
    /// reset, an `unwrap_or_default`) must paint no
    /// chats at all rather than sample chats as if
    /// they were the account. Demo data stands only
    /// behind the explicit [`DemoModel::demo`].
    fn default() -> Self {
        Self::empty()
    }
}

/// Whether one chat's unread messages count toward the
/// Chats tab badge, the one predicate the model badge
/// and the live adapter badge both read, so the two
/// totals cannot drift apart on archived, muted, locked
/// or channel rows.
pub(crate) fn unread_badge_chat(chat: &Chat) -> bool {
    !chat.archived && !chat.muted && !chat.locked && !chat.is_channel()
}

impl DemoModel {
    /// The empty model: no chats, messages, statuses,
    /// channels, communities, calls or labels, with
    /// the default settings and no selection.
    #[must_use]
    pub fn empty() -> Self {
        Self::from_parts(
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Settings::default(),
            BTreeMap::new(),
            0,
        )
    }

    /// The fixed demo dataset. Calling this twice yields equal models.
    #[must_use]
    pub fn demo() -> Self {
        let day = MINUTES_PER_DAY;
        let at = |days: i64, hour: i64, minute: i64| days * day + hour * 60 + minute;

        let mut emma = Chat::new(1, "Emma Wilson", ChatKind::Direct, "online", at(3, 18, 40));
        // Demo About lines, labelled as demo data: they
        // stand in the same field the live adapter fills
        // from ContactAbout, so surfaces paint demo and
        // live through one path. No demo chat carries
        // profile photo bytes: a photo-less contact
        // paints the silhouette disc in the native avatar
        // tint pair through the existing avatar fallback,
        // never a generated cream disc standing in as a
        // profile photo.
        emma.about = Some("Coffee first, then the garden.".to_owned());
        // One labelled demo username, in the same field the
        // live adapter fills from the public identity, so
        // the contact dock's `@username` line paints
        // through the one path.
        emma.username = Some("emma_wilson".to_owned());
        emma.pinned = true;
        emma.favorite = true;
        emma.unread_count = 2;

        let mut hikers =
            Chat::new(2, "Weekend Hikers", ChatKind::Group, "Emma, Liam, Sofia, You", at(3, 17, 5));
        hikers.pinned = true;
        hikers.unread_count = 5;
        // One of the unread tail mentions the account,
        // the labelled demo share the live adapter
        // derives from the tail, so the @ circle paints
        // through the one row path.
        hikers.mention_count = 1;

        let mut liam = Chat::new(
            3,
            "Liam Carter",
            ChatKind::Direct,
            "last seen today at 16:12",
            at(3, 16, 12),
        );
        liam.about = Some("Trail run on Sunday, who is in?".to_owned());
        liam.favorite = true;
        // The named demo partners are saved contacts,
        // except Emma: the demo business profile stands
        // behind her chat, and a business the holder has
        // not saved is the safety card's whole case, the
        // fake backend's saved-set rule.
        liam.saved = true;

        let mut sofia = Chat::new(4, "Sofia Reyes", ChatKind::Direct, "online", at(3, 9, 31));
        sofia.about = Some("New sketchbook, same old pencils.".to_owned());
        sofia.unread_count = 1;
        sofia.saved = true;

        let mut family =
            Chat::new(5, "Family", ChatKind::Group, "Mom, Dad, Noah, You", at(2, 20, 14));
        family.muted = true;
        family.unread_count = 12;

        let mut noah = Chat::new(
            6,
            "Noah Brooks",
            ChatKind::Direct,
            "last seen yesterday at 21:03",
            at(2, 21, 3),
        );
        noah.archived = true;
        noah.saved = true;

        let mut ava = Chat::new(7, "Ava Thompson", ChatKind::Direct, "online", at(1, 13, 48));
        ava.muted = true;
        ava.unread_count = 3;
        ava.saved = true;

        // Labelled demo fixture for the Meta AI row and
        // header: the same `meta_ai` flag the live adapter
        // sets from a bot address, with no canned assistant
        // reply and no invented preview, so the gradient
        // flower paints through the one live path and
        // nothing here pretends to be a real bot
        // conversation.
        let mut meta_ai = Chat::new(8, "Meta AI", ChatKind::Direct, "", at(3, 18, 41));
        meta_ai.meta_ai = true;
        // The bot carries the verified badge in the
        // reference client, the egui convert rule.
        meta_ai.verified = true;

        let chats = vec![emma, hikers, meta_ai, liam, sofia, family, noah, ava];

        let mut photo = Message::incoming(
            4,
            1,
            "Emma Wilson",
            "the table is all set for Saturday",
            at(3, 18, 39),
        );
        photo.kind = MessageKind::Image;
        // The labelled demo thumbnail rides the message
        // in the same field a live wire thumbnail lands
        // in, so the bubble, drawer gallery and media
        // gallery paint a photo tile the native way: a
        // soft scenic preview at tile measure, never the
        // undownloaded placeholder and never the 48x48
        // cream disc stretched across the tile.
        photo.media_bytes = Some(Arc::from(DEMO_MEDIA_PHOTO_JPEG));
        // Labelled demo video: its poster fixture rides
        // the same field under the play disc, and no
        // video bytes stand behind it, so the viewer
        // fetch refuses in test mode instead of faking
        // playback.
        let mut video =
            Message::incoming(13, 1, "Emma Wilson", "the garden tour clip", at(3, 18, 41));
        video.kind = MessageKind::Video;
        video.video_secs = 65;
        video.media_bytes = Some(Arc::from(DEMO_MEDIA_VIDEO_POSTER_JPEG));
        let mut voice = Message::incoming(9, 4, "Sofia Reyes", "", at(3, 9, 31));
        voice.kind = MessageKind::Voice;
        voice.voice_secs = 42;
        let mut starred =
            Message::outgoing(2, 1, "Dinner at my place on Saturday at seven.", at(3, 18, 35));
        starred.starred = true;
        starred.pinned = true;
        let mut reacted = Message::incoming(
            3,
            1,
            "Emma Wilson",
            "And the tomatoes are finally ripe.",
            at(3, 18, 37),
        );
        reacted.reactions = vec![("\u{2764}\u{fe0f}".to_owned(), 2), ("\u{1f44d}".to_owned(), 1)];
        reacted.my_reaction = Some("\u{2764}\u{fe0f}".to_owned());
        let mut reply =
            Message::incoming(5, 1, "Emma Wilson", "Perfect, I will bring dessert.", at(3, 18, 40));
        reply.reply_to = Some(MessageId(2));
        reply.quoted_sender = Some("You".to_owned());
        reply.quoted_body = Some("Dinner at my place on Saturday at seven.".to_owned());
        // One disappearing demo message, labelled by
        // its expiry alone: the Keep row stands on it
        // in demo exactly as live, and keeping it
        // paints the bookmark mark.
        reply.expires_at = 4_102_444_800;
        // Labelled demo poll and event in the same fields
        // the live adapter fills from the wire kinds and
        // their ballots, so the cards, View votes and the
        // RSVP row paint demo and live through one path.
        let mut poll =
            Message::incoming(14, 2, "Liam Carter", "Hike on Saturday morning?", at(3, 17, 3));
        poll.kind = MessageKind::Poll;
        poll.poll = Some(PollMessage {
            question: "Hike on Saturday morning?".to_owned(),
            options: vec![("Yes".to_owned(), 2), ("Not yet".to_owned(), 1)],
            multiple: false,
            my_votes: vec![0],
            correct: None,
            voters: vec![
                PollVoter {
                    label: "Liam Carter".to_owned(),
                    picks: vec![0],
                    address: None,
                    avatar_seed: crate::avatar::seed_for("Liam Carter"),
                    photo: None,
                    photo_loading: false,
                },
                PollVoter {
                    label: "Sofia Reyes".to_owned(),
                    picks: vec![1],
                    address: None,
                    avatar_seed: crate::avatar::seed_for("Sofia Reyes"),
                    photo: None,
                    photo_loading: false,
                },
            ],
        });
        let mut event = Message::outgoing(15, 2, "Trailhead meetup", at(3, 17, 4));
        event.kind = MessageKind::Event;
        event.event = Some(EventMessage {
            name: "Trailhead meetup".to_owned(),
            description: "Bring water and a hat.".to_owned(),
            start_time: at(5, 19, 0) * 60,
            end_time: at(5, 21, 0) * 60,
            start_wall_minutes: at(5, 19, 0),
            end_wall_minutes: at(5, 21, 0),
            location: "Trailhead".to_owned(),
            join_link: String::new(),
            scheduled_call: false,
            extra_guests: true,
            canceled: false,
            my_rsvp: Some(EventRsvp::Going),
            my_guests: 0,
            going: 2,
            maybe: 1,
            not_going: 0,
        });

        // Labelled demo interactive messages in the
        // same standing the live adapter fills from
        // the wire kinds, so the button, list and
        // carousel rows paint and answer demo and
        // live through one path.
        let mut buttons = Message::incoming(
            16,
            2,
            "Liam Carter",
            "Shall I book the trailhead parking?",
            at(3, 17, 4),
        );
        buttons.kind = MessageKind::Buttons;
        buttons.interactive = Some(InteractiveMessage::Buttons {
            footer: "Parking fills up by nine.".to_owned(),
            flavor: ButtonsFlavor::Buttons,
            buttons: vec![
                InteractiveButton {
                    id: "book-parking".to_owned(),
                    text: "Book it".to_owned(),
                    index: 0,
                    action: None,
                },
                InteractiveButton {
                    id: "skip-parking".to_owned(),
                    text: "Skip it".to_owned(),
                    index: 1,
                    action: None,
                },
            ],
        });
        let mut list = Message::incoming(17, 2, "Liam Carter", "Pick a trail", at(3, 17, 4));
        list.kind = MessageKind::ListMsg;
        list.interactive = Some(InteractiveMessage::List {
            description: "Three loops from the trailhead.".to_owned(),
            button_label: "View trails".to_owned(),
            footer: String::new(),
            sections: vec![InteractiveListSection {
                title: "Loops".to_owned(),
                rows: vec![
                    InteractiveListRow {
                        id: "ridge-loop".to_owned(),
                        title: "Ridge loop".to_owned(),
                        description: "6 km, steady climb".to_owned(),
                    },
                    InteractiveListRow {
                        id: "lake-loop".to_owned(),
                        title: "Lake loop".to_owned(),
                        description: "4 km, mostly flat".to_owned(),
                    },
                ],
            }],
        });
        let mut carousel =
            Message::incoming(18, 2, "Liam Carter", "Trail cards", at(3, 17, 4));
        carousel.kind = MessageKind::Carousel;
        // The first row's cards carry thumbnail bytes
        // in the same field a live wire header
        // thumbnail lands in, so their tiles paint the
        // picture at once; the second row carries no
        // bytes and stands fetchable, so its tiles
        // paint the labelled placeholder until the
        // card picture fetch lands its picture, the
        // live byte-less card whole, in English.
        carousel.interactive = Some(InteractiveMessage::Carousel {
            cards: vec![
                InteractiveCard {
                    title: "Ridge loop".to_owned(),
                    body: "Views over the valley.".to_owned(),
                    image: Some("Ridge at sunrise".to_owned()),
                    thumbnail: Some(Arc::from(DEMO_MEDIA_PHOTO_JPEG)),
                    image_fetchable: false,
                    buttons: vec!["Ridge loop".to_owned()],
                },
                InteractiveCard {
                    title: "Lake loop".to_owned(),
                    body: "Shade most of the way.".to_owned(),
                    image: Some("Lake in shade".to_owned()),
                    thumbnail: Some(Arc::from(DEMO_MEDIA_VIDEO_POSTER_JPEG)),
                    image_fetchable: false,
                    buttons: vec!["Lake loop".to_owned()],
                },
                InteractiveCard {
                    title: "Forest loop".to_owned(),
                    body: "Pines and a stream crossing.".to_owned(),
                    image: Some("Pines by the stream".to_owned()),
                    thumbnail: None,
                    image_fetchable: true,
                    buttons: vec!["Forest loop".to_owned()],
                },
                InteractiveCard {
                    title: "Summit loop".to_owned(),
                    body: "The long climb to the top.".to_owned(),
                    image: Some("Summit above the clouds".to_owned()),
                    thumbnail: None,
                    image_fetchable: true,
                    buttons: vec!["Summit loop".to_owned()],
                },
            ],
        });

        // Labelled demo product in the same standing
        // the live adapter fills from the wire kind, so
        // the card, preview, quote and search paint
        // demo and live through one path, in English.
        let mut product = Message::incoming(
            20,
            2,
            "Liam Carter",
            "Demo Trail Shoes",
            at(3, 17, 4),
        );
        product.kind = MessageKind::Product;
        product.product = Some(ProductMessage {
            title: "Demo Trail Shoes".to_owned(),
            description: "Lightweight shoes for the ridge loop.".to_owned(),
            price_amount_1000: Some(450_000),
            currency: "IDR".to_owned(),
            retailer_id: "demo-trail-shoes".to_owned(),
            url: String::new(),
            catalog_title: "Demo Outdoor Catalog".to_owned(),
            footer: String::new(),
            thumbnail: Some(Arc::from(DEMO_MEDIA_PHOTO_JPEG)),
        });

        // Labelled demo system chip with a long English
        // typed summary, in the same kind and label field
        // the live adapter files a pin notice under, so
        // the centered chip wraps over several lines in
        // demo exactly as a long live label does, never
        // truncating on one line. It stands before the
        // group's last message, so the chat preview keeps
        // naming that message, the system row rule.
        let mut pinned_notice = Message::incoming(
            19,
            2,
            "Liam Carter",
            "Liam Carter pinned a message about the Saturday trailhead meeting point, the parking plan and who brings the trail map for the whole group",
            at(3, 17, 4),
        );
        pinned_notice.kind = MessageKind::System;

        let messages = vec![
            Message::incoming(
                1,
                1,
                "Emma Wilson",
                "The garden looks lovely after the rain.",
                at(3, 18, 33),
            ),
            starred,
            reacted,
            photo,
            reply,
            video,
            Message::incoming(
                6,
                2,
                "Liam Carter",
                "I will bring the trail map.",
                at(3, 16, 58),
            ),
            poll,
            event,
            buttons,
            list,
            carousel,
            product,
            pinned_notice,
            Message::incoming(
                7,
                2,
                "Sofia Reyes",
                "I found a shaded route for Saturday.",
                at(3, 17, 5),
            ),
            Message::outgoing(8, 3, "That sounds good, thanks.", at(3, 16, 12)),
            voice,
            Message::incoming(10, 5, "Mom", "Do not forget dinner.", at(2, 20, 14)),
            Message::outgoing(11, 6, "See you at the market tonight.", at(2, 21, 3)),
            Message::incoming(
                12,
                7,
                "Ava Thompson",
                "I sent the photos to the album.",
                at(1, 13, 48),
            ),
        ];
        let next_message_id = messages.iter().map(|m| m.id.0).max().unwrap_or(0).saturating_add(1);

        let statuses = vec![
            StatusUpdate {
                id: StatusId(1),
                author: "Emma Wilson".to_owned(),
                author_address: "Emma Wilson".to_owned(),
                kind: StatusKind::default(),
                media_bytes: None,
                thumbnail: None,
                media_fetch: StatusMediaFetch::Ready,
                video_source: None,
                reactions: Vec::new(),
                viewers: Vec::new(),
                caption: "Morning light, no filter".to_owned(),
                posted_at: at(3, 17, 50),
                seen: false,
                author_muted: false,
                own: false,
                my_reaction: None,
            },
            StatusUpdate {
                id: StatusId(2),
                author: "Liam Carter".to_owned(),
                author_address: "Liam Carter".to_owned(),
                kind: StatusKind::default(),
                media_bytes: None,
                thumbnail: None,
                media_fetch: StatusMediaFetch::Ready,
                video_source: None,
                reactions: Vec::new(),
                viewers: Vec::new(),
                caption: "Trail run done".to_owned(),
                posted_at: at(3, 15, 20),
                seen: false,
                author_muted: false,
                own: false,
                my_reaction: None,
            },
            StatusUpdate {
                id: StatusId(3),
                author: "Sofia Reyes".to_owned(),
                author_address: "Sofia Reyes".to_owned(),
                kind: StatusKind::default(),
                media_bytes: None,
                thumbnail: None,
                media_fetch: StatusMediaFetch::Ready,
                video_source: None,
                reactions: Vec::new(),
                viewers: Vec::new(),
                caption: "New sketchbook".to_owned(),
                posted_at: at(3, 8, 5),
                seen: true,
                author_muted: false,
                own: false,
                my_reaction: None,
            },
            StatusUpdate {
                id: StatusId(4),
                author: "Ava Thompson".to_owned(),
                author_address: "Ava Thompson".to_owned(),
                kind: StatusKind::default(),
                media_bytes: None,
                thumbnail: None,
                media_fetch: StatusMediaFetch::Ready,
                video_source: None,
                reactions: Vec::new(),
                viewers: Vec::new(),
                caption: "Market finds".to_owned(),
                posted_at: at(2, 19, 0),
                seen: false,
                author_muted: true,
                own: false,
                my_reaction: None,
            },
        ];

        // Labelled demo fixture for the My status row:
        // one own update, apart from the feed above, in
        // the same shape the live adapter files a
        // `from_me` wire status under.
        let own_statuses = vec![StatusUpdate {
            id: StatusId(5),
            author: "You".to_owned(),
            author_address: "You".to_owned(),
            kind: StatusKind::default(),
            media_bytes: None,
            thumbnail: None,
            media_fetch: StatusMediaFetch::Ready,
            video_source: None,
            // Labelled demo viewers and tally in the same
            // fields broadcast read receipts and reaction
            // updates fill live, so the viewers sheet
            // paints demo and live through one path.
            reactions: vec![("\u{2764}".to_owned(), 1)],
            viewers: vec![
                StatusViewer { address: "Emma Wilson".to_owned(), viewed_at: at(3, 16, 20) },
                StatusViewer { address: "Liam Carter".to_owned(), viewed_at: at(3, 16, 45) },
            ],
            caption: "Weekend plans are coming together".to_owned(),
            posted_at: at(3, 16, 0),
            seen: true,
            author_muted: false,
            own: true,
            my_reaction: None,
        }];

        let channels = vec![
            Channel {
                id: ChannelId(1),
                name: "WhatNext Updates".to_owned(),
                description: String::new(),
                following: true,
                role: ChannelRole::Follower,
                followers: 12_480,
                verified: true,
                unread_count: 2,
                muted: false,
                follower_muted: false,
                favorite: false,
                blocked: false,
                archived: false,
                invite_code: None,
                chat_id: None,
                created_at: 0,
                last_post: "New stickers and reactions are here.".to_owned(),
                last_activity: at(3, 12, 0),
            },
            Channel {
                id: ChannelId(2),
                name: "Morning News".to_owned(),
                description: String::new(),
                following: true,
                role: ChannelRole::Follower,
                followers: 98_200,
                verified: true,
                unread_count: 0,
                muted: true,
                follower_muted: false,
                favorite: false,
                blocked: false,
                archived: false,
                invite_code: None,
                chat_id: None,
                created_at: 0,
                last_post: "Your morning briefing is ready.".to_owned(),
                last_activity: at(2, 7, 30),
            },
            // A guest channel the account does not follow:
            // the directory's demo row, so Find channels
            // paints a Follow pill in demo and the followed
            // list leaves it off until followed.
            Channel {
                id: ChannelId(3),
                name: "Harbor Weather".to_owned(),
                description: "Harbor forecasts and tide tables, twice a day.".to_owned(),
                following: false,
                role: ChannelRole::Guest,
                followers: 3_208,
                verified: false,
                unread_count: 0,
                muted: false,
                follower_muted: false,
                favorite: false,
                blocked: false,
                archived: false,
                invite_code: None,
                chat_id: None,
                created_at: 0,
                last_post: String::new(),
                last_activity: at(2, 6, 0),
            },
        ];

        // Labelled demo fixtures in the same shape the live
        // adapter derives: Outdoor Club is admined by this
        // account with Weekend Hikers linked in, a joinable
        // subgroup and a member list, so the management
        // surface paints in demo; Book Club is a plain
        // membership. The invite link starts unfetched, the
        // native order.
        let communities = vec![
            Community {
                description: Some("Weekend walks, trail days and picnics.".to_owned()),
                member_count: 114,
                unread_count: 4,
                announcement: "Trailhead parking opens at seven on Saturday.".to_owned(),
                groups: vec![ChatId(2)],
                other_groups: vec![CommunityOtherGroup {
                    id: ChatId(201),
                    name: "Trail Runners".to_owned(),
                    member_count: Some(38),
                    avatar_seed: crate::avatar::seed_for("Trail Runners"),
                }],
                members: vec![
                    CommunityMember {
                        address: "you@s.whatsapp.net".to_owned(),
                        label: "You".to_owned(),
                        admin: true,
                        member_label: None,
                    },
                    CommunityMember {
                        address: "emma@s.whatsapp.net".to_owned(),
                        label: "Emma Wilson".to_owned(),
                        admin: true,
                        member_label: None,
                    },
                    CommunityMember {
                        address: "liam@s.whatsapp.net".to_owned(),
                        label: "Liam Carter".to_owned(),
                        admin: false,
                        member_label: None,
                    },
                    CommunityMember {
                        address: "sofia@s.whatsapp.net".to_owned(),
                        label: "Sofia Reyes".to_owned(),
                        admin: false,
                        member_label: None,
                    },
                ],
                own_admin: true,
                link_candidates: vec![ChatId(5)],
                last_activity: at(3, 10, 15),
                ..Community::bare(CommunityId(1), "Outdoor Club".to_owned())
            },
            Community {
                description: Some("A community for book lovers.".to_owned()),
                member_count: 2_340,
                announcement: "Next meetup is at the library on Friday.".to_owned(),
                last_activity: at(1, 19, 45),
                ..Community::bare(CommunityId(2), "Book Club".to_owned())
            },
        ];

        let calls = vec![
            Call {
                id: CallId(1),
                peer: "Emma Wilson".to_owned(),
                kind: CallKind::Video,
                direction: CallDirection::Incoming,
                started_at: at(3, 14, 2),
                duration_seconds: Some(754),
            },
            Call {
                id: CallId(2),
                peer: "Liam Carter".to_owned(),
                kind: CallKind::Audio,
                direction: CallDirection::Outgoing,
                started_at: at(3, 11, 26),
                duration_seconds: Some(183),
            },
            Call {
                id: CallId(3),
                peer: "Sofia Reyes".to_owned(),
                kind: CallKind::Audio,
                direction: CallDirection::Missed,
                started_at: at(2, 22, 41),
                duration_seconds: None,
            },
        ];

        // Labelled demo fixtures in the shape the live
        // adapter files from `LabelEdited`,
        // `ChatLabelChanged` and `MessageLabelChanged`, so
        // the labels pages and the bubble tag strip paint
        // demo and live through one path. Both stand as
        // custom lists (no predefined id, no list kind),
        // the legacy classification.
        let labels = vec![
            Label {
                id: "demo-label-work".to_owned(),
                name: "Work".to_owned(),
                color: 2,
                chat_ids: vec![ChatId(1), ChatId(2)],
                message_ids: vec![MessageId(3)],
                predefined_id: None,
                list_type: None,
            },
            Label {
                id: "demo-label-family".to_owned(),
                name: "Family".to_owned(),
                color: 5,
                chat_ids: vec![ChatId(5)],
                message_ids: Vec::new(),
                predefined_id: None,
                list_type: None,
            },
        ];

        let (chip_counts, archived_total) = roster_counts(&chats);
        Self {
            roster_stamp: mint_roster_stamp(),
            chip_counts,
            archived_total,
            chats: Rc::new(chats),
            // The demo bot stands in the roster, so no
            // detached slot stands and the rail entry
            // names the roster fixture.
            detached_chat: None,
            meta_ai_chat_id: Some(ChatId(8)),
            messages: Rc::new(messages),
            statuses: Rc::new(statuses),
            own_statuses: Rc::new(own_statuses),
            status_audience: StatusAudience::default(),
            channels: Rc::new(channels),
            communities: Rc::new(communities),
            calls: Rc::new(calls),
            labels: Rc::new(labels),
            // The labelled demo identity, seeded here and
            // nowhere else: the settings default carries
            // no name or About, so only this explicit
            // dataset paints one.
            settings: Settings {
                profile_name: "You".to_owned(),
                about: "Hey there! I am using WhatNext.".to_owned(),
                // The labelled demo reserved username, in
                // the same field the backend read-back
                // fills, so the mobile root username line
                // and the profile editor row paint through
                // the one path.
                username: Some("whatnext".to_owned()),
                username_reserved: true,
                ..Settings::default()
            },
            selected_chat: Some(ChatId(1)),
            search_query: String::new(),
            filter: ChatFilter::All,
            label_filter: None,
            drafts: Rc::new(BTreeMap::new()),
            now_minutes: DEMO_NOW_MINUTES,
            next_message_id,
        }
    }

    /// Builds a model from port snapshot rows. The shell renders
    /// from this shape whichever backend stands behind the port,
    /// so a live snapshot and the demo dataset share one render
    /// contract. Per-chat drafts ride along as port data, so a
    /// snapshot's chat list paints the native draft preview
    /// without the shell stamping anything in. Selection,
    /// filter and search start empty: those stay shell-local
    /// state the shell stamps in after taking the snapshot.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(
        chats: Vec<Chat>,
        messages: Vec<Message>,
        statuses: Vec<StatusUpdate>,
        own_statuses: Vec<StatusUpdate>,
        channels: Vec<Channel>,
        communities: Vec<Community>,
        calls: Vec<Call>,
        labels: Vec<Label>,
        settings: Settings,
        drafts: BTreeMap<ChatId, String>,
        now_minutes: i64,
    ) -> Self {
        let next_message_id = messages.iter().map(|m| m.id.0).max().unwrap_or(0).saturating_add(1);
        let (chip_counts, archived_total) = roster_counts(&chats);
        Self {
            roster_stamp: mint_roster_stamp(),
            chip_counts,
            archived_total,
            chats: Rc::new(chats),
            detached_chat: None,
            meta_ai_chat_id: None,
            messages: Rc::new(messages),
            statuses: Rc::new(statuses),
            own_statuses: Rc::new(own_statuses),
            status_audience: StatusAudience::default(),
            channels: Rc::new(channels),
            communities: Rc::new(communities),
            calls: Rc::new(calls),
            labels: Rc::new(labels),
            settings,
            selected_chat: None,
            search_query: String::new(),
            filter: ChatFilter::All,
            label_filter: None,
            drafts: Rc::new(drafts.into_iter().filter(|(_, draft)| !draft.is_empty()).collect()),
            now_minutes,
            next_message_id,
        }
    }

    // -- shared collections --------------------------------------------
    //
    // The one write door per heavy collection:
    // `Rc::make_mut` copies the collection only
    // while a snapshot still shares it, so reads
    // and clones stay count bumps and the copy
    // lands on the first edit that needs it.

    fn chats_mut(&mut self) -> &mut Vec<Chat> {
        Rc::make_mut(&mut self.chats)
    }

    fn messages_mut(&mut self) -> &mut Vec<Message> {
        Rc::make_mut(&mut self.messages)
    }

    fn statuses_mut(&mut self) -> &mut Vec<StatusUpdate> {
        Rc::make_mut(&mut self.statuses)
    }

    fn own_statuses_mut(&mut self) -> &mut Vec<StatusUpdate> {
        Rc::make_mut(&mut self.own_statuses)
    }

    fn communities_mut(&mut self) -> &mut Vec<Community> {
        Rc::make_mut(&mut self.communities)
    }

    fn labels_mut(&mut self) -> &mut Vec<Label> {
        Rc::make_mut(&mut self.labels)
    }

    fn drafts_mut(&mut self) -> &mut BTreeMap<ChatId, String> {
        Rc::make_mut(&mut self.drafts)
    }

    // -- clock -------------------------------------------------------------

    #[must_use]
    pub fn now_minutes(&self) -> i64 {
        self.now_minutes
    }

    /// Advances the demo clock. Negative amounts are ignored so message
    /// ordering can never go backwards.
    pub fn advance_minutes(&mut self, minutes: i64) {
        if minutes > 0 {
            self.now_minutes = self.now_minutes.saturating_add(minutes);
        }
    }

    fn tick(&mut self) -> i64 {
        self.now_minutes = self.now_minutes.saturating_add(1);
        self.now_minutes
    }

    // -- chat list -----------------------------------------------------------

    #[must_use]
    pub fn chats(&self) -> &[Chat] {
        &self.chats
    }

    /// The detached slot standing, when one does: the
    /// offered Meta AI chat never opened, opened from
    /// the rail into the slot the list never renders.
    #[must_use]
    pub fn detached_chat(&self) -> Option<&Chat> {
        self.detached_chat.as_ref()
    }

    /// The Meta AI chat the rail entry opens, when one
    /// stands offered or in the roster.
    #[must_use]
    pub fn meta_ai_chat_id(&self) -> Option<ChatId> {
        self.meta_ai_chat_id
    }

    /// Stamps the port's detached slot and Meta AI
    /// standing onto a snapshot assembled from its
    /// rows, the one door beside `from_parts`.
    pub fn set_detached_chat(&mut self, detached_chat: Option<Chat>) {
        self.detached_chat = detached_chat;
    }

    pub fn set_meta_ai_chat_id(&mut self, meta_ai_chat_id: Option<ChatId>) {
        self.meta_ai_chat_id = meta_ai_chat_id;
    }

    /// The roster stamp standing, minted fresh
    /// where the counts or the tally
    /// eligibility move, so a tally cache
    /// keyed by it answers while it stands.
    #[must_use]
    pub(crate) fn roster_stamp(&self) -> u64 {
        self.roster_stamp
    }

    /// The chip counts in chip order and the
    /// Archived count standing beside the
    /// chats, read whole with no roster pass.
    #[must_use]
    pub(crate) fn roster_counts(&self) -> ([usize; 4], usize) {
        (self.chip_counts, self.archived_total)
    }

    /// One chat's seats settled into the
    /// standing counts, in or out, and a fresh
    /// stamp minted where the seats move a
    /// count or the tally eligibility: a seat
    /// standing in no count and naming no
    /// eligible pick, a locked chat or an
    /// unarchived channel, moves neither.
    fn settle_count_seats(&mut self, seats: ([bool; 4], bool), eligible: bool, landing: bool) {
        let (seats, archived_seat) = seats;
        let mut moved = eligible;
        for (count, seat) in self.chip_counts.iter_mut().zip(seats) {
            if seat {
                moved = true;
                if landing {
                    *count = count.saturating_add(1);
                } else {
                    *count = count.saturating_sub(1);
                }
            }
        }
        if archived_seat {
            moved = true;
            if landing {
                self.archived_total = self.archived_total.saturating_add(1);
            } else {
                self.archived_total = self.archived_total.saturating_sub(1);
            }
        }
        if moved {
            self.roster_stamp = mint_roster_stamp();
        }
    }

    /// A chat landing on the roster, its seats
    /// settled beside the push.
    fn push_chat(&mut self, chat: Chat) {
        let seats = chat_count_seats(&chat);
        let eligible = !chat.locked && !chat.is_channel();
        self.chats_mut().push(chat);
        self.settle_count_seats(seats, eligible, true);
    }

    /// Every row naming `id` leaving the
    /// roster, each row's seats settled out
    /// beside the retain, so a locked row
    /// leaving moves no count and mints no
    /// stamp where a counted row does.
    fn remove_chats(&mut self, id: ChatId) {
        let mut leaving: Vec<(([bool; 4], bool), bool)> = Vec::new();
        self.chats_mut().retain(|chat| {
            if chat.id == id {
                leaving.push((
                    chat_count_seats(chat),
                    !chat.locked && !chat.is_channel(),
                ));
                false
            } else {
                true
            }
        });
        for (seats, eligible) in leaving {
            self.settle_count_seats(seats, eligible, false);
        }
    }

    /// One chat by id: the roster first, then the
    /// detached slot, so the conversation, header and
    /// dock open the offered Meta AI chat exactly as a
    /// listed chat while the list itself never sees it,
    /// the egui detached lookup whole.
    #[must_use]
    pub fn chat(&self, id: ChatId) -> Option<&Chat> {
        self.chats
            .iter()
            .find(|chat| chat.id == id)
            .or_else(|| self.detached_chat.as_ref().filter(|chat| chat.id == id))
    }

    /// One chat edited in place, the counts
    /// settled by the seats the edit moved:
    /// the seats standing before the edit and
    /// behind it answer the delta whole, so
    /// an edit moving no seat, a rename, a
    /// mute, a preview, an unread move inside
    /// its side of zero or a favorite flip on
    /// an archived chat, leaves the counts and
    /// the stamp standing, and an edit moving
    /// a seat settles that one delta and mints
    /// the fresh stamp. Panic safe: an edit
    /// panicking mid-write settles the seats
    /// as they stand behind the panic before
    /// the panic resumes, so a caller catching
    /// it reads counts naming the roster it
    /// holds, never the roster before it.
    fn edit_chat<T>(&mut self, id: ChatId, edit: impl FnOnce(&mut Chat) -> T) -> Option<T> {
        let at = self.chats.iter().position(|chat| chat.id == id)?;
        let standing_id = self.chats[at].id;
        let before = chat_count_seats(&self.chats[at]);
        let eligible_before = !self.chats[at].locked && !self.chats[at].is_channel();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            edit(&mut self.chats_mut()[at])
        }));
        let after = chat_count_seats(&self.chats[at]);
        let eligible_after = !self.chats[at].locked && !self.chats[at].is_channel();
        if self.chats[at].id != standing_id {
            self.roster_stamp = mint_roster_stamp();
        }
        if before != after || eligible_before != eligible_after {
            // The delta settles seat by seat: a
            // seat the edit left leaves the count
            // and a seat it took joins it, a seat
            // standing both sides untouched.
            let mut moved = eligible_before != eligible_after;
            for index in 0..4 {
                match (before.0[index], after.0[index]) {
                    (true, false) => {
                        self.chip_counts[index] =
                            self.chip_counts[index].saturating_sub(1);
                        moved = true;
                    }
                    (false, true) => {
                        self.chip_counts[index] =
                            self.chip_counts[index].saturating_add(1);
                        moved = true;
                    }
                    _ => {}
                }
            }
            match (before.1, after.1) {
                (true, false) => {
                    self.archived_total = self.archived_total.saturating_sub(1);
                    moved = true;
                }
                (false, true) => {
                    self.archived_total = self.archived_total.saturating_add(1);
                    moved = true;
                }
                _ => {}
            }
            if moved {
                self.roster_stamp = mint_roster_stamp();
            }
        }
        match outcome {
            Ok(value) => Some(value),
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    /// Files picture bytes on one chat row, the demo
    /// counterpart of a confirmed group picture write.
    /// `false` for an unknown chat.
    /// Clears one chat row's picture, the demo
    /// counterpart of a confirmed picture removal.
    pub fn clear_chat_photo(&mut self, id: ChatId) -> bool {
        self.edit_chat(id, |chat| {
            chat.photo = None;
            chat.photo_loading = false;
        })
        .is_some()
    }

    pub fn set_chat_photo(&mut self, id: ChatId, photo: PhotoBytes) -> bool {
        self.edit_chat(id, |chat| {
            chat.photo = Some(photo);
            chat.photo_loading = false;
        })
        .is_some()
    }

    #[must_use]
    pub fn filter(&self) -> ChatFilter {
        self.filter
    }

    pub fn set_filter(&mut self, filter: ChatFilter) {
        self.filter = filter;
    }

    /// The label narrowing the chat list, if one stands:
    /// a label is a filter chip beside the built-in chips,
    /// never a second narrowing over them (the egui Lists
    /// construction).
    #[must_use]
    pub fn label_filter(&self) -> Option<&str> {
        self.label_filter.as_deref()
    }

    pub fn set_label_filter(&mut self, label_id: Option<String>) {
        self.label_filter = label_id;
    }

    /// The label the filter names, resolved against the
    /// standing set; a deleted label resolves to `None`
    /// so callers clear the filter instead of naming a
    /// label that no longer exists.
    #[must_use]
    pub fn label_filter_label(&self) -> Option<&Label> {
        let id = self.label_filter.as_deref()?;
        self.labels.iter().find(|label| label.id == id)
    }

    /// Every tag for one message, in label-name order,
    /// for the bubble's strip line (the egui
    /// `message_tags` rule: no truncation, the strip wraps
    /// inside the bubble).
    #[must_use]
    pub fn message_tags(&self, message_id: MessageId) -> Vec<&Label> {
        self.labels().into_iter().filter(|label| label.message_ids.contains(&message_id)).collect()
    }

    #[must_use]
    pub fn search_query(&self) -> &str {
        &self.search_query
    }

    pub fn set_search_query(&mut self, query: &str) {
        self.search_query = query.trim().to_owned();
    }

    pub fn clear_search(&mut self) {
        self.search_query.clear();
    }

    /// Whether `chat` stands as a phantom row in this
    /// model: the [`Chat::is_phantom`] roster rule,
    /// unless a cached message stands behind the chat.
    /// The egui preview syncs from the loaded last
    /// message, so a chat with messages there never
    /// reads as a phantom; this model's preview can
    /// still stand empty over a cached message (the
    /// demo rows, a roster refresh that stated none),
    /// and hiding a real conversation over that would
    /// trade the pollution for a disappearance.
    #[must_use]
    pub fn is_phantom_chat(&self, chat: &Chat) -> bool {
        chat.is_phantom() && self.last_message(chat.id).is_none()
    }

    /// Chats passing the active filter and search query, pinned first and
    /// then by most recent activity. Ties break by name, then id, so the
    /// order is stable across runs. A typed query on the
    /// plain list also surfaces an archived chat, the
    /// egui `filter_chats` rule in
    /// [`ChatFilter::matches_search`]; the label filter
    /// still narrows over it, the egui order.
    #[must_use]
    pub fn visible_chats(&self) -> Vec<&Chat> {
        let tokens = search_tokens(&self.search_query);
        // The phantom gate and the search matcher both
        // read the message cache, and this list rebuilds
        // on the render path: one pass over the cache
        // answers both for the whole roster. Per chat,
        // each stood a full cache scan, so a roster of
        // thousands over a six-figure cache paid
        // chats-times-messages before the first row
        // painted, every frame a query stood.
        let phantom_messaged = self.phantom_messaged_ids();
        let masked = (!tokens.is_empty() && tokens.len() <= 64).then(|| {
            (self.body_token_masks(&tokens), self.last_messages_by_chat())
        });
        let mut visible: Vec<&Chat> = self
            .chats
            .iter()
            .filter(|chat| !chat.is_phantom() || phantom_messaged.contains(&chat.id))
            .filter(|chat| self.filter.matches_search(chat, !tokens.is_empty()))
            .filter(|chat| match self.label_filter_label() {
                Some(label) => label.chat_ids.contains(&chat.id),
                // No label filter, or its label was deleted
                // under it: the list stands unnarrowed
                // until the caller clears the stale id.
                None => true,
            })
            .filter(|chat| match &masked {
                Some((masks, lasts)) => chat_matches_search_masked(
                    chat,
                    &tokens,
                    lasts.get(&chat.id).copied(),
                    masks.get(&chat.id).copied().unwrap_or(0),
                ),
                None => tokens.is_empty() || self.chat_matches_search(chat, &tokens),
            })
            .collect();
        visible.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.last_activity.cmp(&a.last_activity))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        visible
    }

    /// Whether one chat answers a tokenised chat-list
    /// search: every token stands in the title, the
    /// roster preview or its sender, the cached last
    /// message's preview (both catalog locales, so the
    /// painted media word finds its row in either) or
    /// its sender, or a message body, the egui
    /// `filter_chats` fields over this model's facts.
    /// A deleted message and a view-once caption are
    /// sealed content and never match, the egui
    /// `visible_text` rule; the raw body stands for
    /// every other kind, the mention rule search
    /// already reads by.
    pub(crate) fn chat_matches_search(&self, chat: &Chat, tokens: &[String]) -> bool {
        if tokens.len() > 64 {
            // Past the mask's width the field-list rule
            // answers, over borrowed fields: no body is
            // cloned to be searched.
            let last = self.last_message(chat.id);
            let preview_stands = last.is_none_or(|message| {
                chat.preview == message.preview() || chat.last_activity > message.sent_at
            });
            let mut fields: Vec<String> = vec![chat.name.clone()];
            if preview_stands {
                fields.push(chat.preview.clone());
                if let Some(sender) = &chat.preview_sender {
                    fields.push(sender.clone());
                }
            }
            if let Some(last) = last {
                fields.push(last.preview());
                fields.push(last.preview_in(crate::i18n::Locale::Id));
                if let Sender::Other(sender) = &last.sender {
                    fields.push(sender.clone());
                }
            }
            return tokens.iter().all(|token| {
                fields.iter().any(|field| field_matches_token(field, token))
                    || self.messages.iter().any(|message| {
                        message.chat_id == chat.id
                            && !message.deleted
                            && !message.view_once
                            && field_matches_token(&message.body, token)
                    })
            });
        }
        let mut body_mask = 0_u64;
        for message in self.messages.iter().filter(|message| {
            message.chat_id == chat.id && !message.deleted && !message.view_once
        }) {
            body_mask = token_mask_for_text(&message.body, tokens, body_mask);
            if body_mask == full_token_mask(tokens) {
                break;
            }
        }
        chat_matches_search_masked(chat, tokens, self.last_message(chat.id), body_mask)
    }

    /// The phantom chats a cached message stands
    /// behind, answered in one pass over the cache
    /// instead of one scan per phantom row. Empty
    /// when no phantom row stands, the resting roster
    /// paying nothing for the gate.
    #[must_use]
    pub(crate) fn phantom_messaged_ids(&self) -> HashSet<ChatId> {
        let mut waiting: HashSet<ChatId> =
            self.chats.iter().filter(|chat| chat.is_phantom()).map(|chat| chat.id).collect();
        if waiting.is_empty() {
            return waiting;
        }
        let mut messaged = HashSet::new();
        for message in self.messages.iter() {
            if waiting.remove(&message.chat_id) {
                messaged.insert(message.chat_id);
                if waiting.is_empty() {
                    break;
                }
            }
        }
        messaged
    }

    /// Every chat's body token mask in one pass over
    /// the cache, the [`Self::chat_matches_search`]
    /// body rule answered for the whole roster at
    /// once. A chat whose mask fills stops being
    /// searched; its remaining bodies cost one map
    /// read each, never a fold or a clone.
    #[must_use]
    pub(crate) fn body_token_masks(&self, tokens: &[String]) -> HashMap<ChatId, u64> {
        let full = full_token_mask(tokens);
        let mut masks: HashMap<ChatId, u64> = HashMap::new();
        // The cache loads chat by chat, so a run of one
        // chat's messages answers from the standing
        // mask in hand; the map is touched only when
        // the run changes, never per message.
        let mut run: Option<(ChatId, u64)> = None;
        for message in self.messages.iter() {
            if message.deleted || message.view_once {
                continue;
            }
            let standing = match run {
                Some((chat_id, mask)) if chat_id == message.chat_id => mask,
                _ => {
                    if let Some((chat_id, mask)) = run.take() {
                        if mask != 0 {
                            masks.insert(chat_id, mask);
                        }
                    }
                    masks.get(&message.chat_id).copied().unwrap_or(0)
                }
            };
            let mask = if standing == full {
                standing
            } else {
                token_mask_for_text(&message.body, tokens, standing)
            };
            run = Some((message.chat_id, mask));
        }
        if let Some((chat_id, mask)) = run {
            if mask != 0 {
                masks.insert(chat_id, mask);
            }
        }
        masks
    }

    /// Messages matching `query` across every chat, oldest first.
    #[must_use]
    pub fn search_messages(&self, query: &str) -> Vec<&Message> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<&Message> =
            self.messages.iter().filter(|message| message.matches_search(&query)).collect();
        hits.sort_by_key(|message| (message.sent_at, message.id));
        hits
    }

    /// Badge count: unread messages, not unread chats,
    /// matching the native Chats tab badge and its
    /// accessible wording. The Unread filter chip counts
    /// chats instead, so the two numbers name different
    /// units and need not agree. Archived, muted and
    /// locked chats and channels stay out: channel unread
    /// posts belong to the Channels surface, and a locked
    /// chat's unread stays behind the folder gate instead
    /// of leaking its count onto the rail, the egui
    /// roster-total rule. Every surface that paints this
    /// count reads it from the one render snapshot, so
    /// the rail, the bottom bar, the tray and the account
    /// switcher can never name different totals in one
    /// frame.
    #[must_use]
    pub fn unread_badge_count(&self) -> u32 {
        self.chats
            .iter()
            .filter(|chat| unread_badge_chat(chat))
            .fold(0_u32, |total, chat| total.saturating_add(chat.unread_count))
    }

    /// Chats the Archived destination lists, counted by
    /// that destination's own filter: a chat both archived
    /// and locked belongs to the locked folder, so the
    /// entry row never counts it and never stands for an
    /// empty destination, the egui roster-count rule.
    #[must_use]
    pub fn archived_count(&self) -> usize {
        self.archived_total
    }

    /// The chats the Archived destination lists, in
    /// roster order, decided by that destination's own
    /// filter whole: a chat both archived and locked
    /// belongs to the locked folder and never stands
    /// here, while an archived channel lands in its
    /// state folder. The entry row's count is the size
    /// of this list, so the count and the rows it opens
    /// cannot disagree.
    #[must_use]
    pub fn archived_chats(&self) -> Vec<&Chat> {
        self.chats
            .iter()
            .filter(|chat| ChatFilter::Archived.matches(chat))
            .collect()
    }

    // -- selection and per-chat transitions --------------------------------

    #[must_use]
    pub fn selected_chat(&self) -> Option<ChatId> {
        self.selected_chat
    }

    /// Stamps the selection without the read transition, for
    /// a shell rebuilding its snapshot from a backend that
    /// already owns the read state.
    pub fn set_selected_chat(&mut self, id: Option<ChatId>) {
        self.selected_chat = id.filter(|id| self.chat(*id).is_some());
    }

    /// Opens a chat and marks it read, like tapping a row natively.
    /// Returns `false` for an unknown id and leaves state untouched.
    pub fn select_chat(&mut self, id: ChatId) -> bool {
        if self.chat(id).is_none() {
            return false;
        }
        self.selected_chat = Some(id);
        self.mark_read(id)
    }

    pub fn mark_read(&mut self, id: ChatId) -> bool {
        if self.edit_chat(id, |chat| chat.set_unread_count(0)).is_none() {
            return false;
        }
        for message in self
            .messages_mut()
            .iter_mut()
            .filter(|message| message.chat_id == id && !message.is_outgoing())
        {
            message.status = MessageStatus::Read;
        }
        true
    }

    /// Marks a chat unread with at least one unread message, without
    /// inventing a count the user never saw.
    pub fn mark_unread(&mut self, id: ChatId) -> bool {
        self.edit_chat(id, |chat| {
            chat.set_unread_count(chat.unread_count.max(1));
        })
        .is_some()
    }

    /// Archiving the open chat clears the selection so the conversation
    /// pane never points at a row the list no longer shows.
    pub fn set_archived(&mut self, id: ChatId, archived: bool) -> bool {
        if self
            .edit_chat(id, |chat| chat.archived = archived)
            .is_none()
        {
            return false;
        }
        if archived && self.selected_chat == Some(id) {
            self.selected_chat = None;
        }
        true
    }

    pub fn toggle_archived(&mut self, id: ChatId) -> bool {
        match self.chat(id) {
            Some(chat) => self.set_archived(id, !chat.archived),
            None => false,
        }
    }

    pub fn set_muted(&mut self, id: ChatId, muted: bool) -> bool {
        self.edit_chat(id, |chat| chat.muted = muted).is_some()
    }

    pub fn set_locked(&mut self, id: ChatId, locked: bool) -> bool {
        self.edit_chat(id, |chat| chat.locked = locked).is_some()
    }

    pub fn set_blocked(&mut self, id: ChatId, blocked: bool) -> bool {
        self.edit_chat(id, |chat| chat.blocked = blocked).is_some()
    }

    pub fn set_saved(&mut self, id: ChatId, saved: bool) -> bool {
        self.edit_chat(id, |chat| chat.saved = saved).is_some()
    }

    pub fn set_disappearing_secs(&mut self, id: ChatId, secs: u32) -> bool {
        self.edit_chat(id, |chat| chat.disappearing_secs = secs).is_some()
    }

    pub fn toggle_muted(&mut self, id: ChatId) -> bool {
        match self.chat(id) {
            Some(chat) => self.set_muted(id, !chat.muted),
            None => false,
        }
    }

    pub fn toggle_favorite(&mut self, id: ChatId) -> bool {
        self.edit_chat(id, |chat| chat.favorite = !chat.favorite)
            .is_some()
    }

    /// Pins or unpins a chat. Pinning beyond [`MAX_PINNED_CHATS`] is
    /// refused and leaves state untouched, matching the native limit.
    pub fn toggle_pinned(&mut self, id: ChatId) -> bool {
        let Some(chat) = self.chat(id) else {
            return false;
        };
        if !chat.pinned && self.chats.iter().filter(|c| c.pinned).count() >= MAX_PINNED_CHATS {
            return false;
        }
        self.edit_chat(id, |chat| chat.pinned = !chat.pinned);
        true
    }

    // -- messages ------------------------------------------------------------

    /// Messages of one chat, oldest first.
    #[must_use]
    pub fn messages_for(&self, chat_id: ChatId) -> Vec<&Message> {
        let mut messages: Vec<&Message> =
            self.messages.iter().filter(|message| message.chat_id == chat_id).collect();
        messages.sort_by_key(|message| (message.sent_at, message.id));
        messages
    }

    /// Whether the loaded window of one chat carries
    /// an outgoing message, the safety card's
    /// already-replied read: a linear scan with no
    /// sort or allocation, since the card gate reads
    /// it on the render path.
    #[must_use]
    pub fn has_outgoing(&self, chat_id: ChatId) -> bool {
        self.messages.iter().any(|message| message.chat_id == chat_id && message.is_outgoing())
    }

    #[must_use]
    pub fn last_message(&self, chat_id: ChatId) -> Option<&Message> {
        self.messages
            .iter()
            .filter(|message| message.chat_id == chat_id)
            .max_by_key(|message| (message.sent_at, message.id))
    }

    /// Every chat's last message in one pass, the
    /// [`Self::last_message`] rule answered for the
    /// whole roster at once: the chat list snapshot
    /// front reads a last message per visible row, so
    /// the per-row scan stood rows-times-messages in
    /// front of its cache key. A tie on the sent
    /// minute and id keeps the later message in the
    /// run, exactly `max_by_key`'s answer.
    #[must_use]
    pub fn last_messages_by_chat(&self) -> HashMap<ChatId, &Message> {
        let mut last: HashMap<ChatId, &Message> = HashMap::new();
        // A run of one chat's messages, the shape the
        // cache loads in, answers from the standing
        // message in hand; the map is touched only
        // when the run changes.
        let mut run: Option<&Message> = None;
        for message in self.messages.iter() {
            let standing = match run {
                Some(standing) if standing.chat_id == message.chat_id => Some(standing),
                _ => {
                    if let Some(standing) = run.take() {
                        last.insert(standing.chat_id, standing);
                    }
                    last.get(&message.chat_id).copied()
                }
            };
            run = Some(match standing {
                Some(standing)
                    if (standing.sent_at, standing.id) > (message.sent_at, message.id) =>
                {
                    standing
                }
                _ => message,
            });
        }
        if let Some(standing) = run {
            last.insert(standing.chat_id, standing);
        }
        last
    }

    #[must_use]
    pub fn chat_preview(&self, chat_id: ChatId) -> Option<String> {
        self.chat_preview_in(chat_id, crate::i18n::Locale::En)
    }

    #[must_use]
    pub fn chat_preview_in(&self, chat_id: ChatId, locale: crate::i18n::Locale) -> Option<String> {
        self.last_message(chat_id).map(|message| message.preview_in(locale))
    }

    #[must_use]
    pub fn draft(&self, chat_id: ChatId) -> &str {
        self.drafts.get(&chat_id).map_or("", String::as_str)
    }

    /// Every standing per-chat draft, keyed by chat. The
    /// map only ever holds real text: an empty draft is
    /// removed, never stored.
    #[must_use]
    pub fn drafts(&self) -> &BTreeMap<ChatId, String> {
        &self.drafts
    }

    /// The draft text a chat row previews in place of the
    /// last-message snippet, the native draft row: the
    /// accent "Draft: " prefix is the surface's, this is
    /// the text after it. `None` when no draft stands or
    /// the draft is blank, the egui row-state rule, so a
    /// whitespace-only composer never replaces a preview.
    #[must_use]
    pub fn draft_preview(&self, chat_id: ChatId) -> Option<&str> {
        let draft = self.draft(chat_id);
        (!draft.trim().is_empty()).then_some(draft)
    }

    /// Stores a composer draft per chat; an empty draft is removed so the
    /// map only ever holds real text.
    pub fn set_draft(&mut self, chat_id: ChatId, draft: &str) {
        if draft.is_empty() {
            self.drafts_mut().remove(&chat_id);
        } else {
            self.drafts_mut().insert(chat_id, draft.to_owned());
        }
    }

    /// Sends the selected chat's draft. Returns the new message id, or
    /// `None` when nothing is selected or the draft is blank.
    pub fn send_draft(&mut self) -> Option<MessageId> {
        let chat_id = self.selected_chat?;
        let draft = self.draft(chat_id).to_owned();
        self.send_message_to(chat_id, &draft)
    }

    pub fn send_message(&mut self, body: &str) -> Option<MessageId> {
        let chat_id = self.selected_chat?;
        self.send_message_to(chat_id, body)
    }

    /// Appends an outgoing message, clears that chat's draft, marks the
    /// chat read, and unarchives it, matching native send behaviour.
    /// Blank bodies and unknown chats are rejected without side effects.
    pub fn send_message_to(&mut self, chat_id: ChatId, body: &str) -> Option<MessageId> {
        self.send_reply_to(chat_id, body, None)
    }

    /// [`DemoModel::send_message_to`] carrying a reply
    /// quote: the target must stand in the same chat (a
    /// foreign quote never rides), and the echo stamps
    /// the quote pair resolved at send time, so a target
    /// deleted since the reply was armed quotes its
    /// placeholder and a view-once target quotes its
    /// kind label alone, never sealed content.
    pub fn send_reply_to(
        &mut self,
        chat_id: ChatId,
        body: &str,
        reply_to: Option<MessageId>,
    ) -> Option<MessageId> {
        let body = body.trim();
        if body.is_empty() {
            return None;
        }
        let quote = match reply_to {
            Some(target) => {
                let original = self.message(target)?;
                if original.chat_id != chat_id {
                    return None;
                }
                Some((
                    target,
                    match &original.sender {
                        Sender::Me => "You".to_owned(),
                        Sender::Other(name) => name.clone(),
                    },
                    original.preview(),
                ))
            }
            None => None,
        };
        let id = self.send_typed_to(chat_id, MessageKind::Text, body, None, false)?;
        if let (Some((target, sender, excerpt)), Some(message)) =
            (quote, self.messages_mut().iter_mut().find(|m| m.id == id))
        {
            message.reply_to = Some(target);
            message.quoted_sender = Some(sender);
            message.quoted_body = Some(excerpt);
        }
        Some(id)
    }

    /// Whether `chat_id` is a community announcement
    /// (parent) group: the only chat a comment may
    /// land in, the egui armed-target gate. A plain
    /// group, a subgroup and a direct chat are not,
    /// however group-like they read.
    #[must_use]
    pub fn is_announcement_chat(&self, chat_id: ChatId) -> bool {
        self.communities.iter().any(|community| community.announcement_chat == Some(chat_id))
    }

    /// [`DemoModel::send_message_to`] as a comment on
    /// one announcement post: the chat must be a
    /// community announcement group and the parent a
    /// message standing in that same chat, or nothing
    /// files. The echo carries the parent linkage on
    /// `comment_parent` alone, the egui comment echo:
    /// no quote pair rides it, because a comment is
    /// threaded under its post, not quoting it.
    pub fn send_comment_to(
        &mut self,
        chat_id: ChatId,
        parent: MessageId,
        body: &str,
    ) -> Option<MessageId> {
        let body = body.trim();
        if body.is_empty() || !self.is_announcement_chat(chat_id) {
            return None;
        }
        if self.message(parent).is_none_or(|post| post.chat_id != chat_id) {
            return None;
        }
        let id = self.send_typed_to(chat_id, MessageKind::Text, body, None, false)?;
        if let Some(message) = self.messages_mut().iter_mut().find(|m| m.id == id) {
            message.comment_parent = Some(parent);
        }
        Some(id)
    }

    /// Appends an outgoing message of a named kind: the
    /// media, location and contact sends file through here
    /// the way text files through
    /// [`DemoModel::send_message_to`], with the same draft
    /// clearing, read marking and unarchiving. The body is
    /// the caption or label the kind carries; an empty body
    /// stands for a captionless media send, so only an
    /// unknown chat refuses. View-once bytes are never
    /// stored, the model-wide rule.
    pub fn send_typed_to(
        &mut self,
        chat_id: ChatId,
        kind: MessageKind,
        body: &str,
        media_bytes: Option<PhotoBytes>,
        view_once: bool,
    ) -> Option<MessageId> {
        self.chat(chat_id)?;
        let sent_at = self.tick();
        let id = MessageId(self.next_message_id);
        self.next_message_id = self.next_message_id.saturating_add(1);
        let mut message = Message::outgoing(id.0, chat_id.0, body, sent_at);
        message.kind = kind;
        message.status = MessageStatus::Sent;
        message.view_once = view_once;
        message.media_bytes = if view_once { None } else { media_bytes };
        // The roster preview follows the sent message,
        // sealed-safe through its own preview, and an
        // own preview names no sender, the egui send
        // settlement.
        let preview = message.preview();
        self.messages_mut().push(message);
        self.drafts_mut().remove(&chat_id);
        self.edit_chat(chat_id, |chat| {
            chat.last_activity = sent_at;
            chat.set_unread_count(0);
            chat.archived = false;
            chat.preview = preview;
            chat.preview_sender = None;
        });
        Some(id)
    }

    /// Files a forwarded copy of one message into another
    /// chat, the demo forward: kind, body and paintable
    /// bytes carry over, the copy is mine and sent, and
    /// star and reaction stay behind with the original.
    /// View-once media refuses, in demo as on the wire.
    pub fn forward_message_to(&mut self, id: MessageId, target: ChatId) -> Option<MessageId> {
        let original = self.message(id)?;
        if original.view_once || original.deleted || self.chat(target).is_none() {
            return None;
        }
        let (kind, body, bytes, secs, waveform, video) = (
            original.kind,
            original.body.clone(),
            original.media_bytes.clone(),
            original.voice_secs,
            original.voice_waveform.clone(),
            (
                original.video_secs,
                original.video_size_bytes,
                original.gif_playback,
                original.video_source.clone(),
            ),
        );
        // The copy joins the forwarding chain: marked
        // forwarded, one more hop when the original was
        // itself a forward, the egui demo forward.
        let forwarding_score = if original.forwarded {
            original.forwarding_score.saturating_add(1)
        } else {
            original.forwarding_score
        };
        // A forwarded poll or event is a fresh one in
        // the target chat: its shape carries, its votes
        // and answers stay behind with the original.
        let poll = original.poll.as_ref().map(|poll| PollMessage {
            question: poll.question.clone(),
            options: poll.options.iter().map(|(label, _)| (label.clone(), 0)).collect(),
            multiple: poll.multiple,
            my_votes: Vec::new(),
            correct: poll.correct,
            voters: Vec::new(),
        });
        let contact = original.contact.clone();
        let interactive = original.interactive.clone();
        let event = original.event.as_ref().map(|event| EventMessage {
            canceled: false,
            my_rsvp: None,
            my_guests: 0,
            going: 0,
            maybe: 0,
            not_going: 0,
            ..event.clone()
        });
        let id = self.send_typed_to(target, kind, &body, bytes, false)?;
        if let Some(copy) = self.messages_mut().iter_mut().find(|m| m.id == id) {
            copy.voice_secs = secs;
            copy.voice_waveform = waveform;
            copy.video_secs = video.0;
            copy.video_size_bytes = video.1;
            copy.gif_playback = video.2;
            copy.video_source = video.3;
            copy.poll = poll;
            copy.contact = contact;
            copy.event = event;
            copy.interactive = interactive;
            copy.forwarded = true;
            copy.forwarding_score = forwarding_score;
        }
        Some(id)
    }

    /// Files a forwarded copy of one status update into
    /// another chat, the demo half of the status forward:
    /// the words and the paintable bytes carry over under
    /// the message kind the chat surface paints them as,
    /// mine and sent. A
    /// payload the viewer cannot present refuses, the same
    /// gate the viewer menu paints.
    pub fn forward_status_to(&mut self, id: StatusId, target: ChatId) -> Option<MessageId> {
        self.chat(target)?;
        let status =
            self.statuses.iter().chain(self.own_statuses.iter()).find(|status| status.id == id)?;
        let (kind, secs) = match status.kind {
            StatusKind::Text { .. } => (MessageKind::Text, 0),
            StatusKind::Photo => (MessageKind::Image, 0),
            StatusKind::Video { seconds } => (MessageKind::Video, seconds),
            StatusKind::Voice { seconds } => (MessageKind::Voice, seconds),
            StatusKind::Other(_) => return None,
        };
        let body = status.caption.clone();
        let bytes = status.media_bytes.clone().or_else(|| status.thumbnail.clone());
        let source = status.video_source.clone();
        let id = self.send_typed_to(target, kind, &body, bytes, false)?;
        if let Some(copy) = self.messages_mut().iter_mut().find(|m| m.id == id) {
            copy.voice_secs = secs;
            copy.video_secs = secs;
            copy.video_source = source;
        }
        Some(id)
    }

    /// Appends an incoming message. Unread grows unless the chat is open;
    /// an archived chat stays archived only when the user asked to keep
    /// chats archived in settings.
    pub fn receive_message(
        &mut self,
        chat_id: ChatId,
        sender: &str,
        body: &str,
    ) -> Option<MessageId> {
        let body = body.trim();
        if body.is_empty() || self.chat(chat_id).is_none() {
            return None;
        }
        let sent_at = self.tick();
        let id = MessageId(self.next_message_id);
        self.next_message_id = self.next_message_id.saturating_add(1);
        let mut message = Message::incoming(id.0, chat_id.0, sender, body, sent_at);
        let is_open = self.selected_chat == Some(chat_id);
        if is_open {
            message.status = MessageStatus::Read;
        }
        let preview = message.preview();
        self.messages_mut().push(message);
        let keep_archived = self.settings.keep_chats_archived;
        self.edit_chat(chat_id, |chat| {
            chat.last_activity = sent_at;
            chat.preview = preview;
            chat.preview_sender = Some(sender.to_owned());
            if !is_open {
                chat.unread_count = chat.unread_count.saturating_add(1);
            }
            if !keep_archived {
                chat.archived = false;
            }
        });
        Some(id)
    }

    /// One message by id, whichever chat it lives in.
    #[must_use]
    pub fn message(&self, id: MessageId) -> Option<&Message> {
        self.messages.iter().find(|message| message.id == id)
    }

    /// One message by id, for the writes that stamp
    /// facts onto a filed message (a sent video's local
    /// source and length).
    pub fn message_mut(&mut self, id: MessageId) -> Option<&mut Message> {
        self.messages_mut().iter_mut().find(|message| message.id == id)
    }

    /// Stars or unstars a message, the write the port's
    /// star vocabulary carries. Returns `false` for an
    /// unknown id and leaves state untouched.
    pub fn set_starred(&mut self, id: MessageId, starred: bool) -> bool {
        match self.messages_mut().iter_mut().find(|m| m.id == id) {
            Some(message) => {
                message.starred = starred;
                true
            }
            None => false,
        }
    }

    pub fn toggle_starred(&mut self, id: MessageId) -> bool {
        match self.message(id) {
            Some(message) => self.set_starred(id, !message.starred),
            None => false,
        }
    }

    /// Keeps or un-keeps a disappearing message, the
    /// write the port's keep vocabulary carries.
    /// Returns `false` for an unknown id.
    pub fn set_kept(&mut self, id: MessageId, kept: bool) -> bool {
        match self.messages_mut().iter_mut().find(|m| m.id == id) {
            Some(message) => {
                message.kept = kept;
                true
            }
            None => false,
        }
    }

    /// Sets my reaction on a message, or clears it with
    /// `None`, the write the port's reaction vocabulary
    /// carries (the wire `React` command's empty emoji).
    /// Returns `false` for an unknown id.
    pub fn set_reaction(&mut self, id: MessageId, reaction: Option<&str>) -> bool {
        match self.messages_mut().iter_mut().find(|m| m.id == id) {
            Some(message) => {
                // The tally moves with my standing, never
                // beside it: clear, set and move all run
                // through the one accounting.
                let (tally, mine) = match reaction {
                    Some(emoji)
                        if !message
                            .my_reaction
                            .as_deref()
                            .is_some_and(|mine| same_reaction(mine, emoji)) =>
                    {
                        apply_my_reaction(&message.reactions, message.my_reaction.as_deref(), emoji)
                    }
                    Some(emoji) => (message.reactions.clone(), Some(emoji.to_owned())),
                    None => match message.my_reaction.clone() {
                        Some(old) => apply_my_reaction(&message.reactions, Some(&old), &old),
                        None => (message.reactions.clone(), None),
                    },
                };
                message.reactions = tally;
                message.my_reaction = mine;
                true
            }
            None => false,
        }
    }

    /// Sets a reaction, or clears it when the same one is chosen again.
    pub fn toggle_reaction(&mut self, id: MessageId, reaction: &str) -> bool {
        match self.messages_mut().iter_mut().find(|m| m.id == id) {
            Some(message) => {
                let (tally, mine) =
                    apply_my_reaction(&message.reactions, message.my_reaction.as_deref(), reaction);
                message.reactions = tally;
                message.my_reaction = mine;
                true
            }
            None => false,
        }
    }

    /// Pins or unpins a message in its chat. Returns
    /// `false` for an unknown id.
    pub fn set_pinned(&mut self, id: MessageId, pinned: bool) -> bool {
        match self.messages_mut().iter_mut().find(|m| m.id == id) {
            Some(message) => {
                message.pinned = pinned;
                true
            }
            None => false,
        }
    }

    /// Deletes a message for everyone: the tombstone
    /// stands with body, media and reactions gone, the
    /// egui local apply. `false` for an unknown id.
    pub fn delete_for_everyone(&mut self, id: MessageId) -> bool {
        match self.messages_mut().iter_mut().find(|m| m.id == id) {
            Some(message) => {
                message.deleted = true;
                message.body.clear();
                message.contact = None;
                message.interactive = None;
                message.media_bytes = None;
                message.video_source = None;
                message.reactions.clear();
                message.my_reaction = None;
                true
            }
            None => false,
        }
    }

    /// Applies an edit to one message: the new body and
    /// the edited mark land together, the egui local
    /// apply. `false` for an unknown id.
    pub fn edit_message(&mut self, id: MessageId, new_body: &str) -> bool {
        match self.messages_mut().iter_mut().find(|m| m.id == id) {
            Some(message) => {
                message.body = new_body.to_owned();
                message.edited = true;
                true
            }
            None => false,
        }
    }

    /// Files an outgoing contact card with its
    /// standing, the demo send; the body carries the
    /// name, the egui demo contact echo.
    pub fn send_contact_to(
        &mut self,
        chat_id: ChatId,
        name: &str,
        phone: &str,
    ) -> Option<MessageId> {
        let id = self.send_typed_to(chat_id, MessageKind::Contact, name.trim(), None, false)?;
        if let Some(message) = self.messages_mut().iter_mut().find(|m| m.id == id) {
            message.contact =
                Some(ContactMessage { name: name.trim().to_owned(), phone: phone.to_owned() });
        }
        Some(id)
    }

    /// Files an outgoing poll with its standing, the
    /// demo send; the body carries the question.
    pub fn send_poll_to(
        &mut self,
        chat_id: ChatId,
        question: &str,
        options: &[String],
        multiple: bool,
    ) -> Option<MessageId> {
        let id = self.send_typed_to(chat_id, MessageKind::Poll, question.trim(), None, false)?;
        if let Some(message) = self.messages_mut().iter_mut().find(|m| m.id == id) {
            message.poll = Some(PollMessage {
                question: question.trim().to_owned(),
                options: options.iter().map(|label| (label.clone(), 0)).collect(),
                multiple,
                my_votes: Vec::new(),
                correct: None,
                voters: Vec::new(),
            });
        }
        Some(id)
    }

    /// Files an outgoing event with its standing, the
    /// demo send; the body carries the name.
    pub fn send_event_to(&mut self, chat_id: ChatId, event: EventMessage) -> Option<MessageId> {
        let id = self.send_typed_to(chat_id, MessageKind::Event, &event.name, None, false)?;
        if let Some(message) = self.messages_mut().iter_mut().find(|m| m.id == id) {
            message.event = Some(event);
        }
        Some(id)
    }

    /// Casts or changes my vote on a poll, the core
    /// `apply_vote` rule whole (single-choice moves or
    /// retracts, multiple toggles). `false` for an
    /// unknown id, a non-poll, or an option the poll
    /// does not carry.
    pub fn vote_poll(&mut self, id: MessageId, option: usize) -> bool {
        let Some(message) = self.messages_mut().iter_mut().find(|m| m.id == id) else {
            return false;
        };
        let Some(poll) = &mut message.poll else {
            return false;
        };
        if option >= poll.options.len() {
            return false;
        }
        let (options, my_votes) =
            core::rich::apply_vote(&poll.options, &poll.my_votes, poll.multiple, option);
        poll.options = options;
        poll.my_votes = my_votes;
        true
    }

    /// Answers an event, or updates my guest count with
    /// a Going answer: my old answer leaves its bucket,
    /// the new one joins, the egui local apply. `false`
    /// for an unknown id or a non-event.
    pub fn respond_event(&mut self, id: MessageId, response: EventRsvp, guests: i32) -> bool {
        let Some(message) = self.messages_mut().iter_mut().find(|m| m.id == id) else {
            return false;
        };
        let Some(event) = &mut message.event else {
            return false;
        };
        if event.canceled {
            return false;
        }
        match event.my_rsvp {
            Some(EventRsvp::Going) => event.going = event.going.saturating_sub(1),
            Some(EventRsvp::Maybe) => event.maybe = event.maybe.saturating_sub(1),
            Some(EventRsvp::NotGoing) => {
                event.not_going = event.not_going.saturating_sub(1);
            }
            None => {}
        }
        match response {
            EventRsvp::Going => event.going = event.going.saturating_add(1),
            EventRsvp::Maybe => event.maybe = event.maybe.saturating_add(1),
            EventRsvp::NotGoing => event.not_going = event.not_going.saturating_add(1),
        }
        event.my_rsvp = Some(response);
        event.my_guests = guests.max(0);
        true
    }

    /// Replaces an event's fields whole (an edit or a
    /// cancellation), keeping my answer, guest count and
    /// the tallies the ballots already earned, the egui
    /// `apply_event_edit` keep rule. `false` for an
    /// unknown id or a non-event.
    pub fn edit_event(&mut self, id: MessageId, fields: EventMessage) -> bool {
        let Some(message) = self.messages_mut().iter_mut().find(|m| m.id == id) else {
            return false;
        };
        let Some(event) = &mut message.event else {
            return false;
        };
        let kept = (event.my_rsvp, event.my_guests, event.going, event.maybe, event.not_going);
        *event = fields;
        (event.my_rsvp, event.my_guests, event.going, event.maybe, event.not_going) = kept;
        message.body = event.name.clone();
        true
    }

    /// Records an incoming voice note as played here.
    /// `false` for an unknown id.
    pub fn mark_voice_played(&mut self, id: MessageId) -> bool {
        match self.messages_mut().iter_mut().find(|m| m.id == id) {
            Some(message) => {
                message.voice_played = true;
                true
            }
            None => false,
        }
    }

    /// Files an outgoing voice note with the length and
    /// waveform the recording measured, the demo send.
    pub fn send_voice_to(
        &mut self,
        chat_id: ChatId,
        secs: u32,
        waveform: Option<Arc<[u8]>>,
    ) -> Option<MessageId> {
        let id = self.send_typed_to(chat_id, MessageKind::Voice, "", None, false)?;
        if let Some(message) = self.messages_mut().iter_mut().find(|m| m.id == id) {
            message.voice_secs = secs;
            message.voice_waveform = waveform;
        }
        Some(id)
    }

    /// Deletes a message and recomputes the chat's activity from what
    /// remains, so list order and preview never point at a ghost.
    pub fn delete_message(&mut self, id: MessageId) -> bool {
        let Some(position) = self.messages.iter().position(|m| m.id == id) else {
            return false;
        };
        let chat_id = self.messages[position].chat_id;
        self.messages_mut().remove(position);
        // Activity and the roster preview recompute
        // from what remains, so neither points at the
        // deleted ghost; nothing remaining clears the
        // preview whole.
        let last = self.last_message(chat_id).map(|message| {
            (
                message.sent_at,
                message.preview(),
                match &message.sender {
                    Sender::Other(sender) => Some(sender.clone()),
                    Sender::Me => None,
                },
            )
        });
        self.edit_chat(chat_id, |chat| match last {
            Some((sent_at, preview, sender)) => {
                chat.last_activity = sent_at;
                chat.preview = preview;
                chat.preview_sender = sender;
            }
            None => {
                chat.preview.clear();
                chat.preview_sender = None;
            }
        });
        true
    }

    /// The next second an unkept message in this model
    /// expires, or `None` when no disappearing timer
    /// stands: the sweep gate's deadline, so a caller
    /// on a frame or poll cadence pays one comparison
    /// while the deadline stands in the future and
    /// scans only once it falls due. A kept message
    /// names no deadline, the [`Message::is_expired`]
    /// exemption whole.
    #[must_use]
    pub fn next_message_expiry(&self) -> Option<i64> {
        self.messages
            .iter()
            .filter(|message| !message.kept && message.expires_at > 0)
            .map(|message| message.expires_at)
            .min()
    }

    /// The in-session disappearing-messages sweep:
    /// every message whose timer has run out at `now`
    /// (unix seconds) leaves the model whole, kept
    /// messages standing past their timers, and each
    /// touched chat's activity and roster preview
    /// recompute from what remains, so neither points
    /// at an expired ghost. Label associations naming
    /// a swept message leave with it. Answers the
    /// swept `(chat, message)` pairs in model order,
    /// empty when nothing was due; the caller supplies
    /// the clock, so the pass is testable without
    /// sleeping, the core expiry rule.
    pub fn expire_messages(&mut self, now: i64) -> Vec<(ChatId, MessageId)> {
        let swept: Vec<(ChatId, MessageId)> = self
            .messages
            .iter()
            .filter(|message| message.is_expired(now))
            .map(|message| (message.chat_id, message.id))
            .collect();
        if swept.is_empty() {
            return swept;
        }
        self.messages_mut().retain(|message| !message.is_expired(now));
        for label in self.labels_mut() {
            label.message_ids.retain(|id| !swept.iter().any(|(_, swept_id)| swept_id == id));
        }
        let mut touched: Vec<ChatId> = Vec::new();
        for (chat_id, _) in &swept {
            if !touched.contains(chat_id) {
                touched.push(*chat_id);
            }
        }
        for chat_id in touched {
            let last = self.last_message(chat_id).map(|message| {
                (
                    message.sent_at,
                    message.preview(),
                    match &message.sender {
                        Sender::Other(sender) => Some(sender.clone()),
                        Sender::Me => None,
                    },
                    message.is_outgoing().then_some(message.status),
                )
            });
            self.edit_chat(chat_id, |chat| match last {
                Some((sent_at, preview, sender, delivery)) => {
                    chat.last_activity = sent_at;
                    chat.preview = preview;
                    chat.preview_sender = sender;
                    chat.preview_delivery = delivery;
                }
                None => {
                    chat.preview.clear();
                    chat.preview_sender = None;
                    chat.preview_delivery = None;
                }
            });
        }
        swept
    }

    /// Clears one chat's messages, keeping starred ones
    /// when `keep_starred` stands, the clear confirmation's
    /// checkbox rule. The chat row, its settings and its
    /// draft stay. `false` for an unknown chat.
    pub fn clear_chat(&mut self, id: ChatId, keep_starred: bool) -> bool {
        if self.chat(id).is_none() {
            return false;
        }
        self.messages_mut().retain(|m| m.chat_id != id || (keep_starred && m.starred));
        // The roster preview leaves with the cleared
        // messages, the egui demo clear settlement,
        // even when a starred survivor stays.
        self.edit_chat(id, |chat| {
            chat.preview.clear();
            chat.preview_sender = None;
        });
        true
    }

    /// Deletes one chat whole: row, messages, draft and
    /// selection. `false` for an unknown chat.
    pub fn delete_chat(&mut self, id: ChatId) -> bool {
        if self.chat(id).is_none() {
            return false;
        }
        let gone: Vec<MessageId> =
            self.messages.iter().filter(|m| m.chat_id == id).map(|m| m.id).collect();
        self.remove_chats(id);
        // The detached slot leaves with its chat, the
        // egui deletion rule, and a Meta AI standing
        // naming the gone chat clears with it.
        if self.detached_chat.as_ref().is_some_and(|chat| chat.id == id) {
            self.detached_chat = None;
        }
        if self.meta_ai_chat_id == Some(id) {
            self.meta_ai_chat_id = None;
        }
        self.messages_mut().retain(|m| m.chat_id != id);
        self.drafts_mut().remove(&id);
        for label in self.labels_mut() {
            label.chat_ids.retain(|chat_id| *chat_id != id);
            label.message_ids.retain(|message_id| !gone.contains(message_id));
        }
        if self.selected_chat == Some(id) {
            self.selected_chat = None;
        }
        true
    }

    /// Adds one broadcast-list chat row, the demo
    /// counterpart of a list the phone created. The name
    /// stands as given; an empty name adds nothing.
    pub fn add_broadcast_chat(&mut self, name: &str) -> Option<ChatId> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let id = ChatId(self.chats.iter().map(|chat| chat.id.0).max().unwrap_or(0) + 1);
        let at = self.tick();
        self.push_chat(Chat::new(id.0, name, ChatKind::Broadcast, "", at));
        Some(id)
    }

    /// Renames one chat row in place. `false` for an
    /// unknown chat or an empty name.
    pub fn rename_chat(&mut self, id: ChatId, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        self.edit_chat(id, |chat| chat.name = name.to_owned())
            .is_some()
    }

    /// Every message sent on one epoch day, oldest first:
    /// the date-filtered search's day half, query or not.
    #[must_use]
    pub fn messages_on_day(&self, day: i64) -> Vec<&Message> {
        let mut hits: Vec<&Message> = self
            .messages
            .iter()
            .filter(|message| message.sent_at.div_euclid(MINUTES_PER_DAY) == day)
            .collect();
        hits.sort_by_key(|message| (message.sent_at, message.id));
        hits
    }

    // -- status --------------------------------------------------------------

    /// Unseen first, muted authors last, newest first within each group.
    #[must_use]
    pub fn statuses(&self) -> Vec<&StatusUpdate> {
        let mut statuses: Vec<&StatusUpdate> = self.statuses.iter().collect();
        statuses.sort_by(|a, b| {
            a.author_muted
                .cmp(&b.author_muted)
                .then_with(|| a.seen.cmp(&b.seen))
                .then_with(|| b.posted_at.cmp(&a.posted_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        statuses
    }

    /// This account's own status updates, newest first,
    /// apart from the feed: the native My status surface
    /// reads these, the feed never contains them.
    #[must_use]
    pub fn own_statuses(&self) -> Vec<&StatusUpdate> {
        let mut own: Vec<&StatusUpdate> = self.own_statuses.iter().collect();
        own.sort_by(|a, b| b.posted_at.cmp(&a.posted_at).then_with(|| a.id.cmp(&b.id)));
        own
    }

    #[must_use]
    pub fn unseen_status_count(&self) -> usize {
        self.statuses.iter().filter(|status| !status.seen && !status.author_muted).count()
    }

    pub fn mark_status_seen(&mut self, id: StatusId) -> bool {
        match self.statuses_mut().iter_mut().find(|s| s.id == id) {
            Some(status) => {
                status.seen = true;
                true
            }
            None => false,
        }
    }

    // -- channels and communities -------------------------------------------

    #[must_use]
    /// Sets or clears my reaction on one feed status.
    /// `false` for an unknown id or an own update, which
    /// native never reacts to.
    pub fn set_status_reaction(&mut self, id: StatusId, reaction: Option<char>) -> bool {
        match self.statuses_mut().iter_mut().find(|status| status.id == id) {
            Some(status) => {
                status.my_reaction = reaction;
                true
            }
            None => false,
        }
    }

    /// Replies to one feed status: the outgoing text
    /// lands in the author's direct chat, the local echo
    /// the egui demo reply files. An author with no chat
    /// yet gains the direct chat a reply starts, the way
    /// the real client opens one. `None` for an unknown
    /// or own status, or a blank reply.
    pub fn reply_to_status(&mut self, id: StatusId, body: &str) -> Option<(ChatId, MessageId)> {
        let body = body.trim();
        if body.is_empty() {
            return None;
        }
        let author = self
            .statuses
            .iter()
            .find(|status| status.id == id)
            .map(|status| status.author.clone())?;
        let chat_id = match self
            .chats
            .iter()
            .find(|chat| chat.kind == ChatKind::Direct && chat.name == author)
        {
            Some(chat) => chat.id,
            None => {
                let chat_id = self.next_chat_id();
                let at = self.tick();
                self.push_chat(Chat::new(chat_id.0, &author, ChatKind::Direct, "", at));
                chat_id
            }
        };
        let message_id = self.send_message_to(chat_id, body)?;
        Some((chat_id, message_id))
    }

    /// The standing status-privacy record.
    #[must_use]
    pub fn status_audience(&self) -> &StatusAudience {
        &self.status_audience
    }

    /// Writes the status-privacy record: mode and list
    /// whole, each cross-post flag only when named, so an
    /// audience edit never resets cross-posting.
    pub fn set_status_audience(
        &mut self,
        mode: StatusAudienceMode,
        list: Vec<String>,
        share_facebook: Option<bool>,
        share_instagram: Option<bool>,
    ) {
        self.status_audience.mode = mode;
        self.status_audience.list = list;
        if let Some(on) = share_facebook {
            self.status_audience.share_facebook = on;
        }
        if let Some(on) = share_instagram {
            self.status_audience.share_instagram = on;
        }
    }

    /// Mutes or unmutes one author's status updates by
    /// address. `false` when no feed status names that
    /// author, so the caller refuses instead of filing a
    /// mute nobody stands behind.
    pub fn set_status_author_muted(&mut self, author_address: &str, muted: bool) -> bool {
        let mut known = false;
        for status in self.statuses_mut() {
            if status.author_address == author_address {
                status.author_muted = muted;
                known = true;
            }
        }
        known
    }

    /// Posts one of my own status updates at the demo
    /// clock and answers it whole, the local post the
    /// egui demo composer files. The id is fresh past
    /// every standing status, feed and mine alike.
    pub fn post_own_status(
        &mut self,
        kind: StatusKind,
        caption: String,
        media_bytes: Option<PhotoBytes>,
        thumbnail: Option<PhotoBytes>,
    ) -> StatusUpdate {
        let id = self
            .statuses
            .iter()
            .chain(self.own_statuses.iter())
            .map(|status| status.id.0)
            .max()
            .unwrap_or(0)
            + 1;
        let posted_at = self.tick();
        let video_source = match (&kind, &media_bytes) {
            (StatusKind::Video { .. }, Some(bytes)) => {
                Some(StatusVideoSource::Bytes(bytes.clone()))
            }
            _ => None,
        };
        let status = StatusUpdate {
            id: StatusId(id),
            author: "You".to_owned(),
            author_address: "You".to_owned(),
            kind,
            caption,
            media_bytes,
            thumbnail,
            media_fetch: StatusMediaFetch::Ready,
            video_source,
            reactions: Vec::new(),
            viewers: Vec::new(),
            posted_at,
            seen: true,
            author_muted: false,
            own: true,
            my_reaction: None,
        };
        self.own_statuses_mut().push(status.clone());
        status
    }

    /// Deletes one of my own status updates. `false` for
    /// an id no own update carries: a feed status is
    /// never deletable here.
    pub fn delete_own_status(&mut self, id: StatusId) -> bool {
        let before = self.own_statuses.len();
        self.own_statuses_mut().retain(|status| status.id != id);
        self.own_statuses.len() != before
    }

    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }

    /// The rail badge's channel count: muted and
    /// archived channels silent, the core
    /// `channels_have_unread` quiet rule. Each count is
    /// adopted from the wire, so the total saturates
    /// instead of overflowing, the core `total_unread`
    /// rule.
    #[must_use]
    pub fn channel_unread_count(&self) -> u32 {
        self.channels
            .iter()
            .filter(|channel| !channel.muted && !channel.archived)
            .fold(0u32, |total, channel| total.saturating_add(channel.unread_count))
    }

    pub fn mark_channel_read(&mut self, id: ChannelId) -> bool {
        match self.channels_mut().iter_mut().find(|c| c.id == id) {
            Some(channel) => {
                channel.unread_count = 0;
                true
            }
            None => false,
        }
    }

    pub fn toggle_channel_muted(&mut self, id: ChannelId) -> bool {
        match self.channels_mut().iter_mut().find(|c| c.id == id) {
            Some(channel) => {
                channel.muted = !channel.muted;
                true
            }
            None => false,
        }
    }

    #[must_use]
    /// Follows or unfollows one channel. `false` for an
    /// unknown id.
    pub fn set_channel_following(&mut self, id: ChannelId, following: bool) -> bool {
        match self.channels_mut().iter_mut().find(|channel| channel.id == id) {
            Some(channel) => {
                channel.following = following;
                // Admin and owner standings survive a follow
                // write; only the guest/follower line moves.
                if !channel.role.can_post() {
                    channel.role =
                        if following { ChannelRole::Follower } else { ChannelRole::Guest };
                }
                true
            }
            None => false,
        }
    }

    /// Mutable channel rows, for the backend adapter
    /// applying a confirmed channel write to its model.
    pub fn channels_mut(&mut self) -> &mut Vec<Channel> {
        Rc::make_mut(&mut self.channels)
    }

    /// The channel's standing posts. The demo model
    /// carries the last post only, so the stream is that
    /// one post, never an invented history behind it; an
    /// unknown or post-less channel reads empty.
    #[must_use]
    pub fn channel_posts(&self, id: ChannelId) -> Vec<ChannelPost> {
        let Some(channel) = self.channels.iter().find(|channel| channel.id == id) else {
            return Vec::new();
        };
        if channel.last_post.is_empty() {
            return Vec::new();
        }
        vec![ChannelPost {
            id: format!("{}-post", channel.id.0),
            kind: ChannelPostKind::Text,
            body: channel.last_post.clone(),
            sent_at: channel.last_activity,
            media_bytes: None,
            duration_secs: 0,
            document_name: None,
            // My reaction and its tally live in the demo
            // backend's one channel record, folded in by
            // its `channel_posts`; the model carries none.
            reactions: Vec::new(),
            my_reaction: None,
            poll: None,
            views: None,
            edited: false,
        }]
    }

    /// Creates a channel locally, the demo counterpart of
    /// the wire `CreateChannel`: this account owns it, the
    /// row lands at the head of the list muted like the
    /// egui demo create files it, and no post stands behind
    /// it yet. The roster chat files beside it, the live
    /// create's `fresh_channel_chat` rule, so the channel
    /// view's composer door opens a real conversation the
    /// owner posts from instead of answering unavailable
    /// forever. `None` for a blank name.
    pub fn create_channel(&mut self, name: &str, description: &str) -> Option<ChannelId> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let id = ChannelId(self.channels.iter().map(|channel| channel.id.0).max().unwrap_or(0) + 1);
        let chat_id = self.next_chat_id();
        let at = self.tick();
        let mut roster = Chat::new(chat_id.0, name, ChatKind::Channel, "", at);
        roster.muted = true;
        self.push_chat(roster);
        self.channels_mut().insert(
            0,
            Channel {
                id,
                name: name.to_owned(),
                description: description.trim().to_owned(),
                following: true,
                role: ChannelRole::Owner,
                followers: 0,
                verified: false,
                unread_count: 0,
                muted: true,
                follower_muted: false,
                favorite: false,
                blocked: false,
                archived: false,
                invite_code: None,
                chat_id: Some(chat_id),
                created_at: at,
                last_post: String::new(),
                last_activity: at,
            },
        );
        Some(id)
    }

    /// Rewrites the standing post named by `post_id`, the
    /// demo counterpart of the wire `EditChannelUpdate`.
    /// `false` for an unknown channel or post.
    pub fn edit_channel_post(&mut self, id: ChannelId, post_id: &str, text: &str) -> bool {
        match self.channels_mut().iter_mut().find(|channel| channel.id == id) {
            Some(channel)
                if !channel.last_post.is_empty() && post_id == format!("{}-post", channel.id.0) =>
            {
                channel.last_post = text.to_owned();
                true
            }
            _ => false,
        }
    }

    /// Deletes the standing post named by `post_id`
    /// (the id [`DemoModel::channel_posts`] minted).
    /// `false` for an unknown channel or post.
    pub fn delete_channel_post(&mut self, id: ChannelId, post_id: &str) -> bool {
        match self.channels_mut().iter_mut().find(|channel| channel.id == id) {
            Some(channel)
                if !channel.last_post.is_empty() && post_id == format!("{}-post", channel.id.0) =>
            {
                channel.last_post.clear();
                true
            }
            _ => false,
        }
    }

    pub fn communities(&self) -> &[Community] {
        &self.communities
    }

    pub fn mark_community_read(&mut self, id: CommunityId) -> bool {
        match self.communities_mut().iter_mut().find(|c| c.id == id) {
            Some(community) => {
                community.unread_count = 0;
                true
            }
            None => false,
        }
    }

    fn community_mut(&mut self, id: CommunityId) -> Option<&mut Community> {
        self.communities_mut().iter_mut().find(|c| c.id == id)
    }

    fn next_chat_id(&self) -> ChatId {
        let from_chats = self.chats.iter().map(|chat| chat.id.0).max().unwrap_or(0);
        let from_other = self
            .communities
            .iter()
            .flat_map(|community| community.other_groups.iter().map(|group| group.id.0))
            .max()
            .unwrap_or(0);
        ChatId(from_chats.max(from_other) + 1)
    }

    /// Creates a community locally, the demo counterpart of
    /// the wire `CreateCommunity`: the announcement group
    /// is a real roster chat under the community's name,
    /// this account admins it, and the community lands at
    /// the head of the list. `None` for a blank name.
    pub fn create_community(
        &mut self,
        name: &str,
        description: Option<&str>,
    ) -> Option<CommunityId> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let chat_id = self.next_chat_id();
        let at = self.tick();
        let mut announcement = Chat::new(chat_id.0, name, ChatKind::Group, "", at);
        announcement.subtitle = "Announcements".to_owned();
        self.push_chat(announcement);
        let id = CommunityId(
            self.communities.iter().map(|community| community.id.0).max().unwrap_or(0) + 1,
        );
        let mut community = Community::bare(id, name.to_owned());
        community.description =
            description.map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
        community.member_count = 1;
        community.announcement_chat = Some(chat_id);
        community.own_admin = true;
        community.last_activity = at;
        self.communities_mut().insert(0, community);
        Some(id)
    }

    /// Creates a subgroup inside a community: a real group
    /// chat filed under it. `None` for an unknown
    /// community or a blank name.
    pub fn create_community_subgroup(&mut self, id: CommunityId, name: &str) -> Option<ChatId> {
        let name = name.trim();
        if name.is_empty() || self.community_mut(id).is_none() {
            return None;
        }
        let chat_id = self.next_chat_id();
        let at = self.tick();
        self.push_chat(Chat::new(chat_id.0, name, ChatKind::Group, "", at));
        if let Some(community) = self.community_mut(id) {
            community.groups.push(chat_id);
            community.last_activity = at;
        }
        Some(chat_id)
    }

    /// Creates a group chat from picked direct chats: the
    /// subtitle names the participants and You, the seeded
    /// groups' form. `None` for a blank subject or a pick
    /// that is not a direct chat.
    pub fn create_group(&mut self, name: &str, participants: &[ChatId]) -> Option<ChatId> {
        let name = name.trim();
        if name.is_empty() || participants.is_empty() {
            return None;
        }
        let mut names = Vec::new();
        for id in participants {
            let chat = self.chat(*id)?;
            if chat.kind != ChatKind::Direct {
                return None;
            }
            names.push(chat.name.clone());
        }
        names.push("You".to_owned());
        let chat_id = self.next_chat_id();
        let at = self.tick();
        let mut chat = Chat::new(chat_id.0, name, ChatKind::Group, &names.join(", "), at);
        chat.last_activity = at;
        self.push_chat(chat);
        Some(chat_id)
    }

    /// Joins a not-yet-joined subgroup: it becomes a roster
    /// group chat under the community. `false` when the
    /// group is not joinable here.
    pub fn join_community_group(&mut self, id: CommunityId, group: ChatId) -> bool {
        let Some(community) = self.community_mut(id) else {
            return false;
        };
        let Some(at) = community.other_groups.iter().position(|other| other.id == group) else {
            return false;
        };
        let other = community.other_groups.remove(at);
        community.groups.push(group);
        let at = self.tick();
        let mut chat = Chat::new(group.0, &other.name, ChatKind::Group, "", at);
        chat.last_activity = at;
        self.push_chat(chat);
        true
    }

    /// Links an existing group into a community. `false`
    /// for an unknown community, a non-group chat, or a
    /// group already filed under a community.
    pub fn link_community_group(&mut self, id: CommunityId, group: ChatId) -> bool {
        let is_group = self.chat(group).is_some_and(|chat| chat.is_group());
        let filed = self.communities.iter().any(|community| {
            community.groups.contains(&group) || community.announcement_chat == Some(group)
        });
        if !is_group || filed {
            return false;
        }
        let Some(community) = self.community_mut(id) else {
            return false;
        };
        community.groups.push(group);
        community.link_candidates.retain(|candidate| *candidate != group);
        true
    }

    /// Unlinks a subgroup; the group survives standalone.
    pub fn unlink_community_group(&mut self, id: CommunityId, group: ChatId) -> bool {
        let Some(community) = self.community_mut(id) else {
            return false;
        };
        let before = community.groups.len();
        community.groups.retain(|filed| *filed != group);
        if community.groups.len() == before {
            return false;
        }
        if !community.link_candidates.contains(&group) {
            community.link_candidates.push(group);
        }
        true
    }

    /// Removes a member from the whole community.
    pub fn remove_community_member(&mut self, id: CommunityId, address: &str) -> bool {
        let Some(community) = self.community_mut(id) else {
            return false;
        };
        let before = community.members.len();
        community.members.retain(|member| member.address != address);
        if community.members.len() == before {
            return false;
        }
        community.member_count = community.member_count.saturating_sub(1);
        true
    }

    /// Promotes or demotes a community member.
    pub fn set_community_member_admin(
        &mut self,
        id: CommunityId,
        address: &str,
        admin: bool,
    ) -> bool {
        let Some(community) = self.community_mut(id) else {
            return false;
        };
        match community.members.iter_mut().find(|member| member.address == address) {
            Some(member) => {
                member.admin = admin;
                true
            }
            None => false,
        }
    }

    /// Fetches (or resets) the demo invite link. The link
    /// is a labelled demo fixture, never a real invite:
    /// it names the demo community and a reset generation.
    pub fn fetch_community_invite(&mut self, id: CommunityId, reset: bool) -> Option<String> {
        let community = self.community_mut(id)?;
        if reset || community.invite_link.is_none() {
            let generation = community
                .invite_link
                .as_deref()
                .and_then(|link| link.rsplit('-').next())
                .and_then(|tail| tail.parse::<u32>().ok())
                .map_or(1, |generation| generation.saturating_add(1));
            community.invite_link =
                Some(format!("https://chat.whatsapp.com/demo-community-{}-{generation}", id.0));
        }
        community.invite_link.clone()
    }

    /// Deactivates a community: subgroups survive as
    /// ordinary groups, the announcement chat goes away.
    pub fn deactivate_community(&mut self, id: CommunityId) -> bool {
        let Some(at) = self.communities.iter().position(|community| community.id == id) else {
            return false;
        };
        let community = self.communities_mut().remove(at);
        if let Some(chat_id) = community.announcement_chat {
            self.remove_chats(chat_id);
            self.messages_mut().retain(|message| message.chat_id != chat_id);
            if self.selected_chat == Some(chat_id) {
                self.selected_chat = None;
            }
        }
        true
    }

    /// Leaves a community: it drops out of the list and
    /// its announcement chat is archived, the leave-group
    /// rule applied to the parent group.
    pub fn exit_community(&mut self, id: CommunityId) -> bool {
        let Some(at) = self.communities.iter().position(|community| community.id == id) else {
            return false;
        };
        let community = self.communities_mut().remove(at);
        if let Some(chat_id) = community.announcement_chat {
            let _ = self.set_archived(chat_id, true);
        }
        true
    }

    // -- calls ---------------------------------------------------------------

    /// Most recent call first.
    #[must_use]
    pub fn calls(&self) -> Vec<&Call> {
        let mut calls: Vec<&Call> = self.calls.iter().collect();
        calls.sort_by(|a, b| b.started_at.cmp(&a.started_at).then_with(|| a.id.cmp(&b.id)));
        calls
    }

    #[must_use]
    pub fn missed_call_count(&self) -> usize {
        self.calls.iter().filter(|call| call.direction == CallDirection::Missed).count()
    }

    // -- labels --------------------------------------------------------------

    /// Labels by name, case-folded with the raw name
    /// breaking ties, the egui list order.
    #[must_use]
    pub fn labels(&self) -> Vec<&Label> {
        let mut labels: Vec<&Label> = self.labels.iter().collect();
        // The folded name stands once per label, not
        // once per comparison: the tag walk in front
        // of the chat list snapshot reads this order
        // every frame.
        labels.sort_by_cached_key(|label| (label.name.to_lowercase(), label.name.clone()));
        labels
    }

    /// Creates or renames/recolors one label, associations
    /// untouched. An existing id edits in place; a new id
    /// files with no chats yet.
    pub fn save_label(&mut self, id: &str, name: &str, color: i32) {
        match self.labels_mut().iter_mut().find(|label| label.id == id) {
            Some(label) => {
                label.name = name.to_owned();
                label.color = color;
            }
            None => self.labels_mut().push(Label {
                id: id.to_owned(),
                name: name.to_owned(),
                color,
                chat_ids: Vec::new(),
                message_ids: Vec::new(),
                predefined_id: None,
                list_type: None,
            }),
        }
    }

    /// Stamps one label a custom list (`list_type` 5),
    /// the egui lists-create local stamp: the wire save
    /// carries no kind, so the created entry says so
    /// itself until a sync echo classifies it.
    pub fn stamp_custom_list(&mut self, id: &str) {
        if let Some(label) = self.labels_mut().iter_mut().find(|label| label.id == id) {
            label.list_type = Some(5);
        }
    }

    /// Deletes one label and its associations; the chats
    /// keep existing. `false` for an unknown id.
    pub fn delete_label(&mut self, id: &str) -> bool {
        let before = self.labels.len();
        self.labels_mut().retain(|label| label.id != id);
        if self.label_filter.as_deref() == Some(id) {
            self.label_filter = None;
        }
        self.labels.len() != before
    }

    /// Adds or removes one chat association. `false` for
    /// an unknown label or chat; setting the standing
    /// value still answers `true`.
    pub fn set_chat_label(&mut self, label_id: &str, chat_id: ChatId, labeled: bool) -> bool {
        if self.chat(chat_id).is_none() {
            return false;
        }
        let Some(label) = self.labels_mut().iter_mut().find(|label| label.id == label_id) else {
            return false;
        };
        if labeled {
            if !label.chat_ids.contains(&chat_id) {
                label.chat_ids.push(chat_id);
            }
        } else {
            label.chat_ids.retain(|id| *id != chat_id);
        }
        true
    }

    /// Adds or removes one message association. `false`
    /// for an unknown label or message; setting the
    /// standing value still answers `true`.
    pub fn set_message_label(
        &mut self,
        label_id: &str,
        message_id: MessageId,
        labeled: bool,
    ) -> bool {
        if self.message(message_id).is_none() {
            return false;
        }
        let Some(label) = self.labels_mut().iter_mut().find(|label| label.id == label_id) else {
            return false;
        };
        if labeled {
            if !label.message_ids.contains(&message_id) {
                label.message_ids.push(message_id);
            }
        } else {
            label.message_ids.retain(|id| *id != message_id);
        }
        true
    }

    // -- settings --------------------------------------------------------------

    pub fn toggle_theme(&mut self) {
        self.settings.theme = match self.settings.theme {
            Theme::Dark => Theme::Light,
            Theme::Light => Theme::Dark,
        };
    }
}

/// `HH:MM` clock label for a wall-clock minute value.
#[must_use]
pub fn format_clock(minutes: i64) -> String {
    let minute_of_day = minutes.rem_euclid(MINUTES_PER_DAY);
    format!("{:02}:{:02}", minute_of_day / 60, minute_of_day % 60)
}

/// Civil date (year, month, day) for a wall-minute
/// value, Hinnant's civil-from-days on the model's
/// local grid: the event card's calendar tile and when
/// line and the edit form's date fields read it.
#[must_use]
pub fn civil_from_wall_minutes(minutes: i64) -> (i64, u32, u32) {
    let z = minutes.div_euclid(MINUTES_PER_DAY).saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe.saturating_add(era.saturating_mul(400));
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y.saturating_add(1) } else { y }, m, d)
}

/// The event form's strict text fields for one
/// wall-minute instant, `YYYY-MM-DD` and `HH:MM`, the
/// egui `fmt_event_form_fields` on the model grid.
#[must_use]
pub fn event_form_fields(wall_minutes: i64) -> (String, String) {
    let (y, m, d) = civil_from_wall_minutes(wall_minutes);
    (format!("{y:04}-{m:02}-{d:02}"), format_clock(wall_minutes))
}

/// Relative day label against `now`, for chat rows and date dividers.
#[must_use]
pub fn format_day_label(minutes: i64, now: i64) -> String {
    let days_ago = now.div_euclid(MINUTES_PER_DAY) - minutes.div_euclid(MINUTES_PER_DAY);
    match days_ago {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ => format!("Day {}", minutes.div_euclid(MINUTES_PER_DAY)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visible_ids(model: &DemoModel) -> Vec<u32> {
        model.visible_chats().iter().map(|chat| chat.id.0).collect()
    }

    /// Brutal load fixture, run by hand in release:
    /// `cargo test --release -p gpui-app load_127 -- --ignored --nocapture`.
    /// 2,000 chats with 50 cached messages each, one
    /// 20,000-message chat, media bytes shared by Arc.
    /// Every phase prints its median wall time against
    /// the 8.33 ms frame budget; nothing here asserts
    /// a time, the numbers are the evidence.
    #[test]
    #[ignore = "load measurement, run in release by hand"]
    fn load_127_roster_search_and_long_chat() {
        use std::time::Instant;
        let mut model = DemoModel::empty();
        let photo: PhotoBytes = Arc::from(vec![7_u8; 50_000].into_boxed_slice());
        let mut next_id = 1_u64;
        for chat in 1..=2_000_u32 {
            let mut row = Chat::new(
                chat,
                &format!("Contact {chat}"),
                ChatKind::Direct,
                "online",
                i64::from(chat),
            );
            row.preview = "See you at the garden market".to_owned();
            row.unread_count = chat % 3;
            model.chats_mut().push(row);
            for index in 0..50 {
                let needle = if chat % 500 == 0 && index == 25 { " needleword" } else { "" };
                let mut message = Message::outgoing(
                    next_id,
                    chat,
                    &format!(
                        "Message {index} about the garden market and the \
                         weekend plan with everyone from the office{needle}"
                    ),
                    i64::from(chat) * 100 + index,
                );
                if index % 10 == 0 {
                    message.kind = MessageKind::Image;
                    message.media_bytes = Some(photo.clone());
                }
                next_id += 1;
                model.messages_mut().push(message);
            }
        }
        model.chats_mut().push(Chat::new(9_999, "Long Chat", ChatKind::Group, "many", 999_999));
        for index in 0..20_000_i64 {
            model.messages_mut().push(Message::outgoing(
                next_id,
                9_999,
                "A long conversation line about the garden market plan",
                1_000_000 + index,
            ));
            next_id += 1;
        }
        assert_eq!(model.chats.len(), 2_001);
        assert_eq!(model.messages.len(), 120_000);

        fn median_ms(label: &str, runs: usize, mut phase: impl FnMut() -> usize) {
            let mut samples = Vec::with_capacity(runs);
            let mut checksum = 0_usize;
            for _ in 0..runs {
                let start = Instant::now();
                checksum = checksum.wrapping_add(phase());
                samples.push(start.elapsed().as_secs_f64() * 1_000.0);
            }
            samples.sort_by(f64::total_cmp);
            println!(
                "load127 {label}: median {:.3} ms min {:.3} max {:.3} \
                 budget8.33 x{:.2} checksum {checksum}",
                samples[runs / 2],
                samples[0],
                samples[runs - 1],
                samples[runs / 2] / 8.33,
            );
        }

        median_ms("visible_chats resting roster", 30, || model.visible_chats().len());
        model.set_search_query("needleword");
        median_ms("visible_chats search rare token", 30, || model.visible_chats().len());
        assert_eq!(model.visible_chats().len(), 4);
        model.set_search_query("garden market");
        median_ms("visible_chats search common tokens", 30, || model.visible_chats().len());
        model.clear_search();
        median_ms("search_messages rare token", 30, || model.search_messages("needleword").len());
        median_ms("search_messages common token", 30, || {
            model.search_messages("garden").len()
        });
        median_ms("messages_for long chat 20k", 30, || model.messages_for(ChatId(9_999)).len());
        median_ms("last_messages_by_chat roster", 30, || model.last_messages_by_chat().len());
        median_ms("model clone snapshot", 30, || model.clone().messages.len());
        median_ms("media preview and paintable scan", 30, || {
            model
                .messages
                .iter()
                .filter(|message| message.paintable_media_bytes().is_some())
                .map(|message| message.preview().len())
                .sum()
        });
        median_ms("unread badge count", 30, || model.unread_badge_count() as usize);
    }


    #[test]
    fn model_clone_shares_collections_until_an_edit() {
        // The snapshot contract behind the shared
        // collections: a clone stands on the same
        // chats, messages and drafts, an edit on
        // either side copies only its collection,
        // and neither side ever sees the other move.
        let mut model = DemoModel::demo();
        let chat_id = model.chats()[0].id;
        let mut snapshot = model.clone();
        assert!(Rc::ptr_eq(&model.chats, &snapshot.chats));
        assert!(Rc::ptr_eq(&model.messages, &snapshot.messages));
        assert!(Rc::ptr_eq(&model.drafts, &snapshot.drafts));
        assert_eq!(model, snapshot);

        let sent = snapshot.send_message_to(chat_id, "snapshot only").unwrap();
        assert!(snapshot.message(sent).is_some());
        assert!(model.message(sent).is_none(), "the edit stays on its side");
        assert!(!Rc::ptr_eq(&model.messages, &snapshot.messages));
        assert!(!Rc::ptr_eq(&model.chats, &snapshot.chats), "send edits the row too");

        model.set_draft(chat_id, "original only");
        assert_eq!(model.draft(chat_id), "original only");
        assert_eq!(snapshot.draft(chat_id), "", "the draft stays on its side");
        assert!(!Rc::ptr_eq(&model.drafts, &snapshot.drafts));
    }

    #[test]
    fn field_matches_token_answers_the_folded_rule() {
        // The oracle is the rule this matcher replaced:
        // fold the whole field, then substring. Tokens
        // stand lowercased, as search_tokens leaves them.
        for (field, token) in [
            ("Emma Wilson", "emma"),
            ("Emma Wilson", "wilson"),
            ("Garden MARKET", "market"),
            ("marketplace", "market"),
            ("CAFÉ", "café"),
            ("İstanbul", "i̇stanbul"),
            ("ΟΣ", "ος"),
            ("Straße", "straße"),
            ("plain words", "absent"),
            ("plain words", ""),
            ("", "word"),
            ("ÜMLÄUT", "ümläut"),
        ] {
            assert_eq!(
                field_matches_token(field, token),
                field.to_lowercase().contains(token),
                "{field:?} / {token:?}",
            );
        }
    }

    #[test]
    fn masked_search_answers_the_field_list_rule() {
        // The oracle rebuilds the field list the old
        // matcher cloned per chat and folds it whole;
        // the masked path must name the same chats.
        let mut model = DemoModel::demo();
        for query in ["emma", "garden market", "photo", "the", "absentword", "emma garden"] {
            model.set_search_query(query);
            let tokens = search_tokens(query);
            let oracle: Vec<u32> = model
                .chats
                .iter()
                .filter(|chat| !model.is_phantom_chat(chat))
                .filter(|chat| {
                    let last = model.last_message(chat.id);
                    let preview_stands = last.is_none_or(|message| {
                        chat.preview == message.preview()
                            || chat.last_activity > message.sent_at
                    });
                    let mut fields = vec![chat.name.clone()];
                    if preview_stands {
                        fields.push(chat.preview.clone());
                        if let Some(sender) = &chat.preview_sender {
                            fields.push(sender.clone());
                        }
                    }
                    if let Some(last) = last {
                        fields.push(last.preview());
                        fields.push(last.preview_in(crate::i18n::Locale::Id));
                        if let Sender::Other(sender) = &last.sender {
                            fields.push(sender.clone());
                        }
                    }
                    fields.extend(
                        model
                            .messages
                            .iter()
                            .filter(|message| {
                                message.chat_id == chat.id
                                    && !message.deleted
                                    && !message.view_once
                            })
                            .map(|message| message.body.clone()),
                    );
                    let folded: Vec<String> =
                        fields.iter().map(|field| field.to_lowercase()).collect();
                    tokens
                        .iter()
                        .all(|token| folded.iter().any(|field| field.contains(token.as_str())))
                })
                .map(|chat| chat.id.0)
                .collect();
            let mut visible = visible_ids(&model);
            visible.sort_unstable();
            let mut oracle = oracle;
            oracle.sort_unstable();
            assert_eq!(visible, oracle, "query {query:?}");
        }
    }

    #[test]
    fn search_past_the_mask_width_still_answers() {
        let mut model = DemoModel::empty();
        model.chats_mut().push(Chat::new(1, "Contact", ChatKind::Direct, "online", 10));
        model.messages_mut().push(Message::outgoing(1, 1, "the garden plan", 10));
        model.set_search_query(&"garden ".repeat(65));
        assert_eq!(visible_ids(&model), vec![1]);
        model.set_search_query(&format!("{} absentword", "garden ".repeat(64)));
        assert!(visible_ids(&model).is_empty());
    }

    #[test]
    fn demo_is_deterministic() {
        assert_eq!(DemoModel::demo(), DemoModel::demo());
        // The default is empty, never the demo
        // dataset, so a default taken on the live
        // path paints no sample chats as the account.
        assert_eq!(DemoModel::default(), DemoModel::empty());
        assert!(DemoModel::default().chats().is_empty());
        assert_ne!(DemoModel::default(), DemoModel::demo());
        // The default identity is empty too: no sample
        // name or About paints as the account before
        // the own profile lands, while the labelled
        // demo dataset keeps its seeded identity.
        assert!(Settings::default().profile_name.is_empty());
        assert!(Settings::default().about.is_empty());
        assert!(DemoModel::default().settings.profile_name.is_empty());
        assert!(DemoModel::default().settings.about.is_empty());
        assert_eq!(DemoModel::demo().settings.profile_name, "You");
        assert_eq!(
            DemoModel::demo().settings.about,
            "Hey there! I am using WhatNext."
        );
    }

    #[test]
    fn roster_counts_settle_by_delta_and_no_count_edit_mints_no_stamp() {
        // The counts standing beside the chats
        // answer the filter gates whole at
        // assembly, an edit moving no seat keeps
        // the stamp standing, an edit moving a
        // seat settles that delta alone, and a
        // snapshot assembled fresh from the same
        // rows carries the same counts whole.
        let mut model = DemoModel::demo();
        let oracle = |model: &DemoModel| {
            (
                [
                    ChatFilter::All,
                    ChatFilter::Unread,
                    ChatFilter::Favorites,
                    ChatFilter::Groups,
                ]
                .map(|filter| {
                    model
                        .chats()
                        .iter()
                        .filter(|chat| filter.matches(chat))
                        .count()
                }),
                model
                    .chats()
                    .iter()
                    .filter(|chat| ChatFilter::Archived.matches(chat))
                    .count(),
            )
        };
        assert_eq!(model.roster_counts(), oracle(&model));
        let stamp = model.roster_stamp();
        assert!(model.rename_chat(ChatId(1), "Emma renamed"));
        assert!(model.set_muted(ChatId(1), true));
        assert_eq!(model.roster_stamp(), stamp, "no count moved, no stamp minted");
        assert_eq!(model.roster_counts(), oracle(&model));
        assert!(model.mark_read(ChatId(1)));
        assert_ne!(model.roster_stamp(), stamp, "the unread seat left");
        assert_eq!(model.roster_counts(), oracle(&model));
        let stamp = model.roster_stamp();
        assert!(model.set_archived(ChatId(1), true));
        assert_ne!(model.roster_stamp(), stamp);
        assert_eq!(model.roster_counts(), oracle(&model));
        assert_eq!(model.archived_count(), oracle(&model).1);
        let fresh = DemoModel::from_parts(
            model.chats().to_vec(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Settings::default(),
            BTreeMap::new(),
            0,
        );
        assert_eq!(fresh.roster_counts(), model.roster_counts());
        // A panicking edit settles the seats as
        // they stand behind the panic: the
        // archive flip landed before it, and
        // the counts name the roster held.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            model.edit_chat(ChatId(2), |chat| {
                chat.archived = true;
                panic!("edit panic probe");
            })
        }));
        assert!(outcome.is_err());
        assert!(model.chat(ChatId(2)).expect("chat stands").archived);
        assert_eq!(model.roster_counts(), oracle(&model));
    }

    #[test]
    fn meta_ai_flag_comes_from_the_address_not_the_name() {
        assert!(is_meta_ai_jid("867051314767696@bot"));
        assert!(is_meta_ai_jid(META_AI_CLASSIC_JID));
        // A lookalike contact and the classic number's
        // neighbour are ordinary direct chats.
        assert!(!is_meta_ai_jid("10000000001@s.whatsapp.net"));
        assert!(!is_meta_ai_jid("13135550003@s.whatsapp.net"));
        assert!(!is_meta_ai_jid("120207000000000000@g.us"));
        // Only the labelled demo fixture carries the flag.
        let model = DemoModel::demo();
        let flagged: Vec<u32> =
            model.chats().iter().filter(|chat| chat.meta_ai).map(|chat| chat.id.0).collect();
        assert_eq!(flagged, vec![8]);
    }

    #[test]
    fn visible_chats_pin_first_then_recent_and_hide_archived() {
        let model = DemoModel::demo();
        // Pinned: Emma (18:40), Studio (17:05). Then the demo
        // Meta AI fixture (18:41), Liam, Sofia, Family,
        // Ava by activity. Noah is archived and hidden.
        assert_eq!(visible_ids(&model), vec![1, 2, 8, 3, 4, 5, 7]);
        assert_eq!(model.archived_count(), 1);
    }

    #[test]
    fn channel_and_broadcast_are_their_own_kinds() {
        let channel = Chat::new(20, "Updates", ChatKind::Channel, "", 0);
        let broadcast = Chat::new(21, "Family list", ChatKind::Broadcast, "", 0);
        assert!(channel.is_channel() && !channel.is_group() && !channel.is_broadcast());
        assert!(broadcast.is_broadcast() && !broadcast.is_group() && !broadcast.is_channel());
        // The Groups chip is groups only, the native set:
        // neither a channel nor a broadcast list joins it.
        // The broadcast list still rides the All list; the
        // channel lives in the Channels list and passes
        // no chat-list filter, the egui rule, until it
        // stands archived in its state folder.
        assert!(!ChatFilter::Groups.matches(&channel));
        assert!(!ChatFilter::Groups.matches(&broadcast));
        assert!(!ChatFilter::All.matches(&channel));
        assert!(!ChatFilter::Unread.matches(&channel));
        assert!(!ChatFilter::Favorites.matches(&channel));
        assert!(!ChatFilter::Archived.matches(&channel));
        assert!(ChatFilter::All.matches(&broadcast));
        let mut archived_channel = channel.clone();
        archived_channel.archived = true;
        assert!(ChatFilter::Archived.matches(&archived_channel));
        assert!(!ChatFilter::All.matches(&archived_channel));
    }

    #[test]
    fn archived_count_counts_the_destination_not_the_locked_folder() {
        // The count is the size of the list it labels:
        // the archived demo chat counts while it stands
        // in the destination and stops counting once it
        // joins the locked folder, which owns it then.
        let mut model = DemoModel::demo();
        model.set_filter(ChatFilter::Archived);
        assert_eq!(model.archived_count(), model.visible_chats().len());
        // The destination list the Archived page paints
        // stands the same rows the count names.
        assert_eq!(
            model.archived_chats().iter().map(|chat| chat.id).collect::<Vec<_>>(),
            vec![ChatId(6)]
        );
        assert!(model.set_locked(ChatId(6), true));
        assert_eq!(model.archived_count(), 0);
        assert!(model.visible_chats().is_empty());
        // Locked and archived at once, the chat leaves
        // the destination list whole: the page is no
        // door around the locked folder gate.
        assert!(model.archived_chats().is_empty());
        assert!(model.set_locked(ChatId(6), false));
        assert_eq!(model.archived_count(), 1);
        assert_eq!(model.archived_chats().len(), model.archived_count());
    }

    #[test]
    fn filters_match_native_chips() {
        let mut model = DemoModel::demo();
        model.set_filter(ChatFilter::Unread);
        assert_eq!(visible_ids(&model), vec![1, 2, 4, 5, 7]);
        model.set_filter(ChatFilter::Favorites);
        assert_eq!(visible_ids(&model), vec![1, 3]);
        model.set_filter(ChatFilter::Groups);
        assert_eq!(visible_ids(&model), vec![2, 5]);
        model.set_filter(ChatFilter::Archived);
        assert_eq!(visible_ids(&model), vec![6]);
    }

    #[test]
    fn search_matches_name_and_message_body_case_insensitively() {
        let mut model = DemoModel::demo();
        model.set_search_query("  EMMA ");
        assert_eq!(visible_ids(&model), vec![1]);
        model.set_search_query("shaded route");
        assert_eq!(visible_ids(&model), vec![2]);
        model.set_search_query("no such text");
        assert!(model.visible_chats().is_empty());
        model.clear_search();
        assert_eq!(visible_ids(&model).len(), 7);
    }

    #[test]
    fn plain_search_surfaces_archived_and_matches_word_by_word() {
        // The egui `filter_chats` rule whole: a typed
        // query on the plain list finds the archived
        // chat by title (the Archived panel carries no
        // search control), word by word in any order
        // across title, preview and preview sender,
        // while the unsearched list and a kind-filtered
        // search still hide it, and a locked or channel
        // row never surfaces here.
        let mut model = DemoModel::demo();
        model.set_search_query("brooks noah");
        assert_eq!(visible_ids(&model), vec![6], "archived title, reversed words");
        model.set_search_query("noah market");
        assert_eq!(visible_ids(&model), vec![6], "title plus preview word");
        model.set_filter(ChatFilter::Unread);
        model.set_search_query("noah");
        assert!(model.visible_chats().is_empty(), "a kind-filtered search hides archived");
        model.set_filter(ChatFilter::All);
        assert!(model.set_locked(ChatId(6), true));
        assert!(model.visible_chats().is_empty(), "locked stays behind the folder");
        assert!(model.set_locked(ChatId(6), false));
        assert_eq!(visible_ids(&model), vec![6]);
        model.clear_search();
        assert!(!visible_ids(&model).contains(&6), "unsearched All hides archived");
        // The preview sender is a search field: the
        // group preview names Sofia, and a name plus a
        // preview word narrows to the one row.
        model.set_search_query("sofia shaded");
        assert_eq!(visible_ids(&model), vec![2]);
        model.set_search_query("sofia hikers");
        assert_eq!(visible_ids(&model), vec![2], "sender plus title word");
        // Sealed content never matches: a deleted or
        // view-once body is not a search field.
        let mut sealed = DemoModel::demo();
        let photo = sealed.messages_mut().iter_mut().find(|m| m.id == MessageId(4)).unwrap();
        photo.view_once = true;
        sealed.set_search_query("table is all set");
        assert!(sealed.visible_chats().is_empty(), "view-once caption stays sealed");
        let reply = sealed.messages_mut().iter_mut().find(|m| m.id == MessageId(5)).unwrap();
        reply.deleted = true;
        sealed.set_search_query("bring dessert");
        assert!(sealed.visible_chats().is_empty(), "deleted body never matches");
    }

    #[test]
    fn phantom_direct_rows_hide_until_a_real_signal_stands() {
        // The egui phantom guard whole: a direct chat
        // whose preview is only the encryption notice
        // or nothing, with no unread, pin, favorite or
        // bot standing, is a history record for someone
        // never messaged and hides from the plain list
        // and its search alike, while archived and
        // locked rows keep their folders and a cached
        // message or a real preview returns the row.
        let mut model = DemoModel::demo();
        let mut phantom = Chat::new(40, "Never Messaged", ChatKind::Direct, "", 9_999);
        phantom.preview = "Messages and calls are end-to-end encrypted.".to_owned();
        model.push_chat(phantom);
        let mut blank = Chat::new(41, "Blank Preview", ChatKind::Direct, "", 9_998);
        blank.preview = "  ".to_owned();
        model.push_chat(blank);
        assert!(!visible_ids(&model).contains(&40));
        assert!(!visible_ids(&model).contains(&41));
        model.set_search_query("never messaged");
        assert!(model.visible_chats().is_empty(), "search does not surface a phantom");
        model.clear_search();
        // Each real signal returns its row on its own.
        for signal in ["unread", "pinned", "favorite", "meta", "preview", "message"] {
            let mut model = model.clone();
            if signal == "message" {
                model.messages_mut().push(Message::incoming(
                    900,
                    40,
                    "Never Messaged",
                    "hello",
                    9_999,
                ));
            } else {
                model.edit_chat(ChatId(40), |chat| match signal {
                    "unread" => chat.unread_count = 1,
                    "pinned" => chat.pinned = true,
                    "favorite" => chat.favorite = true,
                    "meta" => chat.meta_ai = true,
                    _ => chat.preview = "see you".to_owned(),
                });
            }
            assert!(visible_ids(&model).contains(&40), "{signal} returns the row");
        }
        // Archived and locked phantoms keep their
        // folders: the Archived destination and the
        // plain-list search still find the archived one.
        model.edit_chat(ChatId(40), |chat| chat.archived = true);
        model.set_filter(ChatFilter::Archived);
        assert!(visible_ids(&model).contains(&40));
        model.set_filter(ChatFilter::All);
        model.set_search_query("never messaged");
        assert_eq!(visible_ids(&model), vec![40]);
        model.clear_search();
        assert!(model.set_locked(ChatId(40), true));
        assert!(!model.chat(ChatId(40)).unwrap().is_phantom());
        // The demo rows stand over cached messages, so
        // reading one never hides it: Sofia's preview
        // field is empty and her voice note is the fact.
        let mut model = DemoModel::demo();
        assert!(model.mark_read(ChatId(4)));
        assert!(visible_ids(&model).contains(&4));
    }

    #[test]
    fn search_messages_spans_chats_oldest_first() {
        let model = DemoModel::demo();
        let hits = model.search_messages("market");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chat_id, ChatId(6));
        assert!(model.search_messages("  ").is_empty());
    }

    #[test]
    fn search_matches_only_the_visible_text_of_each_kind() {
        // The egui matcher the archive index stores: text
        // and media captions match, a document matches by
        // file name and never by caption, and the kinds
        // whose body only names them for previews, plus
        // deleted and view-once messages, match nothing.
        let mut photo = Message::incoming(1, 1, "Emma", "the harbour at dawn", 10);
        photo.kind = MessageKind::Image;
        assert!(photo.matches_search("harbour"));
        photo.view_once = true;
        assert!(!photo.matches_search("harbour"), "a sealed caption never matches");
        photo.view_once = false;
        photo.deleted = true;
        assert!(!photo.matches_search("harbour"), "a tombstone never matches");

        let mut document = Message::incoming(2, 1, "Emma", "the numbers inside", 11);
        document.kind = MessageKind::Document;
        document.document_name = Some("QuarterlyReport".to_owned());
        assert!(document.matches_search("quarterlyreport"));
        assert!(!document.matches_search("numbers"), "never by caption");
        document.document_name = None;
        assert!(!document.matches_search("document"), "no invented fallback name");

        for kind in [
            MessageKind::Voice,
            MessageKind::Location,
            MessageKind::Contact,
            MessageKind::Poll,
            MessageKind::Event,
            MessageKind::Order,
            MessageKind::Unavailable,
            MessageKind::Notice,
        ] {
            let mut named = Message::incoming(3, 1, "Emma", "harbour", 12);
            named.kind = kind;
            assert!(!named.matches_search("harbour"), "{kind:?} carries no search text");
        }
        let mut unsupported = Message::incoming(4, 1, "Emma", "Live location", 13);
        unsupported.kind = MessageKind::Unsupported;
        assert!(unsupported.matches_search("live location"));
        assert!(!unsupported.matches_search(""), "an empty needle matches nothing");
    }

    #[test]
    fn select_chat_marks_read_and_rejects_unknown() {
        let mut model = DemoModel::demo();
        assert!(model.select_chat(ChatId(2)));
        assert_eq!(model.selected_chat(), Some(ChatId(2)));
        assert_eq!(model.chat(ChatId(2)).unwrap().unread_count, 0);
        assert!(!model.select_chat(ChatId(99)));
        assert_eq!(model.selected_chat(), Some(ChatId(2)));
    }

    #[test]
    fn mark_unread_keeps_existing_count() {
        let mut model = DemoModel::demo();
        assert!(model.mark_unread(ChatId(3)));
        assert_eq!(model.chat(ChatId(3)).unwrap().unread_count, 1);
        assert!(model.mark_unread(ChatId(5)));
        assert_eq!(model.chat(ChatId(5)).unwrap().unread_count, 12);
        assert!(!model.mark_unread(ChatId(99)));
    }

    #[test]
    fn badge_excludes_archived_muted_and_locked() {
        let mut model = DemoModel::demo();
        // Emma 2 + Weekend Hikers 5 + Sofia 1; Family and Ava are muted.
        assert_eq!(model.unread_badge_count(), 8);
        assert!(model.set_muted(ChatId(1), true));
        assert_eq!(model.unread_badge_count(), 6);
        assert!(model.toggle_muted(ChatId(1)));
        assert_eq!(model.unread_badge_count(), 8);
        assert!(!model.set_muted(ChatId(99), true));
        // A locked chat's unread stays behind the folder
        // gate instead of leaking onto the rail badge.
        assert!(model.set_locked(ChatId(2), true));
        assert_eq!(model.unread_badge_count(), 3);
        // Wire-maximum counts saturate the badge
        // instead of overflowing the sum.
        let ids: Vec<ChatId> = model.chats.iter().map(|chat| chat.id).collect();
        for id in ids {
            model.edit_chat(id, |chat| {
                chat.archived = false;
                chat.muted = false;
                chat.locked = false;
                chat.unread_count = u32::MAX;
            });
        }
        assert_eq!(model.unread_badge_count(), u32::MAX);
    }

    #[test]
    fn archiving_selected_chat_clears_selection() {
        let mut model = DemoModel::demo();
        assert_eq!(model.selected_chat(), Some(ChatId(1)));
        assert!(model.toggle_archived(ChatId(1)));
        assert_eq!(model.selected_chat(), None);
        assert!(!visible_ids(&model).contains(&1));
        assert!(model.toggle_archived(ChatId(1)));
        assert!(visible_ids(&model).contains(&1));
    }

    #[test]
    fn pin_limit_is_enforced() {
        let mut model = DemoModel::demo();
        assert!(model.toggle_pinned(ChatId(3))); // third pin
        assert!(!model.toggle_pinned(ChatId(4))); // beyond the limit
        assert!(!model.chat(ChatId(4)).unwrap().pinned);
        assert!(model.toggle_pinned(ChatId(3))); // unpin frees a slot
        assert!(model.toggle_pinned(ChatId(4)));
        assert_eq!(visible_ids(&model)[..3], [1, 2, 4]);
    }

    #[test]
    fn send_message_trims_updates_preview_and_order() {
        let mut model = DemoModel::demo();
        let id = model.send_message_to(ChatId(7), "  On my way.  ").unwrap();
        let message = model.last_message(ChatId(7)).unwrap();
        assert_eq!(message.id, id);
        assert_eq!(message.body, "On my way.");
        assert_eq!(message.status, MessageStatus::Sent);
        assert_eq!(model.chat_preview(ChatId(7)).as_deref(), Some("On my way."));
        // Ava is muted but not pinned, so she leads the unpinned rows.
        assert_eq!(visible_ids(&model), vec![1, 2, 7, 8, 3, 4, 5]);
        assert_eq!(model.chat(ChatId(7)).unwrap().unread_count, 0);
    }

    #[test]
    fn last_messages_by_chat_answers_the_per_chat_rule() {
        // The one-pass index stands for the per-chat
        // scan whole: every chat with a message maps
        // to the same message, and a chat with none
        // maps to nothing.
        let mut model = DemoModel::demo();
        assert!(model.receive_message(ChatId(3), "Liam Carter", "Ping.").is_some());
        assert!(model.send_message_to(ChatId(7), "On my way.").is_some());
        let last = model.last_messages_by_chat();
        for chat in model.chats() {
            assert_eq!(
                last.get(&chat.id).map(|message| message.id),
                model.last_message(chat.id).map(|message| message.id),
                "chat {}",
                chat.id.0
            );
        }
        assert!(last.get(&ChatId(99)).is_none());
    }

    #[test]
    fn send_rejects_blank_unknown_and_unarchives() {
        let mut model = DemoModel::demo();
        assert_eq!(model.send_message_to(ChatId(1), "   "), None);
        assert_eq!(model.send_message_to(ChatId(99), "hello"), None);
        assert!(model.send_message_to(ChatId(6), "Back again.").is_some());
        assert!(!model.chat(ChatId(6)).unwrap().archived);
    }

    #[test]
    fn draft_round_trip_and_send_draft() {
        let mut model = DemoModel::demo();
        model.set_draft(ChatId(1), "half typed");
        model.set_draft(ChatId(3), "other chat");
        assert_eq!(model.draft(ChatId(1)), "half typed");
        assert!(model.send_draft().is_some());
        assert_eq!(model.draft(ChatId(1)), "");
        assert_eq!(model.draft(ChatId(3)), "other chat");
        assert_eq!(model.send_draft(), None);
        model.set_draft(ChatId(3), "");
        assert_eq!(model.draft(ChatId(3)), "");
    }

    #[test]
    fn receive_message_unread_only_when_not_open() {
        let mut model = DemoModel::demo();
        assert!(model.receive_message(ChatId(3), "Liam Carter", "Ping.").is_some());
        assert_eq!(model.chat(ChatId(3)).unwrap().unread_count, 1);
        // Emma is the open chat: no unread growth, message lands read.
        assert!(model.receive_message(ChatId(1), "Emma Wilson", "Here.").is_some());
        assert_eq!(model.chat(ChatId(1)).unwrap().unread_count, 2);
        assert_eq!(model.last_message(ChatId(1)).unwrap().status, MessageStatus::Read);
        assert_eq!(model.receive_message(ChatId(99), "Ghost", "Boo."), None);
        assert_eq!(model.receive_message(ChatId(3), "Liam Carter", " "), None);
    }

    #[test]
    fn receive_respects_keep_archived_setting() {
        let mut model = DemoModel::demo();
        model.settings.keep_chats_archived = false;
        assert!(model.receive_message(ChatId(6), "Noah Brooks", "Hi.").is_some());
        assert!(!model.chat(ChatId(6)).unwrap().archived);

        let mut model = DemoModel::demo();
        model.settings.keep_chats_archived = true;
        assert!(model.receive_message(ChatId(6), "Noah Brooks", "Hi.").is_some());
        assert!(model.chat(ChatId(6)).unwrap().archived);
    }

    #[test]
    fn message_ids_stay_unique_and_clock_only_moves_forward() {
        let mut model = DemoModel::demo();
        let first = model.send_message("one").unwrap();
        let second = model.send_message("two").unwrap();
        assert!(second.0 > first.0);
        let now = model.now_minutes();
        model.advance_minutes(-30);
        assert_eq!(model.now_minutes(), now);
        model.advance_minutes(15);
        assert_eq!(model.now_minutes(), now + 15);
        model.now_minutes = i64::MAX;
        model.advance_minutes(15);
        assert_eq!(model.now_minutes(), i64::MAX);
        model.next_message_id = u64::MAX;
        assert_eq!(model.send_message("ceiling"), Some(MessageId(u64::MAX)));
        assert_eq!(model.next_message_id, u64::MAX);
    }

    #[test]
    fn star_reaction_and_delete_transitions() {
        let mut model = DemoModel::demo();
        assert!(model.toggle_starred(MessageId(1)));
        assert!(model.messages_for(ChatId(1))[0].starred);
        // The demo tally stands at heart 2 (mine among
        // them) and thumbs up 1: clearing mine leaves
        // the other heart, picking thumbs up joins it.
        assert!(model.toggle_reaction(MessageId(3), "\u{2764}\u{fe0f}"));
        let cleared = &model.messages_for(ChatId(1))[2];
        assert_eq!(cleared.my_reaction, None);
        assert_eq!(
            cleared.reactions,
            vec![("\u{2764}\u{fe0f}".to_owned(), 1), ("\u{1f44d}".to_owned(), 1)]
        );
        assert!(model.toggle_reaction(MessageId(3), "\u{1f44d}"));
        let picked = &model.messages_for(ChatId(1))[2];
        assert_eq!(picked.my_reaction.as_deref(), Some("\u{1f44d}"));
        assert_eq!(
            picked.reactions,
            vec![("\u{2764}\u{fe0f}".to_owned(), 1), ("\u{1f44d}".to_owned(), 2)]
        );
        assert!(!model.toggle_starred(MessageId(99)));

        assert_eq!(model.chat_preview(ChatId(1)).as_deref(), Some("Video: the garden tour clip"));
        assert!(model.delete_message(MessageId(13)));
        assert_eq!(
            model.chat_preview(ChatId(1)).as_deref(),
            Some("Perfect, I will bring dessert.")
        );
        assert!(model.delete_message(MessageId(5)));
        assert_eq!(
            model.chat_preview(ChatId(1)).as_deref(),
            Some("Photo: the table is all set for Saturday")
        );
        assert!(!model.delete_message(MessageId(5)));
    }

    #[test]
    fn expiry_sweep_takes_due_unkept_and_spares_kept() {
        let mut model = DemoModel::demo();
        // Message 5 is the demo disappearing message;
        // message 13 stands newer in the same chat, so
        // its expiry moves the roster preview back.
        model.message_mut(MessageId(5)).unwrap().expires_at = 1_000;
        model.message_mut(MessageId(13)).unwrap().expires_at = 2_000;
        assert_eq!(model.next_message_expiry(), Some(1_000));
        // Before the deadline nothing is due.
        assert!(model.expire_messages(999).is_empty());
        assert!(model.message(MessageId(5)).is_some());
        // The expiry second itself is due.
        assert_eq!(model.expire_messages(1_000), vec![(ChatId(1), MessageId(5))]);
        assert!(model.message(MessageId(5)).is_none(), "the due message leaves the model");
        assert_eq!(model.next_message_expiry(), Some(2_000));
        // A kept message stands past its timer whole,
        // and names no deadline while kept.
        assert!(model.set_kept(MessageId(13), true));
        assert_eq!(model.next_message_expiry(), None);
        assert!(model.expire_messages(9_999).is_empty());
        assert!(model.message(MessageId(13)).is_some(), "the kept message survives");
        // Unkeeping re-arms the same timer: the next
        // sweep at its second takes it and the preview
        // recomputes from what remains.
        assert!(model.set_kept(MessageId(13), false));
        assert_eq!(model.next_message_expiry(), Some(2_000));
        assert_eq!(model.expire_messages(2_000), vec![(ChatId(1), MessageId(13))]);
        assert_eq!(
            model.chat(ChatId(1)).unwrap().preview,
            "Photo: the table is all set for Saturday"
        );
        // No timer and a corrupt negative stamp never expire.
        model.message_mut(MessageId(4)).unwrap().expires_at = -5;
        assert!(model.expire_messages(i64::MAX).is_empty());
        assert!(model.message(MessageId(4)).is_some());
    }

    #[test]
    fn reply_send_stamps_quote_and_refuses_foreign_target() {
        let mut model = DemoModel::demo();
        let id = model.send_reply_to(ChatId(1), "on it", Some(MessageId(3))).unwrap();
        let sent = model.message(id).unwrap();
        assert_eq!(sent.reply_to, Some(MessageId(3)));
        assert_eq!(sent.quoted_sender.as_deref(), Some("Emma Wilson"));
        assert_eq!(sent.quoted_body.as_deref(), Some("And the tomatoes are finally ripe."));
        // A target in another chat never rides, and the
        // refusal files nothing.
        let before = model.messages_for(ChatId(1)).len();
        assert_eq!(model.send_reply_to(ChatId(1), "wrong chat", Some(MessageId(6))), None);
        assert_eq!(model.messages_for(ChatId(1)).len(), before);
        assert_eq!(model.send_reply_to(ChatId(1), "gone", Some(MessageId(99))), None);
    }

    #[test]
    fn comment_send_files_parented_echo_and_refuses_other_chats() {
        let mut model = DemoModel::demo();
        // No seeded community carries an announcement
        // chat, so a plain group post takes no comment
        // and the refusal files nothing.
        assert!(!model.is_announcement_chat(ChatId(2)));
        let before = model.messages_for(ChatId(2)).len();
        assert_eq!(model.send_comment_to(ChatId(2), MessageId(6), "first"), None);
        assert_eq!(model.messages_for(ChatId(2)).len(), before);
        // A created community's announcement group is
        // the one chat a comment lands in.
        let community = model.create_community("Morning Class", None).unwrap();
        let announcement = model
            .communities()
            .iter()
            .find(|c| c.id == community)
            .and_then(|c| c.announcement_chat)
            .unwrap();
        assert!(model.is_announcement_chat(announcement));
        let post = model.send_message_to(announcement, "Hall booking is open.").unwrap();
        let id = model.send_comment_to(announcement, post, "  Count me in.  ").unwrap();
        let sent = model.message(id).unwrap();
        assert_eq!(sent.body, "Count me in.");
        assert_eq!(sent.comment_parent, Some(post));
        // Threaded, not quoting: no reply pair rides it.
        assert_eq!(sent.reply_to, None);
        assert_eq!(sent.quoted_sender, None);
        assert_eq!(sent.quoted_body, None);
        // A parent outside the announcement chat, a
        // missing parent and a blank body file nothing.
        let before = model.messages_for(announcement).len();
        assert_eq!(model.send_comment_to(announcement, MessageId(6), "wrong chat"), None);
        assert_eq!(model.send_comment_to(announcement, MessageId(99), "gone"), None);
        assert_eq!(model.send_comment_to(announcement, post, "   "), None);
        assert_eq!(model.messages_for(announcement).len(), before);
    }

    #[test]
    fn reply_quote_never_leaks_sealed_or_deleted_content() {
        let mut model = DemoModel::demo();
        // A view-once photo quotes by kind label alone,
        // its caption stays sealed.
        if let Some(photo) = model.message_mut(MessageId(4)) {
            photo.view_once = true;
            photo.body = "sealed caption".to_owned();
        }
        let id = model.send_reply_to(ChatId(1), "saw it", Some(MessageId(4))).unwrap();
        assert_eq!(model.message(id).unwrap().quoted_body.as_deref(), Some("Photo"));
        // A target deleted for everyone quotes the
        // placeholder, never the wiped body.
        assert!(model.delete_for_everyone(MessageId(3)));
        let id = model.send_reply_to(ChatId(1), "noted", Some(MessageId(3))).unwrap();
        assert_eq!(
            model.message(id).unwrap().quoted_body.as_deref(),
            Some("This message was deleted")
        );
        let tombstone = model.message(MessageId(3)).unwrap();
        assert!(tombstone.deleted && tombstone.body.is_empty() && tombstone.reactions.is_empty());
    }

    #[test]
    fn actor_reaction_tally_moves_and_clears() {
        let tally = vec![("\u{1f44d}".to_owned(), 2)];
        let moved = apply_actor_reaction(&tally, Some("\u{1f44d}"), "\u{1f602}");
        assert_eq!(moved, vec![("\u{1f44d}".to_owned(), 1), ("\u{1f602}".to_owned(), 1)]);
        let cleared = apply_actor_reaction(&moved, Some("\u{1f602}"), "");
        assert_eq!(cleared, vec![("\u{1f44d}".to_owned(), 1)]);
        assert_eq!(apply_actor_reaction(&tally, Some("\u{1f44d}"), "\u{1f44d}"), tally);
    }

    #[test]
    fn heart_presentation_forms_are_one_reaction() {
        // The bare heart some clients send and the
        // emoji-presentation heart the quick strip sends
        // are one reaction: tapping the strip heart over
        // a standing bare heart clears it instead of
        // re-setting it, and the tally never splits into
        // two heart entries.
        assert!(same_reaction("\u{2764}", "\u{2764}\u{fe0f}"));
        assert!(!same_reaction("\u{2764}", "\u{1f44d}"));
        assert!(!same_reaction("\u{fe0f}", ""));
        let tally = vec![("\u{2764}".to_owned(), 2)];
        let (cleared, mine) = apply_my_reaction(&tally, Some("\u{2764}"), "\u{2764}\u{fe0f}");
        assert_eq!(cleared, vec![("\u{2764}".to_owned(), 1)]);
        assert_eq!(mine, None);
        let (joined, mine) = apply_my_reaction(&tally, None, "\u{2764}\u{fe0f}");
        assert_eq!(joined, vec![("\u{2764}".to_owned(), 3)]);
        assert_eq!(mine.as_deref(), Some("\u{2764}\u{fe0f}"));
        assert_eq!(
            apply_actor_reaction(&tally, Some("\u{2764}\u{fe0f}"), "\u{2764}"),
            tally
        );
    }

    #[test]
    fn demo_media_carries_its_thumbnail_fixture_and_view_once_never_paints() {
        let model = DemoModel::demo();
        let photo = model
            .messages_for(ChatId(1))
            .into_iter()
            .find(|message| message.kind == MessageKind::Image)
            .expect("demo dataset carries a photo");
        // The labelled thumbnail fixtures ride the media
        // messages in the wire thumbnail field, so the
        // demo photo and video paint scenic tiles the
        // native way instead of the undownloaded
        // placeholder, each its own picture.
        assert_eq!(photo.media_bytes.as_deref(), Some(DEMO_MEDIA_PHOTO_JPEG));
        assert_eq!(
            photo.paintable_media_bytes().map(|bytes| &bytes[..]),
            Some(DEMO_MEDIA_PHOTO_JPEG)
        );
        assert!(!photo.view_once);
        let video = model
            .messages_for(ChatId(1))
            .into_iter()
            .find(|message| message.kind == MessageKind::Video)
            .expect("demo dataset carries a video");
        assert_eq!(video.media_bytes.as_deref(), Some(DEMO_MEDIA_VIDEO_POSTER_JPEG));
        assert_eq!(
            video.paintable_media_bytes().map(|bytes| &bytes[..]),
            Some(DEMO_MEDIA_VIDEO_POSTER_JPEG)
        );
        assert_ne!(DEMO_MEDIA_PHOTO_JPEG, DEMO_MEDIA_VIDEO_POSTER_JPEG);
        // Bytes the live adapter lands in the same field
        // paint through the one path.
        let mut landed = photo.clone();
        landed.media_bytes = Some(Arc::from(DEMO_PHOTO_PNG));
        assert_eq!(landed.paintable_media_bytes().map(|bytes| &bytes[..]), Some(DEMO_PHOTO_PNG));
        // Text carries no media bytes.
        let text = model.messages_for(ChatId(1))[0];
        assert!(text.media_bytes.is_none());
        assert!(text.paintable_media_bytes().is_none());
        // View-once never paints, even with bytes attached
        // by mistake: the gate, not the caller, decides.
        let mut once = landed;
        once.view_once = true;
        assert!(once.media_bytes.is_some());
        assert!(once.paintable_media_bytes().is_none());
    }

    #[test]
    fn demo_contacts_carry_no_profile_photo_fixture() {
        // No demo chat stands on generated photo bytes:
        // every photo-less contact paints the silhouette
        // disc in the native avatar tint pair through the
        // avatar fallback, and the coarse cream disc
        // fixture never poses as a profile photo. Nothing
        // is left loading either, so the fallback paints
        // at once instead of the plain loading disc.
        let model = DemoModel::demo();
        assert!(model.chats().iter().all(|chat| chat.photo.is_none()));
        assert!(model.chats().iter().all(|chat| !chat.photo_loading));
        assert!(model.settings.own_photo.is_none());
        let emma = model.chat(ChatId(1)).expect("demo dataset carries Emma");
        assert_eq!(crate::avatar::AvatarKind::for_chat(emma), crate::avatar::AvatarKind::Person);
    }

    #[test]
    fn media_preview_labels() {
        let model = DemoModel::demo();
        assert_eq!(model.chat_preview(ChatId(4)).as_deref(), Some("Voice message: 0:42"));
        assert_eq!(model.chat_preview(ChatId(99)), None);
        // An audio file previews as a file, never as a
        // voice message: its name when one stands, else
        // its format label, else its length.
        let mut audio = model.messages_for(ChatId(4)).pop().unwrap().clone();
        audio.kind = MessageKind::Audio;
        audio.body = "MP3".to_owned();
        audio.document_name = Some("Blue in Green.mp3".to_owned());
        audio.voice_secs = 327;
        assert_eq!(audio.preview(), "Audio file: Blue in Green.mp3");
        assert!(audio.matches_search("blue"));
        audio.document_name = None;
        assert_eq!(audio.preview(), "Audio file: MP3");
        audio.body = String::new();
        assert_eq!(audio.preview(), "Audio file: 5:27");
        // A GIF previews as a GIF beside its caption,
        // never as an ordinary video, sealed or not.
        let mut gif = Message::incoming(20, 1, "Emma", "the loop", 20);
        gif.kind = MessageKind::Video;
        gif.gif_playback = true;
        assert_eq!(gif.preview(), "GIF: the loop");
        gif.view_once = true;
        assert_eq!(gif.preview(), "GIF");
        // A poll and an event preview under their kind
        // label beside the question and the name, and
        // a canceled event previews as canceled.
        let mut poll = Message::incoming(21, 1, "Emma", "Lunch where?", 21);
        poll.kind = MessageKind::Poll;
        assert_eq!(poll.preview(), "Poll: Lunch where?");
        let mut event = Message::incoming(22, 1, "Emma", "Trail day", 22);
        event.kind = MessageKind::Event;
        assert_eq!(event.preview(), "Event: Trail day");
        event.event = Some(EventMessage { canceled: true, ..EventMessage::default() });
        assert_eq!(event.preview(), "Event canceled");
        // A product previews under its kind label
        // beside its title and searches by that title,
        // never as plain text the sender typed.
        let product = DemoModel::demo()
            .messages_for(ChatId(2))
            .into_iter()
            .find(|message| message.kind == MessageKind::Product)
            .expect("demo dataset carries a product")
            .clone();
        assert_eq!(product.preview(), "Product: Demo Trail Shoes");
        assert!(product.matches_search("trail"));
        assert!(product.product.is_some());
    }

    #[test]
    fn statuses_unseen_first_muted_last() {
        let mut model = DemoModel::demo();
        let order: Vec<u32> = model.statuses().iter().map(|s| s.id.0).collect();
        assert_eq!(order, vec![1, 2, 3, 4]);
        assert_eq!(model.unseen_status_count(), 2);
        assert!(model.mark_status_seen(StatusId(1)));
        assert_eq!(model.unseen_status_count(), 1);
        let order: Vec<u32> = model.statuses().iter().map(|s| s.id.0).collect();
        assert_eq!(order, vec![2, 1, 3, 4]);
        assert!(!model.mark_status_seen(StatusId(99)));
    }

    #[test]
    fn channels_communities_and_calls() {
        let mut model = DemoModel::demo();
        assert_eq!(model.channel_unread_count(), 2);
        // An archived channel keeps its unread out of
        // the badge the shell paints, the egui rule.
        model.channels_mut()[0].archived = true;
        assert_eq!(model.channel_unread_count(), 0);
        model.channels_mut()[0].archived = false;
        // Wire counts saturate the badge instead of
        // overflowing it, the core total rule.
        model.channels_mut()[0].unread_count = u32::MAX;
        model.channels_mut()[1].muted = false;
        model.channels_mut()[1].unread_count = 1;
        assert_eq!(model.channel_unread_count(), u32::MAX);
        model.channels_mut()[0].unread_count = 2;
        model.channels_mut()[1].muted = true;
        model.channels_mut()[1].unread_count = 0;
        assert!(model.toggle_channel_muted(ChannelId(1)));
        assert_eq!(model.channel_unread_count(), 0);
        assert!(model.mark_channel_read(ChannelId(1)));
        assert!(model.toggle_channel_muted(ChannelId(1)));
        assert_eq!(model.channel_unread_count(), 0);
        assert!(!model.mark_channel_read(ChannelId(99)));

        assert_eq!(model.communities()[0].unread_count, 4);
        assert!(model.mark_community_read(CommunityId(1)));
        assert_eq!(model.communities()[0].unread_count, 0);

        let order: Vec<u32> = model.calls().iter().map(|c| c.id.0).collect();
        assert_eq!(order, vec![1, 2, 3]);
        assert_eq!(model.missed_call_count(), 1);
    }

    #[test]
    fn community_actions_mutate_the_demo_structure() {
        let mut model = DemoModel::demo();
        // Create: announcement chat stands, creator admins.
        let id = model.create_community("Morning Class", Some("Class info")).unwrap();
        let created = &model.communities()[0];
        assert_eq!(created.id, id);
        assert!(created.own_admin);
        let announcement = created.announcement_chat.unwrap();
        assert!(model.chat(announcement).is_some());
        assert!(model.create_community("  ", None).is_none());

        // Subgroup, link, unlink.
        let subgroup = model.create_community_subgroup(id, "Homework").unwrap();
        assert!(model.communities()[0].groups.contains(&subgroup));
        assert!(model.link_community_group(CommunityId(1), ChatId(5)));
        assert!(!model.link_community_group(CommunityId(1), ChatId(5)));
        assert!(model.unlink_community_group(CommunityId(1), ChatId(5)));
        assert!(model
            .communities()
            .iter()
            .find(|community| community.id == CommunityId(1))
            .unwrap()
            .link_candidates
            .contains(&ChatId(5)));

        // Join a joinable subgroup of the seeded community.
        assert!(model.join_community_group(CommunityId(1), ChatId(201)));
        assert!(model.chat(ChatId(201)).is_some());
        assert!(!model.join_community_group(CommunityId(1), ChatId(201)));

        // Member admin change and removal.
        assert!(model.set_community_member_admin(CommunityId(1), "liam@s.whatsapp.net", true));
        assert!(
            model
                .communities()
                .iter()
                .find(|community| community.id == CommunityId(1))
                .unwrap()
                .members
                .iter()
                .find(|member| member.address == "liam@s.whatsapp.net")
                .unwrap()
                .admin
        );
        assert!(model.remove_community_member(CommunityId(1), "liam@s.whatsapp.net"));
        assert!(!model.remove_community_member(CommunityId(1), "liam@s.whatsapp.net"));

        // Invite fetch stands, reset mints a new generation.
        let first = model.fetch_community_invite(CommunityId(1), false).unwrap();
        assert_eq!(model.fetch_community_invite(CommunityId(1), false).unwrap(), first);
        let reset = model.fetch_community_invite(CommunityId(1), true).unwrap();
        assert_ne!(reset, first);
        model
            .communities_mut()
            .iter_mut()
            .find(|community| community.id == CommunityId(1))
            .unwrap()
            .invite_link = Some(format!("https://chat.whatsapp.com/demo-community-1-{}", u32::MAX));
        let ceiling = model.fetch_community_invite(CommunityId(1), true).unwrap();
        assert!(ceiling.ends_with(&u32::MAX.to_string()));

        // Deactivate drops the community and its
        // announcement chat; subgroups survive.
        assert!(model.deactivate_community(id));
        assert!(model.chat(announcement).is_none());
        assert!(model.chat(subgroup).is_some());

        // Exit drops the community.
        assert!(model.exit_community(CommunityId(2)));
        assert_eq!(model.communities().len(), 1);
    }

    #[test]
    fn settings_defaults_and_theme_toggle() {
        let mut model = DemoModel::demo();
        assert_eq!(model.settings.theme, Theme::Dark);
        assert!(model.settings.notify_messages);
        assert!(model.settings.notify_groups);
        assert!(model.settings.notify_calls);
        assert!(model.settings.keep_chats_archived);
        assert!(!model.settings.message_preview_in_notifications);
        assert!(!model.settings.notify_status);
        model.toggle_theme();
        assert_eq!(model.settings.theme, Theme::Light);
        model.toggle_theme();
        assert_eq!(model.settings.theme, Theme::Dark);
    }

    #[test]
    fn labels_save_associate_and_delete() {
        let mut model = DemoModel::demo();
        let names: Vec<&str> = model.labels().iter().map(|label| label.name.as_str()).collect();
        assert_eq!(names, vec!["Family", "Work"]);
        // Rename keeps the associations.
        model.save_label("demo-label-work", "Studio", 3);
        let work = model.labels().into_iter().find(|label| label.id == "demo-label-work").unwrap();
        assert_eq!(work.chat_ids, vec![ChatId(1), ChatId(2)]);
        assert!(model.set_chat_label("demo-label-work", ChatId(3), true));
        assert!(model.set_chat_label("demo-label-work", ChatId(1), false));
        assert!(!model.set_chat_label("missing", ChatId(1), true));
        assert!(!model.set_chat_label("demo-label-work", ChatId(99), true));
        // Deleting a chat prunes its associations.
        assert!(model.delete_chat(ChatId(2)));
        let work = model.labels().into_iter().find(|label| label.id == "demo-label-work").unwrap();
        assert_eq!(work.chat_ids, vec![ChatId(3)]);
        assert!(model.delete_label("demo-label-work"));
        assert!(!model.delete_label("demo-label-work"));
    }

    #[test]
    fn message_tags_and_custom_list_classification() {
        let mut model = DemoModel::demo();
        // The demo Work label tags message 3; Family
        // joins it and name order leads.
        let tags: Vec<&str> =
            model.message_tags(MessageId(3)).iter().map(|l| l.name.as_str()).collect();
        assert_eq!(tags, vec!["Work"]);
        assert!(model.set_message_label("demo-label-family", MessageId(3), true));
        let tags: Vec<&str> =
            model.message_tags(MessageId(3)).iter().map(|l| l.name.as_str()).collect();
        assert_eq!(tags, vec!["Family", "Work"]);
        assert!(!model.set_message_label("missing", MessageId(3), true));
        assert!(!model.set_message_label("demo-label-work", MessageId(99), true));
        assert!(model.set_message_label("demo-label-work", MessageId(3), false));
        let tags: Vec<&str> =
            model.message_tags(MessageId(3)).iter().map(|l| l.name.as_str()).collect();
        assert_eq!(tags, vec!["Family"]);
        // The custom-list split is the wire classification
        // alone, the egui rule: modern custom 5, legacy
        // unclassified, everything else never a list.
        let label = |predefined_id, list_type| Label {
            id: "x".to_owned(),
            name: "X".to_owned(),
            color: 0,
            chat_ids: Vec::new(),
            message_ids: Vec::new(),
            predefined_id,
            list_type,
        };
        assert!(label(None, Some(5)).is_custom_list());
        assert!(label(None, None).is_custom_list());
        assert!(label(None, Some(0)).is_custom_list());
        assert!(!label(Some(1), None).is_custom_list());
        assert!(!label(Some(1), Some(4)).is_custom_list());
        assert!(!label(None, Some(1)).is_custom_list(), "built-in unread is no list");
        assert!(!label(None, Some(3)).is_custom_list(), "built-in favorites is no list");
        // The Meta AI system list is never custom, whatever
        // kind it carries, modern or legacy.
        let meta_ai = |predefined_id, list_type| Label {
            id: "__meta_ai_list__".to_owned(),
            ..label(predefined_id, list_type)
        };
        assert!(!meta_ai(None, Some(5)).is_custom_list(), "Meta AI list is no custom list");
        assert!(!meta_ai(None, None).is_custom_list(), "legacy Meta AI list is no custom list");
        assert!(!meta_ai(None, Some(0)).is_custom_list(), "legacy Meta AI list is no custom list");
    }

    #[test]
    fn label_filter_narrows_the_list() {
        let mut model = DemoModel::demo();
        // Work tags chats 1 and 2; Family tags chat 5.
        // Membership stays model state whole even though
        // the chat row paints no label pill: the filter
        // chip and the labels pages read it from here.
        let names: Vec<&str> = model
            .labels()
            .into_iter()
            .filter(|label| label.chat_ids.contains(&ChatId(1)))
            .map(|label| label.name.as_str())
            .collect();
        assert_eq!(names, vec!["Work"]);
        assert!(model.set_chat_label("demo-label-family", ChatId(1), true));
        let names: Vec<&str> = model
            .labels()
            .into_iter()
            .filter(|label| label.chat_ids.contains(&ChatId(1)))
            .map(|label| label.name.as_str())
            .collect();
        assert_eq!(names, vec!["Family", "Work"], "name order");
        model.set_label_filter(Some("demo-label-work".to_owned()));
        let visible: Vec<u32> = model.visible_chats().iter().map(|chat| chat.id.0).collect();
        assert_eq!(visible.len(), 2);
        assert!(visible.contains(&1) && visible.contains(&2));
        // Deleting the filtering label clears the filter.
        assert!(model.delete_label("demo-label-work"));
        assert_eq!(model.label_filter(), None);
        assert!(model.visible_chats().len() > 2);
    }

    #[test]
    fn time_labels() {
        let model = DemoModel::demo();
        assert_eq!(format_clock(model.now_minutes()), "18:42");
        assert_eq!(format_clock(0), "00:00");
        assert_eq!(format_day_label(model.now_minutes(), model.now_minutes()), "Today");
        assert_eq!(
            format_day_label(model.now_minutes() - MINUTES_PER_DAY, model.now_minutes()),
            "Yesterday"
        );
    }

    #[test]
    fn poll_vote_moves_toggles_and_retracts() {
        let mut model = DemoModel::demo();
        // The labelled demo poll: my pick stands on Yes.
        let poll = model.message(MessageId(14)).unwrap().poll.clone().unwrap();
        assert_eq!(poll.my_votes, vec![0]);
        assert_eq!(poll.total_votes(), 3);
        // Single choice: picking the other option moves
        // the vote, counts follow.
        assert!(model.vote_poll(MessageId(14), 1));
        let poll = model.message(MessageId(14)).unwrap().poll.clone().unwrap();
        assert_eq!(poll.my_votes, vec![1]);
        assert_eq!(poll.options, vec![("Yes".to_owned(), 1), ("Not yet".to_owned(), 2)]);
        // Picking the standing option retracts it.
        assert!(model.vote_poll(MessageId(14), 1));
        let poll = model.message(MessageId(14)).unwrap().poll.clone().unwrap();
        assert!(poll.my_votes.is_empty());
        assert_eq!(poll.options[1].1, 1);
        // Out of range and non-poll refuse.
        assert!(!model.vote_poll(MessageId(14), 9));
        assert!(!model.vote_poll(MessageId(1), 0));
    }

    #[test]
    fn event_rsvp_moves_buckets_and_edit_keeps_tallies() {
        let mut model = DemoModel::demo();
        let event = model.message(MessageId(15)).unwrap().event.clone().unwrap();
        assert_eq!(event.my_rsvp, Some(EventRsvp::Going));
        assert!(event.shows_guests());
        assert!(model.respond_event(MessageId(15), EventRsvp::Maybe, 0));
        let event = model.message(MessageId(15)).unwrap().event.clone().unwrap();
        assert_eq!((event.going, event.maybe, event.not_going), (1, 2, 0));
        assert!(!event.shows_guests());
        // Edit keeps the answers standing.
        let mut fields = event.clone();
        fields.name = "Trailhead meetup moved".to_owned();
        fields.canceled = true;
        assert!(model.edit_event(MessageId(15), fields));
        let message = model.message(MessageId(15)).unwrap();
        assert_eq!(message.body, "Trailhead meetup moved");
        let event = message.event.clone().unwrap();
        assert!(event.canceled);
        assert_eq!((event.going, event.maybe), (1, 2));
        // A canceled event takes no answer.
        assert!(!model.respond_event(MessageId(15), EventRsvp::Going, 0));
    }

    #[test]
    fn event_rsvp_tally_saturates_at_the_ceiling() {
        let mut model = DemoModel::demo();
        let event = model
            .messages_mut()
            .iter_mut()
            .find(|message| message.id == MessageId(15))
            .and_then(|message| message.event.as_mut())
            .unwrap();
        event.my_rsvp = None;
        event.maybe = u32::MAX;
        assert!(model.respond_event(MessageId(15), EventRsvp::Maybe, 0));
        let event = model.message(MessageId(15)).unwrap().event.clone().unwrap();
        assert_eq!(event.maybe, u32::MAX);
    }

    #[test]
    fn civil_grid_round_trips_form_fields() {
        // 29 November 2026, 19:05 on the wall grid.
        let minutes = crate::media::event_minutes("2026-11-29", "19:05").unwrap();
        assert_eq!(civil_from_wall_minutes(minutes), (2026, 11, 29));
        assert_eq!(event_form_fields(minutes), ("2026-11-29".to_owned(), "19:05".to_owned()));
        assert_eq!(civil_from_wall_minutes(0), (1970, 1, 1));
        assert_eq!(crate::media::event_minutes("2026-02-31", "10:00"), None);
    }

    #[test]
    fn forwarded_poll_and_event_start_fresh() {
        let mut model = DemoModel::demo();
        let poll_id = model.forward_message_to(MessageId(14), ChatId(1)).unwrap();
        let poll = model.message(poll_id).unwrap().poll.clone().unwrap();
        assert_eq!(poll.options, vec![("Yes".to_owned(), 0), ("Not yet".to_owned(), 0)]);
        assert!(poll.my_votes.is_empty() && poll.voters.is_empty());
        // A canceled original forwards as a fresh,
        // uncanceled event: the copy is a new event,
        // not the canceled one reposted.
        if let Some(original) =
            model.messages_mut().iter_mut().find(|m| m.id == MessageId(15)).and_then(|m| m.event.as_mut())
        {
            original.canceled = true;
        }
        let event_id = model.forward_message_to(MessageId(15), ChatId(1)).unwrap();
        let event = model.message(event_id).unwrap().event.clone().unwrap();
        assert_eq!((event.going, event.maybe, event.not_going), (0, 0, 0));
        assert_eq!(event.my_rsvp, None);
        assert!(!event.canceled, "the forwarded copy starts uncanceled");
    }

    #[test]
    fn forwarded_label_follows_the_forward_metadata() {
        let locale = crate::i18n::Locale::default();
        let mut message = Message::outgoing(1, 1, "hello", 0);
        assert_eq!(message.forwarded_label(locale), None);
        message.forwarded = true;
        message.forwarding_score = 1;
        assert_eq!(message.forwarded_label(locale), Some(("Forwarded", false)));
        message.forwarding_score = FORWARDED_MANY_TIMES_THRESHOLD - 1;
        assert_eq!(message.forwarded_label(locale), Some(("Forwarded", false)));
        message.forwarding_score = FORWARDED_MANY_TIMES_THRESHOLD;
        assert_eq!(message.forwarded_label(locale), Some(("Forwarded many times", true)));
        // The demo forward joins the chain: the copy is
        // marked forwarded and counts one more hop.
        let mut model = DemoModel::demo();
        if let Some(original) = model.messages_mut().iter_mut().find(|m| m.id == MessageId(14)) {
            original.forwarded = true;
            original.forwarding_score = FORWARDED_MANY_TIMES_THRESHOLD - 1;
        }
        let copy_id = model.forward_message_to(MessageId(14), ChatId(1)).unwrap();
        let copy = model.message(copy_id).unwrap();
        assert!(copy.forwarded);
        assert_eq!(copy.forwarding_score, FORWARDED_MANY_TIMES_THRESHOLD);
        assert_eq!(copy.forwarded_label(locale), Some(("Forwarded many times", true)));
    }

    #[test]
    fn quiz_reveal_follows_the_egui_rule() {
        let mut poll = PollMessage {
            question: "Quiz".to_owned(),
            options: vec![("A".to_owned(), 0), ("B".to_owned(), 0)],
            multiple: false,
            my_votes: Vec::new(),
            correct: Some(1),
            voters: Vec::new(),
        };
        assert!(!poll.quiz_revealed(false));
        assert!(poll.quiz_revealed(true));
        poll.my_votes = vec![0];
        assert!(poll.quiz_revealed(false));
        poll.correct = None;
        assert!(!poll.quiz_revealed(true));
    }

    #[test]
    fn media_auto_download_keys_round_trip() {
        for choice in
            [MediaAutoDownload::Never, MediaAutoDownload::Wifi, MediaAutoDownload::WifiAndMobile]
        {
            assert_eq!(MediaAutoDownload::from_key(Some(choice.key())), choice);
        }
        assert_eq!(MediaAutoDownload::from_key(None), MediaAutoDownload::Wifi);
        assert_eq!(MediaAutoDownload::from_key(Some("junk")), MediaAutoDownload::Wifi);
        assert!(!MediaAutoDownload::Never.allows());
        assert!(MediaAutoDownload::Wifi.allows());
        assert!(MediaAutoDownload::WifiAndMobile.allows());
    }

    #[test]
    fn preview_reads_painted_text_without_markers() {
        let mut message = Message::outgoing(1, 1, "*hi* @6281111111111", 0);
        message.display_body = Some("*hi* @Alex Example".to_owned());
        message.mention_spans = vec![MentionSpan::new("@Alex Example".to_owned(), 5..18)];
        assert_eq!(message.preview(), "hi @Alex Example");
        let document = Message {
            kind: MessageKind::Document,
            body: "the *caption*".to_owned(),
            document_name: Some("report.pdf".to_owned()),
            ..Message::outgoing(2, 1, "", 0)
        };
        assert_eq!(document.preview(), "Document: the caption");
        assert_eq!(document.preview_in(crate::i18n::Locale::Id), "Dokumen: the caption");
    }

    #[test]
    fn system_chip_labels_localize_and_own_words_stand() {
        // The backend classifier's fixed typed summaries
        // read through the catalog in both locales, on
        // the chip and in the preview alike; a summary
        // carrying its own words (a group invite's group
        // name) and a text message that merely states a
        // label keep their body as stated.
        let summary = |id: u64, body: &str| Message {
            kind: MessageKind::System,
            body: body.to_owned(),
            ..Message::outgoing(id, 1, "", 0)
        };
        for (body, en, id) in [
            ("Pinned a message", "Pinned a message", "Pesan disematkan"),
            ("Unpinned a message", "Unpinned a message", "Pesan tidak lagi disematkan"),
            ("Album", "Album", "Album"),
            ("Channel comment", "Channel comment", "Komentar saluran"),
        ] {
            let row = summary(1, body);
            assert_eq!(row.system_chip_label(crate::i18n::Locale::En), Some(en), "{body}");
            assert_eq!(row.system_chip_label(crate::i18n::Locale::Id), Some(id), "{body}");
            assert_eq!(row.preview(), en, "{body}");
            assert_eq!(row.preview_in(crate::i18n::Locale::Id), id, "{body}");
        }
        let invite = summary(2, "Trail Crew");
        assert_eq!(invite.system_chip_label(crate::i18n::Locale::Id), None);
        assert_eq!(invite.preview_in(crate::i18n::Locale::Id), "Trail Crew");
        let typed = Message::outgoing(3, 1, "Album", 0);
        assert_eq!(typed.system_chip_label(crate::i18n::Locale::Id), None);
        assert_eq!(typed.preview_in(crate::i18n::Locale::Id), "Album");
    }

    #[test]
    fn typed_summaries_localize_and_own_words_stand() {
        // Every fixed typed summary the backend states
        // in English previews through the one summary
        // door in both locales, with no kind prefix
        // repeating it; a body carrying its own words
        // (a question, a title, a caption) stands as
        // stated beside its localized kind label.
        let row = |kind: MessageKind, body: &str| Message {
            kind,
            body: body.to_owned(),
            ..Message::outgoing(1, 1, "", 0)
        };
        for (kind, body, en, id) in [
            (MessageKind::Product, "Product", "Product", "Produk"),
            (MessageKind::Poll, "Poll", "Poll", "Jajak pendapat"),
            (MessageKind::Poll, "", "Poll", "Jajak pendapat"),
            (MessageKind::Event, "Event", "Event", "Acara"),
            (MessageKind::Event, "Event canceled", "Event canceled", "Acara dibatalkan"),
            (MessageKind::Order, "Order", "Order", "Pesanan"),
            (MessageKind::Buttons, "Buttons", "Buttons", "Tombol"),
            (MessageKind::ListMsg, "List", "List", "Daftar"),
            (MessageKind::Carousel, "", "Carousel", "Karosel"),
            (MessageKind::Contact, "", "Contact", "Kontak"),
            (MessageKind::Location, "Shared location", "Shared location", "Lokasi bersama"),
            (MessageKind::Audio, "MP3 audio file", "MP3 audio file", "File audio MP3"),
            (MessageKind::Audio, "Audio file", "Audio file", "File audio"),
            (MessageKind::Image, "Photo", "Photo", "Foto"),
            (MessageKind::Video, "Video", "Video", "Video"),
            (MessageKind::Sticker, "Sticker", "Sticker", "Stiker"),
            (MessageKind::Document, "Document", "Document", "Dokumen"),
            (MessageKind::System, "Poll results", "Poll results", "Hasil jajak pendapat"),
            (MessageKind::System, "Sticker pack", "Sticker pack", "Paket stiker"),
            (MessageKind::System, "Channel invite", "Channel invite", "Undangan saluran"),
            (MessageKind::System, "Channel update", "Channel update", "Pembaruan saluran"),
            (MessageKind::System, "Group invite", "Group invite", "Undangan grup"),
            (
                MessageKind::System,
                "Group invite: Weekend Hikers\nBring water",
                "Group invite: Weekend Hikers\nBring water",
                "Undangan grup: Weekend Hikers\nBring water",
            ),
            (
                MessageKind::System,
                "Channel invite: City News",
                "Channel invite: City News",
                "Undangan saluran: City News",
            ),
            (MessageKind::Unsupported, "Live location", "Live location", "Lokasi langsung"),
            (
                MessageKind::Unsupported,
                "Live location: On my way",
                "Live location: On my way",
                "Lokasi langsung: On my way",
            ),
            (
                MessageKind::Unsupported,
                "Encrypted message",
                "Encrypted message",
                "Pesan terenkripsi",
            ),
            (MessageKind::Notice, "Notice", "Notice", "Pemberitahuan"),
            (
                MessageKind::Notice,
                "Messages and calls are end-to-end encrypted.",
                "Messages and calls are end-to-end encrypted.",
                "Pesan dan panggilan terenkripsi end-to-end.",
            ),
        ] {
            let message = row(kind, body);
            assert_eq!(message.preview(), en, "{kind:?} {body}");
            assert_eq!(message.preview_in(crate::i18n::Locale::Id), id, "{kind:?} {body}");
        }
        // A GIF summary and a voice summary name their
        // kind, never the video or text they ride as.
        let mut gif = row(MessageKind::Video, "Video");
        gif.gif_playback = true;
        assert_eq!(gif.preview(), "GIF");
        assert_eq!(gif.preview_in(crate::i18n::Locale::Id), "GIF");
        let voice = row(MessageKind::Voice, "Voice message");
        assert_eq!(voice.preview_in(crate::i18n::Locale::Id), "Pesan suara");
        // A business notice naming the business keeps
        // the name inside its localized sentence.
        let notice = row(
            MessageKind::Notice,
            "Trail Shop is no longer registered as a business account.",
        );
        assert_eq!(
            notice.preview_in(crate::i18n::Locale::Id),
            "Trail Shop tidak lagi terdaftar sebagai akun bisnis."
        );
        // The contact detail line localizes its fixed
        // forms and leaves a real number alone.
        let mut contact = row(MessageKind::Contact, "");
        contact.contact = Some(ContactMessage {
            name: String::new(),
            phone: "3 contacts".to_owned(),
        });
        assert_eq!(
            contact.contact_detail_label(crate::i18n::Locale::Id).as_deref(),
            Some("3 kontak")
        );
        contact.contact.as_mut().unwrap().phone = "+62 812 3456".to_owned();
        assert_eq!(contact.contact_detail_label(crate::i18n::Locale::Id), None);
        // Own words stand: a question, a title and a
        // caption that merely read like a kind word
        // keep their text beside the localized label.
        let mut poll = row(MessageKind::Poll, "Poll");
        poll.poll = Some(PollMessage { question: "Poll".to_owned(), ..PollMessage::default() });
        assert_eq!(poll.typed_summary_label(crate::i18n::Locale::Id), None);
        assert_eq!(poll.preview_in(crate::i18n::Locale::Id), "Jajak pendapat: Poll");
        let mut product = row(MessageKind::Product, "Product");
        product.product =
            Some(ProductMessage { title: "Product".to_owned(), ..ProductMessage::default() });
        assert_eq!(product.preview_in(crate::i18n::Locale::Id), "Produk: Product");
        let caption = row(MessageKind::Image, "Trail Crew at dawn");
        assert_eq!(caption.preview_in(crate::i18n::Locale::Id), "Foto: Trail Crew at dawn");
    }
}
