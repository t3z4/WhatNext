//! Backend adapter contract for the GPUI spike.
//!
//! Surfaces talk to a [`BackendPort`], never to a data source directly.
//! The shape mirrors the real crates so a live adapter is a translation
//! exercise, not a redesign:
//!
//! * `crates/backend` owns the protocol boundary: a `Backend` worker
//!   thread receives `BackendCommand`s (send text, chat action, status
//!   mute, channel mute, privacy, profile) and answers with
//!   `BackendEvent`s (`ChatUpsert`, `MessageUpsert`, `MessageSent`,
//!   `Receipt`, `StatusReceived`, `ChannelsListed`, and friends)
//!   carrying `LiveChat`, `LiveMessage`, `LiveStatus`, and
//!   `LiveChannel` payloads keyed by JID.
//! * `crates/core` owns the presentation model the app renders
//!   (`Chat`, `Message` with `Delivery`, `CallEntry`, `Community`).
//! * `crates/store` owns the archive, including global search
//!   (`SearchHit`, newest first over visible text).
//!
//! The port speaks in [`crate::model`] types so surfaces never
//! name wire types. Two implementations sit behind it:
//! [`DemoBackend`] over the deterministic demo model, and
//! [`crate::live::LiveBackend`] over the real backend channels
//! (the same adapter for the WhatsApp session and for
//! `backend::FakeBackend`). The mapping is:
//!
//! | port type | real counterpart |
//! |---|---|
//! | [`Chat`] | `LiveChat` / core `Chat` (JID becomes [`ChatId`], title, unread, pinned, muted, archived, favorite carry over) |
//! | [`Message`] | `LiveMessage` / core `Message` (`MessageStatus` is core `Delivery` whole, `Sending` rung included) |
//! | [`StatusUpdate`] | `LiveStatus` (own updates apart from the feed, `own_statuses`) |
//! | draft | parked per-chat composer text, the egui `chat_drafts` map; no wire command |
//! | star / reaction write | wire `StarMessage` / `React`, optimistic with failure rollback |
//! | keep write | wire `KeepMessage` on a disappearing message, optimistic with `KeepFailed` rollback; `MessageKept` from any device settles the model and the archive kept bit |
//! | expiry sweep | no wire command: the shell's once-a-second drain gate asks the port to sweep disappearing messages whose timer ran out in-session; kept messages stand, due rows leave the model and the archive with their saved downloads and cached playback files, and `MessageDeleted` plus the recomputed chat row announce each removal |
//! | clear / delete chat | wire `ClearChat` / `DeleteChat`, applied only on the confirming event |
//! | leave group | wire `LeaveGroup`, optimistic archive with failure rollback |
//! | status reaction | wire `React` to the status broadcast, optimistic with rollback |
//! | status post / delete | wire `PostTextStatus` / `PostMediaStatus` / `DeleteStatus`, settled by their answer events; the audience is computed from the saved contacts and the privacy record |
//! | status privacy / mute | wire `FetchStatusPrivacy` / `SetStatusPrivacy` / `SetStatusMute`, dispatch first and mirror only once the command left |
//! | status media fetch | wire `FetchPhoto` / `FetchVideo` addressed to the broadcast, failed only re-asked by the retry gesture |
//! | status reply | wire `SendText` to the author's direct chat quoting the status under the broadcast (`QuotedRef.remote_jid`), minted id and `Sending` echo in that chat |
//! | status viewers / tallies | broadcast `Receipt` read names a viewer of an own status, read-self marks the feed seen; other actors' `ReactionUpdate` on the broadcast feeds the own tally |
//! | status new post | wire `StatusReceived` for an id the feed does not hold yet, `live` false for catch-up stamped before this connection; a redelivery, a media landing and a seen receipt are their own events, never a new post |
//! | status forward / download | wire `ForwardMessage` / `DownloadMedia` from the broadcast address; the forward is dispatch only, the download settles as `StatusMediaSaved` / `StatusMediaDownloadFailed` named by status; both ride the session protocol cache, so a history-synced status answers the backend's own failure notice instead of a fabricated copy or file |
//! | channel follow | wire `FollowChannel` / `UnfollowChannel`, optimistic with rollback |
//! | channel directory | wire `FetchChannelDirectory` (the MEX directory list, or its search while a query stands), paged by cursor and settled by its Fetched/Failed answers; entries file as guest channels so Follow runs the ordinary follow write, and the demo answers its labelled channels landed |
//! | channel info | wire `FetchChannelInfo`, its `ChannelInfoFetched` answer filed as the admin count and follower sample beside the metadata (creation day on the channel record), the egui dock payload |
//! | channel create / edit / picture / poll / post edit | wire `CreateChannel`, `UpdateChannelInfo`, `SetChannelPicture`, `CreateChannelPoll`, `EditChannelUpdate`; settled by their answer events, the post edit optimistic with rollback |
//! | group create | wire `CreateGroup` over the picked direct chats, settled by the answering group upsert (the picked picture then rides `SetGroupPicture`), a wire `Error` settling it failed; the demo files the group at once |
//! | group info / members | wire `FetchGroupMembers` (its `GroupMembers`, `GroupApprovalState`, `GroupModesState` and `GroupPermissionsState` answers), `SetGroupInfo` settled by `GroupInfoSaved` / `GroupInfoFailed`, `GroupParticipants` add/remove/promote/demote settled by the refreshed member list, invite fetch/reset, approval, announce/locked and the permission setters settled by their state answers; the demo applies each locally |
//! | group picture | wire `SetGroupPicture` (a community create's photo rides it on the parent) |
//! | group requests / reported / label / history | wire `FetchJoinRequests` and `ReviewJoinRequest` answered by `JoinRequests`, `FetchReportedMessages` answered by `ReportedMessages` / `ReportedMessagesFailed`, `ReportMessageToAdmins` settled by its answer pair, `SetOwnMemberLabel` settled by `MemberLabelSet` / `MemberLabelFailed` with `MemberLabelChanged` following other devices, `AddGroupParticipantsWithHistory` and `RetryGroupHistoryShare` settled by `GroupHistoryReported` (the retryable failure standing on the record); the demo applies each locally over seeded requests and reports |
//! | chat report | wire `ReportSpam` over the chat's latest incoming message, the egui dock rule |
//! | community actions | wire `CreateCommunity`, subgroup create/join, link/unlink, member remove/promote/demote, invite fetch/reset, deactivate, exit as `LeaveGroup` on the parent; settled by their answer events, failures roll the optimistic half back |
//! | community comment | wire `SendComment` naming the parent post (its protocol id, author and own flag resolved at send time, the egui comment target); the demo files the parented echo at once, live files its minted `Sending` echo parented with the borrowed quote header, binds it to the library-assigned id on the confirmation's `echo_id`, migrates the pending archive row with it, and resends a failed comment as a comment; incoming comments file under their parent post in the upsert and the archive page-in alike |
//! | poll / event send | wire `CreatePoll` / `CreateEvent` from the attach drafts; received polls and events carry their standing on the model, vote / RSVP / edit dispatch first with whole rollback on their failure events |
//! | media / location / contact send | wire `SendMedia` / `SendLocation` / `SendContact`, minted id and `Sending` echo live |
//! | forward / download | wire `ForwardMessage` (dispatch only, no optimistic copy) / `DownloadMedia` answered by `MediaSaved` / `MediaDownloadFailed` |
//! | voice note send / recording state / played / fetch | wire `SendMedia` voice kind, `SetRecording`, `MarkAsPlayed`, `FetchVoice` answered by `VoiceBytes` |
//! | message edit | wire `EditMessage` (channel posts `EditChannelUpdate`), optimistic with `EditMessageFailed` rollback |
//! | message menu | reply rides `SendText` with a `QuotedRef` resolved at send time; pin `PinMessage` and revoke `RevokeMessage` (channel posts `RevokeChannelUpdate`) optimistic with `PinFailed` / `RevokeMessageFailed` rollback; delete-for-me `DeleteMessageForMe` with `DeleteForMeFailed` restore; report `ReportSpam` naming the message; reactions tally per actor over `ReactionUpdate` |
//! | contact cards | direct chats whose address is a phone number, the egui contact picker's roster rule |
//! | self chat | the own JID from `OwnProfile`, row filed on first open |
//! | [`Label`] | `LiveLabel` plus chat and message associations and the wire classification (`LabelEdited`, `ChatLabelChanged`, `MessageLabelChanged`), with the custom subset rebuilt from the server snapshot once per link after the first completed sync (`RebuildLabels` answered by `LabelsRebuilt` or `LabelsRebuildFailed`) |
//! | contact lookup | wire `LookupContact` / `LookupUsername`, answered by port events |
//! | business profile / catalog / orders | wire `FetchOwnBusinessProfile`, `UpdateOwnBusinessProfile`, `FetchBusinessProfile`, `FetchBusinessCategories`, `FetchCatalog`, `FetchCollections`, `FetchProductImage`, `FetchOrderDetails`, settled by their Fetched/Failed answers |
//! | [`QuickReply`] | `LiveQuickReply` app-state sync (`QuickReplyEdited`), optimistic save with rollback, delete on ack, archive seed and sync write-through |
//! | verified name | wire `FetchVerifiedName`, answered by `VerifiedNameResult` |
//! | [`Channel`] | `LiveChannel` |
//! | [`Community`] | core `Community` / `CommunityOverview` |
//! | [`Call`] | `CallRecord` / core `CallEntry` (missed is a flag there, a direction here) |
//! | live call | wire `StartCall` / `StartGroupCall` / `JoinCallLink` and the in-call controls, adopted on `CallChanged`, settled by their typed answer events; the demo backend refuses, the egui live-mode rule |
//! | [`Settings`] | own profile (name, About, photo bytes) plus privacy commands |
//! | `Chat.about` / `Chat.photo` | `FetchContactAbout` / `FetchAvatar` answers (`ContactAbout`, `AvatarBytes`) |
//! | `Message.media_bytes` | wire media thumbnails, upgraded by the `FetchPhoto` and `FetchSticker` answers (`PhotoBytes`, `StickerBytes`); view-once carries none |
//! | carousel card picture | wire header thumbnail, upgraded per card by `FetchCarouselCardImage` (`CarouselCardImageBytes`) for a byte-less card whose header reference stands; failure settles on the labelled placeholder |
//! | `Chat.avatar_seed` | derived from the JID, the egui derivation; the wire carries no seed |
//! | pairing QR | wire `QrCode` payload, encoded by `backend::qr_matrix` |
//! | [`SearchHit`] | store `SearchHit`; the date filter narrows by the hit's day, and a blank query with a day reads that day's messages |
//! | broadcast list | a roster chat of kind Broadcast; the contract carries no create, edit, delete or send for lists, so live writes refuse and only the demo applies them |
//! | block / disappearing timer | wire `BlockContact` seeded by `Blocklist`, `SetDisappearingTimer` echoed by `DisappearingChanged`; optimistic with failure rollback |
//! | channel reaction / follower mute / favorite / block | wire `WatchChannel` armed on stream open with `ChannelCountersUpdated` replacing reaction and poll tallies, `ReactToChannelUpdate`, `SetChannelFollowerMuted`, the roster chat's favorite `ChatAction`, and the JID-generic `BlockContact` on the newsletter address; optimistic with failure rollback |
//! | typing / presence | wire `SetTyping`, `SetOwnPresence`, `SetPresenceSubscription`, the egui change-only discipline |
//! | sticker favorites | synced filehashes adopted from `StickerFavoriteChanged` and persisted in the encrypted archive where one stands; the picker's synced favorites and recents tiles resolve them against the archive's by-hash reference read (the session's sticker references where no archive stands) and fetch their bytes by reference (`FetchStickerByRef`, answered by `StickerRefBytes`); device-local pack favorites persist in the slot document and never claim to sync |
//! | older history | wire `FetchOlderMessages` anchored on the archive's oldest row once the archive stands paged in whole, settled by `HistoryPageFetched` / `HistoryBoundary` / `HistoryFetchFailed`; the fetching and boundary standings paint at the stream top, exhaustion latches in the adapter |
//! | privacy audience | wire `SetPrivacy` / `SetPrivacyExceptions`, answered by `PrivacyState` with `{category}_exceptions` lists; dispatch first, mirror once the command left |
//!
//! Two deliberate differences from the real boundary. First, reads are
//! synchronous snapshots: a GPUI entity renders from owned state each
//! frame, so the port hands back clones the surface may keep, and a
//! live adapter serves them from its local cache of upserts. Second,
//! mutations return a typed [`BackendError`] immediately and queue a
//! [`BackendEvent`] for anything the rest of the shell must react to,
//! where the real backend confirms asynchronously over its channel.
//! [`BackendPort::drain_events`] is that channel, drained once per
//! frame by the shell. The shell renders from
//! [`BackendPort::snapshot`], one owned [`DemoModel`] assembled
//! from the port reads, so demo and live data paint through the
//! exact same surface code. Drafts, star and reaction writes,
//! own statuses, channel and broadcast chat kinds, and the
//! sending delivery rung are port vocabulary, so no shell-local
//! override stands in for them; only shell-local state the port
//! still has no vocabulary for (filter, search, selection) is
//! stamped onto the snapshot by the shell and never pretends
//! to be backend data.

use std::collections::BTreeMap;
use std::fmt;

use crate::avatar::AvatarPhotoBytes;
use crate::i18n::{self, Locale};
use crate::model::{
    same_reaction, Call, Channel, ChannelId, ChannelInfo, ChannelPost, ChannelRole, Chat,
    ChatFilter, ChatId, ChatKind, Community, CommunityId, DemoModel, EventMessage, EventRsvp,
    Label, Message, MessageId, MessageReceipt, MessageStatus, PhotoBytes, PinDuration, ReceiptKind,
    Sender, Settings, StatusAudience, StatusAudienceMode, StatusId, StatusKind, StatusUpdate,
    MAX_PINNED_CHATS,
};
use crate::storage::{ClearOutcome, StorageClear, StorageReport};

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Why a port operation was refused. Refusals never mutate state, the
/// same rule the real backends apply to commands they reject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    UnknownChat(ChatId),
    UnknownMessage(MessageId),
    UnknownStatus(StatusId),
    UnknownChannel(ChannelId),
    UnknownCommunity(CommunityId),
    UnknownLabel(String),
    /// A send whose body is empty after trimming.
    EmptyMessage,
    /// A draft the native form refuses. The payload is
    /// the catalog key of the refusal line, never the
    /// wording itself, so the shell resolves it in the
    /// standing locale through [`BackendError::localized`].
    Invalid(&'static str),
    /// Pinning beyond [`MAX_PINNED_CHATS`], the native limit.
    PinLimitReached,
    /// The operation exists in the contract but this backend cannot
    /// perform it (for example a live-only action on the demo data).
    Unsupported(&'static str),
    /// The backend is not connected, so the operation cannot run.
    /// Carries the human-readable reason for the shell to surface.
    Unavailable(String),
    /// The live start aborted before anything spawned (a
    /// database key that could not be read, a stranded
    /// move that failed): the message is the whole
    /// user-facing reason, the egui failed-start panel's
    /// words, with no prefix to strip.
    StartFailed(String),
}

impl BackendError {
    /// The refusal in `locale`, the words the shell
    /// paints: an [`BackendError::Invalid`] key resolves
    /// through the catalogs, the pin limit through its
    /// counted catalog line, and every other refusal
    /// keeps its [`fmt::Display`] words, which carry no
    /// catalog line of their own.
    #[must_use]
    pub fn localized(&self, locale: Locale) -> String {
        match self {
            Self::Invalid(key) => refusal_text(key, locale).to_owned(),
            Self::PinLimitReached => i18n::tf(
                "shell.pin_limit",
                locale,
                &[("count", &MAX_PINNED_CHATS.to_string())],
            ),
            other => other.to_string(),
        }
    }
}

/// One refusal key in `locale`: the central catalog
/// first, then the four module tables, English behind
/// either, and the key itself when no table carries it
/// (visible in development, never a panic), the same
/// contract as [`i18n::t`]. A refusal may name a key
/// any table carries, so the search stands here
/// rather than in one module's facade.
fn refusal_text(key: &'static str, locale: Locale) -> &'static str {
    let tables = [
        (i18n::EN, i18n::ID),
        (crate::calls::EN, crate::calls::ID),
        (crate::channels::EN, crate::channels::ID),
        (crate::communities::EN, crate::communities::ID),
        (crate::status::EN, crate::status::ID),
    ];
    for (en, id) in tables {
        let table = match locale {
            Locale::En => en,
            Locale::Id => id,
        };
        for candidate in [table, en] {
            if let Ok(index) = candidate.binary_search_by(|(name, _)| (*name).cmp(key)) {
                return candidate[index].1;
            }
        }
    }
    key
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownChat(id) => write!(f, "unknown chat {}", id.0),
            Self::UnknownMessage(id) => write!(f, "unknown message {}", id.0),
            Self::UnknownStatus(id) => write!(f, "unknown status {}", id.0),
            Self::UnknownChannel(id) => write!(f, "unknown channel {}", id.0),
            Self::UnknownCommunity(id) => write!(f, "unknown community {}", id.0),
            Self::UnknownLabel(id) => write!(f, "unknown label {id}"),
            Self::EmptyMessage => write!(f, "message body is empty"),
            Self::Invalid(key) => write!(f, "{}", refusal_text(key, Locale::En)),
            Self::PinLimitReached => {
                write!(f, "at most {MAX_PINNED_CHATS} chats can be pinned")
            }
            Self::Unsupported(what) => write!(f, "{what} is not supported by this backend"),
            Self::Unavailable(reason) => write!(f, "backend unavailable: {reason}"),
            Self::StartFailed(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for BackendError {}

pub type BackendResult<T> = Result<T, BackendError>;

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

/// Which instrument is limiting the account, the port
/// mirror of the wire restriction kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountRestrictionKind {
    /// The account reachout timelock is active.
    ReachoutTimelock,
    /// The new-chat message cap for this cycle is used up.
    NewChatCap,
}

/// Something changed that surfaces other than the caller may render.
/// Payloads are full snapshots, like the real `ChatUpsert` and
/// `MessageUpsert`, so a consumer never has to read back to converge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendEvent {
    /// The account is linked and data may be read.
    Connected,
    /// The transport dropped; the backend reconnects on
    /// its own and the link stands. Reads may keep
    /// serving the last snapshot, sends will fail as
    /// unavailable until it returns.
    Disconnected,
    /// Catch-up sync is running (the wire `SyncProgress`):
    /// the bug center's session summary reads syncing
    /// while the episode stands, the egui sync state. No
    /// surface paints a sync row for it.
    SyncProgress,
    /// The catch-up sync finished (the wire
    /// `SyncCompleted`): the one latch of synced in the
    /// session summary.
    SyncCompleted,
    /// The offline drain was interrupted (the wire
    /// `SyncInterrupted`): the episode stays open and
    /// synced never latches from it.
    SyncInterrupted,
    /// The session ended logged out, by this shell's
    /// confirmed log out or from the phone: the device
    /// is unlinked and pairing starts over.
    LoggedOut,
    /// A pairing code was issued for the typed number
    /// (the wire `PairCode`): the connect tiles paint it
    /// until it links, expires or the gate replaces it.
    PairCodeReady(String),
    /// The server gated this link behind a passkey check
    /// (the wire `PasskeyRequired`): the verbatim WebAuthn
    /// request options the ceremony signs against.
    PasskeyRequired {
        /// The server's request options, verbatim JSON.
        request_options_json: String,
    },
    /// The passkey link reached verification (the wire
    /// `PasskeyConfirmation`): show `code` for the user's
    /// confirm, or confirm at once when `skip_handoff_ux`
    /// says continuity was already proven, the egui rule.
    PasskeyConfirmation {
        /// The verification code.
        code: String,
        /// Whether the code display may be skipped.
        skip_handoff_ux: bool,
    },
    /// The passkey link failed (the wire `PasskeyFailed`);
    /// `continuation` names the verification stage.
    PasskeyFailed {
        /// Human-readable failure description.
        message: String,
        /// Whether the failure was at verification.
        continuation: bool,
    },
    /// A wire `Error` landed while no account is linked:
    /// a refused pairing-code request answers this way,
    /// and the egui shell settles the link attempt as
    /// failed instead of leaving the code tiles waiting
    /// on a code that will never arrive. The message is
    /// already scrubbed for display, the egui rule.
    PairingFailed(String),
    /// The server temporarily banned this account (the
    /// wire `TemporaryBan`); `code` is its reason code,
    /// which the connect surface names as the ban
    /// duration, the egui `LinkStatus::Banned` shape.
    TemporaryBan {
        /// Server ban reason code.
        code: u32,
    },
    /// The account itself is under a confirmed WhatsApp
    /// reachout restriction (the wire
    /// `AccountRestricted`): the shell names it in a
    /// localized notice, the egui rule, because sends
    /// under it fail without a send-path error.
    /// `ends_at` is the unix second it ends, when the
    /// server reported one.
    AccountRestricted {
        /// Which instrument is limiting the account.
        kind: AccountRestrictionKind,
        /// Unix second the restriction ends, if reported.
        ends_at: Option<i64>,
    },
    /// A contact's security code changed (the wire
    /// `SecurityCodeChanged`) and the local security
    /// notifications switch stands on: the shell names
    /// the contact in a localized notice. The adapter
    /// resolves the display name; an unknown contact
    /// stands as its number, never a raw JID.
    SecurityCodeChanged {
        /// The contact's display name.
        name: String,
    },
    /// The QR rotation budget ran out (the wire
    /// `QrExpired`): no further codes issue for this
    /// session, so the shell settles the attempt unless
    /// a pairing code stands or is still outstanding,
    /// the egui guard.
    QrExpired,
    /// The backend worker crashed (the wire `Crashed`,
    /// summary already scrubbed by the supervisor);
    /// `restarted` says whether its bounded restart
    /// budget still had a restart to spend.
    WorkerCrashed {
        /// Scrubbed failure summary.
        summary: String,
        /// Whether the supervisor restarted the worker.
        restarted: bool,
    },
    /// A chat appeared or any of its rendered fields changed: flags,
    /// unread count, preview activity, archive or mute state.
    ChatUpserted(Chat),
    /// The connect-time bot directory answer landed:
    /// the Meta AI chat this account is offered, or
    /// `None` when the server offers none and any
    /// earlier offer clears, the wire `MetaAiOffered`
    /// whole. The rail entry opens the named chat,
    /// through the detached slot while no roster row
    /// stands for it.
    MetaAiOffered { chat_id: Option<ChatId> },
    /// A group sender's avatar facts moved: bytes
    /// landed, a known-absent answer settled, an
    /// unavailable answer released the loading mark, a
    /// picture change retired the standing picture, or
    /// a roster row landing adopted the sender entry
    /// behind the address. The facts may stand on the
    /// direct chat row itself, whose
    /// [`BackendEvent::ChatUpserted`] moves the roster
    /// only, so the open conversation restamps its
    /// sender seats from
    /// [`BackendPort::ensure_sender_avatar`] instead of
    /// waiting for the next message.
    SenderAvatarChanged { jid: String },
    /// An incoming message landed in a chat. `live` is
    /// false for history (first-sync or offline catch-up
    /// stamped before this connection came up), which must
    /// never raise an OS notification; `mentions_me` is the
    /// wire's mentioned JIDs against the account's own.
    MessageReceived { message: Box<Message>, live: bool, mentions_me: bool },
    /// An outgoing message was accepted. The matching
    /// [`BackendEvent::ChatUpserted`] carries the new preview state.
    MessageSent { chat_id: ChatId, message_id: MessageId },
    /// A message was deleted from a chat.
    MessageDeleted { chat_id: ChatId, message_id: MessageId },
    /// A message's star changed, by this shell's write or
    /// confirmed back from the wire (`StarChanged`, or a
    /// `StarFailed` rollback to the confirmed value).
    MessageStarChanged { chat_id: ChatId, message_id: MessageId, starred: bool },
    /// My reaction on a message changed, by this shell's
    /// write or confirmed back from the wire
    /// (`ReactionUpdate`, or a `ReactionFailed` rollback).
    /// `None` is the cleared reaction.
    MessageReactionChanged { chat_id: ChatId, message_id: MessageId, reaction: Option<String> },
    /// A message's pin changed, by this shell's write,
    /// confirmed back from the wire (`MessagePinChanged`),
    /// or rolled back (`PinFailed`).
    MessagePinChanged { chat_id: ChatId, message_id: MessageId, pinned: bool },
    /// A disappearing message's kept standing changed,
    /// by this shell's write, confirmed back from the
    /// wire (`MessageKept`), or rolled back
    /// (`KeepFailed`).
    MessageKeepChanged { chat_id: ChatId, message_id: MessageId, kept: bool },
    /// A message was deleted for everyone: the tombstone
    /// stands (the wire `MessageRevoked`, or this shell's
    /// optimistic revoke). A refused revoke answers
    /// [`BackendEvent::ActionFailed`] after the message
    /// is restored whole.
    MessageRevoked { chat_id: ChatId, message_id: MessageId },
    /// A genuinely new feed status post landed: its id
    /// was not held before, so a redelivery of a held
    /// update, its media bytes landing
    /// ([`BackendEvent::StatusChanged`]) and a seen
    /// receipt ([`BackendEvent::StatusSeen`]) never
    /// raise it. `live` is false for history (catch-up
    /// stamped before this connection came up), which
    /// must never raise an OS notification, the message
    /// rule. Own posts never raise it: they settle
    /// through [`BackendEvent::StatusPosted`] or
    /// [`BackendEvent::OwnStatusChanged`].
    StatusReceived { status: StatusUpdate, live: bool },
    /// A status update was marked seen.
    StatusSeen(StatusId),
    /// My reaction on a status update changed, by this
    /// shell's write or confirmed back from the wire.
    StatusReactionChanged { status_id: StatusId, reaction: Option<char> },
    /// An own status update landed or changed, apart
    /// from the feed: the My status row repaints from
    /// this, the feed never carries it.
    OwnStatusChanged(StatusUpdate),
    /// An own status update was deleted or revoked.
    OwnStatusDeleted(StatusId),
    /// A status post this shell made landed (the wire
    /// `StatusPosted` / `StatusMediaPosted`): the update
    /// stands in My status and the composer settles. An
    /// own update arriving from another device is
    /// [`BackendEvent::OwnStatusChanged`] instead, so it
    /// never closes a composer it did not post from.
    StatusPosted(StatusUpdate),
    /// A status post this shell made was refused (the
    /// wire `StatusPostFailed`), in user words; the
    /// composer keeps its draft for a retry.
    StatusPostFailed(String),
    /// A delete of one of my statuses was refused (the
    /// wire `StatusDeleteFailed`); the update stands and
    /// the viewer speaks the failure.
    StatusDeleteFailed { status_id: StatusId, message: String },
    /// A privacy audience or exception list changed, by
    /// this shell's write or confirmed back from the wire
    /// (`PrivacyState`); readers repaint from
    /// [`BackendPort::privacy_records`].
    PrivacyChanged,
    /// The broadcast list set changed (demo writes; the
    /// live contract has no list write to settle).
    BroadcastChanged,
    /// The status-privacy record or the saved-contact
    /// set behind it changed: privacy readers repaint
    /// from [`BackendPort::status_audience`] and
    /// [`BackendPort::status_contacts`].
    StatusAudienceChanged,
    /// One author's status mute changed, by this shell's
    /// write or confirmed from another device (the wire
    /// `StatusMuteChanged`).
    StatusAuthorMuteChanged { author_address: String, muted: bool },
    /// One status update's media bytes landed or its
    /// fetch failed; the viewer repaints from the feed.
    StatusChanged(StatusUpdate),
    /// A channel's unread or mute state changed.
    ChannelUpdated(Channel),
    /// A channel directory page landed or its fetch
    /// failed; the directory surface repaints from
    /// [`BackendPort::channel_directory`].
    ChannelDirectoryChanged,
    /// A community's unread state changed.
    CommunityUpdated(Community),
    /// A channel write settled on the backend: the answer
    /// event landed (`success`) or the wire refused it and
    /// any optimistic half was rolled back. The shell
    /// releases the matching form guard (create pending,
    /// edit saving) and speaks `message` when one stands.
    /// `channel_id` names the channel the write stood on,
    /// or the newly created one; a failed create names
    /// none.
    ChannelActionSettled {
        channel_id: Option<ChannelId>,
        action: ChannelActionKind,
        success: bool,
        message: Option<String>,
    },
    /// A group write settled on the backend: the answer
    /// event landed (`success`) or the wire refused it.
    /// `chat_id` names the group the write stood on, or
    /// the newly created one; a failed create names none.
    GroupActionSettled {
        chat_id: Option<ChatId>,
        action: GroupActionKind,
        success: bool,
        message: Option<String>,
    },
    /// A chat report was accepted by the server (the wire
    /// `SpamReported`); the shell names the chat in its
    /// notice, the egui rule. A refused report answers
    /// [`BackendEvent::ActionFailed`] instead.
    ChatReported { chat_id: ChatId },
    /// A community action settled on the backend: the
    /// answer event landed (`success`) or the wire refused
    /// it and any optimistic half was rolled back. The
    /// shell releases the matching in-flight guard and
    /// speaks `message` when one stands (a refusal reason,
    /// or an approval-pending notice on a settled join).
    CommunityActionSettled {
        community_id: Option<CommunityId>,
        action: CommunityActionKind,
        success: bool,
        message: Option<String>,
    },
    /// What an invite link points at, answering
    /// [`BackendPort::preview_invite_link`]: the join
    /// dialog's preview card, for exactly that link.
    InvitePreviewReady(InvitePreview),
    /// A chat's composer draft changed; an empty draft is
    /// the cleared state (sent, or emptied by hand). The
    /// chat list repaints its native draft preview from
    /// this, the conversation its composer text.
    DraftChanged { chat_id: ChatId, draft: String },
    /// A chat's messages were cleared, confirmed by the
    /// backend (the wire `ChatCleared`); the chat row
    /// stays, its stream is empty or starred-only.
    ChatCleared(ChatId),
    /// A chat was deleted whole, confirmed by the
    /// backend (the wire `ChatDeleted`), or removed with
    /// the whole roster at log-out; a shell standing
    /// in it closes the pane.
    ChatDeleted(ChatId),
    /// A dispatched clear never reached the server (the
    /// wire `ClearChatFailed`); nothing was staged
    /// locally, so the shell only retires the busy notice
    /// its own pending clear armed and shows `message`.
    ChatClearFailed { chat_id: ChatId, message: String },
    /// A dispatched delete never reached the server (the
    /// wire `DeleteChatFailed`); the delete counterpart
    /// of [`BackendEvent::ChatClearFailed`].
    ChatDeleteFailed { chat_id: ChatId, message: String },
    /// A dispatched action failed on the wire and any
    /// optimistic half was rolled back; the message is
    /// the wire's user words for the shell's notice.
    ActionFailed(String),
    /// One chat's older-history standing moved: a page
    /// landed (`HistoryPageFetched`, its messages already
    /// filed through the ordinary upserts ahead of this)
    /// or the boundary latch moved (`HistoryBoundary`).
    /// The shell repaints the stream top from
    /// [`BackendPort::older_history`]; no message rides
    /// here because the rows already stand in the model.
    OlderHistoryChanged { chat_id: ChatId },
    /// An older-history page request ended unanswered
    /// (the wire `HistoryFetchFailed`): the chat is idle
    /// again, never latched exhausted, and `message` is
    /// the backend's user words. Named by chat so the
    /// shell speaks only for the chat on screen, the
    /// egui rule; it is not an
    /// [`BackendEvent::ActionFailed`], so no unrelated
    /// pending write retires beside it.
    OlderHistoryFailed { chat_id: ChatId, message: String },
    /// A media download landed on disk (the wire
    /// `MediaSaved`); the path is the shell's notice.
    MediaSaved { message_id: MessageId, path: String },
    /// A media download failed (the wire
    /// `MediaDownloadFailed`), named by message so
    /// the shell retires exactly that download's
    /// in-flight mark and shows the wire's words. It
    /// is not an [`BackendEvent::ActionFailed`]: a
    /// refused save must not retire a call start or a
    /// business editor standing beside it.
    MediaDownloadFailed { message_id: MessageId, message: String },
    /// A status media download landed on disk (the
    /// wire `MediaSaved` addressed to the broadcast),
    /// named by status so the shell retires exactly
    /// that save's in-flight mark; a broadcast save
    /// never names a chat message.
    StatusMediaSaved { status_id: StatusId, path: String },
    /// A status media download failed (the wire
    /// `MediaDownloadFailed` addressed to the
    /// broadcast), named by status for the same
    /// retirement, in the backend's words.
    StatusMediaDownloadFailed { status_id: StatusId, message: String },
    /// A message's body was edited, by this shell's
    /// write confirmed back from the wire
    /// (`MessageEdited`) or by the sender on another
    /// device. A refused edit answers
    /// [`BackendEvent::ActionFailed`] after the
    /// optimistic body rolls back.
    MessageEdited { chat_id: ChatId, message_id: MessageId },
    /// A poll or event message's standing changed: a
    /// vote or response landed (mine confirmed, another
    /// person's, or another device's), an event edit
    /// applied, or a refused write rolled back whole.
    /// Readers repaint from the snapshot; a refusal
    /// also answers [`BackendEvent::ActionFailed`].
    MessageChanged { chat_id: ChatId, message_id: MessageId },
    /// A voice fetch for playback finished (the wire
    /// `VoiceBytes`); the decrypted bytes travel in
    /// memory only, never to disk.
    VoiceBytes { message_id: MessageId, bytes: Vec<u8> },
    /// A voice fetch for playback failed (the wire
    /// `VoiceFetchFailed`), in user words.
    VoiceFetchFailed { message_id: MessageId, message: String },
    /// A video fetch for playback finished (the wire
    /// `VideoReady` cache file, or `VideoBytes` held in
    /// memory): the source stands on the message model,
    /// and this event tells the shell a viewer waiting
    /// on it may start its player.
    VideoReady { message_id: MessageId },
    /// A video fetch for playback failed (the wire
    /// `VideoFetchFailed`), in user words.
    VideoFetchFailed { message_id: MessageId, message: String },
    /// Settings were replaced; theme and privacy readers re-render.
    SettingsChanged(Box<Settings>),
    /// An own-profile save dispatched through
    /// [`BackendPort::update_settings`] settled: the live
    /// adapter answers success only on the backend's
    /// `OwnProfile` read-back carrying the saved fields,
    /// and failure on its `OwnProfileSaveFailed`, so the
    /// editor never claims a save the server refused and
    /// keeps its draft for a retry. The demo backend
    /// applies locally and settles success at once.
    OwnProfileSaveSettled {
        /// The backend confirmed the saved fields.
        success: bool,
        /// The refusal in user words, on failure.
        message: Option<String>,
    },
    /// The label set or one association changed, by this
    /// shell's write, its rollback, or app-state sync from
    /// another device; label readers repaint from
    /// [`BackendPort::labels`].
    LabelsChanged,
    /// A contact lookup resolved; the chat is ready to
    /// open (the wire `ContactResolved`, alt-address
    /// deduplication already applied).
    ContactResolved(ChatId),
    /// A lookup completed and nobody answers to the
    /// input: an answer, not a failure.
    ContactNotFound(ContactLookup),
    /// The username exists but demands its username key
    /// before the lookup can resolve it.
    ContactLookupKeyRequired(String),
    /// A lookup itself failed, in user words; never
    /// reported as not found.
    ContactLookupFailed(String),
    /// A contact save landed (the wire `ContactSaved`,
    /// matched to this shell's outstanding save in the
    /// live adapter; the demo backend answers its local
    /// save at once). `phone` is the number as dispatched,
    /// so the shell can continue into the lookup that
    /// opens the chat, the egui save flow.
    ContactSaved { phone: String },
    /// A contact save failed (the wire
    /// `ContactSaveFailed`, matched the same way), in
    /// user words; nothing was saved and the form keeps
    /// its draft.
    ContactSaveFailed { message: String },
    /// An incoming call is ringing. Accept or reject it
    /// through the port; only one call exists at a time,
    /// so a second offer waits behind the first, the
    /// backend's ringing-slot rule.
    IncomingCall {
        /// Backend call id.
        call_id: String,
        /// The caller's chat (the group chat for a group
        /// invitation), interned even when the roster has
        /// no row for it yet.
        chat_id: ChatId,
        /// Whether the offer asks for video.
        video: bool,
        /// A group call invitation.
        group: bool,
    },
    /// The current call changed phase. While `Active`
    /// the backend re-emits this roughly once a second
    /// with the running duration. An outgoing call is
    /// adopted from its first `Ringing` report (a link
    /// join from its first `Connecting`), the egui rule:
    /// dispatch alone paints no stage. A standing call
    /// no wire report will ever end, at log-out or on a
    /// worker crash, ends through this event's `Ended`
    /// phase ahead of the boundary event itself, the
    /// egui session boundary; a call waiting behind it
    /// ends the same way first.
    CallPhaseChanged {
        /// Backend call id.
        call_id: String,
        /// The chat the call belongs to; `None` for a
        /// call-link call, which has no chat behind it.
        chat_id: Option<ChatId>,
        /// New phase.
        phase: CallPhase,
        /// Talk duration in seconds (0 until Active).
        seconds: u32,
        /// For `Ended`: how it ended, in user words.
        reason: Option<String>,
    },
    /// A call that rang this account ended on another of
    /// the account's devices. The history entry is filed
    /// by the adapter either way (incoming, not missed);
    /// the shell ends a ringing stage it is showing.
    CallEndedElsewhere {
        /// Backend call id.
        call_id: String,
        /// The caller's chat.
        chat_id: ChatId,
        /// True when another device answered; false when
        /// another device declined.
        answered: bool,
    },
    /// A call rang and ended unanswered without ever
    /// ringing here (the offer could not be shown, or it
    /// replayed from the offline queue). The history
    /// entry is already filed; this names it for the
    /// shell's notice, the egui rule.
    CallMissed {
        /// The caller's chat, when the roster knows it.
        chat_id: Option<ChatId>,
    },
    /// The call history moved: a record landed, an ended
    /// call filed its entry, a missed call was
    /// recorded, a worker crash filed the standing
    /// call's entry, or a log-out cleared the ended
    /// account's history whole ahead of its event.
    /// History readers repaint from
    /// [`BackendPort::calls`].
    CallHistoryChanged,
    /// The current group or link call's roster, re-sent
    /// whole on every change; replace, never merge.
    CallParticipants(Vec<CallParticipant>),
    /// A participant's in-call reaction changed;
    /// transient display state the roster snapshots do
    /// not carry.
    CallReaction {
        /// The reacting participant's address.
        address: String,
        /// Their current reaction, or `None` when it
        /// cleared.
        emoji: Option<String>,
    },
    /// The current call's waiting room, re-sent whole on
    /// every change. Only a hosted call link produces
    /// these.
    CallWaitingRoom {
        /// This device hosts and may admit or deny.
        is_admin: bool,
        /// Joining currently requires approval.
        approval_required: bool,
        /// The people waiting, in arrival order.
        users: Vec<CallWaitingUser>,
    },
    /// An in-call audio toggle was confirmed by the call
    /// engine: each carried field is authoritative and
    /// settles the oldest unsettled send of its kind.
    CallAudioState {
        /// Confirmed mute state, when this answers the
        /// mute toggle.
        muted: Option<bool>,
        /// Confirmed speaker state, when this answers
        /// the speaker toggle.
        speaker: Option<bool>,
    },
    /// The call's video state, confirmed by the engine:
    /// answers a camera toggle and reports the other
    /// side as it changes.
    CallVideoState {
        /// My camera is sending.
        local_on: bool,
        /// The other side's video is on.
        remote_on: bool,
        /// Why local video cannot run, in user words,
        /// when it cannot (no camera, the camera would
        /// not open).
        local_note: Option<String>,
    },
    /// The local camera's latest preview frame, decoded
    /// RGBA pixels for the stage's local tile. Only the
    /// newest matters; the adapter drops stale frames
    /// the way the wire does.
    CallPreviewFrame {
        /// RGBA pixels, row-major, `width` by `height`.
        rgba: Vec<u8>,
        /// Frame width in pixels.
        width: u32,
        /// Frame height in pixels.
        height: u32,
    },
    /// One remote video access unit, Annex-B H.264 as the
    /// wire carries it, for the stage's raw decoder
    /// sessions, one per sender. Units ride chain-whole:
    /// the adapter bounds the queue in units and bytes and
    /// drops a sender's whole chain under pressure,
    /// resyncing at its next keyframe, never one unit out
    /// of a chain the decoder still holds. A participant
    /// with no decoded frame yet keeps the avatar tile,
    /// never a fake face.
    CallRemoteAu {
        /// The sending participant's address in a group or
        /// link call; `None` on a 1:1 call, where the
        /// sender is the peer by definition.
        sender: Option<String>,
        /// The access unit, Annex-B start codes included.
        data: Vec<u8>,
        /// The unit carries a keyframe a decoder can start
        /// or resync from.
        keyframe: bool,
        /// Frame rotation bits (0..3) from the stream's
        /// own metadata. Carried whole; the stage does
        /// not rotate yet (the egui stage's standing
        /// limit, recorded in PARITY.md).
        orientation: u8,
    },
    /// A call link was created, answering
    /// [`BackendPort::create_call_link`].
    CallLinkCreated {
        /// The link URL, ready to share.
        url: String,
        /// True for a video link.
        video: bool,
    },
    /// A call link's facts, answering
    /// [`BackendPort::preview_call_link`].
    CallLinkPreview(CallLinkPreview),
    /// Creating or reading a call link failed, in user
    /// words. Typed so the link dialog shows it where
    /// the user is looking, never only as a toast.
    CallLinkFailed(String),
    /// One in-call control send failed: the event names
    /// the control, and only that kind's oldest
    /// unsettled send rolls back, the egui discipline.
    /// An unrelated generic error never trips a revert.
    CallControlFailed {
        /// The control whose send failed.
        control: CallControlKind,
        /// Why it failed, in user words.
        message: String,
    },
    /// Business data moved: a profile, catalog,
    /// collections, order, category, quick reply or
    /// verified name answer landed, or an optimistic
    /// quick reply write applied or rolled back. Readers
    /// repaint from the business port reads.
    BusinessChanged,
    /// A business save settled on the backend: the own
    /// profile delta or a quick reply delete was
    /// confirmed (`success`), or refused with the wire's
    /// user words in `message`. The shell releases its
    /// in-flight save guard and navigates on success.
    BusinessSaveSettled { success: bool, message: Option<String> },
    /// The synced sticker-favorite set moved (the wire
    /// `StickerFavoriteChanged`, or a local pack favorite
    /// write); readers repaint from
    /// [`BackendPort::synced_sticker_favorites`] and
    /// [`BackendPort::local_sticker_favorites`].
    StickerFavoritesChanged,
    /// The picker's synced sticker tiles moved: a
    /// by-reference fetch landed or settled failed, or
    /// a synced recent-sticker removal landed; readers
    /// repaint from [`BackendPort::synced_stickers`].
    SyncedStickersChanged,
}

/// One synced sticker tile in the picker: a favorite or
/// recent the account sync named by filehash, resolved
/// against an archived download reference. `bytes` is
/// the fetched sticker itself once it lands (`None`
/// while the by-reference fetch stands in flight or
/// waits its budget turn); a tile whose fetch settled
/// failed leaves the read whole, the egui row rule, so
/// no inert placeholder paints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedSticker {
    /// The sticker's filehash, its sync identity.
    pub filehash: String,
    /// The fetched sticker bytes, once landed.
    pub bytes: Option<std::sync::Arc<[u8]>>,
    /// Whether the by-reference fetch stands in flight.
    pub fetching: bool,
}

/// The picker's synced sticker sections, each in the
/// archive scan's newest-first order: the account's
/// favorites, and its recents minus the occurrences
/// the synced removals cover, bounded to a strip. A
/// sticker both favorite and recent stands in both
/// sections, the egui sections whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncedStickers {
    /// Favorite tiles.
    pub favorites: Vec<SyncedSticker>,
    /// Recent tiles.
    pub recents: Vec<SyncedSticker>,
}

/// Lifecycle of the one live call, in the terms the
/// stage renders: the wire `CallPhase` whole. Incoming
/// ringing is its own event, not a phase here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPhase {
    /// Outgoing, ringing at the peer.
    Ringing,
    /// Accepted, media path being set up (a link join
    /// waits for the host here).
    Connecting,
    /// Media flowing; the duration counter runs.
    Active,
    /// Over; the reason on the event says how.
    Ended,
}

/// One in-call control send a failure can name, so the
/// shell rolls back exactly that kind's oldest queued
/// backup and no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallControlKind {
    /// Microphone mute.
    Mute,
    /// Speaker route.
    Speaker,
    /// Camera on or off.
    Camera,
    /// Hand raised or lowered.
    Hand,
    /// My reaction.
    Reaction,
    /// Waiting-room approval toggle.
    Approval,
    /// Admit or deny one waiting user.
    WaitingAdmit,
    /// Invite one participant.
    Invite,
}

/// One participant on a group or link call's roster, as
/// the call engine's snapshot reports them. The address
/// is the stable identity (never painted as a name);
/// `name` is already resolved where the roster or the
/// member list knows it, and stays `None` rather than
/// inventing one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallParticipant {
    /// The participant's wire address.
    pub address: String,
    /// The roster chat behind the address, when the
    /// roster knows one (its photo paints the tile).
    pub chat_id: Option<ChatId>,
    /// Display name, when resolved.
    pub name: Option<String>,
    /// This device.
    pub is_self: bool,
    /// Their hand is raised.
    pub hand_raised: bool,
    /// They are sharing their screen.
    pub sharing: bool,
    /// The roster's state word ("connected" paints
    /// nothing; anything else paints verbatim).
    pub state: String,
}

/// One person waiting in a call's waiting room for the
/// host to let them in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallWaitingUser {
    /// The waiting person's wire address; admit and
    /// deny name it.
    pub address: String,
    /// The roster chat behind the address, when known.
    pub chat_id: Option<ChatId>,
    /// Display name, when resolved.
    pub name: Option<String>,
    /// Their phone number, when the snapshot carries
    /// one alongside the address.
    pub phone: Option<String>,
}

/// A call link's facts as its preview reported them,
/// before joining. The creator's name resolves the egui
/// way (the roster title, else the number for a phone
/// address, else nothing) and a raw address is never
/// the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallLinkPreview {
    /// The link's canonical URL.
    pub url: String,
    /// Creator display name, when resolved.
    pub creator_name: Option<String>,
    /// True for a video link. A video link must be
    /// joined with video endpoints, an audio link
    /// without them, so the join carries this kind.
    pub video: bool,
    /// Joining waits for the host to admit this device.
    pub waiting_room: bool,
}

/// Which channel write a settlement answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelActionKind {
    Create,
    UpdateInfo,
    SetPicture,
    CreatePoll,
    EditPost,
}

/// Which group write a settlement answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupActionKind {
    Create,
    UpdateInfo,
    AddParticipants,
    RemoveMember,
    MemberAdmin,
    FetchInvite,
    ResetInvite,
    SetApproval,
    SetAnnounce,
    SetLocked,
    SetPermission,
    AddWithHistory,
    RetryHistory,
    SetMemberLabel,
    FetchJoinRequests,
    ReviewJoinRequest,
    FetchReported,
    ReportToAdmins,
}

/// One group member as the info dock paints it: the
/// wire member row resolved against the roster, so a
/// member with a direct chat opens it and the self row
/// is named by address, never by name guess.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupMember {
    /// Wire address; participant writes name it.
    pub address: String,
    /// Display label; never a raw address.
    pub label: String,
    pub admin: bool,
    /// The member's own label in this group, when set.
    pub member_label: Option<String>,
    /// The roster direct chat behind the address.
    pub chat_id: Option<ChatId>,
    /// This account's own row.
    pub is_self: bool,
}

/// A group's permission standings. Every field is
/// `None` until the backend reported it: an unloaded
/// choice paints no standing, never a guessed default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroupPermissions {
    /// Joining needs an admin's approval.
    pub approval: Option<bool>,
    /// Only admins can send messages.
    pub announce: Option<bool>,
    /// Only admins can edit the group info.
    pub locked: Option<bool>,
    /// Only admins can add members.
    pub member_add_admins_only: Option<bool>,
    /// Only admins can share the invite link.
    pub member_link_admins_only: Option<bool>,
    /// Frequently-forwarded messages are restricted.
    pub no_frequently_forwarded: Option<bool>,
    /// Members can send messages for admin review.
    pub allow_admin_reports: Option<bool>,
    /// Sharing outside the group is limited.
    pub limit_sharing: Option<bool>,
}

/// Which boolean permission a setter writes, the
/// `GroupPermissionsState` fields beyond approval,
/// announce and locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupPermission {
    MemberAddAdminsOnly,
    MemberLinkAdminsOnly,
    NoFrequentlyForwarded,
    AllowAdminReports,
    LimitSharing,
}

/// One pending membership request as the review page
/// paints it: the wire address the review names, and
/// the label resolved from the roster or masked, never
/// the raw address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupJoinRequest {
    pub address: String,
    pub label: String,
}

/// One message reported to a group's admins, as the
/// admin page paints it: the archived sender and body
/// when this device holds the message, and the
/// reporters resolved to labels, never raw addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupReportedMessage {
    pub snippet: Option<(String, String)>,
    pub reporters: Vec<String>,
}

/// One group's management record: members, own role,
/// description, invite link and permissions, each
/// unknown until the backend reported it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GroupInfo {
    pub members: Vec<GroupMember>,
    /// The member list has landed at least once.
    pub members_loaded: bool,
    pub own_admin: bool,
    pub own_label: Option<String>,
    /// The description this client last saved or was
    /// told; `None` paints the native empty line.
    pub description: Option<String>,
    pub invite_link: Option<String>,
    pub permissions: GroupPermissions,
    /// Pending membership requests; `None` until a
    /// fetch or review answered, so an unasked page
    /// never reads as an empty queue.
    pub join_requests: Option<Vec<GroupJoinRequest>>,
    /// Messages reported to the admins; `None` until
    /// the admin fetch answered.
    pub reported: Option<Vec<GroupReportedMessage>>,
    /// The reported fetch's failure, in words; the
    /// page paints it with its retry.
    pub reported_error: Option<String>,
    /// A history share failed retryably and the
    /// prepared bundle stands, so the settings page
    /// offers the retry, the egui standing flag.
    pub history_retry: bool,
}

/// One group the shown contact belongs to, as the
/// contact dock's groups-in-common section paints it:
/// the group chat and its member-names line, resolved
/// by the backend from the member lists it already
/// holds, never from a name guess in live mode. It
/// carries no picture copy: the shell resolves
/// `chat_id` against the roster and the dock row
/// derives its avatar state from that chat record
/// alone, so the photo keeps one source of truth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommonGroup {
    pub chat_id: ChatId,
    /// The member names, joined for the row's second
    /// line; labels only, never raw addresses.
    pub members_line: String,
}

/// Which community action a settlement answers. The
/// join carries its group so the shell releases that
/// row's guard and no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommunityActionKind {
    Create,
    PreviewInvite,
    JoinByLink,
    CreateSubgroup,
    JoinGroup(ChatId),
    LinkGroup,
    UnlinkGroup,
    RemoveMember,
    MemberAdmin,
    FetchInvite,
    ResetInvite,
    Deactivate,
    Exit,
}

/// What an invite link points at, once fetched: the
/// join dialog's preview card. The wire
/// `GroupInviteInfo` whole, creator already resolved to
/// a display label (never a raw JID).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitePreview {
    pub link: String,
    pub title: String,
    pub member_count: u32,
    pub description: Option<String>,
    pub creator_label: Option<String>,
    /// The target is a community rather than a plain
    /// group: the tile wears the rounded square.
    pub community: bool,
    /// The target's avatar tint seed, derived from its
    /// wire identity so the preview tile wears the tint
    /// its roster chat will wear once joined.
    pub avatar_seed: u8,
    /// The target's wire address, so the shell can ask
    /// the sender-avatar funnel for its picture; never
    /// painted.
    pub target_jid: String,
}

/// One global-search hit: the matched message plus the chat context
/// the result list renders, mirroring the store's `SearchHit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub chat_id: ChatId,
    pub chat_name: String,
    pub message: Message,
}

/// One broadcast list as the lists page paints it.
/// `recipients` is the picked identities when the backend
/// knows them (demo); live roster rows carry no recipient
/// roster, so the list is empty there and `recipient_count`
/// is `None`, never an invented zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastListInfo {
    /// List identity: the broadcast address live, the
    /// minted demo id in demo.
    pub id: String,
    /// The roster chat the list opens as, when one stands.
    pub chat_id: Option<ChatId>,
    /// Display name as the roster or the create named it.
    pub name: String,
    /// Picked recipient identities, when known.
    pub recipients: Vec<String>,
    /// Recipient count when known; `None` live.
    pub recipient_count: Option<usize>,
    /// Last activity, snapshot minutes.
    pub last_activity: i64,
    /// Unread replies waiting in the list's chat.
    pub unread_count: u32,
}

/// One privacy category the audience pickers edit, in the
/// wire spellings the contract validates. About rides the
/// `status` category, the protocol's own naming; the
/// status audience itself is the separate
/// [`BackendPort::status_audience`] record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrivacyCategory {
    /// Last seen (`last`).
    LastSeen,
    /// Online (`online`).
    Online,
    /// Profile photo (`profile`).
    ProfilePhoto,
    /// About (`status`).
    About,
    /// Who can add me to groups (`groupadd`).
    Groups,
    /// Who can call me (`calladd`).
    Calls,
}

impl PrivacyCategory {
    /// Every category, in Privacy page order.
    pub const ALL: [PrivacyCategory; 6] = [
        PrivacyCategory::LastSeen,
        PrivacyCategory::Online,
        PrivacyCategory::ProfilePhoto,
        PrivacyCategory::About,
        PrivacyCategory::Groups,
        PrivacyCategory::Calls,
    ];

    /// The wire category spelling.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::LastSeen => "last",
            Self::Online => "online",
            Self::ProfilePhoto => "profile",
            Self::About => "status",
            Self::Groups => "groupadd",
            Self::Calls => "calladd",
        }
    }

    /// The category a wire spelling names, when one does.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|category| category.wire() == value)
    }

    /// Whether the protocol gives this category an
    /// exception list (the contract's four).
    #[must_use]
    pub const fn has_exceptions(self) -> bool {
        matches!(self, Self::LastSeen | Self::ProfilePhoto | Self::About | Self::Groups)
    }
}

/// One privacy category's standing record: the audience
/// value in wire spelling (`all`, `contacts`, `none`,
/// `contact_blacklist`, `match_last_seen`, `known`) and
/// the confirmed exception list behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyRecord {
    /// The category.
    pub category: PrivacyCategory,
    /// Audience value, wire spelling.
    pub value: String,
    /// Excepted contact identities; only meaningful
    /// while the value is `contact_blacklist`.
    pub exceptions: Vec<String>,
}

/// One contact lookup input, as the picker classified
/// it: phone digits in international form, or a username
/// handle without its `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContactLookup {
    Phone(String),
    Username(String),
}

/// Which media one outgoing send carries, the wire
/// `MediaKind` vocabulary plus the GIF form: a GIF send
/// is a video with the looping playback flag, never a
/// kind of its own on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutgoingMediaKind {
    Photo,
    Video,
    /// A looping GIF-style clip (wire video, gif playback).
    Gif,
    Document,
    /// An audio file, not a voice note.
    Audio,
    Sticker,
    /// A recorded voice note (push-to-talk): wire
    /// voice kind, `audio/ogg; codecs=opus`, no caption
    /// and no file name, the egui recording send.
    Voice,
}

/// One media send as the composer stages it: the bytes
/// travel with the call, the way the wire `SendMedia`
/// carries them. An empty payload refuses before any
/// dispatch, the backend's own up-front rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingMedia {
    pub kind: OutgoingMediaKind,
    pub data: Vec<u8>,
    pub mime: String,
    /// Caption for photo, video and document; ignored
    /// for sticker and audio sends.
    pub caption: String,
    /// File name for documents.
    pub file_name: Option<String>,
    /// Duration in seconds for video, GIF and voice
    /// notes; 0 unknown.
    pub seconds: u32,
    /// View-once wrapper, photos and videos only.
    pub view_once: bool,
    /// The recording's measured waveform bars for a
    /// voice note, filed on the echo bubble; the wire
    /// send carries the bytes and length only, the
    /// receiving clients read their waveform from the
    /// note itself.
    pub waveform: Option<Vec<u8>>,
}

/// One contact the contact picker may send as a card:
/// a direct chat whose address is a phone number, named
/// as the roster names it. The phone is the address
/// digits, never a subtitle or About line relabelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactCard {
    pub chat_id: ChatId,
    pub name: String,
    pub phone: String,
}

/// One blocked contact for the blocked-contacts pages:
/// every direct address in the account's blocked set,
/// including one with no roster chat row (blocked from
/// the phone, never chatted with here), named from the
/// roster or the saved contacts and falling back to the
/// formatted number, the egui blocked page's rule.
/// Channels never appear here; a blocked channel
/// unblocks from its own dock. `chat_id` names the
/// address for [`BackendPort::set_blocked`] whether or
/// not a roster row stands behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedContact {
    pub chat_id: ChatId,
    pub name: String,
    pub detail: String,
}

/// One contact the status audience picker offers: a
/// direct-chat partner or a saved contact, the egui
/// picker's set. `id` is the address the audience list
/// stores (the canonical JID live, the roster name in
/// demo); `chat_id` names the roster row when one
/// stands, for the photo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusContactInfo {
    pub id: String,
    pub name: String,
    pub chat_id: Option<ChatId>,
}

/// One media status post as the composer stages it: the
/// bytes travel with the call, the way the wire
/// `PostMediaStatus` carries them, with the JPEG
/// thumbnail the receiving clients present (empty posts
/// without a preview, never a fabricated one). An empty
/// payload refuses before any dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingStatusMedia {
    /// A video when true, a photo when false; no other
    /// kind posts as a status.
    pub video: bool,
    pub data: Vec<u8>,
    pub mime: String,
    /// Caption, may be empty.
    pub caption: String,
    /// JPEG thumbnail bytes, may be empty.
    pub thumbnail: Vec<u8>,
    /// Duration in seconds for a video; 0 unknown.
    pub seconds: u32,
}

/// The demo event standing for one form submission:
/// the wall minutes are the demo grid's instants, so
/// the unix pair is the same reading in seconds. The
/// live adapter converts through the device zone
/// instead and never calls this.
fn demo_event_standing(fields: &EventDraftFields, canceled: bool) -> EventMessage {
    EventMessage {
        name: fields.name.trim().to_owned(),
        description: fields.description.trim().to_owned(),
        start_time: fields.start_wall_minutes.saturating_mul(60),
        end_time: fields.end_wall_minutes.map_or(0, |end| end.saturating_mul(60)),
        start_wall_minutes: fields.start_wall_minutes,
        end_wall_minutes: fields.end_wall_minutes.unwrap_or(0),
        location: fields.location.trim().to_owned(),
        join_link: fields.link.trim().to_owned(),
        scheduled_call: false,
        extra_guests: fields.extra_guests,
        canceled,
        my_rsvp: None,
        my_guests: 0,
        going: 0,
        maybe: 0,
        not_going: 0,
    }
}

/// The event form's standing fields, as the attach draft
/// collects them. Start and end are wall-clock minutes on
/// the model's local grid (the draft's date and time text
/// parsed); the live adapter converts them to unix
/// seconds in the device zone, the egui conversion, and
/// the demo backend files the name as the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventDraftFields {
    pub name: String,
    pub description: String,
    pub start_wall_minutes: i64,
    pub end_wall_minutes: Option<i64>,
    pub location: String,
    pub link: String,
    pub extra_guests: bool,
}

// ---------------------------------------------------------------------------
// Business vocabulary
// ---------------------------------------------------------------------------

/// One business category: the stable id profile updates
/// carry and its display name, the wire
/// `LiveBusinessCategory` whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessCategory {
    pub id: String,
    pub name: String,
}

/// One day's opening hours, wire spellings kept (`mon` to
/// `sun` or full names; `open_24h`, `specific_hours`,
/// `appointment_only`, `closed`, or a later mode verbatim)
/// so the surface's own mapping names what it can and
/// carries the rest unrewritten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessDayHours {
    pub day: String,
    pub mode: String,
    pub open_minutes: Option<u32>,
    pub close_minutes: Option<u32>,
}

/// A business profile as the protocol reports it. The
/// display name is not here: the contract profile has no
/// name field, the business's name is the account name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BusinessProfile {
    pub description: String,
    pub email: Option<String>,
    pub websites: Vec<String>,
    pub categories: Vec<BusinessCategory>,
    pub address: Option<String>,
    pub hours_timezone: Option<String>,
    pub hours: Vec<BusinessDayHours>,
}

/// Where one business profile fetch stands. A fetched
/// non-business is its own answer, never an empty profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusinessProfileState {
    /// Not asked yet, or the fetch is in flight.
    Loading,
    /// The fetch failed, in user words. Latched until a
    /// forced retry asks again, the egui rule.
    Failed(String),
    /// Fetched: this account has no business profile.
    NotBusiness,
    /// Fetched: the profile.
    Loaded(BusinessProfile),
}

/// The opening-hours half of a profile update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessHoursUpdate {
    pub timezone: Option<String>,
    pub note: Option<String>,
    pub days: Vec<BusinessDayHours>,
}

/// A delta to the account's own business profile: an
/// outer `None` leaves the field untouched, `Some(None)`
/// clears a text field, `Some` list replaces it whole.
/// Only changed fields are set, so a save can never clear
/// a field the form did not show.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BusinessProfileUpdate {
    pub description: Option<Option<String>>,
    pub email: Option<Option<String>>,
    pub address: Option<Option<String>>,
    pub websites: Option<Vec<String>>,
    /// Category ids, from the profile's own categories or
    /// the fetched directory.
    pub categories: Option<Vec<String>>,
    pub hours: Option<BusinessHoursUpdate>,
}

impl BusinessProfileUpdate {
    /// Whether the delta changes nothing; the caller
    /// closes the editor without sending, the egui rule.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The business category directory as it stands: the
/// pickable pairs once fetched, the failure latch beside
/// them. A directory fetched earlier survives a failed
/// refresh, the egui rule.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BusinessCategories {
    pub categories: Vec<BusinessCategory>,
    pub loading: bool,
    pub failed: Option<String>,
    /// A fetch has landed at least once.
    pub landed: bool,
}

/// The channel directory as it stands: the fetched
/// pages in directory order, the failure latch beside
/// them. A page fetched earlier survives a failed
/// refresh or next page, the business categories rule;
/// `has_more` stands only while a next page cursor
/// does.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChannelDirectory {
    pub entries: Vec<Channel>,
    pub loading: bool,
    pub failed: Option<String>,
    /// A fetch has landed at least once.
    pub landed: bool,
    /// A next page stands behind the load-more row.
    pub has_more: bool,
}

/// One catalog product. Only `id` is guaranteed; the
/// image bytes ride once the caller-side fetch landed,
/// and a product with none keeps the neutral tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessProduct {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub price_amount_1000: Option<i64>,
    pub sale_amount_1000: Option<i64>,
    pub price_currency: Option<String>,
    pub availability: Option<String>,
    pub hidden: bool,
    pub image_url: Option<String>,
    pub image: Option<PhotoBytes>,
}

/// A named group of products; the inline products are a
/// prefix of the collection, never dressed as the whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessCollection {
    pub id: Option<String>,
    pub name: Option<String>,
    pub products: Vec<BusinessProduct>,
}

/// One business's catalog as the port holds it: the flat
/// pages loaded so far, the collections answer and the
/// paging state, mirroring the egui `CatalogState`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BusinessCatalog {
    pub products: Vec<BusinessProduct>,
    pub collections: Option<Vec<BusinessCollection>>,
    pub loading: bool,
    pub collections_loading: bool,
    pub failed: Option<String>,
    pub collections_failed: Option<String>,
    pub has_next_page: bool,
    /// A first page has landed.
    pub landed: bool,
}

/// One order line item, as quoted when placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessOrderItem {
    pub name: Option<String>,
    pub price_amount_1000: Option<i64>,
    pub price_currency: Option<String>,
    pub quantity: Option<i64>,
    pub variant: Vec<(String, String)>,
}

/// An order's line items and totals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessOrder {
    pub items: Vec<BusinessOrderItem>,
    pub subtotal_amount_1000: Option<i64>,
    pub total_amount_1000: Option<i64>,
    pub currency: Option<String>,
}

/// One order in the orders list, resolved from its order
/// message. The per-order token never leaves the backend:
/// the details fetch names the chat and order id and the
/// adapter supplies the capability it filed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessOrderSummary {
    pub chat_id: ChatId,
    pub order_id: String,
    /// The other party's display name as the roster
    /// states it.
    pub peer_name: String,
    pub item_count: u32,
    pub total_amount_1000: i64,
    pub currency: String,
    /// Status, wire spelling (`INQUIRY`, `ACCEPTED`,
    /// `DECLINED`, or a later spelling verbatim).
    pub status: String,
    /// When it was placed, model minutes.
    pub placed_minutes: i64,
}

/// Where one order's details fetch stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusinessOrderLoad {
    Loading,
    Loaded(BusinessOrder),
    Failed(String),
}

/// One synced business quick reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickReply {
    pub id: String,
    pub shortcut: String,
    pub message: String,
    pub keywords: Vec<String>,
    pub count: i32,
}

/// The quick reply editor's save rule, shared by both
/// shipped backends: a message and a trigger that can
/// actually trigger (no slash, no whitespace). Answers
/// the trimmed shortcut and message.
pub(crate) fn validate_quick_reply(
    shortcut: &str,
    message: &str,
) -> BackendResult<(String, String)> {
    if message.trim().is_empty() {
        return Err(BackendError::Invalid("business.quick_reply_message_required"));
    }
    let shortcut = shortcut.trim();
    if shortcut.is_empty() {
        return Err(BackendError::Invalid("business.quick_reply_shortcut_required"));
    }
    if shortcut.chars().any(|c| c == '/' || c.is_whitespace()) {
        return Err(BackendError::Invalid("business.quick_reply_shortcut_invalid"));
    }
    Ok((shortcut.to_owned(), message.trim().to_owned()))
}

// ---------------------------------------------------------------------------
// Port
// ---------------------------------------------------------------------------

/// One registered account slot: its folder id under
/// `accounts/` and the label the registry recorded for
/// it (empty when none was recorded; the switcher then
/// paints its stored-account words, never an invented
/// name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSlotInfo {
    /// Slot id, the folder name under `accounts/`.
    pub id: String,
    /// Recorded label, empty when unknown.
    pub label: String,
}

/// Whether this platform's default file system treats
/// two slot ids that differ only in letter case as the
/// same folder, the egui `CASE_INSENSITIVE_SLOT_FS`
/// rule. Windows and macOS do, so there `GPUI-2` and
/// `gpui-2` are one stored session, never two; on
/// Linux they are two folders and stay two slots.
const CASE_INSENSITIVE_SLOT_FS: bool = cfg!(any(windows, target_os = "macos"));

/// Whether two ids name the same slot on this platform
/// (see [`CASE_INSENSITIVE_SLOT_FS`]): on a folding
/// file system a `GPUI-2` folder and a `gpui-2`
/// registry line are one account, never two switcher
/// rows over one store; on Linux the two spellings are
/// two stores and neither may stand for the other.
#[must_use]
pub fn same_gpui_slot(a: &str, b: &str) -> bool {
    same_gpui_slot_on(a, b, CASE_INSENSITIVE_SLOT_FS)
}

fn same_gpui_slot_on(a: &str, b: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// Whether `id` names a slot this binary owns: its first
/// slot `gpui` and the added-account slots `gpui-<n>` it
/// mints. The egui binary's slots (`default`,
/// `account-<n>`) share the data directory and the
/// registry, but never this binary's roster: opening one
/// here could run two binaries on one session store.
/// The namespace itself folds case on every platform,
/// the egui `is_gpui_slot_id` rule, so a `GPUI-2`
/// folder is this binary's slot to list and never the
/// egui binary's; whether it is the same slot as
/// `gpui-2` is [`same_gpui_slot`]'s platform question,
/// not this one's.
#[must_use]
pub fn is_gpui_slot(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower == "gpui"
        || lower
            .strip_prefix("gpui-")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// The next free added-account slot id given the ids
/// already taken, the egui `next_account_id` rule in
/// this binary's namespace: ids are never reused while
/// taken, so an added account can never inherit a
/// previous slot's session store by accident.
#[must_use]
pub fn next_gpui_slot(taken: &[String]) -> String {
    let mut n = 2usize;
    loop {
        let candidate = format!("gpui-{n}");
        // On a folding file system a taken `GPUI-2`
        // folder is `gpui-2`, so minting it would pair
        // inside that store; on Linux the two folders
        // are distinct and the mint may name its own.
        if !taken.iter().any(|id| same_gpui_slot(id, &candidate)) {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

/// Parses the shared accounts registry (`id<TAB>label`
/// lines, labels only) down to this binary's slots,
/// first occurrence wins, the egui registry contract.
#[must_use]
pub fn parse_gpui_registry(text: &str) -> Vec<AccountSlotInfo> {
    let mut slots: Vec<AccountSlotInfo> = Vec::new();
    for line in text.lines() {
        let Some((id, label)) = line.split_once('\t') else { continue };
        let id = id.trim();
        if !is_gpui_slot(id) || slots.iter().any(|slot| same_gpui_slot(&slot.id, id)) {
            continue;
        }
        slots.push(AccountSlotInfo { id: id.to_owned(), label: label.trim().to_owned() });
    }
    slots
}

/// The registry text with `slot`'s label recorded,
/// every other line (the egui binary's slots included)
/// preserved verbatim: this binary updates its own
/// roster entry and never rewrites the other's.
#[must_use]
pub fn record_registry_label(text: &str, slot: &str, label: &str) -> String {
    let label = label.replace(['\t', '\n', '\r'], " ");
    let mut out = String::new();
    let mut recorded = false;
    for line in text.lines() {
        if line.split_once('\t').is_some_and(|(id, _)| same_gpui_slot(id.trim(), slot)) {
            if !recorded {
                out.push_str(&format!("{slot}\t{label}\n"));
                recorded = true;
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !recorded {
        out.push_str(&format!("{slot}\t{label}\n"));
    }
    out
}

/// Every slot id of this binary already taken under
/// `data_dir`: registry lines plus every `gpui-<n>`
/// directory on disk, session store or not. Minting an
/// added account over a directory that holds only an
/// archive or settings would let the new account
/// inherit the previous one's files, so taken means
/// the directory stands, not that it can switch.
#[must_use]
pub fn taken_gpui_slots(data_dir: &std::path::Path) -> Vec<String> {
    let mut taken: Vec<String> = std::fs::read_to_string(data_dir.join("accounts-registry.txt"))
        .map(|text| parse_gpui_registry(&text).into_iter().map(|slot| slot.id).collect())
        .unwrap_or_default();
    if let Ok(entries) = std::fs::read_dir(data_dir.join("accounts")) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if is_gpui_slot(name) && !taken.iter().any(|id| same_gpui_slot(id, name)) {
                    taken.push(name.to_owned());
                }
            }
        }
    }
    taken
}

/// Every slot of this binary stored under `data_dir`:
/// the registry's labels merged with the slot
/// directories actually holding a session store, plus
/// `current` even before its store lands, so the
/// switcher always names the running account. Sorted
/// with the first slot first, the egui roster order.
#[must_use]
pub fn discover_gpui_slots(
    data_dir: &std::path::Path,
    current: Option<&str>,
) -> Vec<AccountSlotInfo> {
    let mut slots = std::fs::read_to_string(data_dir.join("accounts-registry.txt"))
        .map(|text| parse_gpui_registry(&text))
        .unwrap_or_default();
    let mut on_disk: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(data_dir.join("accounts")) {
        for entry in entries.flatten() {
            if entry.path().join("session.db").is_file() {
                if let Some(name) = entry.file_name().to_str() {
                    if is_gpui_slot(name) {
                        on_disk.push(name.to_owned());
                    }
                }
            }
        }
    }
    if let Some(current) = current {
        if is_gpui_slot(current) && !on_disk.iter().any(|id| same_gpui_slot(id, current)) {
            on_disk.push(current.to_owned());
        }
    }
    // One row per store: a disk folder and a registry
    // line that name the same slot on this platform
    // merge, and the folder's own casing stands as the
    // id, so a switch respawns into the store that
    // actually stands instead of minting a case twin
    // beside it. On Linux a `GPUI-2` folder and a
    // `gpui-2` line are two stores and keep two rows.
    for id in &on_disk {
        match slots.iter_mut().find(|slot| same_gpui_slot(&slot.id, id)) {
            Some(slot) => slot.id.clone_from(id),
            None => slots.push(AccountSlotInfo { id: id.clone(), label: String::new() }),
        }
    }
    slots.retain(|slot| {
        current.is_some_and(|current| same_gpui_slot(&slot.id, current))
            || on_disk.iter().any(|id| same_gpui_slot(id, &slot.id))
    });
    slots.sort_by(|a, b| {
        (!same_gpui_slot(&a.id, "gpui"))
            .cmp(&!same_gpui_slot(&b.id, "gpui"))
            .then_with(|| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()))
            // Case twins on a case-sensitive file system
            // tie on the folded key; the exact spelling
            // breaks the tie so the roster order never
            // follows directory read order.
            .then_with(|| a.id.cmp(&b.id))
    });
    slots
}

/// The registry text with `slot`'s label line removed,
/// every other line preserved verbatim: a start fresh
/// retires the slot's recorded label with its stranded
/// stores, so the switcher never names the fresh slot
/// with the old account's label.
#[must_use]
pub fn clear_registry_label(text: &str, slot: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        if line.split_once('\t').is_some_and(|(id, _)| same_gpui_slot(id.trim(), slot)) {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Whether a database outside `slot` stands under
/// `data_dir`: the egui first slot's top-level archive,
/// or any other slot's session store or archive (the
/// egui slots and this binary's other slots alike; an
/// added slot keeps its archive beside its session
/// store, the egui `archive_path_for`, so an
/// archive-only slot still stands on the key). Every
/// database in the shared directory encrypts under the
/// one `db.key`, so its presence decides whether a
/// start fresh may set the key aside with this slot's
/// stores.
#[must_use]
pub fn other_database_stands(data_dir: &std::path::Path, slot: &str) -> bool {
    fn present(path: &std::path::Path) -> bool {
        std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
    }
    if present(&data_dir.join("archive.db")) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(data_dir.join("accounts")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_name().to_str().is_none_or(|name| !same_gpui_slot(name, slot))
            && (present(&entry.path().join("session.db"))
                || present(&entry.path().join("archive.db")))
    })
}

/// The files a start fresh sets aside for `slot`: its
/// session store and archive with their SQLite
/// sidecars, plus the shared `db.key` only when no
/// database outside the slot stands under it. Moving
/// the key while another slot's store remains would
/// strand that account behind a key it no longer has,
/// so the key stays and the fresh slot links under it;
/// with nothing else standing, the key moves with the
/// stores it stranded, the egui rule scoped to this
/// binary's namespace.
#[must_use]
pub fn stranded_gpui_files(data_dir: &std::path::Path, slot: &str) -> Vec<std::path::PathBuf> {
    let slot_dir = data_dir.join("accounts").join(slot);
    let mut files = Vec::new();
    for name in [
        "session.db",
        "session.db-wal",
        "session.db-shm",
        "session.db-journal",
        "archive.db",
        "archive.db-wal",
        "archive.db-shm",
        "archive.db-journal",
    ] {
        files.push(slot_dir.join(name));
    }
    if !other_database_stands(data_dir, slot) {
        files.push(data_dir.join("db.key"));
    }
    files.retain(|path| path.exists());
    files
}

/// Sets `slot`'s stranded databases aside into a fresh
/// `stranded-<unix seconds>` folder inside the slot,
/// moved never deleted, and clears the slot's registry
/// label. Returns the backup folder.
///
/// # Errors
/// The first I/O failure (creating the folder, moving a
/// file, rewriting the registry). The caller aborts the
/// start on it, the egui rule: spawning over a
/// half-moved slot would pair against the stranded
/// store it meant to set aside.
pub fn move_stranded_gpui_slot(
    data_dir: &std::path::Path,
    slot: &str,
) -> std::io::Result<std::path::PathBuf> {
    let slot_dir = data_dir.join("accounts").join(slot);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut backup = slot_dir.join(format!("stranded-{stamp}"));
    let mut n = 1usize;
    while backup.exists() {
        n = n.saturating_add(1);
        backup = slot_dir.join(format!("stranded-{stamp}-{n}"));
    }
    std::fs::create_dir_all(&backup)?;
    for file in stranded_gpui_files(data_dir, slot) {
        let Some(name) = file.file_name() else { continue };
        std::fs::rename(&file, backup.join(name))?;
    }
    let registry = data_dir.join("accounts-registry.txt");
    if let Ok(text) = std::fs::read_to_string(&registry) {
        std::fs::write(&registry, clear_registry_label(&text, slot))?;
    }
    Ok(backup)
}

/// Decides a live start's database key from the key
/// load, the egui `key_decision`: a real start fails
/// closed on a load error, because a substitute key
/// would open or create the session store under a
/// publicly known key and strand the linked account.
/// The fake session is the one exception: it never
/// opens a database, so the placeholder key encrypts
/// nothing.
///
/// # Errors
/// The user-facing abort reason for a real start whose
/// key could not be read.
pub fn live_key_decision(
    key_result: Result<[u8; 32], String>,
    fake: bool,
) -> Result<[u8; 32], String> {
    match key_result {
        Ok(key) => Ok(key),
        Err(_) if fake => Ok([0; 32]),
        Err(error) => Err(format!(
            "WhatNext could not unlock your saved chats, so it did not connect. \
             The unlock key stored on this device could not be read ({error}). \
             Nothing was changed. Make the key available again (the key file \
             in the app data folder, or unlock your keyring) and try connecting again."
        )),
    }
}

/// Decides whether a live launch may spawn a session at
/// all. Only a build carrying the real WhatsApp session
/// (the `whatsapp` feature) may: a build without it
/// refuses with an honest reason instead of standing a
/// fake session in for the account, because demo data
/// belongs behind the explicit `--demo` flag, never on
/// the default launch path.
///
/// # Errors
/// The user-facing abort reason for a build without the
/// real session.
pub fn live_launch_decision(whatsapp_feature: bool) -> Result<(), String> {
    if whatsapp_feature {
        Ok(())
    } else {
        Err("This build of WhatNext does not include a real WhatsApp session, \
             so it did not connect and no demo data stands in for your account. \
             Build with the whatsapp feature for a live session, or run with \
             --demo for the demo shell."
            .to_owned())
    }
}

/// One chat's older-history standing as the stream top
/// paints it, the egui history latch read whole.
/// `fetching` stands only while a page request is
/// outstanding with the phone, so the loading row never
/// paints without a fetch behind it; `boundary` stands
/// while the phone holds messages older than the loaded
/// window and the history is not exhausted, so the
/// native boundary pill paints. Exhaustion itself is
/// adapter state, not paint: it clears `boundary` and
/// refuses later requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OlderHistoryState {
    /// A page request is outstanding with the phone.
    pub fetching: bool,
    /// Older messages remain on the phone.
    pub boundary: bool,
}

/// How many carousel card pictures one shown-row ask
/// dispatches at most: one full painted carousel, so
/// a rebuild over a long carousel history queues a
/// bounded batch and the next ask takes the rest.
pub const CAROUSEL_CARD_FETCH_BUDGET: usize = 10;

/// The contract every GPUI surface is sliced against.
///
/// Reads return owned snapshots in render order (chat list pinned
/// first then most recent, messages oldest first, statuses unseen
/// first with muted authors last, calls most recent first), matching
/// the ordering [`DemoModel`] already defines. Mutations validate
/// first, mutate once, and queue the events that describe the change.
pub trait BackendPort {
    // -- chats -----------------------------------------------------------

    /// Chats passing `filter` and the search `query` (name or message
    /// body, case-insensitive), in chat-list order.
    fn chats(&self, filter: ChatFilter, query: &str) -> Vec<Chat>;

    /// Every roster row whole, archived, locked and
    /// phantom rows included: the snapshot assembly
    /// reads the roster itself, never a filtered list,
    /// so a row the list hides (a phantom, a locked
    /// chat, the just-filed self chat) still stands in
    /// the model its conversation opens from. The
    /// default unions the plain and archived lists,
    /// which is the whole roster only for a backend
    /// with no hidden rows; the shipped backends
    /// answer their roster directly.
    fn roster_chats(&self) -> Vec<Chat> {
        let mut chats = self.chats(ChatFilter::All, "");
        chats.extend(self.chats(ChatFilter::Archived, ""));
        chats
    }

    fn chat(&self, id: ChatId) -> BackendResult<Chat>;

    /// The chat this account already has at `jid`, for a
    /// `whatNext://chat/<jid>` deep link. Only a chat in
    /// the roster resolves; a link never creates one. The
    /// default resolves nothing (the demo model carries no
    /// JIDs), the live adapter answers from its roster.
    fn chat_id_for_jid(&self, _jid: &str) -> Option<ChatId> {
        None
    }

    /// The detached slot standing, when one does: a
    /// chat the conversation opens while the roster
    /// never renders it, the egui `detached_chat`. The
    /// live adapter files the offered Meta AI chat
    /// here on its first rail open; a backend with no
    /// offer stands none.
    fn detached_chat(&self) -> Option<Chat> {
        None
    }

    /// The Meta AI chat the rail entry opens and reads
    /// selected against, the egui `meta_ai_chat_id`:
    /// the bot the directory offered this account, or
    /// a bot chat already standing in the roster. The
    /// default answers the roster half alone, which
    /// is the whole answer for a backend no directory
    /// ever offers a bot to; the live adapter answers
    /// the offer first.
    fn meta_ai_chat_id(&self) -> Option<ChatId> {
        self.roster_chats().iter().find(|chat| chat.meta_ai).map(|chat| chat.id)
    }

    /// Opens the Meta AI chat from the rail entry and
    /// answers its id, the egui `open_meta_ai_chat`:
    /// a roster bot opens in place, an offered chat
    /// never opened takes the detached slot until its
    /// first messages land it in the roster, and no
    /// offer beside no roster bot answers `None` so
    /// the click is an honest no-op. The default is
    /// the roster answer whole.
    fn open_meta_ai_chat(&mut self) -> Option<ChatId> {
        self.meta_ai_chat_id()
    }

    /// Rail badge count: unread outside the archive, muted excluded.
    fn unread_badge_count(&self) -> u32;

    fn archived_count(&self) -> usize;

    fn mark_read(&mut self, id: ChatId) -> BackendResult<()>;
    fn mark_unread(&mut self, id: ChatId) -> BackendResult<()>;

    /// Archiving is a flag, not a deletion; archived chats stay
    /// readable and searchable.
    fn set_archived(&mut self, id: ChatId, archived: bool) -> BackendResult<()>;
    fn set_muted(&mut self, id: ChatId, muted: bool) -> BackendResult<()>;
    /// Mutes a chat for one of the row menu's durations
    /// (8 hours, 1 week, always). The live adapter sends
    /// the wire `MuteUntil` end (or the indefinite `Mute`)
    /// first, flips [`Chat::muted`] optimistically under
    /// the same pending snapshot `set_muted` rides, and
    /// rolls back on a mute `ChatActionFailed`. The demo
    /// backend flips locally. The default refuses.
    fn mute_chat_for(
        &mut self,
        _id: ChatId,
        _choice: crate::rowmenu::MuteChoice,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("mute chat for a duration"))
    }
    fn set_pinned(&mut self, id: ChatId, pinned: bool) -> BackendResult<()>;
    fn set_favorite(&mut self, id: ChatId, favorite: bool) -> BackendResult<()>;
    /// Moves a chat into or out of the locked-chats
    /// folder. The folder gate (the local lock code)
    /// is the shell's; this only carries the flag,
    /// synced like archive and pin on the wire.
    fn set_locked(&mut self, id: ChatId, locked: bool) -> BackendResult<()>;

    /// Blocks or unblocks a contact or channel chat. The
    /// live adapter sends the wire `BlockContact` first
    /// (the command is JID-generic, so a newsletter
    /// address blocks the same way, the egui channel-dock
    /// rule), flips [`Chat::blocked`] optimistically, and
    /// rolls back on `BlockFailed` with an
    /// [`BackendEvent::ActionFailed`] notice; the connect
    /// `Blocklist` seed replaces the set wholesale. The
    /// demo backend flips locally. Setting the standing
    /// value is a no-op. The default refuses.
    fn set_blocked(&mut self, _id: ChatId, _blocked: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("block contact"))
    }

    /// The blocked contacts, direct addresses only,
    /// from the blocked set itself rather than the
    /// roster: a contact blocked from the phone with no
    /// chat row here still lists and unblocks. The demo
    /// backend lists its blocked direct chats. The
    /// default is empty.
    fn blocked_contacts(&self) -> Vec<BlockedContact> {
        Vec::new()
    }

    /// Removes one direct chat's person from the saved
    /// contacts, the contact dock's danger row behind
    /// its confirm. The live adapter names the phone
    /// form the save was keyed by and dispatches the
    /// wire `RemoveContact`; only its matching
    /// `ContactRemoved` answer drops the saved entry,
    /// a failure speaking through
    /// [`BackendEvent::ActionFailed`] and dropping
    /// nothing, the egui pending rule. A chat with no
    /// known number form refuses before dispatch. The
    /// demo backend drops the standing locally. The
    /// default refuses.
    fn remove_contact(&mut self, _id: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("remove contact"))
    }

    /// Saves one contact under a name, the new-contact
    /// form's Save: the live adapter dispatches the wire
    /// `SaveContact` (the contact app-state mutation the
    /// official clients write, `save_on_primary` also
    /// landing it in the phone's address book) and only
    /// its matching answer settles the form, through
    /// [`BackendEvent::ContactSaved`] or
    /// [`BackendEvent::ContactSaveFailed`], the removal's
    /// pending rule. The demo backend keeps the save in
    /// its local saved set and answers at once; it
    /// invents no chat and no lookup answer behind it.
    /// The default refuses.
    fn save_contact(
        &mut self,
        _phone: &str,
        _full_name: &str,
        _first_name: &str,
        _save_on_primary: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("save contact"))
    }

    /// Sets a chat's disappearing-messages timer in
    /// seconds (0 off). The live adapter sends the wire
    /// `SetDisappearingTimer` first, applies optimistically,
    /// and rolls back on `DisappearingTimerFailed`; a
    /// remote `DisappearingChanged` adopts the same field.
    /// The demo backend applies locally. The default
    /// refuses.
    fn set_disappearing_timer(&mut self, _id: ChatId, _secs: u32) -> BackendResult<()> {
        Err(BackendError::Unsupported("disappearing timer"))
    }

    /// States or pauses the composing chat state for one
    /// chat, the wire `SetTyping` lifecycle: the shell
    /// sends only on an actual change (composing while
    /// the draft is non-empty, paused on send, clear and
    /// chat switch), the egui discipline, so no
    /// per-keystroke spam leaves. Fire-and-forget. The
    /// demo backend accepts and states nothing. The
    /// default refuses.
    fn set_typing(&mut self, _chat_id: ChatId, _typing: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("typing state"))
    }

    /// Publishes this account's own presence. The shell
    /// owns every transition (foreground and the fetched
    /// `online` privacy value, the egui rule) and calls
    /// only on a change; the live adapter dedupes against
    /// what it last announced and forgets the marker when
    /// the link drops. The demo backend accepts. The
    /// default refuses.
    fn set_own_presence(&mut self, _available: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("own presence"))
    }

    /// Moves the single presence subscription to the
    /// open direct chat (`None` unsubscribes): the wire
    /// `SetPresenceSubscription` watch, armed only once
    /// the command left, a group or channel never
    /// watched, the egui rule. The demo backend accepts.
    /// The default refuses.
    fn set_presence_watch(&mut self, _chat_id: Option<ChatId>) -> BackendResult<()> {
        Err(BackendError::Unsupported("presence subscription"))
    }

    /// The account's synced sticker-favorite filehashes,
    /// adopted from `StickerFavoriteChanged` and seeded
    /// from the persisted slot document, the egui synced
    /// set. No write stands behind it in either shell:
    /// the contract carries no favorite-sticker command,
    /// so this set is read-only here. The default is
    /// empty.
    fn synced_sticker_favorites(&self) -> Vec<String> {
        Vec::new()
    }

    /// The picker's synced sticker tiles as they stand:
    /// favorites and recents resolved against the
    /// archived references, landed bytes aboard, failed
    /// fetches left out. A pure read of the standing
    /// resolution; [`BackendPort::request_synced_stickers`]
    /// refreshes it and asks for the missing bytes. The
    /// demo backend syncs no stickers, so the default
    /// is empty.
    fn synced_stickers(&self) -> SyncedStickers {
        SyncedStickers::default()
    }

    /// Resolves the synced sticker tiles and asks for
    /// the bytes they still miss, the egui synced
    /// sections' fetch plan: `refresh` re-reads the
    /// by-hash reference scan (the picker opening rule,
    /// once per opening, never per frame), and the
    /// by-reference fetches (`FetchStickerByRef`) plan
    /// under a small in-flight budget the settle of
    /// each fetch refills through a later call with
    /// `refresh` false. A landed, in-flight or failed
    /// tile is never re-asked this session. The demo
    /// backend has no synced stickers, so the default
    /// is a no-op.
    fn request_synced_stickers(&mut self, _refresh: bool) -> BackendResult<()> {
        Ok(())
    }

    /// This device's local sticker-pack favorites, by
    /// the picker's stable path-hash id. Device-local by
    /// construction and persisted in the slot document;
    /// never presented as synced. The default is empty.
    fn local_sticker_favorites(&self) -> Vec<u64> {
        Vec::new()
    }

    /// Favorites or unfavorites one local pack sticker.
    /// The live adapter persists the set in the slot
    /// document; the demo backend holds it in memory.
    /// The default refuses.
    fn set_local_sticker_favorite(&mut self, _id: u64, _favorite: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("sticker favorites"))
    }

    /// Clears a chat's messages. The live adapter sends
    /// the wire `ClearChat` and deletes nothing locally
    /// until `ChatCleared` confirms it, the egui rule: a
    /// clear whose local half ran first could destroy the
    /// only copy of messages the server still holds. A
    /// wire failure answers [`BackendEvent::ActionFailed`]
    /// with every message in place. The demo backend
    /// applies at once and emits [`BackendEvent::ChatCleared`].
    /// The default refuses.
    fn clear_chat(&mut self, _id: ChatId, _keep_starred: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("clear chat"))
    }

    /// Deletes a chat whole, under the same
    /// confirm-before-apply rule as [`BackendPort::clear_chat`]
    /// (wire `DeleteChat`, confirmed by `ChatDeleted`).
    fn delete_chat(&mut self, _id: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("delete chat"))
    }

    /// Leaves a group. The live adapter sends the wire
    /// `LeaveGroup` and archives the row optimistically,
    /// the egui rule; a `LeaveGroupFailed` restores the
    /// row's archived flag and answers
    /// [`BackendEvent::ActionFailed`]. The demo backend
    /// archives at once.
    fn leave_group(&mut self, _id: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("leave group"))
    }

    // -- messages ----------------------------------------------------------

    /// Messages of one chat, oldest first.
    fn messages(&self, chat_id: ChatId) -> BackendResult<Vec<Message>>;

    /// Every cached message of the roster chats, the
    /// snapshot assembly read: grouped by roster
    /// order, oldest first inside a chat, messages
    /// of a chat off the roster left out. The
    /// default asks chat by chat; a backend whose
    /// per-chat read scans its whole cache answers
    /// in one cache pass instead, or assembly pays
    /// roster-times-cache before the clone it
    /// feeds even starts.
    fn all_messages(&self, chats: &[Chat]) -> Vec<Message> {
        chats
            .iter()
            .flat_map(|chat| self.messages(chat.id).unwrap_or_default())
            .collect()
    }

    /// Pages one chat's whole archived history into the
    /// cache, the egui `page_chat_fully`: a jump target
    /// outside the loaded rows (a global search hit, an
    /// old starred row, a quote original) lands only
    /// once the archive stands behind the rows, and a
    /// target the archive does not hold either leaves
    /// the conversation extended and the jump a no-op.
    /// Returns whether any row was filed, so the caller
    /// rebuilds its snapshot only when the rows moved.
    /// The demo holds its whole history already and
    /// files nothing.
    fn page_chat_fully(&mut self, _chat_id: ChatId) -> bool {
        false
    }

    /// The receipt history behind one message's Message
    /// info panel, oldest first: the live adapter files
    /// every wire receipt into its bounded log (the egui
    /// `receipt_log`) and resolves actor addresses to
    /// display labels here; the demo backend answers its
    /// labelled fixture. The default is empty, and an
    /// empty history is honest: the panel then states
    /// the message's delivery rung and the live-only
    /// note, never invented people or times.
    fn message_receipts(&self, _id: MessageId) -> Vec<MessageReceipt> {
        Vec::new()
    }

    /// Sends a text message, quoting `reply_to` when it
    /// stands: the quote resolves at send time against
    /// the open chat, so a target deleted since the reply
    /// was armed quotes its placeholder and a view-once
    /// target quotes its kind label alone. A reply target
    /// outside the chat refuses the send whole rather
    /// than sending unquoted behind the reply bar's back.
    /// `mentions` names the wire addresses the body's
    /// picked `@<user>` spans mention, the egui send set;
    /// empty mentions nobody. Sending unarchives the chat
    /// and clears its unread count, matching native
    /// behaviour.
    fn send_message(
        &mut self,
        chat_id: ChatId,
        body: &str,
        reply_to: Option<MessageId>,
        mentions: &[String],
    ) -> BackendResult<MessageId>;

    /// Sends a text comment on one post of a community
    /// announcement group, the wire `SendComment`: a
    /// channel comment threaded under `parent`, never
    /// an ordinary message in the chat and never a
    /// quote of the post. The chat must be a community
    /// announcement group and `parent` a post standing
    /// in that same chat; anything else refuses whole,
    /// with no fallback to a plain send, the egui
    /// armed-target gate. The returned id names the
    /// local echo, the `send_message` rule: the wire
    /// comment send accepts no caller-minted protocol
    /// id, so live files its `Sending` echo under a
    /// minted id, hands that id over as the command's
    /// `send_id` for the failure answer alone, and
    /// binds the echo to the library-assigned id when
    /// the confirmation names it as its `echo_id`, the
    /// egui comment echo discipline. The demo files
    /// the echo settled at once, parented on
    /// [`Message::comment_parent`]. The default refuses.
    fn send_comment(
        &mut self,
        _chat_id: ChatId,
        _parent: MessageId,
        _body: &str,
    ) -> BackendResult<MessageId> {
        Err(BackendError::Unsupported("send comment"))
    }

    /// Re-dispatches the send behind one failed own
    /// echo, the egui `resend_failed_message`: the
    /// retry goes out under the echo's own protocol
    /// id, so a failure that landed after the write
    /// dedupes at the recipient instead of doubling,
    /// and the echo flips back to Sending only once
    /// the dispatch left, so a refused resend keeps
    /// the failure standing and retryable. Only the
    /// kinds whose payload the echo honestly retains
    /// resend (text with its mentions, location,
    /// contact); media keeps no bytes to re-dispatch
    /// and refuses. The default refuses.
    fn resend_failed_message(&mut self, _id: MessageId) -> BackendResult<()> {
        Err(BackendError::Unsupported("resend failed message"))
    }

    /// Deletes a message for me only: it leaves this
    /// account's chats on every device. The live adapter
    /// dispatches the wire `DeleteMessageForMe` first and
    /// removes the local copy once the command left; a
    /// `DeleteForMeFailed` restores the removed message
    /// whole and answers [`BackendEvent::ActionFailed`].
    fn delete_message(&mut self, id: MessageId) -> BackendResult<()>;

    /// Deletes a message for everyone (revoke): my own
    /// message, a group member's under my admin role, or
    /// a channel's own post through the channel contract.
    /// Optimistic tombstone; a `RevokeMessageFailed`
    /// restores the message whole. The default refuses.
    fn delete_message_for_everyone(&mut self, _id: MessageId) -> BackendResult<()> {
        Err(BackendError::Unsupported("delete for everyone"))
    }

    /// Pins or unpins a message in its chat for the
    /// picked duration (unpinning ignores it). Optimistic
    /// with `PinFailed` rollback, the star rule. Setting
    /// the standing value is a no-op. The default refuses.
    fn set_message_pinned(
        &mut self,
        _id: MessageId,
        _pinned: bool,
        _duration: PinDuration,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("pin message"))
    }

    /// Reports one received message as spam, the wire
    /// `ReportSpam` naming it by its archived timestamp.
    /// Settled by [`BackendEvent::ChatReported`] or
    /// [`BackendEvent::ActionFailed`]. The default refuses:
    /// reporting needs a live session, the egui rule.
    fn report_message(&mut self, _id: MessageId) -> BackendResult<()> {
        Err(BackendError::Unsupported("report message"))
    }

    /// Sends a poll to a chat. The live adapter sends the
    /// wire `CreatePoll` exactly as the egui builder does
    /// (trimmed question, blank options dropped, no
    /// correct answer outside a quiz) and the poll lands
    /// from its upsert; the demo backend files the
    /// poll standing on the message, votable at once. A draft under two filled options
    /// refuses with the form's wording. The default
    /// refuses.
    fn send_poll(
        &mut self,
        _chat_id: ChatId,
        _question: &str,
        _options: &[String],
        _multiple: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("send poll"))
    }

    /// Creates an event in a chat, the poll's counterpart:
    /// wire `CreateEvent` live (no scheduled call, the
    /// draft carries no such switch), the event standing filed
    /// on the message in demo, answerable at once. The default refuses.
    fn create_event(&mut self, _chat_id: ChatId, _fields: &EventDraftFields) -> BackendResult<()> {
        Err(BackendError::Unsupported("create event"))
    }

    /// Casts or changes my vote on a poll message: the
    /// core `apply_vote` rule decides the new selection
    /// (single-choice moves or retracts, multiple
    /// toggles). Live dispatches the wire `VotePoll`
    /// first and applies optimistically; a
    /// `PollVoteFailed` rolls my ballot back whole and
    /// answers [`BackendEvent::ActionFailed`], the
    /// `PollVote` echo settles it, and other voters'
    /// ballots land through the same event. A channel
    /// poll votes through
    /// [`BackendPort::vote_channel_poll`] instead, the
    /// egui rule. The default refuses.
    fn vote_poll(&mut self, _id: MessageId, _option: usize) -> BackendResult<()> {
        Err(BackendError::Unsupported("vote poll"))
    }

    /// Answers a received buttons, list or carousel
    /// message with the choice at flat index `choice`
    /// (buttons in wire order, list rows in section
    /// order, carousel labels card by card). Live
    /// dispatches the wire `SendInteractiveResponse`
    /// naming the choice's wire id, the message's
    /// flavor and the button's wire index, and files
    /// the minted `Sending` echo as text carrying the
    /// label and quoting the original, the egui
    /// answer whole; `MessageSent` settles it and
    /// `MessageSendFailed` marks it Failed, its retry
    /// re-dispatching the answer from the retained
    /// record. A choice carrying no wire id (a
    /// carousel label, an id-less button or row)
    /// falls back to a plain text send of the label
    /// quoting the original, never an invented id.
    /// An action button (link, call, copy) is the
    /// shell's to perform and refuses here. The
    /// demo files the same echo at once. Returns the
    /// echo's id. The default refuses.
    fn answer_interactive(
        &mut self,
        _id: MessageId,
        _choice: usize,
    ) -> BackendResult<MessageId> {
        Err(BackendError::Unsupported("answer interactive"))
    }

    /// Answers an event, or updates my extra-guest
    /// count with a Going answer (the wire carries the
    /// count with the response; there is no separate
    /// guest update). Live dispatches `RespondEvent`
    /// first; an `EventRespondFailed` restores my
    /// previous answer and guest count whole. The
    /// default refuses.
    fn respond_event(
        &mut self,
        _id: MessageId,
        _response: EventRsvp,
        _guests: i32,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("respond event"))
    }

    /// Edits one of my own events whole, or cancels it
    /// with `canceled` set, the egui menu pair. Live
    /// dispatches `EditEvent` first; an
    /// `EventEditFailed` restores the previous fields
    /// whole, and a peer's or another device's edit
    /// lands through `EventEdited`. My answer, guest
    /// count and the tallies survive every edit. The
    /// default refuses.
    fn edit_event(
        &mut self,
        _id: MessageId,
        _fields: &EventDraftFields,
        _canceled: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("edit event"))
    }

    /// Sends one media message. The live adapter sends
    /// the wire `SendMedia` exactly as the egui staged
    /// and sticker sends build it (minted id, the chat's
    /// disappearing timer, a GIF as looping video) and
    /// files the `Sending` echo under that id; the demo
    /// backend files the kind the model carries (photo,
    /// video, GIF and sticker as image, document and
    /// audio file as their own kinds) with the caption
    /// or file name as its body. An empty payload
    /// refuses. The default refuses.
    fn send_media(&mut self, _chat_id: ChatId, _media: &OutgoingMedia) -> BackendResult<MessageId> {
        Err(BackendError::Unsupported("send media"))
    }

    /// Sends a location pin. Coordinates outside the
    /// valid ranges refuse with the egui picker's
    /// wording. Live rides the wire `SendLocation` with
    /// a minted id and echo; demo files a location
    /// message named for the place. The default refuses.
    fn send_location(
        &mut self,
        _chat_id: ChatId,
        _name: &str,
        _latitude: f64,
        _longitude: f64,
    ) -> BackendResult<MessageId> {
        Err(BackendError::Unsupported("send location"))
    }

    /// The contacts the contact picker offers, in the
    /// native alphabetical order. Only a direct chat
    /// whose address is a phone number belongs here,
    /// and never one whose roster title is still an
    /// unresolved identifier; the demo roster carries
    /// no numbers and invents none, so its list is
    /// empty, the egui demo rule.
    fn contacts(&self) -> Vec<ContactCard> {
        Vec::new()
    }

    /// Sends one contact card. Live rides the wire
    /// `SendContact` with a minted id and echo; demo
    /// files the name as the message, the model carrying
    /// no contact kind yet. An empty name or a phone
    /// with no digits refuses. The default refuses.
    fn send_contact(
        &mut self,
        _chat_id: ChatId,
        _name: &str,
        _phone: &str,
    ) -> BackendResult<MessageId> {
        Err(BackendError::Unsupported("send contact"))
    }

    /// Forwards one message to another chat. The live
    /// adapter dispatches the wire `ForwardMessage` and
    /// files no optimistic copy, the egui rule: the
    /// forwarded message appears from its own upsert,
    /// and a synthetic copy would show it twice. The
    /// demo backend files the copy at once. View-once
    /// media refuses in both, in the egui wording. The
    /// default refuses.
    fn forward_message(&mut self, _id: MessageId, _to: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("forward message"))
    }

    /// Downloads one media message to the downloads
    /// folder. The live adapter sends the wire
    /// `DownloadMedia`; the answer lands as
    /// [`BackendEvent::MediaSaved`] or
    /// [`BackendEvent::MediaDownloadFailed`], named by
    /// message either way. View-once media
    /// refuses before any dispatch. The demo backend
    /// holds no media files and refuses in the egui
    /// session wording. The default refuses.
    fn download_media(&mut self, _id: MessageId) -> BackendResult<()> {
        Err(BackendError::Unsupported("download media"))
    }

    /// Edits one of my own text messages. The live
    /// adapter dispatches the wire `EditMessage` first
    /// (a channel post edits through
    /// `EditChannelUpdate`, the egui two-contract rule)
    /// and applies the new body optimistically with the
    /// edited mark; an `EditMessageFailed` restores the
    /// previous body and mark and answers
    /// [`BackendEvent::ActionFailed`]. The demo backend
    /// applies at once. An empty replacement refuses.
    /// The default refuses.
    fn edit_message(&mut self, _id: MessageId, _new_body: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("message editing"))
    }

    /// States or pauses the recording chat state for
    /// one chat while a voice note is being recorded,
    /// the wire `SetRecording` lifecycle: recording on
    /// start and resume, paused on pause, send and
    /// cancel. Fire-and-forget, like typing. The demo
    /// backend accepts and states nothing. The default
    /// refuses.
    fn set_recording(&mut self, _chat_id: ChatId, _recording: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("voice messages"))
    }

    /// Records an incoming voice note as played here
    /// and dispatches the played receipt, the wire
    /// `MarkAsPlayed` (a group note names its author).
    /// Playback actually starting is the one dispatch
    /// point; own notes earn no receipt and only the
    /// local record stands. The demo backend takes the
    /// local record. The default refuses.
    fn mark_voice_played(&mut self, _id: MessageId) -> BackendResult<()> {
        Err(BackendError::Unsupported("voice messages"))
    }

    /// Fetches a voice note's bytes for playback, the
    /// wire `FetchVoice` with the archived reference
    /// the adapter kept beside the message. The answer
    /// lands as [`BackendEvent::VoiceBytes`] or
    /// [`BackendEvent::VoiceFetchFailed`]; view-once
    /// notes refuse before any dispatch. The demo
    /// backend holds no note bytes and refuses in the
    /// egui test-mode wording. The default refuses.
    fn fetch_voice(&mut self, _id: MessageId) -> BackendResult<()> {
        Err(BackendError::Unsupported("voice messages"))
    }

    /// Auto-download prefetch of one voice note: the
    /// adapter asks once per note (idle only), a
    /// failed prefetch never retries on its own and
    /// never toasts, and a landed note never
    /// prefetches again. `Ok(true)` only when a fetch
    /// actually dispatched; `Ok(false)` is the no-op
    /// (already loading, failed, landed, view-once, or
    /// not a voice note), so the caller never marks a
    /// note fetching over a fetch that never left and
    /// the user's tap stays live. The default has
    /// nothing to prefetch.
    fn prefetch_voice(&mut self, _id: MessageId) -> BackendResult<bool> {
        Ok(false)
    }

    /// The live name directory for spell checking:
    /// every name the adapter learned this session
    /// (sender push names, group and community
    /// members, saved contacts, certified names, the
    /// own profile), beside the chat titles the shell
    /// adds, a superset of the egui session names.
    /// The default knows none.
    fn spell_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// Fetches a video message's moving picture for
    /// playback, the wire `FetchVideo` with the archived
    /// reference the adapter kept beside the message.
    /// The answer lands on the message model as its
    /// `video_source`, announced by
    /// [`BackendEvent::VideoReady`] or
    /// [`BackendEvent::VideoFetchFailed`]. View-once
    /// video refuses before any dispatch: WhatsApp does
    /// not serve it to linked devices, so no byte of it
    /// may move here. The demo backend holds no video
    /// bytes behind its fixtures and refuses in the
    /// egui test-mode wording; a video sent in the demo
    /// session already carries its local source. The
    /// default refuses.
    fn fetch_video(&mut self, _id: MessageId) -> BackendResult<()> {
        Err(BackendError::Unsupported("video messages"))
    }

    /// The standing composer draft of one chat, empty
    /// when none stands. Drafts are port state, parked
    /// per chat the way the egui composer parks them:
    /// switching chats never loses typed text, and the
    /// chat list previews a standing draft in place of
    /// the last-message snippet. The default refuses;
    /// both shipped backends implement the vocabulary.
    fn draft(&self, _chat_id: ChatId) -> BackendResult<String> {
        Err(BackendError::Unsupported("drafts"))
    }

    /// Every standing draft, keyed by chat, for snapshot
    /// assembly. Empty drafts are never stored.
    fn drafts(&self) -> BTreeMap<ChatId, String> {
        BTreeMap::new()
    }

    /// Parks a composer draft for a chat; an empty draft
    /// clears it. Setting the standing value is a no-op.
    /// Sending a message to the chat clears its draft.
    fn set_draft(&mut self, _chat_id: ChatId, _draft: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("drafts"))
    }

    /// Stars or unstars a message. The live adapter sends
    /// the wire `StarMessage` command exactly as the egui
    /// app builds it (the group author named, my own and
    /// direct-chat targets unnamed) and applies the write
    /// optimistically; a wire `StarFailed` rolls it back
    /// to the last confirmed value. Setting the standing
    /// value is a no-op. The default refuses, so a port
    /// without the vocabulary never pretends the write
    /// landed; both shipped backends implement it.
    fn set_message_starred(&mut self, _id: MessageId, _starred: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("star write"))
    }

    /// Keeps or un-keeps a disappearing message. The
    /// live adapter sends the wire `KeepMessage`
    /// command exactly as the egui app builds it (the
    /// group author named, my own and direct-chat
    /// targets unnamed) and applies the write
    /// optimistically; a wire `KeepFailed` rolls it
    /// back to the last confirmed value and speaks
    /// through `ActionFailed`. A message carrying no
    /// expiry, or view-once media, refuses: there is
    /// nothing for a keep to exempt. Setting the
    /// standing value is a no-op. The default refuses;
    /// both shipped backends implement it.
    fn set_message_kept(&mut self, _id: MessageId, _kept: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("keep write"))
    }

    /// Sets or clears (`None`) my reaction on a message.
    /// The live adapter sends the wire `React` command
    /// exactly as the egui app builds it (empty emoji
    /// clears) and applies the write optimistically; a
    /// wire `ReactionFailed` rolls it back. Setting the
    /// standing value is a no-op. The default refuses;
    /// both shipped backends implement it.
    fn set_message_reaction(
        &mut self,
        _id: MessageId,
        _reaction: Option<&str>,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("reaction write"))
    }

    /// Global search across every chat, oldest first. A blank query
    /// matches nothing rather than everything.
    fn search_messages(&self, query: &str) -> Vec<SearchHit>;

    /// Why the last archive read (search, jump to date, or
    /// starred) failed, when it did. The port reads answer
    /// empty on failure, so this is the channel that keeps
    /// an archive error from painting as no results. A
    /// later successful read clears it.
    fn search_failure(&self) -> Option<String> {
        None
    }

    /// Whether search covers the whole archive rather than
    /// only this session's cached messages. False only for
    /// a live adapter with no archive attached (a build
    /// without the archive feature, or an archive that
    /// would not open); the shell says so beside the
    /// results instead of claiming full coverage.
    fn search_covers_archive(&self) -> bool {
        true
    }

    /// Starred messages across every chat, newest first:
    /// the archive's starred rows where an archive stands,
    /// else this session's starred cache. The default is
    /// empty: a port with no starred vocabulary paints the
    /// honest empty page.
    fn starred_messages(&self) -> Vec<SearchHit> {
        Vec::new()
    }

    /// Search narrowed to one epoch day (the calendar
    /// date filter), oldest first. With a query it is the
    /// global search's hits from that day; with a blank
    /// query it is the day's messages whole, the
    /// jump-to-date read. The store search carries no
    /// date parameter, so the day narrows the bounded
    /// hit page live; the demo model reads its day whole.
    /// The default filters [`BackendPort::search_messages`]
    /// and answers nothing for a blank query.
    fn search_messages_on(&self, query: &str, day: Option<i64>) -> Vec<SearchHit> {
        let hits = self.search_messages(query);
        match day {
            None => hits,
            Some(day) => hits
                .into_iter()
                .filter(|hit| hit.message.sent_at.div_euclid(24 * 60) == day)
                .collect(),
        }
    }

    /// The account's broadcast lists, most recently
    /// active first. Live reads the roster's broadcast
    /// chats (no recipient roster stands behind them);
    /// demo reads its labelled lists. The default is
    /// empty: a port with no list vocabulary paints the
    /// honest empty page.
    fn broadcast_lists(&self) -> Vec<BroadcastListInfo> {
        Vec::new()
    }

    /// Whether broadcast list writes can land at all.
    /// The linked-device contract carries no create,
    /// edit, delete or send for lists, so live stands
    /// false and the shell states that at the door
    /// instead of walking the recipient picker to a
    /// refusal at Save; the demo applies writes
    /// locally and stands true. The default is false:
    /// a port that cannot write must not offer the
    /// flow.
    fn broadcast_write_available(&self) -> bool {
        false
    }

    /// Creates a broadcast list from picked recipient
    /// identities, named for its recipients. The linked
    /// device contract carries no broadcast create, so
    /// the live adapter refuses in the linked-device
    /// wording and files nothing; the demo applies at
    /// once. The default refuses.
    fn create_broadcast_list(
        &mut self,
        _name: &str,
        _recipients: &[String],
    ) -> BackendResult<String> {
        Err(BackendError::Unsupported("broadcast lists on linked devices"))
    }

    /// Replaces one list's recipients (and its
    /// recipient-derived name). Same contract gap as
    /// [`BackendPort::create_broadcast_list`]; the demo
    /// applies at once. The default refuses.
    fn update_broadcast_list(
        &mut self,
        _id: &str,
        _name: &str,
        _recipients: &[String],
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("broadcast lists on linked devices"))
    }

    /// Deletes one broadcast list. Same contract gap;
    /// the demo applies at once. The default refuses.
    fn delete_broadcast_list(&mut self, _id: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("broadcast lists on linked devices"))
    }

    /// Sends one text to a broadcast list's chat. The
    /// backend refuses sends addressed to a broadcast
    /// list on a linked device, so the live adapter
    /// refuses before any dispatch rather than filing an
    /// echo the wire will reject; the demo files the
    /// message in the list's chat. The default refuses.
    fn send_broadcast_message(
        &mut self,
        _chat_id: ChatId,
        _body: &str,
    ) -> BackendResult<MessageId> {
        Err(BackendError::Unsupported("broadcast lists on linked devices"))
    }

    /// The standing privacy records, one per category
    /// the backend has observed. A category with no
    /// record has not been fetched yet; the surface
    /// paints its default and never a guessed audience
    /// as confirmed. The default is empty.
    fn privacy_records(&self) -> Vec<PrivacyRecord> {
        Vec::new()
    }

    /// Writes one category's plain audience value (wire
    /// spelling; never `contact_blacklist`, which names
    /// a list this call cannot carry). The live adapter
    /// sends the wire `SetPrivacy` first and mirrors
    /// only once the command left, the egui rule; the
    /// answering `PrivacyState` re-asserts the record.
    /// The demo applies at once. The default refuses.
    fn set_privacy_value(&mut self, _category: PrivacyCategory, _value: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("privacy audience"))
    }

    /// Writes one category's full exception list; the
    /// category becomes `contact_blacklist` with exactly
    /// this list. The live adapter sends the wire
    /// `SetPrivacyExceptions` first and mirrors only
    /// once the command left, so a rejected edit's
    /// read-back restores the confirmed list. Called
    /// only on a contact toggle: opening the picker
    /// sends nothing. The demo applies at once. The
    /// default refuses.
    fn set_privacy_exceptions(
        &mut self,
        _category: PrivacyCategory,
        _exceptions: &[String],
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("privacy exceptions"))
    }

    // -- status, channels, communities, calls ------------------------------

    /// Other people's status updates, the feed. Own
    /// updates are never in here.
    fn statuses(&self) -> Vec<StatusUpdate>;

    /// This account's own status updates, newest first,
    /// apart from the feed (the native My status row).
    /// The default is empty; both shipped backends carry
    /// the real list.
    fn own_statuses(&self) -> Vec<StatusUpdate> {
        Vec::new()
    }

    fn unseen_status_count(&self) -> usize;
    fn mark_status_seen(&mut self, id: StatusId) -> BackendResult<()>;

    /// Sets or clears (`None`) my reaction on a status
    /// update. The live adapter sends the wire `React`
    /// addressed to the status broadcast with the author
    /// as sender, exactly as the egui viewer builds it,
    /// applies optimistically, and rolls back on a
    /// broadcast `ReactionFailed`. The default refuses.
    fn set_status_reaction(&mut self, _id: StatusId, _reaction: Option<char>) -> BackendResult<()> {
        Err(BackendError::Unsupported("status reaction"))
    }

    /// Replies to one feed status: a text message to the
    /// author's direct chat quoting the status, whose
    /// home is the broadcast. The live adapter sends the
    /// wire `SendText` with a cross-chat quote
    /// (`remote_jid` the broadcast, the excerpt the
    /// status's words) and files the `Sending` echo in
    /// the author's chat under the minted id, exactly as
    /// the egui viewer builds it; an author with no
    /// roster chat yet gains that direct chat, the way
    /// the real client opens one. The demo backend lands
    /// the same echo locally. Answers the echo's id.
    /// The default refuses.
    fn reply_to_status(&mut self, _id: StatusId, _text: &str) -> BackendResult<MessageId> {
        Err(BackendError::Unsupported("status reply"))
    }

    /// The contacts the status audience picker offers,
    /// direct-chat partners first and saved contacts
    /// after, the egui picker's set. The default is
    /// empty: a port with no contact vocabulary paints
    /// the honest empty picker.
    fn status_contacts(&self) -> Vec<StatusContactInfo> {
        Vec::new()
    }

    /// The standing status-privacy record, or `None`
    /// while no audience has been observed yet, which is
    /// not an all-contacts answer: the surface paints
    /// unavailable, offers no write, and the fetch below
    /// asks.
    /// The demo record stands from the start.
    fn status_audience(&self) -> Option<StatusAudience> {
        None
    }

    /// Asks the account for its status privacy, once per
    /// session until an answer stands (the egui
    /// fetch-once rule; a state landing without the
    /// audience keys asks the same way). The answer
    /// lands as [`BackendEvent::StatusAudienceChanged`].
    /// The default is a no-op: the record already stands.
    fn fetch_status_privacy(&mut self) -> BackendResult<()> {
        Ok(())
    }

    /// Writes the status-privacy record. The live
    /// adapter sends the wire `SetStatusPrivacy` first
    /// and mirrors mode, list and any named cross-post
    /// flag only once the command has left, the egui
    /// dispatch-first rule; the backend's answer
    /// re-asserts the record it holds, so a rejected
    /// change reconciles the mirror. A `None` flag
    /// preserves the standing value. The default refuses.
    fn set_status_privacy(
        &mut self,
        _mode: StatusAudienceMode,
        _list: &[String],
        _share_facebook: Option<bool>,
        _share_instagram: Option<bool>,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("status privacy"))
    }

    /// Posts a text status. The live adapter computes
    /// the audience from the saved contacts and the
    /// privacy record and sends the wire
    /// `PostTextStatus`; the composer settles on
    /// [`BackendEvent::StatusPosted`] or
    /// [`BackendEvent::StatusPostFailed`], never on the
    /// dispatch. An empty text or an empty audience
    /// refuses before any dispatch, in the composer's
    /// own wording. The demo backend files the post at
    /// once and answers the same event. The default
    /// refuses.
    fn post_text_status(
        &mut self,
        _text: &str,
        _background_argb: u32,
        _font: u8,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("post status"))
    }

    /// Posts a photo or video status, the media half of
    /// [`BackendPort::post_text_status`]: wire
    /// `PostMediaStatus` live, settled by the same two
    /// events, the posted update carrying the local bytes
    /// until the post is redelivered with references.
    /// The default refuses.
    fn post_media_status(&mut self, _media: &OutgoingStatusMedia) -> BackendResult<()> {
        Err(BackendError::Unsupported("post status"))
    }

    /// Deletes one of my own status updates. The live
    /// adapter sends the wire `DeleteStatus` fanned out
    /// to the audience the post itself used (the current
    /// audience for a post from another device) and
    /// removes nothing until `StatusDeleted` confirms
    /// it; a refusal answers
    /// [`BackendEvent::StatusDeleteFailed`] with the
    /// update standing. The demo backend removes at
    /// once. The default refuses.
    fn delete_status(&mut self, _id: StatusId) -> BackendResult<()> {
        Err(BackendError::Unsupported("delete status"))
    }

    /// Mutes or unmutes one author's status updates by
    /// address. The live adapter sends the wire
    /// `SetStatusMute` first and flips the session
    /// mirror only once the command has left, the egui
    /// rule; the setting is account-level, so it follows
    /// the user across devices. The default refuses.
    fn set_status_author_muted(
        &mut self,
        _author_address: &str,
        _muted: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("status mute"))
    }

    /// Starts (or, with `retry`, re-asks) the media byte
    /// fetch for one status update: wire `FetchPhoto` /
    /// `FetchVideo` addressed to the broadcast, once per
    /// update, a failed fetch re-armed only by the retry
    /// gesture. The answer lands on the update itself
    /// with a [`BackendEvent::StatusChanged`]. The demo
    /// data carries its bytes already, so the default
    /// no-op is its whole answer.
    fn fetch_status_media(&mut self, _id: StatusId, _retry: bool) -> BackendResult<()> {
        Ok(())
    }

    /// Forwards one status update to another chat. The
    /// live adapter dispatches the wire `ForwardMessage`
    /// from the broadcast address, where the session's
    /// protocol cache holds every status received this
    /// session; a status that arrived by history sync is
    /// not in that cache, so the backend answers its own
    /// session-only refusal as an
    /// [`BackendEvent::ActionFailed`] notice, never a
    /// fabricated copy. No optimistic copy files here
    /// either: the forward lands from its own upsert, the
    /// message forward's rule. The demo backend files the
    /// copy at once. The default refuses.
    fn forward_status(&mut self, _id: StatusId, _to: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("forward status"))
    }

    /// Downloads one photo or video status update to the
    /// downloads folder: wire `DownloadMedia` addressed
    /// to the broadcast, answered by
    /// [`BackendEvent::StatusMediaSaved`] or a
    /// [`BackendEvent::StatusMediaDownloadFailed`] notice in the
    /// backend's words (a history-synced status the
    /// session cache never held fails there, since the
    /// download contract carries no photo or video
    /// re-download reference the way the display fetches
    /// do). A text or voice status refuses before any
    /// dispatch. The demo backend holds no media file to
    /// save and refuses in the session wording, like its
    /// message download. The default refuses.
    fn download_status_media(&mut self, _id: StatusId) -> BackendResult<()> {
        Err(BackendError::Unsupported("download status"))
    }

    fn channels(&self) -> Vec<Channel>;
    fn channel_unread_count(&self) -> u32;
    fn mark_channel_read(&mut self, id: ChannelId) -> BackendResult<()>;
    fn set_channel_muted(&mut self, id: ChannelId, muted: bool) -> BackendResult<()>;

    /// Follows or unfollows a channel. The live adapter
    /// sends the wire `FollowChannel` / `UnfollowChannel`,
    /// applies optimistically, and rolls back on the
    /// matching failure event with an
    /// [`BackendEvent::ActionFailed`] notice. The default
    /// refuses.
    fn set_channel_following(&mut self, _id: ChannelId, _following: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("channel follow"))
    }

    /// The channel's posts, oldest first. The live
    /// adapter reads the roster chat's cached updates
    /// (poll standing included, from the wire kind);
    /// the demo model carries its one standing post.
    /// The default is empty: a port with no post
    /// vocabulary paints the honest empty stream.
    /// Reacts to one channel post (an empty `emoji`
    /// removes my reaction), the one route every channel
    /// pick takes: the channels surface pills call it
    /// directly and the conversation menu reaches it
    /// through `set_message_reaction`, which the live
    /// adapter delegates here for newsletter chats, so
    /// settlement has a single authority keyed by
    /// (channel JID, server ID) and no second pending
    /// snapshot or shell-local map stands beside it. The
    /// live adapter sends the
    /// wire `ReactToChannelUpdate` keyed on the post's
    /// server id, applies the tally optimistically the
    /// egui way, and rolls back on
    /// `ChannelReactionFailed`; a post with no server id
    /// yet refuses honestly instead of settling locally.
    /// The demo backend applies to its standing post. The
    /// default refuses.
    fn set_channel_reaction(
        &mut self,
        _id: ChannelId,
        _post_id: &str,
        _emoji: &str,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("channel reaction"))
    }

    /// Mutes or unmutes a channel's follower-activity
    /// notifications (admins and owners). The live
    /// adapter refuses a follower, guest or
    /// not-yet-landed channel record before dispatch;
    /// for an admin or owner it sends the wire
    /// `SetChannelFollowerMuted`, flips optimistically
    /// (egui waits for the answer before painting; the
    /// settled result is the same) and rolls back on
    /// `ChannelFollowerMuteFailed`. The demo backend
    /// applies locally. The default refuses.
    fn set_channel_follower_muted(&mut self, _id: ChannelId, _muted: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("channel follower mute"))
    }

    /// Favorites or unfavorites a channel: the roster
    /// chat row's favorite flag, written through the
    /// same `ChatAction` favorite path a chat takes and
    /// seeded by `FavoritesSync`, the egui channel-dock
    /// rule. The demo backend flips the channel row. The
    /// default refuses.
    fn set_channel_favorite(&mut self, _id: ChannelId, _favorite: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("channel favorite"))
    }

    /// Blocks or unblocks a channel through the
    /// JID-generic wire `BlockContact` on its newsletter
    /// address, seeded by the same `Blocklist` as
    /// contacts. The demo backend flips the channel row.
    /// The default refuses.
    fn set_channel_blocked(&mut self, _id: ChannelId, _blocked: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("channel block"))
    }

    fn channel_posts(&self, _id: ChannelId) -> Vec<ChannelPost> {
        Vec::new()
    }

    /// Demotes one channel admin back to follower
    /// (owner only). The live adapter sends the wire
    /// `DemoteChannelAdmin` and changes nothing locally
    /// until `ChannelAdminDemoted` confirms it, the
    /// egui dispatch rule; a failure answers
    /// [`BackendEvent::ActionFailed`]. The demo backend
    /// validates the owner standing and the target
    /// address. The default refuses.
    fn demote_channel_admin(&mut self, _id: ChannelId, _user_jid: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("demote channel admin"))
    }

    /// Transfers channel ownership to another account
    /// (owner only); this account stays on as an admin
    /// once `ChannelOwnershipTransferred` confirms it,
    /// the egui rule. Same settlement as
    /// [`BackendPort::demote_channel_admin`].
    fn transfer_channel_ownership(&mut self, _id: ChannelId, _user_jid: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("transfer channel ownership"))
    }

    /// Removes the channel's picture (admins and
    /// owners): wire `SetChannelPicture` with no image,
    /// confirmed by `ChannelPictureChanged`, the egui
    /// removal path. The default refuses.
    fn remove_channel_picture(&mut self, _id: ChannelId) -> BackendResult<()> {
        Err(BackendError::Unsupported("remove channel picture"))
    }

    /// Deletes one channel post (revoke for everyone).
    /// The live adapter sends the wire
    /// `RevokeChannelUpdate` keyed on the post's
    /// protocol id and removes nothing until
    /// `ChannelUpdateRevoked` confirms it; a failure
    /// answers [`BackendEvent::ActionFailed`] with the
    /// post standing. The demo backend clears its
    /// standing post. The default refuses.
    fn delete_channel_post(&mut self, _id: ChannelId, _post_id: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("delete channel post"))
    }

    /// Votes one option on a channel poll post. The
    /// live adapter sends the wire `VoteChannelPoll`
    /// keyed on the post's server id with the selected
    /// option names (the egui ballot rule: single-choice
    /// replaces, multiple toggles) and applies the vote
    /// optimistically; `ChannelPollVoteFailed` rolls it
    /// back with an [`BackendEvent::ActionFailed`]
    /// notice. A post with no poll standing or no
    /// server id refuses honestly. The default refuses.
    fn vote_channel_poll(
        &mut self,
        _id: ChannelId,
        _post_id: &str,
        _option: usize,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("channel poll voting"))
    }

    /// Creates a channel owned by this account. The live
    /// adapter sends the wire `CreateChannel` and files
    /// nothing locally until `ChannelCreated` confirms it;
    /// the settlement answers
    /// [`BackendEvent::ChannelActionSettled`] either way,
    /// the egui create rule. A picked picture rides
    /// separately through
    /// [`BackendPort::set_channel_picture`] once the
    /// created channel stands. The demo backend creates
    /// the channel locally at once. The default refuses.
    fn create_channel(&mut self, _name: &str, _description: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("create channel"))
    }

    /// Edits a channel's name and/or description (admins
    /// and owners). A `None` field keeps its current
    /// value; an empty description clears it. The live
    /// adapter sends the wire `UpdateChannelInfo` and
    /// applies nothing until `ChannelInfoUpdated` carries
    /// the refreshed metadata; the settlement answers
    /// [`BackendEvent::ChannelActionSettled`]. The demo
    /// backend applies the delta at once. The default
    /// refuses.
    fn update_channel_info(
        &mut self,
        _id: ChannelId,
        _name: Option<&str>,
        _description: Option<&str>,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("edit channel"))
    }

    /// Sets a channel's picture (admins and owners) to
    /// the given JPEG bytes, cropped and sized by the
    /// caller exactly like a group's picture. The live
    /// adapter sends the wire `SetChannelPicture` and
    /// paints nothing from the picked bytes: the
    /// confirming `ChannelPictureChanged` reconciles
    /// through the avatar funnel, the egui rule; the
    /// settlement answers
    /// [`BackendEvent::ChannelActionSettled`]. Removal is
    /// [`BackendPort::remove_channel_picture`]. The
    /// default refuses.
    fn set_channel_picture(&mut self, _id: ChannelId, _image: Vec<u8>) -> BackendResult<()> {
        Err(BackendError::Unsupported("set channel picture"))
    }

    /// Posts a poll to a channel this account admins. The
    /// live adapter sends the wire `CreateChannelPoll`;
    /// the poll itself lands through the history fetch
    /// the confirming `ChannelPollCreated` triggers, no
    /// local echo, the egui rule. The settlement answers
    /// [`BackendEvent::ChannelActionSettled`]. The demo
    /// backend files the question as the channel's
    /// standing post. The default refuses.
    fn create_channel_poll(
        &mut self,
        _id: ChannelId,
        _question: &str,
        _options: &[String],
        _multiple: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("create channel poll"))
    }

    /// Edits the text of an own channel update. The live
    /// adapter sends the wire `EditChannelUpdate` keyed
    /// on the post's protocol id, applies the new text
    /// optimistically, and rolls it back on
    /// `ChannelUpdateEditFailed`, the egui pending-edit
    /// rule; the settlement answers
    /// [`BackendEvent::ChannelActionSettled`]. The demo
    /// backend rewrites its standing post. The default
    /// refuses.
    fn edit_channel_post(
        &mut self,
        _id: ChannelId,
        _post_id: &str,
        _text: &str,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("edit channel post"))
    }

    /// Creates a group with the picked direct chats as
    /// participants. The live adapter sends the wire
    /// `CreateGroup` with their addresses and files
    /// nothing locally until the answering group upsert
    /// lands, the egui create rule; the settlement
    /// answers [`BackendEvent::GroupActionSettled`]
    /// either way, and a picked picture rides
    /// [`BackendPort::set_group_picture`] on the created
    /// group from there. The demo backend files the
    /// group at once. The default refuses.
    fn create_group(&mut self, _name: &str, _participants: &[ChatId]) -> BackendResult<()> {
        Err(BackendError::Unsupported("create group"))
    }

    /// One group's management record, when the chat is a
    /// group. Fields stand unknown until
    /// [`BackendPort::request_group_info`] answers.
    fn group_info(&self, _chat_id: ChatId) -> Option<GroupInfo> {
        None
    }

    /// The groups a direct contact belongs to, for the
    /// contact dock's groups-in-common section, the
    /// egui panel rule: live mode reads only the member
    /// lists already fetched, a locked group never
    /// stands, and membership is address to address
    /// over the saved-contact forms, never a name
    /// match; the demo reads its seeded member records
    /// by the first-name rule its subtitles carry. A
    /// group whose members were never fetched stands
    /// on no row, so the section never invents a
    /// shared group. The default knows none.
    fn common_groups(&self, _contact_id: ChatId) -> Vec<CommonGroup> {
        Vec::new()
    }

    /// Asks for a group's member list and the approval,
    /// mode and permission standings that answer with
    /// it (wire `FetchGroupMembers`). Fetch-once per
    /// group per session, the community query rule;
    /// participant writes refresh the list themselves.
    /// The demo data stands already, so the default is a
    /// no-op.
    fn request_group_info(&mut self, _chat_id: ChatId) -> BackendResult<()> {
        Ok(())
    }

    /// Saves a group's subject and/or description (wire
    /// `SetGroupInfo`, settled by its answer; nothing
    /// applies at click time, the egui rule). A `None`
    /// field keeps its value, and an empty description
    /// keeps it too: the form never clears it
    /// implicitly. The demo applies at once.
    fn update_group_info(
        &mut self,
        _chat_id: ChatId,
        _subject: Option<&str>,
        _description: Option<&str>,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("edit group info"))
    }

    /// Adds the picked direct chats to a group (wire
    /// `GroupParticipants` add, settled by the refreshed
    /// member list; a per-participant refusal speaks by
    /// name). The demo adds at once.
    fn add_group_participants(
        &mut self,
        _chat_id: ChatId,
        _participants: &[ChatId],
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("add participants"))
    }

    /// Removes one member by address (wire
    /// `GroupParticipants` remove, settled like the
    /// add). The demo removes at once.
    fn remove_group_member(&mut self, _chat_id: ChatId, _address: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("remove member"))
    }

    /// Promotes or demotes one member by address (wire
    /// `GroupParticipants` promote/demote, settled like
    /// the add). The demo applies at once.
    fn set_group_member_admin(
        &mut self,
        _chat_id: ChatId,
        _address: &str,
        _admin: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("member admin change"))
    }

    /// Fetches a group's invite link, optionally
    /// resetting it first (wire `FetchGroupInviteLink`).
    /// A dispatched reset drops the standing link at
    /// once, the community rule. The demo mints a local
    /// link.
    fn fetch_group_invite(&mut self, _chat_id: ChatId, _reset: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("invite link"))
    }

    /// Turns admin approval for new members on or off
    /// (wire `SetMembershipApproval`, settled by
    /// `GroupApprovalState`). The demo applies at once.
    fn set_group_approval(&mut self, _chat_id: ChatId, _enabled: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("membership approval"))
    }

    /// Sets announcement mode, only admins send (wire
    /// `SetGroupAnnounce`, settled by
    /// `GroupModesState`). The demo applies at once.
    fn set_group_announce(&mut self, _chat_id: ChatId, _announce: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("group announce mode"))
    }

    /// Sets locked mode, only admins edit the group
    /// info (wire `SetGroupLocked`, settled like the
    /// announce). The demo applies at once.
    fn set_group_locked(&mut self, _chat_id: ChatId, _locked: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("group locked mode"))
    }

    /// Writes one boolean group permission (the wire
    /// `SetGroup*` permission commands, settled by
    /// `GroupPermissionsState`). The demo applies at
    /// once.
    fn set_group_permission(
        &mut self,
        _chat_id: ChatId,
        _permission: GroupPermission,
        _enabled: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("group permission"))
    }

    /// Adds the picked direct chats to a group and
    /// shares the group's recent text history with
    /// them (wire `AddGroupParticipantsWithHistory`
    /// over the newest 100 eligible records this
    /// device holds, settled by `GroupHistoryReported`
    /// with the add and share outcomes apart; a
    /// retryable share failure stands on the record).
    /// The demo adds at once and shares its seeded
    /// text count.
    fn add_group_participants_with_history(
        &mut self,
        _chat_id: ChatId,
        _participants: &[ChatId],
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("add with shared history"))
    }

    /// Resumes a retryable history share (wire
    /// `RetryGroupHistoryShare`; the members are not
    /// added again), settled like the add. The demo
    /// lands its standing retry.
    fn retry_group_history_share(&mut self, _chat_id: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("retry history share"))
    }

    /// Sets or clears this account's own member label
    /// in a group (wire `SetOwnMemberLabel`, settled
    /// by `MemberLabelSet` / `MemberLabelFailed`;
    /// nothing applies at click time). An empty label
    /// clears it. The demo applies at once.
    fn set_own_member_label(&mut self, _chat_id: ChatId, _label: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("member label"))
    }

    /// Asks for a group's pending membership requests
    /// (wire `FetchJoinRequests`, answered by
    /// `JoinRequests` on the record). The demo data
    /// stands already, so the default is a no-op.
    fn request_join_requests(&mut self, _chat_id: ChatId) -> BackendResult<()> {
        Ok(())
    }

    /// Approves or rejects one pending membership
    /// request by address (wire `ReviewJoinRequest`,
    /// settled by the refreshed request list). The
    /// demo applies at once, an approval joining the
    /// member list.
    fn review_join_request(
        &mut self,
        _chat_id: ChatId,
        _address: &str,
        _approve: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("review member request"))
    }

    /// Asks for the messages reported to a group's
    /// admins (wire `FetchReportedMessages`, answered
    /// on the record or its failure line). The demo
    /// data stands already, so the default is a no-op.
    fn request_reported_messages(&mut self, _chat_id: ChatId) -> BackendResult<()> {
        Ok(())
    }

    /// Reports one group message to the group's own
    /// admins (wire `ReportMessageToAdmins`, settled
    /// by its answer pair; not a spam report). The
    /// demo files it on the reported list at once.
    fn report_message_to_admins(
        &mut self,
        _chat_id: ChatId,
        _message_id: crate::model::MessageId,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("report to admins"))
    }

    /// Sets a group's profile picture to the given JPEG
    /// bytes, cropped and sized by the caller. The live
    /// adapter sends the wire `SetGroupPicture`; the
    /// confirming `GroupPictureChanged` drops the cached
    /// picture so the avatar funnel refetches the
    /// server's state, never painting the picked bytes as
    /// server state, and a failure answers
    /// [`BackendEvent::ActionFailed`]. A community
    /// create's photo rides this on the parent group,
    /// the egui pending-picture pattern. The demo
    /// backend files the bytes on the chat row. The
    /// default refuses.
    fn set_group_picture(&mut self, _chat_id: ChatId, _image: Vec<u8>) -> BackendResult<()> {
        Err(BackendError::Unsupported("set group picture"))
    }

    /// Removes a group's profile picture (wire
    /// `SetGroupPicture` with no image, settled like
    /// the set). The demo clears the row's bytes.
    fn remove_group_picture(&mut self, _chat_id: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("remove group picture"))
    }

    /// Reports a chat to WhatsApp. The report names the
    /// chat's latest incoming message, the egui dock
    /// rule: the dock names no message, so that message
    /// carries the report and is forwarded for review,
    /// as the confirmation says. The live adapter sends
    /// the wire `ReportSpam` over it (the sender named
    /// for a group, never for a direct chat) and answers
    /// [`BackendEvent::ChatReported`] on `SpamReported`;
    /// a chat with nothing reportable refuses honestly
    /// instead of sending a report that names no message.
    /// Reporting neither blocks nor deletes. The demo
    /// backend accepts when an incoming message stands.
    /// The default refuses.
    fn report_chat(&mut self, _chat_id: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("report chat"))
    }

    fn communities(&self) -> Vec<Community>;
    fn mark_community_read(&mut self, id: CommunityId) -> BackendResult<()>;

    /// The account's own addresses (phone JID and LID when
    /// known), so a member list can name the self row.
    /// The demo account knows one labelled address.
    fn own_addresses(&self) -> Vec<String> {
        Vec::new()
    }

    /// Asks for one community's structure: its subgroups,
    /// its linked participants and the parent member list
    /// that names the own-admin role, plus member lists
    /// for link-candidate groups whose role is unknown.
    /// Fetch-once per community per session, the egui
    /// query rule; a failed query releases the latch so
    /// reopening asks again. The demo data stands already,
    /// so the default is a no-op.
    fn request_community_details(&mut self, _id: CommunityId) -> BackendResult<()> {
        Ok(())
    }

    /// Creates a community. The live adapter sends the
    /// wire `CreateCommunity` and settles on
    /// `CommunityCreated`; the demo backend creates it
    /// locally at once. Both answer with a
    /// [`BackendEvent::CommunityActionSettled`] create
    /// settlement. The default refuses.
    fn create_community(&mut self, _name: &str, _description: Option<&str>) -> BackendResult<()> {
        Err(BackendError::Unsupported("create community"))
    }

    /// Creates a subgroup inside a community (wire
    /// `CreateCommunitySubgroup`, settled by its answer;
    /// demo files a real group chat at once).
    fn create_community_subgroup(&mut self, _id: CommunityId, _name: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("create subgroup"))
    }

    /// Joins one of a community's not-yet-joined subgroups
    /// (wire `JoinCommunitySubgroup`; an approval-gated
    /// join settles with the pending-approval notice, the
    /// egui rule).
    fn join_community_group(&mut self, _id: CommunityId, _group: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("join group"))
    }

    /// Links an existing group into a community (wire
    /// `LinkCommunityGroups`; a refused link settles as a
    /// failure naming the refusal count).
    fn link_community_group(&mut self, _id: CommunityId, _group: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("link group"))
    }

    /// Unlinks a subgroup from its community (wire
    /// `UnlinkCommunityGroups`); the group survives
    /// standalone.
    fn unlink_community_group(&mut self, _id: CommunityId, _group: ChatId) -> BackendResult<()> {
        Err(BackendError::Unsupported("unlink group"))
    }

    /// Removes a member from the whole community: parent
    /// group and every linked subgroup (wire
    /// `RemoveCommunityParticipants`).
    fn remove_community_member(&mut self, _id: CommunityId, _address: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("remove member"))
    }

    /// Promotes or demotes a community member: the wire
    /// `GroupParticipants` op on the parent group, with
    /// the member-list refresh the egui op sends after.
    fn set_community_member_admin(
        &mut self,
        _id: CommunityId,
        _address: &str,
        _admin: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("member admin change"))
    }

    /// Fetches the community invite link, optionally
    /// resetting it first. A dispatched reset drops the
    /// standing link at once, the egui rule: a revoked
    /// link never stays copyable while the fresh one is
    /// in flight or after a failure.
    fn fetch_community_invite(&mut self, _id: CommunityId, _reset: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("invite link"))
    }

    /// Deactivates a community (wire
    /// `DeactivateCommunity`). Nothing changes locally
    /// until the answer lands, the egui rule.
    fn deactivate_community(&mut self, _id: CommunityId) -> BackendResult<()> {
        Err(BackendError::Unsupported("deactivate community"))
    }

    /// Leaves a community: the wire `LeaveGroup` on the
    /// announcement (parent) group, optimistic like
    /// [`BackendPort::leave_group`], rolled back whole on
    /// `LeaveGroupFailed`.
    fn exit_community(&mut self, _id: CommunityId) -> BackendResult<()> {
        Err(BackendError::Unsupported("leave community"))
    }

    /// Fetches what an invite link points at, without
    /// joining (wire `FetchGroupInviteInfo`, answered by
    /// [`BackendEvent::InvitePreviewReady`] or a preview
    /// settlement failure). Live only, the egui join
    /// dialog rule; the demo backend refuses.
    fn preview_invite_link(&mut self, _link: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("join by link"))
    }

    /// Joins a group or community from an invite link
    /// (wire `JoinGroupByLink`, settled by the joined
    /// roster row, an approval-pending answer, or a wire
    /// error). Live only, like the preview.
    fn join_by_invite_link(&mut self, _link: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("join by link"))
    }

    fn calls(&self) -> Vec<Call>;
    fn missed_call_count(&self) -> usize;

    /// Asks for the call history again, the failed
    /// view's retry gesture. The wire carries no history
    /// fetch command: records arrive as
    /// `CallHistoryRecord` reports and the archive load
    /// at session start, so the live adapter re-asks for
    /// the standing lists (the reconnect refresh) and
    /// the demo data stands already. The default is a
    /// no-op.
    fn request_call_history(&mut self) -> BackendResult<()> {
        Ok(())
    }

    /// Starts an outgoing 1:1 call to a chat (wire
    /// `StartCall`). Dispatch only: the stage opens when
    /// the backend confirms with a `Ringing` phase, the
    /// egui adoption rule, and a start the backend
    /// refuses answers [`BackendEvent::ActionFailed`].
    /// Calls are live only; the demo backend refuses,
    /// the egui live-mode rule, and never paints a fake
    /// call. The default refuses.
    fn start_call(&mut self, _chat_id: ChatId, _video: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Starts an outgoing group call bound to a group
    /// chat (wire `StartGroupCall`): the group's current
    /// members are rung, the roster answers on
    /// [`BackendEvent::CallParticipants`]. Same
    /// settlement as [`BackendPort::start_call`].
    fn start_group_call(&mut self, _chat_id: ChatId, _video: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Accepts the ringing incoming call (wire
    /// `AcceptCall`). The phase events confirm it; the
    /// shell latches its discs until one lands.
    fn accept_call(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Rejects the ringing incoming call (wire
    /// `RejectCall`): declining is an answer, so its
    /// history entry is incoming, never missed.
    fn reject_call(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Ends the current call, ringing or active (wire
    /// `EndCall`).
    fn end_call(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Mutes or unmutes the microphone (wire
    /// `SetCallMuted`). The shell flips optimistically;
    /// [`BackendEvent::CallAudioState`] confirms and a
    /// [`BackendEvent::CallControlFailed`] naming
    /// [`CallControlKind::Mute`] rolls the flip back.
    fn set_call_muted(&mut self, _muted: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Routes call audio to the speaker or back (wire
    /// `SetCallSpeaker`), settled like the mute toggle.
    fn set_call_speaker(&mut self, _speaker: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Turns the local camera on or off (wire
    /// `SetCallVideo`); on a voice call this upgrades it
    /// to video. [`BackendEvent::CallVideoState`]
    /// confirms, a failure rolls the flip back. Where
    /// no camera can open, the confirmed state carries
    /// the reason instead of pretending.
    fn set_call_video(&mut self, _on: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Raises or lowers my hand (wire
    /// `SetCallHandRaised`). A roster snapshot carrying
    /// the self participant with the sent hand state
    /// settles the send; a failure rolls it back.
    fn set_call_hand_raised(&mut self, _raised: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Sends my in-call reaction, or clears it with
    /// `None` (wire `SendCallReaction`, empty emoji
    /// clears). No event confirms a reaction; a failure
    /// answers the oldest unsettled send in order.
    fn send_call_reaction(&mut self, _emoji: Option<&str>) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Invites one roster chat into the current group
    /// call and rings them (wire
    /// `InviteCallParticipant`). Answers the invitee's
    /// wire address, the identity the roster snapshot
    /// settles the invite by. A failure rolls nothing
    /// back; it only releases the invite latch.
    fn invite_call_participant(&mut self, _chat_id: ChatId) -> BackendResult<String> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Lets one waiting person into the current call,
    /// host side (wire `AdmitWaitingUser`), named by
    /// the address the waiting-room snapshot carried.
    /// The next snapshot accounts for the send.
    fn admit_waiting_user(&mut self, _address: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Refuses one waiting person entry, host side
    /// (wire `DenyWaitingUser`), settled like the admit.
    fn deny_waiting_user(&mut self, _address: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Turns the current call's waiting-room approval
    /// on or off, host side (wire `SetCallApproval`).
    /// The waiting-room snapshot carries the standing
    /// value and settles the send when it reports the
    /// sent one; a failure restores nothing.
    fn set_call_approval(&mut self, _enabled: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Creates a call link others can join (wire
    /// `CreateCallLink`), answered by
    /// [`BackendEvent::CallLinkCreated`] or
    /// [`BackendEvent::CallLinkFailed`]. The approval
    /// choice its dialog carried cannot arm at creation
    /// (the backend exposes approval only through the
    /// live call), so it rides to the join, the egui
    /// rule.
    fn create_call_link(&mut self, _video: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Reads a call link's facts before joining (wire
    /// `PreviewCallLink`), answered by
    /// [`BackendEvent::CallLinkPreview`] or
    /// [`BackendEvent::CallLinkFailed`].
    fn preview_call_link(&mut self, _link: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Joins a call through a call link (wire
    /// `JoinCallLink`) in the kind its preview reported.
    /// The call then behaves like a group call, adopted
    /// from its first `Connecting` phase; a waiting room
    /// holds it there until the host admits this device,
    /// and a denial ends it with the reason spoken.
    fn join_call_link(&mut self, _link: &str, _video: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    // -- labels and contact lookup -------------------------------------------

    /// Labels by name with their chat and message associations. The
    /// default is empty; both shipped backends carry the
    /// real set.
    fn labels(&self) -> Vec<Label> {
        Vec::new()
    }

    /// Creates (`id` is `None`, the backend mints the
    /// opaque id the egui way) or renames/recolors a
    /// label, answering the standing id. The live adapter
    /// sends the wire `SaveLabel` and applies at once; a
    /// wire `LabelActionFailed` rolls the snapshot back
    /// and answers [`BackendEvent::ActionFailed`]. An
    /// empty or duplicate name refuses with the editor's
    /// wording before anything leaves. The default
    /// refuses.
    fn save_label(&mut self, _id: Option<&str>, _name: &str, _color: i32) -> BackendResult<String> {
        Err(BackendError::Unsupported("save label"))
    }

    /// Creates one custom list through the label save
    /// path, answering the minted id: the egui lists
    /// create, color 5 and the entry stamped a custom
    /// list at once. The default rides `save_label`
    /// unclassified, which the custom-list rule already
    /// reads as a legacy list.
    fn create_list(&mut self, name: &str) -> BackendResult<String> {
        self.save_label(None, name, 5)
    }

    /// Deletes a label. The live adapter dispatches the
    /// wire `DeleteLabel` only; the label and its
    /// associations leave on the confirming
    /// `LabelDeleted` (or the sync deletion report), and
    /// a `LabelDeleteFailed` changes nothing and answers
    /// [`BackendEvent::ActionFailed`]. The demo backend
    /// applies at once. The default refuses.
    fn delete_label(&mut self, _id: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("delete label"))
    }

    /// Adds or removes one chat association, optimistic
    /// with rollback exactly as the egui toggle. Setting
    /// the standing value is a no-op. The default
    /// refuses.
    fn set_chat_label(
        &mut self,
        _label_id: &str,
        _chat_id: ChatId,
        _labeled: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("chat label"))
    }

    /// Adds or removes one message association, the same
    /// optimistic discipline as the chat toggle (wire
    /// `SetMessageLabel`, settled by
    /// `MessageLabelChanged`, rolled back on
    /// `LabelActionFailed`). No surface opens a picker for
    /// it: per-message labeling has no UI door in the
    /// native menu set, the egui settlement, so this port
    /// carries the sync associations the bubble tag strip
    /// paints. The default refuses.
    fn set_message_label(
        &mut self,
        _label_id: &str,
        _message_id: MessageId,
        _labeled: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("message label"))
    }

    /// Starts a number or username lookup; exactly one
    /// of [`BackendEvent::ContactResolved`],
    /// [`BackendEvent::ContactNotFound`],
    /// [`BackendEvent::ContactLookupKeyRequired`] or
    /// [`BackendEvent::ContactLookupFailed`] answers it.
    /// The demo backend has no directory and refuses
    /// rather than inventing a not-found answer.
    fn lookup_contact(&mut self, _query: &ContactLookup) -> BackendResult<()> {
        Err(BackendError::Unsupported("contact lookup"))
    }

    /// Resolves a picked contact identity with no roster
    /// chat yet (a phone number, a phone JID, or an
    /// `@handle`) through the same lookup answers as
    /// [`BackendPort::lookup_contact`].
    fn resolve_contact(&mut self, _identity: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("contact lookup"))
    }

    // -- business ------------------------------------------------------------

    /// The account's own business profile as it stands.
    /// The default never asked; both shipped backends
    /// carry the real fetch state.
    fn own_business_profile(&self) -> BusinessProfileState {
        BusinessProfileState::Loading
    }

    /// Asks for the own business profile unless it is
    /// already here, in flight, or failure-latched;
    /// `force` is the retry gesture and clears the latch
    /// first, the egui rule. The answer lands as
    /// [`BackendEvent::BusinessChanged`].
    fn request_own_business_profile(&mut self, _force: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("business profile"))
    }

    /// The phone number a contact form prefills for one
    /// chat, the egui `contact_phone_form` whole: the
    /// chat's own number form when it is one, else the
    /// saved form that resolves to or from it. A LID's
    /// own digits are not a phone number and never
    /// answer here; `None` when no number form is known.
    fn chat_phone_number(&self, _chat_id: ChatId) -> Option<String> {
        None
    }

    /// One chat partner's business profile as it stands.
    fn business_profile(&self, _chat_id: ChatId) -> BusinessProfileState {
        BusinessProfileState::Loading
    }

    /// Asks for one chat's business profile, fetch-once
    /// with the failure latch; `force` retries.
    fn request_business_profile(&mut self, _chat_id: ChatId, _force: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("business profile"))
    }

    /// Applies a delta to the own business profile. The
    /// live adapter dispatches only; settlement answers
    /// [`BackendEvent::BusinessSaveSettled`] and a landed
    /// save re-reads the profile so the surface shows
    /// what the server kept, the egui rule. The demo
    /// backend applies at once and settles immediately.
    fn save_own_business_profile(&mut self, _update: BusinessProfileUpdate) -> BackendResult<()> {
        Err(BackendError::Unsupported("save business profile"))
    }

    /// The business category directory as it stands.
    fn business_categories(&self) -> BusinessCategories {
        BusinessCategories::default()
    }

    /// Asks for the category directory unless it is here
    /// or in flight; a failed fetch may be asked again.
    fn request_business_categories(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("business categories"))
    }

    /// One business's catalog as loaded so far; `None`
    /// is the account's own catalog.
    fn business_catalog(&self, _chat_id: Option<ChatId>) -> BusinessCatalog {
        BusinessCatalog::default()
    }

    /// Asks for a catalog page: the first page (or its
    /// retry) with `next` false, the page behind the
    /// load-more cursor with `next` true. A page already
    /// in flight is not asked twice.
    fn request_business_catalog(
        &mut self,
        _chat_id: Option<ChatId>,
        _next: bool,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("catalog"))
    }

    /// Asks for a catalog's collections, or retries a
    /// failed collections fetch.
    fn request_business_collections(&mut self, _chat_id: Option<ChatId>) -> BackendResult<()> {
        Err(BackendError::Unsupported("collections"))
    }

    /// Synced quick replies in arrival order.
    fn quick_replies(&self) -> Vec<QuickReply> {
        Vec::new()
    }

    /// Creates or edits a quick reply, answering the
    /// standing id. The live adapter sends the wire
    /// `SaveQuickReply` (the usage count it last saw
    /// rides along) and applies at once; a wire
    /// `QuickReplyFailed` rolls back and answers
    /// [`BackendEvent::ActionFailed`]. The editor's rule
    /// refuses before anything leaves.
    fn save_quick_reply(
        &mut self,
        _id: Option<&str>,
        _shortcut: &str,
        _message: &str,
        _keywords: &[String],
    ) -> BackendResult<String> {
        Err(BackendError::Unsupported("save quick reply"))
    }

    /// Deletes a quick reply. The live adapter dispatches
    /// only; the row leaves on `QuickReplyDeleted` and
    /// settlement answers
    /// [`BackendEvent::BusinessSaveSettled`]. The demo
    /// backend applies at once.
    fn delete_quick_reply(&mut self, _id: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("delete quick reply"))
    }

    /// Orders from order messages, newest first.
    fn business_orders(&self) -> Vec<BusinessOrderSummary> {
        Vec::new()
    }

    /// One order's details load state, once asked.
    fn business_order_load(&self, _chat_id: ChatId, _order_id: &str) -> Option<BusinessOrderLoad> {
        None
    }

    /// Asks for one order's line items and totals. An
    /// order message that carried no token cannot
    /// authorize a fetch and settles failed with that
    /// reason, the egui dialog rule.
    fn request_business_order(&mut self, _chat_id: ChatId, _order_id: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("order details"))
    }

    /// The certified business name last answered for one
    /// chat (`None` chat is the own account), when the
    /// identity holds one.
    fn verified_name(&self, _chat_id: Option<ChatId>) -> Option<String> {
        None
    }

    /// Asks for one identity's certified business name,
    /// fetch-once; a transport failure emits nothing on
    /// the wire, so a later ask may retry.
    fn request_verified_name(&mut self, _chat_id: Option<ChatId>) -> BackendResult<()> {
        Err(BackendError::Unsupported("verified name"))
    }

    // -- settings and events -------------------------------------------------

    fn settings(&self) -> Settings;

    /// Measured local storage for the Storage and data
    /// page, when this backend stands on real files.
    /// The demo backend holds no files and answers
    /// `None`, so the page says unavailable instead of
    /// inventing figures. Measuring walks the slot and
    /// media folders; callers cache the answer per page
    /// opening, never per frame.
    fn storage_report(&self) -> Option<StorageReport> {
        None
    }

    /// Empties one shared media folder (cached videos
    /// or saved downloads) after the shell's confirm.
    /// The default refuses: a backend with no files has
    /// nothing to clear.
    fn clear_storage(&mut self, _target: StorageClear) -> BackendResult<ClearOutcome> {
        Err(BackendError::Unsupported("clear storage"))
    }

    /// Removes one chat's saved downloads and cached
    /// videos by stem user part, answering files
    /// removed. The part comes from the measured
    /// report, so a chat since deleted still clears.
    fn clear_chat_media(&mut self, _user_part: &str) -> BackendResult<usize> {
        Err(BackendError::Unsupported("clear chat media"))
    }

    /// The chat name behind one download stem user
    /// part, when a standing chat carries that address.
    /// `None` paints the part itself, never a guess.
    fn chat_name_for_user_part(&self, _user_part: &str) -> Option<String> {
        None
    }

    /// Asks for a fresh own-profile read-back (name,
    /// About, photo, reserved username), the editor-open
    /// refresh. The answer lands in
    /// [`BackendEvent::SettingsChanged`]. The demo
    /// backend holds its profile locally and answers at
    /// once; the live adapter sends the wire
    /// `FetchOwnProfile`.
    fn request_own_profile(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("own profile"))
    }

    /// Replaces settings wholesale; the settings surface edits a copy
    /// and commits it, so partial updates never interleave.
    /// The profile fields (name, About, photo) are account
    /// state: the live adapter dispatches them and holds
    /// the standing values until the backend confirms,
    /// answering [`BackendEvent::OwnProfileSaveSettled`];
    /// the demo backend applies them locally and settles
    /// at once. A second profile save while one is in
    /// flight is refused, never queued over it.
    fn update_settings(&mut self, settings: Settings) -> BackendResult<()>;

    /// Sweeps disappearing messages whose timer has
    /// run out at `now` (unix seconds) out of the
    /// standing model, in-session and without a
    /// restart, the egui expiry pass: a kept message
    /// stands past its timer, a due unkept message
    /// leaves the model (and the archive, where one
    /// stands) with its saved download and cached
    /// playback file, and each removal queues the ordinary
    /// [`BackendEvent::MessageDeleted`] beside the
    /// recomputed chat row, so the shell's deletion
    /// routing closes whatever named the message.
    /// Answers whether anything was swept. The shell
    /// asks at most once a second from its drain, and
    /// an implementation whose next deadline stands
    /// in the future answers from that deadline
    /// alone, never a scan per frame. The default
    /// holds no disappearing messages and sweeps
    /// nothing.
    fn sweep_expired_messages(&mut self, _now: i64) -> bool {
        false
    }

    /// The next second an unkept message expires, when
    /// the backend knows one stands: the shell's
    /// idle wake arms against it instead of waking
    /// every second to ask. `None` names no known
    /// deadline, never a promise that none can land;
    /// the sweep itself stays the authority.
    fn next_expiry_at(&self) -> Option<i64> {
        None
    }

    /// Takes every queued event, oldest first. The shell drains once
    /// per frame and routes each event to the surfaces it touches.
    fn drain_events(&mut self) -> Vec<BackendEvent>;

    /// Events standing in the queue right now, the debug
    /// performance overlay's pending depth. A read, never
    /// a drain: asking must not move the queue it names.
    fn queued_events(&self) -> usize;

    /// Starts the session (pairing or restore) when the backend
    /// needs one. The demo backend stands linked, so the default
    /// is a no-op; the live adapter sends its connect command.
    fn connect(&mut self) -> BackendResult<()> {
        Ok(())
    }

    /// Whether the account menu may offer Log out: a
    /// linked session stands (connected now, or
    /// temporarily disconnected with the link still
    /// held) and no log out is already in flight. The
    /// demo backend has no session to unlink and never
    /// offers it; its row is Exit demo instead.
    fn can_log_out(&self) -> bool {
        false
    }

    /// Logs the linked device out after the shell's
    /// confirmation: the live adapter sends the wire
    /// `Disconnect` exactly once, latched, so a repeat
    /// call sends nothing; a dispatch that never left
    /// leaves the latch unspent and the session linked,
    /// so the log out can be re-issued. The backend
    /// unlinks the device and deletes its sign-in data
    /// when the run ends, answering
    /// [`BackendEvent::LoggedOut`]. The default refuses.
    fn log_out(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("log out"))
    }

    /// Whether the backend run has ended for good: its
    /// event channel closed after every queued event was
    /// delivered. The shell respawns a fresh session for
    /// relinking only once this stands behind a
    /// [`BackendEvent::LoggedOut`], the egui order, so a
    /// failure the backend reports behind the logout (a
    /// deregistration error) is applied before the
    /// teardown instead of dying with the old spawn. A
    /// backend with no run to end (the demo) never ends.
    fn session_ended(&self) -> bool {
        false
    }

    /// Requests an 8-character pairing code for `phone`
    /// (international format, digits only). The answer
    /// lands as [`BackendEvent::PairCodeReady`], or the
    /// passkey gate replaces it. The demo backend refuses:
    /// demo pairing is not real and invents no code.
    fn request_pair_code(&mut self, _phone: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("pairing code"))
    }

    /// Hands the ceremony's finished assertion to the
    /// backend (the wire `SubmitPasskeyAssertion`), only
    /// while a passkey gate stands outstanding. The
    /// answer is [`BackendEvent::PasskeyConfirmation`]
    /// or [`BackendEvent::PasskeyFailed`].
    fn submit_passkey_assertion(
        &mut self,
        _assertion_json: Vec<u8>,
        _credential_id: Vec<u8>,
    ) -> BackendResult<()> {
        Err(BackendError::Unsupported("passkey assertion"))
    }

    /// Confirms the passkey verification code (the wire
    /// `ConfirmPasskeyLink`), only at the confirmation
    /// stage. The link then completes or fails.
    fn confirm_passkey_link(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("passkey confirmation"))
    }

    /// Retires a standing passkey gate's latch without
    /// dispatching anything: the shell settled the link
    /// attempt around the gate (a QR expiry with no code
    /// standing), so no stale assertion or confirmation
    /// may answer a later gate. The shell owns the
    /// settle guard (a standing or outstanding pairing
    /// code outlives the QR budget, gate included), so
    /// the retire runs there, never unconditionally in
    /// the adapter. A backend with no gate ignores it.
    fn retire_passkey_gate(&mut self) {}

    /// Parks this session without unlinking it (the wire
    /// `Shutdown`): the worker stops, the slot's session
    /// store and archive stay on disk ready to resume,
    /// the egui account-switch park. The demo backend
    /// has no worker and parks as a no-op success only
    /// through its own override; the default refuses.
    fn park_session(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("park session"))
    }

    /// Reconnects the standing session (the banner
    /// retry while offline, lost or sync-paused): the
    /// wire `ConnectQr`, which reconnects a linked
    /// account and resumes its sync. The demo backend
    /// has no transport to reconnect and refuses.
    fn reconnect(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("reconnect"))
    }

    /// Every registered account slot on this device,
    /// current included, labels only (never credentials):
    /// the account switcher's roster. The demo backend
    /// registers none beyond itself and answers empty.
    fn account_slots(&self) -> Vec<AccountSlotInfo> {
        Vec::new()
    }

    /// The slot this session runs on, when the backend
    /// owns one. `None` in demo.
    fn current_account_slot(&self) -> Option<String> {
        None
    }

    /// The next free added-account slot id, counting
    /// every slot directory on disk as taken (see
    /// [`taken_gpui_slots`]), never only the switchable
    /// roster.
    fn next_account_slot(&self) -> String {
        let taken: Vec<String> = self.account_slots().into_iter().map(|slot| slot.id).collect();
        next_gpui_slot(&taken)
    }

    /// Asks the backend for the About line and profile
    /// photo of the named direct chats, the rows a picker
    /// or list is about to paint. Fetch-once per identity:
    /// an answered or in-flight chat is skipped, and the
    /// answers land on the chat rows themselves (`about`,
    /// `photo`) with a [`BackendEvent::ChatUpserted`]. The
    /// demo backend carries its demo About in the model
    /// already and no profile photo fixture, so the
    /// default is a no-op; the
    /// live adapter sends `FetchContactAbout` and
    /// `FetchAvatar` per chat, never a bulk roster fetch
    /// (the egui picker's rule: only rows actually shown
    /// are asked about).
    fn request_contact_details(&mut self, _ids: &[ChatId]) -> BackendResult<()> {
        Ok(())
    }

    /// Ensures one group sender's profile picture is on
    /// its way or already here and answers its state
    /// whole, the egui `ensure_avatar` plus
    /// `avatar_state` pair keyed by the author's wire
    /// address. The sender needs no roster direct chat:
    /// a member this account never messaged still gets
    /// the fetch, and the facts stand behind the address
    /// until a roster row for it lands. Fetch-once per
    /// identity under the same marks the contact-details
    /// funnel keeps (in-flight, landed, known-absent and
    /// the unavailable retry gate all answer without a
    /// new ask); a dispatch that really left answers
    /// `Loading`, landed bytes `Photo`, and every
    /// settled no-picture fact `Absent`. The demo model
    /// carries no wire addresses, so the default answers
    /// `Absent` and the seat keeps its name fallback.
    fn ensure_sender_avatar(&mut self, _jid: &str) -> AvatarPhotoBytes {
        AvatarPhotoBytes::Absent
    }

    /// Asks for one direct chat's public identity (wire
    /// `FetchContactInfo`), the answer the contact dock's
    /// `@username` line reads. Fetch-once per identity;
    /// the username lands on the chat row itself with a
    /// [`BackendEvent::ChatUpserted`]. Asked when the dock
    /// opens on the contact, never per shown row, the egui
    /// dock rule. The demo model carries its labelled demo
    /// username already, so the default is a no-op.
    fn request_contact_info(&mut self, _chat_id: ChatId) -> BackendResult<()> {
        Ok(())
    }

    /// Asks the backend for the full display bytes of the
    /// named photo messages, the rows a conversation or
    /// gallery is about to paint. The wire thumbnail
    /// already rides on [`Message::media_bytes`], so this
    /// fetch only upgrades preview fidelity to the photo
    /// itself; the answer replaces `media_bytes` on the
    /// message. Fetch-once per message: an in-flight,
    /// landed, or failed fetch is skipped, never re-asked
    /// per paint (the egui `ensure_photo_fetch` rule), and
    /// view-once photos are never fetched at all. The
    /// demo photo carries its labelled thumbnail
    /// fixture in that same field and no fuller bytes
    /// stand behind it, so the default is a no-op; the
    /// live adapter sends the wire
    /// `FetchPhoto` per
    /// message, never a bulk history fetch.
    fn request_photo_bytes(&mut self, _ids: &[MessageId]) -> BackendResult<()> {
        Ok(())
    }

    /// Re-runs a failed full-photo fetch, the retry
    /// gesture of opening the viewer on a failed photo
    /// (the egui `retry_photo_fetch` rule). A fetch that
    /// never failed is left exactly as
    /// [`BackendPort::request_photo_bytes`] leaves it,
    /// and view-once photos stay unfetched.
    fn retry_photo_bytes(&mut self, _ids: &[MessageId]) -> BackendResult<()> {
        Ok(())
    }

    /// Asks the backend for the full display bytes of the
    /// named sticker messages, the rows a conversation is
    /// about to paint. The wire still frame already rides
    /// on [`Message::media_bytes`], so this fetch upgrades
    /// it to the sticker itself; the answer replaces
    /// `media_bytes` on the message. Fetch-once per
    /// message, the egui `ensure_sticker_fetch` rule: an
    /// in-flight, landed, or failed fetch is skipped, a
    /// Lottie sticker is never fetched (its bytes are
    /// animation JSON and the still frame stands), and
    /// view-once stickers are never fetched at all. The
    /// demo sticker carries its labelled fixture already,
    /// so the default is a no-op; the live adapter sends
    /// the wire `FetchSticker` per message.
    fn request_sticker_bytes(&mut self, _ids: &[MessageId]) -> BackendResult<()> {
        Ok(())
    }

    /// Warms the backend's send caches for one chat, the
    /// egui open rule: a later send then skips the
    /// preparatory queries it would otherwise pay inline.
    /// Fire and forget, no answer event stands. The demo
    /// backend has no send caches, so the default is a
    /// no-op; the live adapter sends the wire
    /// `WarmChatCache`.
    fn warm_chat_cache(&mut self, _chat_id: ChatId) -> BackendResult<()> {
        Ok(())
    }

    /// Asks the phone for the next older page of one
    /// chat's history, the egui scroll-to-top trigger:
    /// the archive pages in whole first (the open rule
    /// already did), so the wire anchor is the archive's
    /// oldest row, never a cache window edge the archive
    /// stands behind. Answers whether a request actually
    /// left: a chat already fetching, latched exhausted,
    /// holding no message to anchor on, or standing as a
    /// channel (its history pages on server ids through
    /// its own command) asks nothing and answers false,
    /// so resting at the top never spams the phone. The
    /// page lands as ordinary message upserts ahead of
    /// [`BackendEvent::OlderHistoryChanged`]; a request
    /// the phone never answers settles as
    /// [`BackendEvent::OlderHistoryFailed`]. The demo
    /// holds its whole history already and asks nothing.
    fn request_older_history(&mut self, _chat_id: ChatId) -> BackendResult<bool> {
        Ok(false)
    }

    /// One chat's older-history standing for the stream
    /// top. The demo never fetches and holds no boundary,
    /// so the default stands idle.
    fn older_history(&self, _chat_id: ChatId) -> OlderHistoryState {
        OlderHistoryState::default()
    }

    /// Asks the backend for the hosted poster frame of
    /// the named video messages whose payload carried
    /// no embedded thumbnail, the rows a conversation
    /// is about to paint. Fetch-once per message, the
    /// egui `ensure_poster_fetch` rule; the answer
    /// lands as the message's poster bytes. View-once
    /// video never asks. The demo video carries its
    /// labelled poster fixture already, so the default
    /// is a no-op.
    fn request_video_posters(&mut self, _ids: &[MessageId]) -> BackendResult<()> {
        Ok(())
    }

    /// Asks the backend for the header pictures of
    /// the named carousel messages' cards that carry
    /// no embedded thumbnail, the rows a conversation
    /// is about to paint. Fetch-once per card, the
    /// poster rule card by card: an in-flight, landed
    /// or failed card is skipped, a card with bytes
    /// or with no fetchable reference is never asked
    /// about, and one call dispatches at most
    /// [`CAROUSEL_CARD_FETCH_BUDGET`] cards so a long
    /// history of carousels never queues unbounded
    /// downloads behind one rebuild; the rest stand
    /// idle for the next shown-row ask. The answer
    /// lands as the card's thumbnail bytes, upgrading
    /// its labelled placeholder; a failure settles
    /// the card failed and the placeholder stands.
    /// The demo answers its fetchable cards with its
    /// labelled fixture picture; the live adapter
    /// sends the wire `FetchCarouselCardImage` per
    /// card.
    fn request_carousel_card_images(&mut self, _ids: &[MessageId]) -> BackendResult<()> {
        Ok(())
    }

    /// The current pairing QR payload, while one stands
    /// unexpired and unscanned. The demo backend issues
    /// none and says so; the live adapter caches the
    /// wire `QrCode` payload until it expires, links, or
    /// logs out. The connect surface encodes it through
    /// `backend::qr_matrix`, the encoder the backend
    /// crate already owns.
    fn qr_payload(&self) -> Option<String> {
        None
    }

    /// Asks for the channel and community lists after linking.
    /// The demo backend carries both lists already, so the
    /// default is a no-op; the live adapter fetches them over
    /// the wire and the answers arrive as events.
    fn request_lists(&mut self) -> BackendResult<()> {
        Ok(())
    }

    /// Asks for one channel's newest history page, the
    /// posts retry gesture. The demo data stands already,
    /// so the default is a no-op; the live adapter sends
    /// the wire `FetchChannelHistory` at the egui page
    /// size.
    fn request_channel_history(&mut self, _id: ChannelId) -> BackendResult<()> {
        Ok(())
    }

    /// Asks for one channel's metadata and follower
    /// sample, the info and followers retry gesture
    /// (wire `FetchChannelInfo` live, no-op in demo).
    fn request_channel_info(&mut self, _id: ChannelId) -> BackendResult<()> {
        Ok(())
    }

    /// One channel's info-fetch record, when the fetch
    /// has answered: the admin count and follower sample
    /// the info page paints. `None` while nothing has
    /// landed, so the page shows the rows its metadata
    /// supports and nothing invented (the egui dock
    /// rule). The demo carries no info fetch and answers
    /// `None`; the live adapter files each
    /// `ChannelInfoFetched` answer here.
    fn channel_info(&self, _id: ChannelId) -> Option<ChannelInfo> {
        None
    }

    /// The channel directory as it stands.
    fn channel_directory(&self) -> ChannelDirectory {
        ChannelDirectory::default()
    }

    /// Asks for one channel directory page: the first
    /// page (or its retry, or a fresh search) with
    /// `more` false, the page behind the load-more
    /// cursor with `more` true. `query` is the directory
    /// search text; blank asks for the unfiltered list.
    /// A page already in flight for the same ask is not
    /// asked twice. The demo answers its labelled
    /// channels at once, so its request is a no-op over
    /// the landed directory it already carries.
    fn request_channel_directory(
        &mut self,
        _query: Option<&str>,
        _more: bool,
    ) -> BackendResult<()> {
        Ok(())
    }

    /// The own identity for the Message yourself row,
    /// `(name, phone)`, when the backend knows it. The
    /// demo account has no number and invents none.
    fn self_contact(&self) -> Option<(String, String)> {
        None
    }

    /// Opens (creating the roster row when the session
    /// has none yet) the chat with this account itself
    /// and answers its id. The default refuses.
    fn open_self_chat(&mut self) -> BackendResult<ChatId> {
        Err(BackendError::Unsupported("message yourself"))
    }

    /// One owned render snapshot assembled from the port reads:
    /// every chat (archived included), every cached message,
    /// statuses, channels, communities, calls and settings.
    /// The clock is the newest row time, which keeps ordering
    /// and day labels stable for a backend with no clock of its
    /// own; backends that know better (the demo clock, the live
    /// wall clock) override this.
    fn snapshot(&self) -> DemoModel {
        assemble_snapshot(self, None)
    }
}

/// Assembles a render snapshot from any port's reads. `now`
/// overrides the clock; without it the newest row time stands,
/// which keeps ordering and day labels stable for a backend
/// with no clock of its own.
pub(crate) fn assemble_snapshot<B: BackendPort + ?Sized>(
    backend: &B,
    now: Option<i64>,
) -> DemoModel {
    let chats = backend.roster_chats();
    let detached_chat = backend.detached_chat();
    let mut messages: Vec<Message> = backend.all_messages(&chats);
    // The detached slot's messages ride the snapshot
    // beside the roster's: `all_messages` answers the
    // roster alone, so a send filed into the slot
    // before its first wire landing would otherwise
    // vanish from the conversation it was typed in.
    if let Some(detached) = &detached_chat {
        if !chats.iter().any(|chat| chat.id == detached.id) {
            messages.extend(backend.messages(detached.id).unwrap_or_default());
        }
    }
    let statuses = backend.statuses();
    let channels = backend.channels();
    let communities = backend.communities();
    let calls = backend.calls();
    let now = now.unwrap_or_else(|| {
        chats
            .iter()
            .map(|chat| chat.last_activity)
            .chain(messages.iter().map(|message| message.sent_at))
            .chain(statuses.iter().map(|status| status.posted_at))
            .chain(calls.iter().map(|call| call.started_at))
            .max()
            .unwrap_or(0)
    });
    let mut model = DemoModel::from_parts(
        chats,
        messages,
        statuses,
        backend.own_statuses(),
        channels,
        communities,
        calls,
        backend.labels(),
        backend.settings(),
        backend.drafts(),
        now,
    );
    model.set_detached_chat(detached_chat);
    model.set_meta_ai_chat_id(backend.meta_ai_chat_id());
    model
}

/// The label editor's name rule, shared by both shipped
/// backends (the egui `label_name_error`): trimmed,
/// non-empty, and not another label's name
/// case-insensitively. Answers the trimmed name.
pub(crate) fn validate_label_name(
    labels: &[Label],
    draft_id: Option<&str>,
    name: &str,
) -> BackendResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(BackendError::Invalid("labels.name_required"));
    }
    let folded = name.to_lowercase();
    let taken = labels.iter().any(|label| {
        Some(label.id.as_str()) != draft_id && label.name.trim().to_lowercase() == folded
    });
    if taken {
        return Err(BackendError::Invalid("labels.name_in_use"));
    }
    Ok(name.to_owned())
}

// ---------------------------------------------------------------------------
// Demo backend
// ---------------------------------------------------------------------------

/// [`BackendPort`] over the deterministic [`DemoModel`].
///
/// This is the spike's stand-in for the real session plus archive: the
/// same dataset every surface was sliced against, now behind the
/// contract a live adapter will implement. It starts connected and
/// queues [`BackendEvent::Connected`] so the shell's event routing is
/// exercised from the first frame.
/// The demo account's business data: labelled demo
/// fixtures behind the same port reads the live adapter
/// serves from the wire, so the business pages paint
/// real rows in demo and edits apply at once. Nothing
/// here pretends to sync.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DemoBusiness {
    own_profile: BusinessProfileState,
    categories: BusinessCategories,
    catalog: BusinessCatalog,
    /// The one demo chat that is a business, stamped by
    /// `from_model` against the roster's first direct chat;
    /// its profile and catalog below are the customer-side
    /// fixtures the info dock and catalog browsing paint.
    chat_id: Option<ChatId>,
    chat_profile: BusinessProfileState,
    chat_catalog: BusinessCatalog,
    quick_replies: Vec<QuickReply>,
    orders: Vec<BusinessOrderSummary>,
    order_loads: BTreeMap<String, BusinessOrderLoad>,
    next_quick_reply_id: u64,
}

impl DemoBusiness {
    /// No business data at all: both profiles stand
    /// unasked (Loading, never a fetched answer), so
    /// a default backend paints no demo shop, catalog
    /// or quick reply as if it were the account's.
    fn empty() -> Self {
        Self {
            own_profile: BusinessProfileState::Loading,
            categories: BusinessCategories::default(),
            catalog: BusinessCatalog::default(),
            chat_id: None,
            chat_profile: BusinessProfileState::Loading,
            chat_catalog: BusinessCatalog::default(),
            quick_replies: Vec::new(),
            orders: Vec::new(),
            order_loads: BTreeMap::new(),
            next_quick_reply_id: 1,
        }
    }

    fn demo() -> Self {
        let day = |day: &str, mode: &str, open: Option<u32>, close: Option<u32>| BusinessDayHours {
            day: day.to_owned(),
            mode: mode.to_owned(),
            open_minutes: open,
            close_minutes: close,
        };
        let product =
            |id: &str, name: &str, price: Option<i64>, availability: &str| BusinessProduct {
                id: id.to_owned(),
                name: Some(name.to_owned()),
                description: None,
                price_amount_1000: price,
                sale_amount_1000: None,
                price_currency: Some("USD".to_owned()),
                availability: Some(availability.to_owned()),
                hidden: false,
                image_url: None,
                image: None,
            };
        let beans = product("demo-beans", "Demo Arabica Beans 200g", Some(18_000), "IN_STOCK");
        let mug = product("demo-mug", "Demo Enamel Mug", Some(12_000), "IN_STOCK");
        let mut hidden = product("demo-hidden", "Demo Hidden Item", Some(5_000), "IN_STOCK");
        hidden.hidden = true;
        let cold_brew =
            product("demo-cold-brew", "Demo Cold Brew Bottle 250ml", Some(6_000), "IN_STOCK");
        Self {
            own_profile: BusinessProfileState::Loaded(BusinessProfile {
                description: "Demo business profile. Edits apply locally in demo mode.".to_owned(),
                email: Some("shop@demo.example".to_owned()),
                websites: vec!["https://demo.example".to_owned()],
                categories: vec![BusinessCategory {
                    id: "demo-cat-cafe".to_owned(),
                    name: "Cafe".to_owned(),
                }],
                address: Some("8 Demo Street, Springfield".to_owned()),
                hours_timezone: Some("Europe/London".to_owned()),
                hours: vec![
                    day("mon", "specific_hours", Some(480), Some(1020)),
                    day("tue", "specific_hours", Some(480), Some(1020)),
                    day("wed", "specific_hours", Some(480), Some(1020)),
                    day("thu", "specific_hours", Some(480), Some(1020)),
                    day("fri", "specific_hours", Some(480), Some(1020)),
                    day("sat", "specific_hours", Some(540), Some(840)),
                    day("sun", "closed", None, None),
                ],
            }),
            categories: BusinessCategories {
                categories: vec![
                    BusinessCategory { id: "demo-cat-cafe".to_owned(), name: "Cafe".to_owned() },
                    BusinessCategory {
                        id: "demo-cat-bakery".to_owned(),
                        name: "Bakery".to_owned(),
                    },
                ],
                loading: false,
                failed: None,
                landed: true,
            },
            catalog: BusinessCatalog {
                collections: Some(vec![BusinessCollection {
                    id: Some("demo-starter".to_owned()),
                    name: Some("Demo starter kits".to_owned()),
                    products: vec![beans.clone()],
                }]),
                products: vec![beans, cold_brew],
                landed: true,
                ..BusinessCatalog::default()
            },
            chat_id: None,
            chat_profile: BusinessProfileState::Loaded(BusinessProfile {
                description: "Demo shop profile. Browsing only in demo mode.".to_owned(),
                email: Some("hello@demo-shop.example".to_owned()),
                websites: vec!["https://demo-shop.example".to_owned()],
                categories: vec![BusinessCategory {
                    id: "demo-cat-bakery".to_owned(),
                    name: "Bakery".to_owned(),
                }],
                address: Some("12 Demo Street, Springfield".to_owned()),
                hours_timezone: Some("Europe/London".to_owned()),
                hours: vec![
                    day("mon", "specific_hours", Some(540), Some(1260)),
                    day("tue", "specific_hours", Some(540), Some(1260)),
                    day("wed", "specific_hours", Some(540), Some(1260)),
                    day("thu", "specific_hours", Some(540), Some(1260)),
                    day("fri", "specific_hours", Some(540), Some(1260)),
                    day("sat", "specific_hours", Some(540), Some(1260)),
                    day("sun", "closed", None, None),
                ],
            }),
            chat_catalog: BusinessCatalog {
                collections: Some(vec![BusinessCollection {
                    id: Some("demo-shop-picks".to_owned()),
                    name: Some("Demo shop picks".to_owned()),
                    products: vec![mug.clone()],
                }]),
                products: vec![mug, hidden],
                landed: true,
                ..BusinessCatalog::default()
            },
            quick_replies: vec![QuickReply {
                id: "demo-quick-thanks".to_owned(),
                shortcut: "thanks".to_owned(),
                message: "Thank you for your order.".to_owned(),
                keywords: vec!["demo".to_owned()],
                count: 0,
            }],
            orders: Vec::new(),
            order_loads: BTreeMap::new(),
            next_quick_reply_id: 1,
        }
    }

    /// Merges one profile delta with the contract's
    /// semantics, the fake backend's merge rule.
    fn apply_update(&mut self, update: BusinessProfileUpdate) {
        let BusinessProfileState::Loaded(profile) = &mut self.own_profile else {
            return;
        };
        if let Some(description) = update.description {
            profile.description = description.unwrap_or_default();
        }
        if let Some(email) = update.email {
            profile.email = email;
        }
        if let Some(address) = update.address {
            profile.address = address;
        }
        if let Some(websites) = update.websites {
            profile.websites = websites;
        }
        if let Some(categories) = update.categories {
            profile.categories = categories
                .iter()
                .map(|id| {
                    let name = profile
                        .categories
                        .iter()
                        .find(|c| &c.id == id)
                        .map(|c| c.name.clone())
                        .or_else(|| {
                            self.categories
                                .categories
                                .iter()
                                .find(|c| &c.id == id)
                                .map(|c| c.name.clone())
                        })
                        .unwrap_or_else(|| id.clone());
                    BusinessCategory { id: id.clone(), name }
                })
                .collect();
        }
        if let Some(hours) = update.hours {
            profile.hours_timezone = hours.timezone;
            profile.hours = hours.days;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoBackend {
    model: DemoModel,
    events: Vec<BackendEvent>,
    /// The next unkept expiry second standing, the
    /// sweep gate: `0` before the first sweep has
    /// read the model, `i64::MAX` when no timer
    /// stands, so a sweep ahead of the deadline is
    /// one comparison and never a model scan. A
    /// stale early deadline (a message kept or
    /// deleted since) costs one scan that recomputes
    /// it; an unkeep and a send into a disappearing
    /// chat pull it earlier at once, so it never
    /// stands late.
    next_expiry_at: i64,
    /// Minted label ids stay deterministic in demo.
    next_label_id: u64,
    business: DemoBusiness,
    /// Demo broadcast lists, applied locally; the live
    /// contract has no list write to mirror.
    broadcasts: Vec<BroadcastListInfo>,
    /// Demo privacy records by wire category.
    privacy: BTreeMap<String, PrivacyRecord>,
    /// Demo group management records by chat, seeded
    /// from each seeded group's member subtitle and
    /// written locally like the channel writes.
    groups: BTreeMap<ChatId, GroupInfo>,
    /// Demo channel-post reactions by post id; the demo
    /// stream's one standing post carries no reaction
    /// field of its own.
    channel_reactions: BTreeMap<String, String>,
    /// The conversation message standing as each owned
    /// channel's one demo stream post, by channel. The
    /// stream itself is the channel row's `last_post`
    /// words; this identity is what lets a conversation
    /// edit or delete move that post only when it edits
    /// or deletes the post itself, never an older one.
    /// A channel-side poll clears it: that post stands
    /// in the stream with no conversation message behind
    /// it.
    channel_stream_posts: BTreeMap<ChannelId, MessageId>,
    /// Demo local sticker favorites; the synced set
    /// stands empty in demo, no account syncs behind it.
    local_sticker_favorites: Vec<u64>,
    /// Labelled demo receipt history for the seeded own
    /// read message, in the same shape the live log
    /// answers, so Message info paints its sections in
    /// demo through the one port read.
    receipts: BTreeMap<MessageId, Vec<MessageReceipt>>,
    /// Demo contacts saved through the new-contact form,
    /// by dispatched number; the save stands locally and
    /// answers at once, never as a synced account fact.
    saved_contacts: BTreeMap<String, String>,
}

impl Default for DemoBackend {
    /// The empty backend, never the demo dataset: a
    /// default taken on the live path (the respawn
    /// stand-in, a reset) must paint no sample chats
    /// and claim no connection. Demo data stands
    /// only behind the explicit [`DemoBackend::demo`],
    /// and `from_model` seeds its demo records only
    /// for that labelled path, so the default builds
    /// its empty parts directly instead of routing
    /// through it.
    fn default() -> Self {
        Self {
            model: DemoModel::empty(),
            events: Vec::new(),
            next_expiry_at: 0,
            next_label_id: 1,
            business: DemoBusiness::empty(),
            broadcasts: Vec::new(),
            privacy: BTreeMap::new(),
            groups: BTreeMap::new(),
            channel_reactions: BTreeMap::new(),
            channel_stream_posts: BTreeMap::new(),
            local_sticker_favorites: Vec::new(),
            receipts: BTreeMap::new(),
            saved_contacts: BTreeMap::new(),
        }
    }
}

impl DemoBackend {
    #[must_use]
    pub fn demo() -> Self {
        Self::from_model(DemoModel::demo())
    }

    #[must_use]
    pub fn from_model(model: DemoModel) -> Self {
        let mut business = DemoBusiness::demo();
        // One labelled demo order against the first direct
        // chat, so the orders pages paint through the same
        // reads a live order message feeds.
        if let Some(chat) =
            model.chats().iter().find(|chat| chat.kind == crate::model::ChatKind::Direct)
        {
            business.chat_id = Some(chat.id);
            business.orders.push(BusinessOrderSummary {
                chat_id: chat.id,
                order_id: "demo-order-1".to_owned(),
                peer_name: chat.name.clone(),
                item_count: 3,
                total_amount_1000: 42_000,
                currency: "USD".to_owned(),
                status: "ACCEPTED".to_owned(),
                placed_minutes: chat.last_activity,
            });
        }
        let privacy = PrivacyCategory::ALL
            .into_iter()
            .map(|category| {
                (
                    category.wire().to_owned(),
                    PrivacyRecord { category, value: "all".to_owned(), exceptions: Vec::new() },
                )
            })
            .collect();
        // Seed each demo group's member record from its
        // subtitle names; You is the admin, so the
        // management pages paint through the same reads
        // a live fetch feeds.
        let mut groups: BTreeMap<ChatId, GroupInfo> = model
            .chats()
            .iter()
            .filter(|chat| chat.is_group())
            .map(|chat| {
                let members = chat
                    .subtitle
                    .split(", ")
                    .filter(|name| !name.is_empty())
                    .map(|name| GroupMember {
                        address: format!("demo:{name}"),
                        label: name.to_owned(),
                        admin: name == "You",
                        member_label: None,
                        chat_id: model
                            .chats()
                            .iter()
                            .find(|other| {
                                other.kind == crate::model::ChatKind::Direct && other.name == name
                            })
                            .map(|other| other.id),
                        is_self: name == "You",
                    })
                    .collect();
                (
                    chat.id,
                    GroupInfo {
                        members,
                        members_loaded: true,
                        own_admin: true,
                        permissions: GroupPermissions {
                            approval: Some(false),
                            announce: Some(false),
                            locked: Some(false),
                            member_add_admins_only: Some(false),
                            member_link_admins_only: Some(false),
                            no_frequently_forwarded: Some(false),
                            allow_admin_reports: Some(false),
                            limit_sharing: Some(false),
                        },
                        ..GroupInfo::default()
                    },
                )
            })
            .collect();
        // The first seeded group carries the approval
        // queue and one reported message, labelled demo
        // data in the same fields a live fetch fills, so
        // the review and reported pages paint in demo
        // the way the fake backend scripts them live.
        let seeded = model.chats().iter().find(|chat| chat.is_group()).map(|chat| chat.id);
        if let Some((chat_id, info)) =
            seeded.and_then(|chat_id| groups.get_mut(&chat_id).map(|info| (chat_id, info)))
        {
            info.permissions.approval = Some(true);
            info.join_requests = Some(vec![
                GroupJoinRequest {
                    address: "demo:Ava Thompson".to_owned(),
                    label: "Ava Thompson".to_owned(),
                },
                GroupJoinRequest {
                    address: "demo:David Kim".to_owned(),
                    label: "David Kim".to_owned(),
                },
            ]);
            let snippet = model
                .messages_for(chat_id)
                .iter()
                .find(|message| message.sender != crate::model::Sender::Me)
                .map(|message| {
                    let sender = match &message.sender {
                        crate::model::Sender::Other(name) => name.clone(),
                        crate::model::Sender::Me => "You".to_owned(),
                    };
                    (sender, message.body.clone())
                });
            let reporter = info
                .members
                .iter()
                .find(|member| !member.is_self)
                .map(|member| member.label.clone());
            info.reported = Some(match (snippet, reporter) {
                (Some(snippet), Some(reporter)) => {
                    vec![GroupReportedMessage { snippet: Some(snippet), reporters: vec![reporter] }]
                }
                _ => Vec::new(),
            });
        }
        // One labelled demo receipt history: the first
        // own read message in a direct chat carries its
        // sent, delivered and read receipts a minute
        // apart, actor-less the way a DM wire receipt
        // lands, so the panel derives the peer row.
        let mut receipts: BTreeMap<MessageId, Vec<MessageReceipt>> = BTreeMap::new();
        let seeded =
            model.chats().iter().filter(|chat| chat.kind == ChatKind::Direct).find_map(|chat| {
                model
                    .messages_for(chat.id)
                    .into_iter()
                    .find(|message| {
                        message.sender == Sender::Me && message.status == MessageStatus::Read
                    })
                    .map(|message| (message.id, message.sent_at))
            });
        if let Some((id, sent_at)) = seeded {
            receipts.insert(
                id,
                vec![
                    MessageReceipt { kind: ReceiptKind::Sent, at_minutes: sent_at, actor: None },
                    MessageReceipt {
                        kind: ReceiptKind::Delivered,
                        at_minutes: sent_at.saturating_add(1),
                        actor: None,
                    },
                    MessageReceipt {
                        kind: ReceiptKind::Read,
                        at_minutes: sent_at.saturating_add(2),
                        actor: None,
                    },
                ],
            );
        }
        Self {
            model,
            events: vec![BackendEvent::Connected],
            next_expiry_at: 0,
            next_label_id: 1,
            business,
            broadcasts: Vec::new(),
            privacy,
            groups,
            channel_reactions: BTreeMap::new(),
            channel_stream_posts: BTreeMap::new(),
            local_sticker_favorites: Vec::new(),
            receipts,
            saved_contacts: BTreeMap::new(),
        }
    }

    /// Read-only view of the underlying model for surfaces that have
    /// not moved to the port yet. New code goes through the trait;
    /// this exists so migration can happen surface by surface.
    #[must_use]
    pub fn model(&self) -> &DemoModel {
        &self.model
    }

    /// Hands the model back, for example when the shell still owns
    /// selection and draft state that the port does not model.
    #[must_use]
    pub fn into_model(self) -> DemoModel {
        self.model
    }

    /// Simulates an incoming message, the demo counterpart of a
    /// `MessageUpsert` arriving from the session. Unread grows unless
    /// the chat is open in the model, exactly as the model defines.
    pub fn simulate_incoming(
        &mut self,
        chat_id: ChatId,
        sender: &str,
        body: &str,
    ) -> BackendResult<MessageId> {
        self.require_chat(chat_id)?;
        if body.trim().is_empty() {
            return Err(BackendError::EmptyMessage);
        }
        let id =
            self.model.receive_message(chat_id, sender, body).ok_or(BackendError::EmptyMessage)?;
        self.stamp_send_expiry(chat_id, id);
        if let Some(message) = self.model.last_message(chat_id) {
            self.events.push(BackendEvent::MessageReceived {
                message: Box::new(message.clone()),
                // The demo clock is scripted, so a simulated
                // arrival is live by construction, the egui
                // fake-backend exemption.
                live: true,
                mentions_me: false,
            });
        }
        self.push_chat_upsert(chat_id);
        Ok(id)
    }

    fn require_chat(&self, id: ChatId) -> BackendResult<&Chat> {
        self.model.chat(id).ok_or(BackendError::UnknownChat(id))
    }

    fn push_chat_upsert(&mut self, id: ChatId) {
        if let Some(chat) = self.model.chat(id) {
            self.events.push(BackendEvent::ChatUpserted(chat.clone()));
        }
    }

    /// The words one conversation message stands as in
    /// a channel stream: its own body or caption when
    /// it carries one, else its preview label, so a
    /// caption-less photo, sticker, document or voice
    /// post still stands in the stream instead of
    /// blanking it. A view-once post stands by its
    /// sealed preview label alone; its caption never
    /// rides the channel row.
    fn channel_stream_body(message: &crate::model::Message) -> String {
        if message.view_once || message.body.trim().is_empty() {
            message.preview()
        } else {
            message.body.trim().to_owned()
        }
    }

    /// A post the owner sent from the channel roster
    /// chat's composer lands in the channel stream too:
    /// the demo stream is the one standing post, so the
    /// sent message takes that place and the channel
    /// row repaints, the live snapshot's preview merge
    /// in demo form. A chat no channel links moves
    /// nothing.
    fn note_channel_post(&mut self, chat_id: ChatId, message_id: MessageId) {
        let Some(body) = self.model.message(message_id).map(Self::channel_stream_body) else {
            return;
        };
        let last_activity = self.model.chat(chat_id).map(|chat| chat.last_activity);
        let Some(channel) =
            self.model.channels_mut().iter_mut().find(|channel| channel.chat_id == Some(chat_id))
        else {
            return;
        };
        channel.last_post = body;
        if let Some(at) = last_activity {
            channel.last_activity = at;
        }
        let channel_id = channel.id;
        let snapshot = channel.clone();
        self.channel_stream_posts.insert(channel_id, message_id);
        self.events.push(BackendEvent::ChannelUpdated(snapshot));
    }

    /// A conversation edit moves the stream only when
    /// the edited message is the post standing in it;
    /// editing an older post leaves the standing post
    /// whole, the way the live preview merge reads the
    /// roster's last message alone.
    fn note_channel_post_edit(&mut self, chat_id: ChatId, message_id: MessageId) {
        let Some(channel_id) = self
            .model
            .channels()
            .iter()
            .find(|channel| channel.chat_id == Some(chat_id))
            .map(|channel| channel.id)
        else {
            return;
        };
        if self.channel_stream_posts.get(&channel_id) != Some(&message_id) {
            return;
        }
        self.note_channel_post(chat_id, message_id);
    }

    /// Deleting the message standing in the stream
    /// moves the stream back to the owner's previous
    /// post still standing in the roster chat, or
    /// clears it when none remains, the live preview
    /// recompute in demo form. Deleting any other
    /// message moves nothing.
    fn note_channel_post_delete(&mut self, chat_id: ChatId, message_id: MessageId) {
        let Some(channel_id) = self
            .model
            .channels()
            .iter()
            .find(|channel| channel.chat_id == Some(chat_id))
            .map(|channel| channel.id)
        else {
            return;
        };
        if self.channel_stream_posts.get(&channel_id) != Some(&message_id) {
            return;
        }
        let fallback = self
            .model
            .messages_for(chat_id)
            .into_iter()
            .rev()
            .find(|message| message.sender == Sender::Me && !message.deleted)
            .map(|message| (message.id, Self::channel_stream_body(message)));
        let last_activity = self.model.chat(chat_id).map(|chat| chat.last_activity);
        let Some(channel) =
            self.model.channels_mut().iter_mut().find(|channel| channel.id == channel_id)
        else {
            return;
        };
        match fallback {
            Some((fallback_id, body)) => {
                channel.last_post = body;
                self.channel_stream_posts.insert(channel_id, fallback_id);
            }
            None => {
                channel.last_post.clear();
                self.channel_stream_posts.remove(&channel_id);
            }
        }
        if let Some(at) = last_activity {
            channel.last_activity = at;
        }
        let snapshot = channel.clone();
        self.events.push(BackendEvent::ChannelUpdated(snapshot));
    }

    /// Pulls the sweep deadline earlier to one
    /// message's expiry: the gate never stands late
    /// behind a timer that just landed or re-armed.
    /// A kept message and a message with no timer
    /// name no deadline.
    fn note_expiry_candidate(&mut self, expires_at: i64, kept: bool) {
        if !kept && expires_at > 0 && (self.next_expiry_at == 0 || expires_at < self.next_expiry_at)
        {
            self.next_expiry_at = expires_at;
        }
    }

    /// Stamps a just-filed demo message with its
    /// chat's disappearing timer on the wall clock,
    /// the live echo rule: the demo model's own
    /// clock is the fixture's, so the stamp reads
    /// real time here or the sweep would take a
    /// fresh send at once. A chat with no timer and
    /// a view-once message stamp nothing.
    fn stamp_send_expiry(&mut self, chat_id: ChatId, message_id: MessageId) {
        let secs = self.model.chat(chat_id).map_or(0, |chat| chat.disappearing_secs);
        if secs == 0 {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX));
        if let Some(message) = self.model.message_mut(message_id) {
            if message.view_once {
                return;
            }
            message.expires_at = now.saturating_add(i64::from(secs));
            let expires_at = message.expires_at;
            self.note_expiry_candidate(expires_at, false);
        }
    }

    /// The demo post gate: the audience the record
    /// computes from the demo contacts must name
    /// somebody, the composer's no-recipients refusal.
    fn require_status_audience(&self) -> BackendResult<()> {
        let contacts: Vec<String> =
            self.status_contacts().into_iter().map(|contact| contact.id).collect();
        if self.model.status_audience().recipients(&contacts).is_empty() {
            return Err(BackendError::Invalid("updates.no_recipients"));
        }
        Ok(())
    }
}

impl BackendPort for DemoBackend {
    fn chats(&self, filter: ChatFilter, query: &str) -> Vec<Chat> {
        // Same predicate and ordering as DemoModel::visible_chats, but
        // parameterised: the port must not mutate the model's own
        // filter and search state to answer a read. The
        // token rule and the archived-under-search rule
        // ride the model's own matcher, so the port and
        // the painted list cannot disagree.
        let tokens = crate::model::search_tokens(query);
        // One pass over the cache answers the phantom
        // gate and the body half of the search for the
        // whole roster, the painted list's own rule.
        let phantom_messaged = self.model.phantom_messaged_ids();
        let masked = (!tokens.is_empty() && tokens.len() <= 64).then(|| {
            (self.model.body_token_masks(&tokens), self.model.last_messages_by_chat())
        });
        let mut visible: Vec<Chat> = self
            .model
            .chats()
            .iter()
            .filter(|chat| !chat.is_phantom() || phantom_messaged.contains(&chat.id))
            .filter(|chat| filter.matches_search(chat, !tokens.is_empty()))
            .filter(|chat| match &masked {
                Some((masks, lasts)) => crate::model::chat_matches_search_masked(
                    chat,
                    &tokens,
                    lasts.get(&chat.id).copied(),
                    masks.get(&chat.id).copied().unwrap_or(0),
                ),
                None => tokens.is_empty() || self.model.chat_matches_search(chat, &tokens),
            })
            .cloned()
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

    fn roster_chats(&self) -> Vec<Chat> {
        self.model.chats().to_vec()
    }

    fn chat(&self, id: ChatId) -> BackendResult<Chat> {
        self.require_chat(id).cloned()
    }

    fn unread_badge_count(&self) -> u32 {
        self.model.unread_badge_count()
    }

    fn archived_count(&self) -> usize {
        self.model.archived_count()
    }

    fn mark_read(&mut self, id: ChatId) -> BackendResult<()> {
        self.require_chat(id)?;
        self.model.mark_read(id);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn mark_unread(&mut self, id: ChatId) -> BackendResult<()> {
        self.require_chat(id)?;
        self.model.mark_unread(id);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn set_archived(&mut self, id: ChatId, archived: bool) -> BackendResult<()> {
        if self.require_chat(id)?.archived == archived {
            return Ok(());
        }
        self.model.set_archived(id, archived);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn set_muted(&mut self, id: ChatId, muted: bool) -> BackendResult<()> {
        if self.require_chat(id)?.muted == muted {
            return Ok(());
        }
        self.model.set_muted(id, muted);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn mute_chat_for(
        &mut self,
        id: ChatId,
        _choice: crate::rowmenu::MuteChoice,
    ) -> BackendResult<()> {
        self.require_chat(id)?;
        self.model.set_muted(id, true);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn set_pinned(&mut self, id: ChatId, pinned: bool) -> BackendResult<()> {
        if self.require_chat(id)?.pinned == pinned {
            return Ok(());
        }
        if pinned
            && self.model.chats().iter().filter(|chat| chat.pinned).count() >= MAX_PINNED_CHATS
        {
            return Err(BackendError::PinLimitReached);
        }
        self.model.toggle_pinned(id);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn set_favorite(&mut self, id: ChatId, favorite: bool) -> BackendResult<()> {
        if self.require_chat(id)?.favorite == favorite {
            return Ok(());
        }
        self.model.toggle_favorite(id);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn set_locked(&mut self, id: ChatId, locked: bool) -> BackendResult<()> {
        if self.require_chat(id)?.locked == locked {
            return Ok(());
        }
        self.model.set_locked(id, locked);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn set_blocked(&mut self, id: ChatId, blocked: bool) -> BackendResult<()> {
        if self.require_chat(id)?.blocked == blocked {
            return Ok(());
        }
        self.model.set_blocked(id, blocked);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn blocked_contacts(&self) -> Vec<BlockedContact> {
        self.model
            .chats()
            .iter()
            .filter(|chat| chat.blocked && chat.kind == crate::model::ChatKind::Direct)
            .map(|chat| BlockedContact {
                chat_id: chat.id,
                name: chat.name.clone(),
                detail: chat.subtitle.clone(),
            })
            .collect()
    }

    fn remove_contact(&mut self, id: ChatId) -> BackendResult<()> {
        if !self.require_chat(id)?.saved {
            return Ok(());
        }
        self.model.set_saved(id, false);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn save_contact(
        &mut self,
        phone: &str,
        full_name: &str,
        _first_name: &str,
        _save_on_primary: bool,
    ) -> BackendResult<()> {
        // The demo save stands in the local saved set
        // under the dispatched number and answers at
        // once. No roster chat is invented behind it and
        // the lookup after it still refuses, the demo
        // directory rule.
        self.saved_contacts.insert(phone.to_owned(), full_name.to_owned());
        self.events.push(BackendEvent::ContactSaved { phone: phone.to_owned() });
        Ok(())
    }

    fn set_disappearing_timer(&mut self, id: ChatId, secs: u32) -> BackendResult<()> {
        if self.require_chat(id)?.disappearing_secs == secs {
            return Ok(());
        }
        self.model.set_disappearing_secs(id, secs);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn set_typing(&mut self, chat_id: ChatId, _typing: bool) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        Ok(())
    }

    fn set_own_presence(&mut self, _available: bool) -> BackendResult<()> {
        Ok(())
    }

    fn set_presence_watch(&mut self, chat_id: Option<ChatId>) -> BackendResult<()> {
        if let Some(id) = chat_id {
            self.require_chat(id)?;
        }
        Ok(())
    }

    fn local_sticker_favorites(&self) -> Vec<u64> {
        self.local_sticker_favorites.clone()
    }

    fn set_local_sticker_favorite(&mut self, id: u64, favorite: bool) -> BackendResult<()> {
        let standing = self.local_sticker_favorites.contains(&id);
        if standing == favorite {
            return Ok(());
        }
        if favorite {
            self.local_sticker_favorites.push(id);
        } else {
            self.local_sticker_favorites.retain(|held| *held != id);
        }
        self.events.push(BackendEvent::StickerFavoritesChanged);
        Ok(())
    }

    fn clear_chat(&mut self, id: ChatId, keep_starred: bool) -> BackendResult<()> {
        // A channel is never cleared from the chat list:
        // it lives in the Channels list, the egui rule.
        if self.require_chat(id)?.is_channel() {
            return Err(BackendError::Unsupported("clearing a channel chat"));
        }
        self.model.clear_chat(id, keep_starred);
        self.events.push(BackendEvent::ChatCleared(id));
        self.push_chat_upsert(id);
        Ok(())
    }

    fn delete_chat(&mut self, id: ChatId) -> BackendResult<()> {
        if self.require_chat(id)?.is_channel() {
            return Err(BackendError::Unsupported("deleting a channel chat"));
        }
        self.model.delete_chat(id);
        self.events.push(BackendEvent::ChatDeleted(id));
        Ok(())
    }

    fn leave_group(&mut self, id: ChatId) -> BackendResult<()> {
        if !self.require_chat(id)?.is_group() {
            return Err(BackendError::Unsupported("leave group"));
        }
        self.model.set_archived(id, true);
        self.push_chat_upsert(id);
        Ok(())
    }

    fn messages(&self, chat_id: ChatId) -> BackendResult<Vec<Message>> {
        self.require_chat(chat_id)?;
        Ok(self.model.messages_for(chat_id).into_iter().cloned().collect())
    }

    fn message_receipts(&self, id: MessageId) -> Vec<MessageReceipt> {
        self.receipts.get(&id).cloned().unwrap_or_default()
    }

    fn send_message(
        &mut self,
        chat_id: ChatId,
        body: &str,
        reply_to: Option<MessageId>,
        mentions: &[String],
    ) -> BackendResult<MessageId> {
        self.require_chat(chat_id)?;
        if body.trim().is_empty() {
            return Err(BackendError::EmptyMessage);
        }
        if let Some(target) = reply_to {
            match self.model.message(target) {
                Some(message) if message.chat_id == chat_id => {}
                _ => return Err(BackendError::UnknownMessage(target)),
            }
        }
        let had_draft = !self.model.draft(chat_id).is_empty();
        let id =
            self.model.send_reply_to(chat_id, body, reply_to).ok_or(BackendError::EmptyMessage)?;
        self.stamp_send_expiry(chat_id, id);
        if !mentions.is_empty() {
            // The demo echo paints the picked spans as
            // mentions, the live echo's display rule: each
            // address resolves to its roster label, and
            // only the standing occurrence paints.
            let labels: Vec<(String, String)> = mentions
                .iter()
                .map(|address| {
                    let label = self
                        .groups
                        .get(&chat_id)
                        .and_then(|info| {
                            info.members.iter().find(|member| &member.address == address)
                        })
                        .map(|member| member.label.clone())
                        .unwrap_or_else(|| address.split('@').next().unwrap_or(address).to_owned());
                    (address.clone(), label)
                })
                .collect();
            if let Some(message) = self.model.message_mut(id) {
                let mut spans = Vec::new();
                for (address, label) in &labels {
                    let user = address.split('@').next().unwrap_or(address);
                    for text in [format!("@{label}"), format!("@{user}")] {
                        if let Some(at) =
                            message.body.match_indices(&text).map(|(at, _)| at).find(|at| {
                                !spans
                                    .iter()
                                    .any(|span: &crate::model::MentionSpan| span.range.start == *at)
                            })
                        {
                            spans.push(crate::model::MentionSpan::new(
                                text.clone(),
                                at..at + text.len(),
                            ));
                            break;
                        }
                    }
                }
                spans.sort_by_key(|span| span.range.start);
                message.mention_spans = spans;
            }
        }
        if had_draft {
            self.events.push(BackendEvent::DraftChanged { chat_id, draft: String::new() });
        }
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post(chat_id, id);
        Ok(id)
    }

    fn send_comment(
        &mut self,
        chat_id: ChatId,
        parent: MessageId,
        body: &str,
    ) -> BackendResult<MessageId> {
        self.require_chat(chat_id)?;
        if body.trim().is_empty() {
            return Err(BackendError::EmptyMessage);
        }
        // Only a community announcement group takes a
        // comment; a plain group, a subgroup or a
        // direct chat refuses by name instead of
        // filing an ordinary message.
        if !self.model.is_announcement_chat(chat_id) {
            return Err(BackendError::Invalid("backend.comments_community_announcement"));
        }
        match self.model.message(parent) {
            Some(post) if post.chat_id == chat_id => {}
            _ => return Err(BackendError::UnknownMessage(parent)),
        }
        let had_draft = !self.model.draft(chat_id).is_empty();
        let id =
            self.model.send_comment_to(chat_id, parent, body).ok_or(BackendError::EmptyMessage)?;
        self.stamp_send_expiry(chat_id, id);
        if had_draft {
            self.events.push(BackendEvent::DraftChanged { chat_id, draft: String::new() });
        }
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        Ok(id)
    }

    fn resend_failed_message(&mut self, id: MessageId) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        // The demo echo settles at once, the demo send
        // rule: only a failed own message of a kind
        // whose payload the echo retains resends, and
        // it lands Sent on the same bubble.
        if message.sender != Sender::Me
            || message.status != MessageStatus::Failed
            || message.deleted
            || !matches!(
                message.kind,
                crate::model::MessageKind::Text
                    | crate::model::MessageKind::Location
                    | crate::model::MessageKind::Contact
            )
        {
            return Err(BackendError::Invalid("backend.message_not_resendable"));
        }
        let chat_id = message.chat_id;
        if let Some(message) = self.model.message_mut(id) {
            message.status = MessageStatus::Sent;
        }
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        Ok(())
    }

    fn delete_message(&mut self, id: MessageId) -> BackendResult<()> {
        let chat_id = self
            .model
            .chats()
            .iter()
            .find_map(|chat| {
                self.model
                    .messages_for(chat.id)
                    .iter()
                    .find(|message| message.id == id)
                    .map(|message| message.chat_id)
            })
            .ok_or(BackendError::UnknownMessage(id))?;
        self.model.delete_message(id);
        self.events.push(BackendEvent::MessageDeleted { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post_delete(chat_id, id);
        Ok(())
    }

    fn delete_message_for_everyone(&mut self, id: MessageId) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if message.deleted {
            return Err(BackendError::Invalid("backend.message_already_deleted"));
        }
        let chat_id = message.chat_id;
        self.model.delete_for_everyone(id);
        self.events.push(BackendEvent::MessageRevoked { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post_delete(chat_id, id);
        Ok(())
    }

    fn set_message_pinned(
        &mut self,
        id: MessageId,
        pinned: bool,
        _duration: PinDuration,
    ) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if pinned && message.deleted {
            return Err(BackendError::Invalid("backend.deleted_message_not_pinnable"));
        }
        if message.pinned == pinned {
            return Ok(());
        }
        let chat_id = message.chat_id;
        self.model.set_pinned(id, pinned);
        self.events.push(BackendEvent::MessagePinChanged { chat_id, message_id: id, pinned });
        Ok(())
    }

    fn send_poll(
        &mut self,
        chat_id: ChatId,
        question: &str,
        options: &[String],
        _multiple: bool,
    ) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        let filled: Vec<&str> = options
            .iter()
            .map(|option| option.trim())
            .filter(|option| !option.is_empty())
            .collect();
        if question.trim().is_empty() || filled.len() < 2 {
            return Err(BackendError::Invalid("poll.error_needs_question_and_options"));
        }
        let labels: Vec<String> = filled.iter().map(|label| (*label).to_owned()).collect();
        let id = self
            .model
            .send_poll_to(chat_id, question, &labels, _multiple)
            .ok_or(BackendError::EmptyMessage)?;
        self.stamp_send_expiry(chat_id, id);
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post(chat_id, id);
        Ok(())
    }

    fn create_event(&mut self, chat_id: ChatId, fields: &EventDraftFields) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        if fields.name.trim().is_empty() {
            return Err(BackendError::Invalid("event.error_name"));
        }
        if fields.end_wall_minutes.is_some_and(|end| end <= fields.start_wall_minutes) {
            return Err(BackendError::Invalid("event.error_end"));
        }
        let id = self
            .model
            .send_event_to(chat_id, demo_event_standing(fields, false))
            .ok_or(BackendError::EmptyMessage)?;
        self.stamp_send_expiry(chat_id, id);
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post(chat_id, id);
        Ok(())
    }

    fn vote_poll(&mut self, id: MessageId, option: usize) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        let chat_id = message.chat_id;
        if message.deleted || !self.model.vote_poll(id, option) {
            return Err(BackendError::Invalid("backend.poll_not_votable"));
        }
        self.events.push(BackendEvent::MessageChanged { chat_id, message_id: id });
        Ok(())
    }

    fn answer_interactive(&mut self, id: MessageId, choice: usize) -> BackendResult<MessageId> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        let chat_id = message.chat_id;
        if message.deleted || message.is_outgoing() {
            return Err(BackendError::Invalid("backend.interactive_not_answerable"));
        }
        // The label the echo carries: the chosen
        // button or row, or a carousel card label,
        // which has no wire id to answer with and so
        // rides the text fallback in demo as live.
        let label = match &message.interactive {
            Some(crate::model::InteractiveMessage::Buttons { buttons, .. }) => {
                let button = buttons
                    .get(choice)
                    .ok_or(BackendError::Invalid("backend.interactive_not_answerable"))?;
                if button.action.is_some() {
                    return Err(BackendError::Invalid("backend.interactive_not_answerable"));
                }
                button.text.clone()
            }
            Some(interactive) => match interactive.choice(choice) {
                Some((_, _, label, _, _)) => label.to_owned(),
                None => match interactive {
                    crate::model::InteractiveMessage::Carousel { cards } => cards
                        .iter()
                        .flat_map(|card| &card.buttons)
                        .nth(choice)
                        .cloned()
                        .ok_or(BackendError::Invalid("backend.interactive_not_answerable"))?,
                    _ => return Err(BackendError::Invalid("backend.interactive_not_answerable")),
                },
            },
            None => return Err(BackendError::Invalid("backend.interactive_not_answerable")),
        };
        if label.trim().is_empty() {
            return Err(BackendError::Invalid("backend.interactive_not_answerable"));
        }
        let echo = self
            .model
            .send_reply_to(chat_id, &label, Some(id))
            .ok_or(BackendError::Invalid("backend.interactive_not_answerable"))?;
        self.stamp_send_expiry(chat_id, echo);
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: echo });
        self.push_chat_upsert(chat_id);
        Ok(echo)
    }

    fn respond_event(
        &mut self,
        id: MessageId,
        response: EventRsvp,
        guests: i32,
    ) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        let chat_id = message.chat_id;
        if message.deleted || !self.model.respond_event(id, response, guests) {
            return Err(BackendError::Invalid("backend.event_not_answerable"));
        }
        self.events.push(BackendEvent::MessageChanged { chat_id, message_id: id });
        Ok(())
    }

    fn edit_event(
        &mut self,
        id: MessageId,
        fields: &EventDraftFields,
        canceled: bool,
    ) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        let chat_id = message.chat_id;
        if fields.name.trim().is_empty() {
            return Err(BackendError::Invalid("event.error_name"));
        }
        if fields.end_wall_minutes.is_some_and(|end| end <= fields.start_wall_minutes) {
            return Err(BackendError::Invalid("event.error_end"));
        }
        if message.deleted || !self.model.edit_event(id, demo_event_standing(fields, canceled)) {
            return Err(BackendError::Invalid("backend.event_not_editable"));
        }
        self.events.push(BackendEvent::MessageChanged { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post_edit(chat_id, id);
        Ok(())
    }

    fn send_media(&mut self, chat_id: ChatId, media: &OutgoingMedia) -> BackendResult<MessageId> {
        self.require_chat(chat_id)?;
        if media.data.is_empty() {
            return Err(BackendError::Invalid("backend.attachment_empty"));
        }
        if media.kind == OutgoingMediaKind::Voice {
            // The demo voice bubble with the recorded
            // length and waveform, the egui demo send;
            // the bytes themselves are not stored, a
            // note is not a photo.
            let waveform = media.waveform.clone().map(std::sync::Arc::from);
            let id = self
                .model
                .send_voice_to(chat_id, media.seconds, waveform)
                .ok_or(BackendError::UnknownChat(chat_id))?;
            self.stamp_send_expiry(chat_id, id);
            self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
            self.push_chat_upsert(chat_id);
            self.note_channel_post(chat_id, id);
            return Ok(id);
        }
        let (kind, body) = match media.kind {
            OutgoingMediaKind::Photo => {
                (crate::model::MessageKind::Image, media.caption.trim().to_owned())
            }
            // A sent sticker files as a sticker, no
            // caption, the live echo's split whole.
            OutgoingMediaKind::Sticker => (crate::model::MessageKind::Sticker, String::new()),
            OutgoingMediaKind::Video | OutgoingMediaKind::Gif => {
                (crate::model::MessageKind::Video, media.caption.trim().to_owned())
            }
            OutgoingMediaKind::Voice => unreachable!("voice sends file above"),
            // The caption is the body and the file name
            // rides `document_name` below, the received
            // message's split.
            OutgoingMediaKind::Document => {
                (crate::model::MessageKind::Document, media.caption.trim().to_owned())
            }
            OutgoingMediaKind::Audio => {
                (crate::model::MessageKind::Audio, media.caption.trim().to_owned())
            }
        };
        // The sent pixels paint the demo bubble at once,
        // the egui demo sticker's texture carry-over;
        // view-once stores none, the model rule. A video
        // carries no poster pixels here: its bytes are
        // the moving picture, filed as the local source
        // the viewer plays, never as a fake poster.
        let is_video = kind == crate::model::MessageKind::Video;
        // Only the image kinds paint their sent bytes;
        // a document or audio file's bytes are the
        // file itself, never a preview image, the live
        // echo's rule.
        let bytes: Option<crate::model::PhotoBytes> =
            matches!(media.kind, OutgoingMediaKind::Photo | OutgoingMediaKind::Sticker)
                .then(|| std::sync::Arc::from(media.data.as_slice()));
        let id = self
            .model
            .send_typed_to(chat_id, kind, &body, bytes, media.view_once)
            .ok_or(BackendError::UnknownChat(chat_id))?;
        if matches!(media.kind, OutgoingMediaKind::Document | OutgoingMediaKind::Audio) {
            if let Some(message) = self.model.message_mut(id) {
                message.document_name =
                    media.file_name.clone().filter(|name| !name.trim().is_empty());
                message.document_size_bytes = media.data.len() as u64;
                if media.kind == OutgoingMediaKind::Audio {
                    message.voice_secs = media.seconds;
                }
            }
        }
        if is_video && !media.view_once {
            if let Some(message) = self.model.message_mut(id) {
                message.video_secs = media.seconds;
                message.video_size_bytes = media.data.len() as u64;
                message.gif_playback = media.kind == OutgoingMediaKind::Gif;
                message.video_source = Some(crate::model::FetchedVideoSource::Bytes(
                    std::sync::Arc::from(media.data.as_slice()),
                ));
            }
        }
        self.stamp_send_expiry(chat_id, id);
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post(chat_id, id);
        Ok(id)
    }

    fn send_location(
        &mut self,
        chat_id: ChatId,
        name: &str,
        latitude: f64,
        longitude: f64,
    ) -> BackendResult<MessageId> {
        self.require_chat(chat_id)?;
        if !latitude.is_finite()
            || !longitude.is_finite()
            || !(-90.0..=90.0).contains(&latitude)
            || !(-180.0..=180.0).contains(&longitude)
        {
            return Err(BackendError::Invalid("attach.location_needs_numbers"));
        }
        let id = self
            .model
            .send_typed_to(chat_id, crate::model::MessageKind::Location, name.trim(), None, false)
            .ok_or(BackendError::UnknownChat(chat_id))?;
        self.stamp_send_expiry(chat_id, id);
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post(chat_id, id);
        Ok(id)
    }

    fn send_contact(
        &mut self,
        chat_id: ChatId,
        name: &str,
        phone: &str,
    ) -> BackendResult<MessageId> {
        self.require_chat(chat_id)?;
        if name.trim().is_empty() || !phone.chars().any(|ch| ch.is_ascii_digit()) {
            return Err(BackendError::Invalid("backend.contact_name_phone_required"));
        }
        let id =
            self.model.send_contact_to(chat_id, name, phone).ok_or(BackendError::EmptyMessage)?;
        self.stamp_send_expiry(chat_id, id);
        self.events.push(BackendEvent::MessageSent { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post(chat_id, id);
        Ok(id)
    }

    fn forward_message(&mut self, id: MessageId, to: ChatId) -> BackendResult<()> {
        let original = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if original.view_once {
            return Err(BackendError::Invalid("backend.view_once_not_forwardable"));
        }
        if original.deleted {
            return Err(BackendError::Invalid("backend.message_deleted"));
        }
        self.require_chat(to)?;
        let copy = self.model.forward_message_to(id, to).ok_or(BackendError::UnknownMessage(id))?;
        self.stamp_send_expiry(to, copy);
        self.events.push(BackendEvent::MessageSent { chat_id: to, message_id: copy });
        self.push_chat_upsert(to);
        self.note_channel_post(to, copy);
        Ok(())
    }

    fn download_media(&mut self, id: MessageId) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if message.view_once {
            return Err(BackendError::Invalid("backend.view_once_not_savable"));
        }
        // The demo session holds no media file to save,
        // the egui demo download's own refusal.
        Err(BackendError::Invalid("backend.media_unavailable_session"))
    }

    fn request_carousel_card_images(&mut self, ids: &[MessageId]) -> BackendResult<()> {
        // The demo fetch answers at once with its
        // labelled fixture pictures, the same bytes
        // the seeded first row carries embedded, so a
        // byte-less fetchable card upgrades from its
        // placeholder exactly as a live answer lands.
        // Fetch-once falls out of the bytes standing:
        // a landed card is never asked about again,
        // and the shared budget bounds one ask.
        let mut budget = CAROUSEL_CARD_FETCH_BUDGET;
        for id in ids {
            if budget == 0 {
                break;
            }
            let Some(message) = self.model.message_mut(*id) else {
                continue;
            };
            if message.deleted || message.view_once {
                continue;
            }
            let chat_id = message.chat_id;
            let Some(crate::model::InteractiveMessage::Carousel { cards }) =
                &mut message.interactive
            else {
                continue;
            };
            let mut landed = false;
            for (index, card) in cards.iter_mut().take(10).enumerate() {
                if budget == 0 {
                    break;
                }
                if card.thumbnail.is_none() && card.image_fetchable {
                    card.thumbnail = Some(std::sync::Arc::from(
                        if index % 2 == 0 {
                            crate::model::DEMO_MEDIA_PHOTO_JPEG
                        } else {
                            crate::model::DEMO_MEDIA_VIDEO_POSTER_JPEG
                        },
                    ));
                    budget -= 1;
                    landed = true;
                }
            }
            if landed {
                self.events.push(BackendEvent::MessageChanged { chat_id, message_id: *id });
                self.push_chat_upsert(chat_id);
            }
        }
        Ok(())
    }

    fn edit_message(&mut self, id: MessageId, new_body: &str) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if new_body.trim().is_empty() {
            return Err(BackendError::EmptyMessage);
        }
        let chat_id = message.chat_id;
        self.model.edit_message(id, new_body.trim());
        self.events.push(BackendEvent::MessageEdited { chat_id, message_id: id });
        self.push_chat_upsert(chat_id);
        self.note_channel_post_edit(chat_id, id);
        Ok(())
    }

    fn set_recording(&mut self, chat_id: ChatId, _recording: bool) -> BackendResult<()> {
        // No peer stands behind the demo roster, so the
        // recording state has nowhere to go; accepting
        // keeps the composer's lifecycle whole.
        self.require_chat(chat_id)?;
        Ok(())
    }

    fn mark_voice_played(&mut self, id: MessageId) -> BackendResult<()> {
        if self.model.message(id).is_none() {
            return Err(BackendError::UnknownMessage(id));
        }
        self.model.mark_voice_played(id);
        Ok(())
    }

    fn fetch_voice(&mut self, id: MessageId) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if message.view_once {
            return Err(BackendError::Invalid("view_once.voice"));
        }
        // Demo notes are scripted fixtures with no audio
        // behind them; that is said plainly instead of
        // animating a playhead over nothing, the egui
        // demo rule. A note recorded in this session
        // plays from the shell's own byte cache and
        // never reaches this fetch.
        Err(BackendError::Invalid("voice.demo_unavailable"))
    }

    fn fetch_video(&mut self, id: MessageId) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if message.kind != crate::model::MessageKind::Video {
            return Err(BackendError::Invalid("backend.message_not_video"));
        }
        if message.view_once {
            return Err(BackendError::Invalid("view_once.video"));
        }
        if message.video_source.is_some() {
            // Already here (sent in this session): the
            // viewer starts from the model, no fetch.
            self.events.push(BackendEvent::VideoReady { message_id: id });
            return Ok(());
        }
        // Demo fixtures carry no video bytes behind the
        // poster; said plainly instead of animating a
        // transport over nothing, the voice rule.
        Err(BackendError::Invalid("video.demo_unavailable"))
    }

    fn set_message_starred(&mut self, id: MessageId, starred: bool) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if message.starred == starred {
            return Ok(());
        }
        let chat_id = message.chat_id;
        self.model.set_starred(id, starred);
        self.events.push(BackendEvent::MessageStarChanged { chat_id, message_id: id, starred });
        Ok(())
    }

    fn set_message_kept(&mut self, id: MessageId, kept: bool) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if message.expires_at == 0 || message.view_once {
            return Err(BackendError::Invalid("backend.message_not_disappearing"));
        }
        if message.kept == kept {
            return Ok(());
        }
        let chat_id = message.chat_id;
        let expires_at = message.expires_at;
        self.model.set_kept(id, kept);
        // Unkeeping re-arms the timer the kept
        // standing exempted: the sweep gate pulls
        // earlier at once, never late.
        self.note_expiry_candidate(expires_at, kept);
        self.events.push(BackendEvent::MessageKeepChanged { chat_id, message_id: id, kept });
        Ok(())
    }

    fn set_message_reaction(&mut self, id: MessageId, reaction: Option<&str>) -> BackendResult<()> {
        let message = self.model.message(id).ok_or(BackendError::UnknownMessage(id))?;
        if message.deleted {
            return Err(BackendError::Invalid("backend.deleted_message_not_reactable"));
        }
        if match (message.my_reaction.as_deref(), reaction) {
            (Some(mine), Some(next)) => same_reaction(mine, next),
            (mine, next) => mine == next,
        } {
            return Ok(());
        }
        let chat_id = message.chat_id;
        self.model.set_reaction(id, reaction);
        self.events.push(BackendEvent::MessageReactionChanged {
            chat_id,
            message_id: id,
            reaction: reaction.map(str::to_owned),
        });
        Ok(())
    }

    fn draft(&self, chat_id: ChatId) -> BackendResult<String> {
        self.require_chat(chat_id)?;
        Ok(self.model.draft(chat_id).to_owned())
    }

    fn drafts(&self) -> BTreeMap<ChatId, String> {
        self.model.drafts().clone()
    }

    fn set_draft(&mut self, chat_id: ChatId, draft: &str) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        if self.model.draft(chat_id) == draft {
            return Ok(());
        }
        self.model.set_draft(chat_id, draft);
        self.events.push(BackendEvent::DraftChanged { chat_id, draft: draft.to_owned() });
        Ok(())
    }

    fn search_messages(&self, query: &str) -> Vec<SearchHit> {
        self.model
            .search_messages(query)
            .into_iter()
            .map(|message| SearchHit {
                chat_id: message.chat_id,
                chat_name: self
                    .model
                    .chat(message.chat_id)
                    .map_or_else(String::new, |chat| chat.name.clone()),
                message: message.clone(),
            })
            .collect()
    }

    fn search_messages_on(&self, query: &str, day: Option<i64>) -> Vec<SearchHit> {
        if query.trim().is_empty() {
            // Jump to date: the day's messages whole.
            return match day {
                None => Vec::new(),
                Some(day) => self
                    .model
                    .messages_on_day(day)
                    .into_iter()
                    .map(|message| SearchHit {
                        chat_id: message.chat_id,
                        chat_name: self
                            .model
                            .chat(message.chat_id)
                            .map_or_else(String::new, |chat| chat.name.clone()),
                        message: message.clone(),
                    })
                    .collect(),
            };
        }
        self.search_messages(query)
            .into_iter()
            .filter(|hit| day.is_none_or(|day| hit.message.sent_at.div_euclid(24 * 60) == day))
            .collect()
    }

    fn starred_messages(&self) -> Vec<SearchHit> {
        let mut hits = Vec::new();
        for chat in self.model.chats() {
            for message in self.model.messages_for(chat.id) {
                if message.starred {
                    hits.push(SearchHit {
                        chat_id: chat.id,
                        chat_name: chat.name.clone(),
                        message: message.clone(),
                    });
                }
            }
        }
        hits.sort_by_key(|hit| std::cmp::Reverse((hit.message.sent_at, hit.message.id)));
        hits
    }

    fn broadcast_lists(&self) -> Vec<BroadcastListInfo> {
        let mut lists = self.broadcasts.clone();
        for list in &mut lists {
            if let Some(chat) = list.chat_id.and_then(|id| self.model.chat(id)) {
                list.last_activity = chat.last_activity;
                list.unread_count = chat.unread_count;
            }
        }
        lists.sort_by_key(|list| std::cmp::Reverse(list.last_activity));
        lists
    }

    fn broadcast_write_available(&self) -> bool {
        // Demo writes apply locally, so the picker flow
        // the live door refuses stands whole here.
        true
    }

    fn create_broadcast_list(
        &mut self,
        name: &str,
        recipients: &[String],
    ) -> BackendResult<String> {
        if recipients.is_empty() {
            return Err(BackendError::Invalid("backend.recipient_required"));
        }
        if recipients.len() > 256 {
            return Err(BackendError::Invalid("backend.broadcast_recipient_limit"));
        }
        let chat_id = self
            .model
            .add_broadcast_chat(name)
            .ok_or(BackendError::Invalid("backend.recipient_required"))?;
        let id = format!("demo-broadcast-{}", chat_id.0);
        self.broadcasts.push(BroadcastListInfo {
            id: id.clone(),
            chat_id: Some(chat_id),
            name: name.trim().to_owned(),
            recipients: recipients.to_vec(),
            recipient_count: Some(recipients.len()),
            last_activity: self.model.chat(chat_id).map_or(0, |chat| chat.last_activity),
            unread_count: 0,
        });
        self.push_chat_upsert(chat_id);
        self.events.push(BackendEvent::BroadcastChanged);
        Ok(id)
    }

    fn update_broadcast_list(
        &mut self,
        id: &str,
        name: &str,
        recipients: &[String],
    ) -> BackendResult<()> {
        if recipients.is_empty() {
            return Err(BackendError::Invalid("backend.recipient_required"));
        }
        if recipients.len() > 256 {
            return Err(BackendError::Invalid("backend.broadcast_recipient_limit"));
        }
        let list = self.broadcasts.iter_mut().find(|list| list.id == id).ok_or_else(|| {
            BackendError::Unavailable("that broadcast list no longer exists".into())
        })?;
        list.name = name.trim().to_owned();
        list.recipients = recipients.to_vec();
        list.recipient_count = Some(recipients.len());
        let chat_id = list.chat_id;
        if let Some(chat_id) = chat_id {
            self.model.rename_chat(chat_id, name);
            self.push_chat_upsert(chat_id);
        }
        self.events.push(BackendEvent::BroadcastChanged);
        Ok(())
    }

    fn delete_broadcast_list(&mut self, id: &str) -> BackendResult<()> {
        let Some(index) = self.broadcasts.iter().position(|list| list.id == id) else {
            return Err(BackendError::Unavailable("that broadcast list no longer exists".into()));
        };
        let list = self.broadcasts.remove(index);
        if let Some(chat_id) = list.chat_id {
            self.model.delete_chat(chat_id);
            self.events.push(BackendEvent::ChatDeleted(chat_id));
        }
        self.events.push(BackendEvent::BroadcastChanged);
        Ok(())
    }

    fn send_broadcast_message(&mut self, chat_id: ChatId, body: &str) -> BackendResult<MessageId> {
        let chat = self.require_chat(chat_id)?;
        if chat.kind != ChatKind::Broadcast {
            return Err(BackendError::Invalid("backend.chat_not_broadcast_list"));
        }
        self.send_message(chat_id, body, None, &[])
    }

    fn privacy_records(&self) -> Vec<PrivacyRecord> {
        PrivacyCategory::ALL
            .into_iter()
            .filter_map(|category| self.privacy.get(category.wire()).cloned())
            .collect()
    }

    fn set_privacy_value(&mut self, category: PrivacyCategory, value: &str) -> BackendResult<()> {
        let allowed: &[&str] = match category {
            PrivacyCategory::Online => &["all", "match_last_seen"],
            PrivacyCategory::Calls => &["all", "known", "contacts"],
            _ => &["all", "contacts", "none"],
        };
        if !allowed.contains(&value) {
            return Err(BackendError::Invalid("backend.privacy_audience_unavailable"));
        }
        let record = self.privacy.entry(category.wire().to_owned()).or_insert_with(|| {
            PrivacyRecord { category, value: "all".to_owned(), exceptions: Vec::new() }
        });
        record.value = value.to_owned();
        self.events.push(BackendEvent::PrivacyChanged);
        Ok(())
    }

    fn set_privacy_exceptions(
        &mut self,
        category: PrivacyCategory,
        exceptions: &[String],
    ) -> BackendResult<()> {
        if !category.has_exceptions() {
            return Err(BackendError::Invalid("backend.privacy_no_exceptions"));
        }
        let record = self.privacy.entry(category.wire().to_owned()).or_insert_with(|| {
            PrivacyRecord { category, value: "all".to_owned(), exceptions: Vec::new() }
        });
        record.value = "contact_blacklist".to_owned();
        record.exceptions = exceptions.to_vec();
        self.events.push(BackendEvent::PrivacyChanged);
        Ok(())
    }

    fn statuses(&self) -> Vec<StatusUpdate> {
        self.model.statuses().into_iter().cloned().collect()
    }

    fn own_statuses(&self) -> Vec<StatusUpdate> {
        self.model.own_statuses().into_iter().cloned().collect()
    }

    fn unseen_status_count(&self) -> usize {
        self.model.unseen_status_count()
    }

    fn mark_status_seen(&mut self, id: StatusId) -> BackendResult<()> {
        if !self.model.mark_status_seen(id) {
            return Err(BackendError::UnknownStatus(id));
        }
        self.events.push(BackendEvent::StatusSeen(id));
        Ok(())
    }

    fn set_status_reaction(&mut self, id: StatusId, reaction: Option<char>) -> BackendResult<()> {
        let current = self
            .model
            .statuses()
            .into_iter()
            .find(|status| status.id == id)
            .ok_or(BackendError::UnknownStatus(id))?
            .my_reaction;
        if current == reaction {
            return Ok(());
        }
        let _ = self.model.set_status_reaction(id, reaction);
        self.events.push(BackendEvent::StatusReactionChanged { status_id: id, reaction });
        Ok(())
    }

    fn reply_to_status(&mut self, id: StatusId, text: &str) -> BackendResult<MessageId> {
        if text.trim().is_empty() {
            return Err(BackendError::EmptyMessage);
        }
        let (chat_id, message_id) =
            self.model.reply_to_status(id, text).ok_or(BackendError::UnknownStatus(id))?;
        self.events.push(BackendEvent::MessageSent { chat_id, message_id });
        self.push_chat_upsert(chat_id);
        Ok(message_id)
    }

    fn status_contacts(&self) -> Vec<StatusContactInfo> {
        // The demo picker set: direct-chat partners under
        // their roster names, the identity demo statuses
        // and the audience list key on.
        self.model
            .chats()
            .iter()
            .filter(|chat| chat.kind == ChatKind::Direct)
            .map(|chat| StatusContactInfo {
                id: chat.name.clone(),
                name: chat.name.clone(),
                chat_id: Some(chat.id),
            })
            .collect()
    }

    fn status_audience(&self) -> Option<StatusAudience> {
        Some(self.model.status_audience().clone())
    }

    fn set_status_privacy(
        &mut self,
        mode: StatusAudienceMode,
        list: &[String],
        share_facebook: Option<bool>,
        share_instagram: Option<bool>,
    ) -> BackendResult<()> {
        self.model.set_status_audience(mode, list.to_vec(), share_facebook, share_instagram);
        self.events.push(BackendEvent::StatusAudienceChanged);
        Ok(())
    }

    fn post_text_status(
        &mut self,
        text: &str,
        background_argb: u32,
        font: u8,
    ) -> BackendResult<()> {
        let text = text.trim();
        if text.is_empty() {
            return Err(BackendError::Invalid("updates.empty_error"));
        }
        self.require_status_audience()?;
        let status = self.model.post_own_status(
            StatusKind::Text { background_argb: Some(background_argb), font },
            text.to_owned(),
            None,
            None,
        );
        self.events.push(BackendEvent::StatusPosted(status));
        Ok(())
    }

    fn post_media_status(&mut self, media: &OutgoingStatusMedia) -> BackendResult<()> {
        if media.data.is_empty() {
            return Err(BackendError::Invalid("shell.file_unreadable"));
        }
        self.require_status_audience()?;
        let kind = if media.video {
            StatusKind::Video { seconds: media.seconds }
        } else {
            StatusKind::Photo
        };
        let bytes: crate::model::PhotoBytes = std::sync::Arc::from(media.data.as_slice());
        let thumbnail =
            (!media.thumbnail.is_empty()).then(|| std::sync::Arc::from(media.thumbnail.as_slice()));
        let status = self.model.post_own_status(
            kind,
            media.caption.trim().to_owned(),
            Some(bytes),
            thumbnail,
        );
        self.events.push(BackendEvent::StatusPosted(status));
        Ok(())
    }

    fn delete_status(&mut self, id: StatusId) -> BackendResult<()> {
        if !self.model.delete_own_status(id) {
            return Err(BackendError::UnknownStatus(id));
        }
        self.events.push(BackendEvent::OwnStatusDeleted(id));
        Ok(())
    }

    fn set_status_author_muted(&mut self, author_address: &str, muted: bool) -> BackendResult<()> {
        if !self.model.set_status_author_muted(author_address, muted) {
            return Err(BackendError::Invalid("backend.status_author_no_updates"));
        }
        self.events.push(BackendEvent::StatusAuthorMuteChanged {
            author_address: author_address.to_owned(),
            muted,
        });
        Ok(())
    }

    fn forward_status(&mut self, id: StatusId, to: ChatId) -> BackendResult<()> {
        let known = self
            .model
            .statuses()
            .into_iter()
            .chain(self.model.own_statuses())
            .any(|status| status.id == id);
        if !known {
            return Err(BackendError::UnknownStatus(id));
        }
        self.require_chat(to)?;
        let copy = self
            .model
            .forward_status_to(id, to)
            .ok_or(BackendError::Invalid("backend.status_not_forwardable"))?;
        self.stamp_send_expiry(to, copy);
        self.events.push(BackendEvent::MessageSent { chat_id: to, message_id: copy });
        self.push_chat_upsert(to);
        self.note_channel_post(to, copy);
        Ok(())
    }

    fn download_status_media(&mut self, id: StatusId) -> BackendResult<()> {
        let status = self
            .model
            .statuses()
            .into_iter()
            .chain(self.model.own_statuses())
            .find(|status| status.id == id)
            .ok_or(BackendError::UnknownStatus(id))?;
        if !matches!(status.kind, StatusKind::Photo | StatusKind::Video { .. }) {
            return Err(BackendError::Invalid("backend.status_no_media_to_save"));
        }
        // The demo session holds no media file to save,
        // the egui demo download's own refusal.
        Err(BackendError::Invalid("backend.media_unavailable_session"))
    }

    fn channels(&self) -> Vec<Channel> {
        self.model.channels().to_vec()
    }

    fn channel_directory(&self) -> ChannelDirectory {
        // The demo directory is the labelled demo
        // dataset itself, landed: the followed channels
        // paint their Following pill and the guest
        // channel its Follow pill, and search narrows
        // the rows the surface already filters. No page
        // stands behind it, so load-more never paints.
        ChannelDirectory {
            entries: self.model.channels().to_vec(),
            loading: false,
            failed: None,
            landed: true,
            has_more: false,
        }
    }

    fn channel_unread_count(&self) -> u32 {
        self.model.channel_unread_count()
    }

    fn mark_channel_read(&mut self, id: ChannelId) -> BackendResult<()> {
        if !self.model.mark_channel_read(id) {
            return Err(BackendError::UnknownChannel(id));
        }
        self.push_channel_update(id);
        Ok(())
    }

    fn set_channel_muted(&mut self, id: ChannelId, muted: bool) -> BackendResult<()> {
        let channel = self
            .model
            .channels()
            .iter()
            .find(|channel| channel.id == id)
            .ok_or(BackendError::UnknownChannel(id))?;
        if channel.muted == muted {
            return Ok(());
        }
        self.model.toggle_channel_muted(id);
        self.push_channel_update(id);
        Ok(())
    }

    fn set_channel_following(&mut self, id: ChannelId, following: bool) -> BackendResult<()> {
        let channel = self
            .model
            .channels()
            .iter()
            .find(|channel| channel.id == id)
            .ok_or(BackendError::UnknownChannel(id))?;
        if channel.following == following {
            return Ok(());
        }
        let _ = self.model.set_channel_following(id, following);
        self.push_channel_update(id);
        Ok(())
    }

    fn set_channel_reaction(
        &mut self,
        id: ChannelId,
        post_id: &str,
        emoji: &str,
    ) -> BackendResult<()> {
        self.require_channel(id)?;
        if !self.model.channel_posts(id).iter().any(|post| post.id == post_id) {
            return Err(BackendError::Invalid("channels.post_unavailable"));
        }
        if emoji.is_empty() {
            self.channel_reactions.remove(post_id);
        } else {
            self.channel_reactions.insert(post_id.to_owned(), emoji.to_owned());
        }
        self.push_channel_update(id);
        Ok(())
    }

    fn set_channel_follower_muted(&mut self, id: ChannelId, muted: bool) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if channel.follower_muted == muted {
            return Ok(());
        }
        if let Some(channel) = self.model.channels_mut().iter_mut().find(|c| c.id == id) {
            channel.follower_muted = muted;
        }
        self.push_channel_update(id);
        Ok(())
    }

    fn set_channel_favorite(&mut self, id: ChannelId, favorite: bool) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if channel.favorite == favorite {
            return Ok(());
        }
        if let Some(channel) = self.model.channels_mut().iter_mut().find(|c| c.id == id) {
            channel.favorite = favorite;
        }
        self.push_channel_update(id);
        Ok(())
    }

    fn set_channel_blocked(&mut self, id: ChannelId, blocked: bool) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if channel.blocked == blocked {
            return Ok(());
        }
        if let Some(channel) = self.model.channels_mut().iter_mut().find(|c| c.id == id) {
            channel.blocked = blocked;
        }
        self.push_channel_update(id);
        Ok(())
    }

    fn channel_posts(&self, id: ChannelId) -> Vec<ChannelPost> {
        let mut posts = self.model.channel_posts(id);
        for post in &mut posts {
            post.my_reaction = self.channel_reactions.get(&post.id).cloned();
            // The standing tally keeps every other
            // reactor; my reaction folds into it instead
            // of replacing it, the live accounting.
            if let Some(mine) = &post.my_reaction {
                match post
                    .reactions
                    .iter_mut()
                    .find(|(emoji, _)| same_reaction(emoji, mine))
                {
                    Some((_, count)) => *count = count.saturating_add(1),
                    None => post.reactions.push((mine.clone(), 1)),
                }
            }
        }
        posts
    }

    fn demote_channel_admin(&mut self, id: ChannelId, user_jid: &str) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if channel.role != ChannelRole::Owner {
            return Err(BackendError::Invalid("backend.channel_owner_demote"));
        }
        if !valid_user_jid(user_jid) {
            return Err(BackendError::Invalid("backend.valid_phone_or_address"));
        }
        // The demo model keeps no admin roster, so the
        // confirmed demotion changes no local row; the
        // channel update is the repaint signal.
        self.push_channel_update(id);
        Ok(())
    }

    fn transfer_channel_ownership(&mut self, id: ChannelId, user_jid: &str) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if channel.role != ChannelRole::Owner {
            return Err(BackendError::Invalid("backend.channel_owner_transfer"));
        }
        if !valid_user_jid(user_jid) {
            return Err(BackendError::Invalid("backend.valid_phone_or_address"));
        }
        // The previous owner stays on as an admin, the
        // wire rule the confirming event states.
        if let Some(channel) = self.model.channels_mut().iter_mut().find(|channel| channel.id == id)
        {
            channel.role = ChannelRole::Admin;
        }
        self.push_channel_update(id);
        Ok(())
    }

    fn remove_channel_picture(&mut self, id: ChannelId) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if !channel.role.can_post() {
            return Err(BackendError::Invalid("backend.channel_admin_photo_remove"));
        }
        // The demo model carries no channel photo bytes;
        // the removal confirms against the standing
        // glyph disc and repaints the row.
        self.push_channel_update(id);
        Ok(())
    }

    fn delete_channel_post(&mut self, id: ChannelId, post_id: &str) -> BackendResult<()> {
        let roster = self.require_channel(id)?.chat_id;
        if !self.model.delete_channel_post(id, post_id) {
            return Err(BackendError::Invalid("channels.post_unavailable"));
        }
        // The stream post and the roster message are
        // one post: deleting it from the channel view
        // removes the conversation message too, never a
        // ghost the next conversation edit resurrects
        // into the stream.
        if let Some(message_id) = self.channel_stream_posts.remove(&id) {
            self.model.delete_message(message_id);
            if let Some(roster) = roster {
                self.push_chat_upsert(roster);
            }
        }
        self.push_channel_update(id);
        Ok(())
    }

    fn vote_channel_poll(
        &mut self,
        id: ChannelId,
        _post_id: &str,
        _option: usize,
    ) -> BackendResult<()> {
        self.require_channel(id)?;
        // The demo stream carries no poll post, so there
        // is no ballot to cast; refuse rather than
        // invent a tally.
        Err(BackendError::Unsupported("channel poll voting"))
    }

    fn create_channel(&mut self, name: &str, description: &str) -> BackendResult<()> {
        let id = self
            .model
            .create_channel(name, description)
            .ok_or(BackendError::Invalid("backend.channel_name_required"))?;
        // The roster chat lands before the channel row,
        // the live create's ChatUpsert then ChannelCreated
        // order, so the shell view holds the conversation
        // the composer door opens.
        if let Some(chat_id) = self
            .model
            .channels()
            .iter()
            .find(|channel| channel.id == id)
            .and_then(|channel| channel.chat_id)
        {
            self.push_chat_upsert(chat_id);
        }
        self.push_channel_update(id);
        self.settle_channel(Some(id), ChannelActionKind::Create, true, None);
        Ok(())
    }

    fn update_channel_info(
        &mut self,
        id: ChannelId,
        name: Option<&str>,
        description: Option<&str>,
    ) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if !channel.role.can_post() {
            return Err(BackendError::Invalid("backend.channel_admin_edit"));
        }
        if name.is_some_and(|name| name.trim().is_empty()) {
            return Err(BackendError::Invalid("backend.channel_name_required"));
        }
        let roster = channel.chat_id;
        if let Some(channel) = self.model.channels_mut().iter_mut().find(|channel| channel.id == id)
        {
            if let Some(name) = name {
                channel.name = name.trim().to_owned();
            }
            if let Some(description) = description {
                channel.description = description.trim().to_owned();
            }
        }
        // A rename renames the roster chat with the
        // channel, the one title both rows carry live;
        // the roster upsert lands before the channel
        // update, the create order.
        if let (Some(name), Some(roster)) = (name, roster) {
            if self.model.rename_chat(roster, name) {
                self.push_chat_upsert(roster);
            }
        }
        self.push_channel_update(id);
        self.settle_channel(Some(id), ChannelActionKind::UpdateInfo, true, None);
        Ok(())
    }

    fn set_channel_picture(&mut self, id: ChannelId, image: Vec<u8>) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if !channel.role.can_post() {
            return Err(BackendError::Invalid("backend.channel_admin_photo_change"));
        }
        if image.is_empty() {
            return Err(BackendError::Invalid("shell.image_unusable"));
        }
        // The demo model carries no channel photo bytes;
        // the write confirms against the standing glyph
        // disc, the removal's rule.
        self.push_channel_update(id);
        self.settle_channel(Some(id), ChannelActionKind::SetPicture, true, None);
        Ok(())
    }

    fn create_channel_poll(
        &mut self,
        id: ChannelId,
        question: &str,
        options: &[String],
        _multiple: bool,
    ) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if !channel.role.can_post() {
            return Err(BackendError::Invalid("backend.channel_admin_post"));
        }
        let options: Vec<&str> = options
            .iter()
            .map(|option| option.trim())
            .filter(|option| !option.is_empty())
            .collect();
        if question.trim().is_empty() || options.len() < 2 {
            return Err(BackendError::Invalid("poll.error_needs_question_and_options"));
        }
        // The demo stream is the one standing post; the
        // poll question takes that place, never an
        // invented tally behind it.
        if let Some(channel) = self.model.channels_mut().iter_mut().find(|channel| channel.id == id)
        {
            channel.last_post = question.trim().to_owned();
        }
        self.channel_stream_posts.remove(&id);
        self.push_channel_update(id);
        self.settle_channel(Some(id), ChannelActionKind::CreatePoll, true, None);
        Ok(())
    }

    fn edit_channel_post(&mut self, id: ChannelId, post_id: &str, text: &str) -> BackendResult<()> {
        let channel = self.require_channel(id)?;
        if !channel.role.can_post() {
            return Err(BackendError::Invalid("backend.channel_admin_edit_updates"));
        }
        if text.trim().is_empty() {
            return Err(BackendError::Invalid("backend.channel_update_empty"));
        }
        let roster = channel.chat_id;
        if !self.model.edit_channel_post(id, post_id, text.trim()) {
            return Err(BackendError::Invalid("channels.post_unavailable"));
        }
        // The stream post and the roster message are
        // one post: a channel-side edit rewrites the
        // conversation message with it, so the two
        // views never carry different words for it.
        if let Some(message_id) = self.channel_stream_posts.get(&id).copied() {
            self.model.edit_message(message_id, text.trim());
            if let Some(roster) = roster {
                self.push_chat_upsert(roster);
            }
        }
        self.push_channel_update(id);
        self.settle_channel(Some(id), ChannelActionKind::EditPost, true, None);
        Ok(())
    }

    fn create_group(&mut self, name: &str, participants: &[ChatId]) -> BackendResult<()> {
        if name.trim().is_empty() {
            return Err(BackendError::Invalid("backend.group_name_required"));
        }
        if participants.is_empty() {
            return Err(BackendError::Invalid("backend.participant_required"));
        }
        let id = self
            .model
            .create_group(name, participants)
            .ok_or(BackendError::Invalid("backend.participant_not_contact_chat"))?;
        // The created group's record names the picks and
        // You the admin, like the seeded groups.
        let mut members: Vec<GroupMember> = participants
            .iter()
            .filter_map(|pick| self.model.chat(*pick))
            .map(|chat| GroupMember {
                address: format!("demo:{}", chat.name),
                label: chat.name.clone(),
                admin: false,
                member_label: None,
                chat_id: Some(chat.id),
                is_self: false,
            })
            .collect();
        members.push(GroupMember {
            address: "demo:You".to_owned(),
            label: "You".to_owned(),
            admin: true,
            member_label: None,
            chat_id: None,
            is_self: true,
        });
        self.groups.insert(
            id,
            GroupInfo {
                members,
                members_loaded: true,
                own_admin: true,
                permissions: GroupPermissions {
                    approval: Some(false),
                    announce: Some(false),
                    locked: Some(false),
                    member_add_admins_only: Some(false),
                    member_link_admins_only: Some(false),
                    no_frequently_forwarded: Some(false),
                    allow_admin_reports: Some(false),
                    limit_sharing: Some(false),
                },
                ..GroupInfo::default()
            },
        );
        self.push_chat_upsert(id);
        self.settle_group(Some(id), GroupActionKind::Create, true, None);
        Ok(())
    }

    fn group_info(&self, chat_id: ChatId) -> Option<GroupInfo> {
        if !self.model.chat(chat_id)?.is_group() {
            return None;
        }
        Some(self.groups.get(&chat_id).cloned().unwrap_or_default())
    }

    fn common_groups(&self, contact_id: ChatId) -> Vec<CommonGroup> {
        let Some(contact) =
            self.model.chat(contact_id).filter(|chat| chat.kind == crate::model::ChatKind::Direct)
        else {
            return Vec::new();
        };
        // The seeded member records name their members
        // by first name, the egui demo rule; a member
        // added locally carries the contact's chat id
        // instead, and either form stands as membership.
        let first = contact.name.split_whitespace().next().unwrap_or("");
        self.model
            .chats()
            .iter()
            .filter(|chat| chat.is_group())
            .filter_map(|group| {
                let info = self.groups.get(&group.id)?;
                info.members
                    .iter()
                    .any(|member| {
                        member.chat_id == Some(contact_id)
                            || (!first.is_empty() && member.label == first)
                    })
                    .then(|| CommonGroup {
                        chat_id: group.id,
                        members_line: info
                            .members
                            .iter()
                            .map(|member| member.label.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                    })
            })
            .collect()
    }

    fn update_group_info(
        &mut self,
        chat_id: ChatId,
        subject: Option<&str>,
        description: Option<&str>,
    ) -> BackendResult<()> {
        if subject.is_some_and(|subject| subject.trim().is_empty()) {
            return Err(BackendError::Invalid("backend.group_name_required"));
        }
        self.demo_group(chat_id)?;
        if let Some(subject) = subject {
            self.model.rename_chat(chat_id, subject.trim());
        }
        if let Some(description) = description.filter(|text| !text.trim().is_empty()) {
            if let Some(info) = self.groups.get_mut(&chat_id) {
                info.description = Some(description.trim().to_owned());
            }
        }
        self.push_chat_upsert(chat_id);
        self.settle_group(Some(chat_id), GroupActionKind::UpdateInfo, true, None);
        Ok(())
    }

    fn add_group_participants(
        &mut self,
        chat_id: ChatId,
        participants: &[ChatId],
    ) -> BackendResult<()> {
        if participants.is_empty() {
            return Err(BackendError::Invalid("backend.participant_required"));
        }
        let mut added = Vec::new();
        for pick in participants {
            let chat = self.require_chat(*pick)?;
            if chat.kind != crate::model::ChatKind::Direct {
                return Err(BackendError::Invalid("backend.participant_not_contact_chat"));
            }
            added.push(GroupMember {
                address: format!("demo:{}", chat.name),
                label: chat.name.clone(),
                admin: false,
                member_label: None,
                chat_id: Some(chat.id),
                is_self: false,
            });
        }
        let info = self.demo_group(chat_id)?;
        for member in added {
            if !info.members.iter().any(|standing| standing.address == member.address) {
                info.members.push(member);
            }
        }
        self.settle_group(Some(chat_id), GroupActionKind::AddParticipants, true, None);
        Ok(())
    }

    fn remove_group_member(&mut self, chat_id: ChatId, address: &str) -> BackendResult<()> {
        let info = self.demo_group(chat_id)?;
        let before = info.members.len();
        info.members.retain(|member| member.address != address || member.is_self);
        if info.members.len() == before {
            return Err(BackendError::Invalid("backend.member_not_in_group"));
        }
        self.settle_group(Some(chat_id), GroupActionKind::RemoveMember, true, None);
        Ok(())
    }

    fn set_group_member_admin(
        &mut self,
        chat_id: ChatId,
        address: &str,
        admin: bool,
    ) -> BackendResult<()> {
        let info = self.demo_group(chat_id)?;
        let Some(member) =
            info.members.iter_mut().find(|member| member.address == address && !member.is_self)
        else {
            return Err(BackendError::Invalid("backend.member_not_in_group"));
        };
        member.admin = admin;
        self.settle_group(Some(chat_id), GroupActionKind::MemberAdmin, true, None);
        Ok(())
    }

    fn fetch_group_invite(&mut self, chat_id: ChatId, reset: bool) -> BackendResult<()> {
        let info = self.demo_group(chat_id)?;
        if reset || info.invite_link.is_none() {
            let generation = info
                .invite_link
                .as_deref()
                .and_then(|link| link.rsplit('-').next())
                .and_then(|tail| tail.parse::<u32>().ok())
                .map_or(1, |generation| generation.saturating_add(1));
            info.invite_link =
                Some(format!("https://chat.whatsapp.com/demo-group-{}-{generation}", chat_id.0));
        }
        let kind = if reset { GroupActionKind::ResetInvite } else { GroupActionKind::FetchInvite };
        self.settle_group(Some(chat_id), kind, true, None);
        Ok(())
    }

    fn set_group_approval(&mut self, chat_id: ChatId, enabled: bool) -> BackendResult<()> {
        self.demo_group(chat_id)?.permissions.approval = Some(enabled);
        self.settle_group(Some(chat_id), GroupActionKind::SetApproval, true, None);
        Ok(())
    }

    fn set_group_announce(&mut self, chat_id: ChatId, announce: bool) -> BackendResult<()> {
        self.demo_group(chat_id)?.permissions.announce = Some(announce);
        self.settle_group(Some(chat_id), GroupActionKind::SetAnnounce, true, None);
        Ok(())
    }

    fn set_group_locked(&mut self, chat_id: ChatId, locked: bool) -> BackendResult<()> {
        self.demo_group(chat_id)?.permissions.locked = Some(locked);
        self.settle_group(Some(chat_id), GroupActionKind::SetLocked, true, None);
        Ok(())
    }

    fn set_group_permission(
        &mut self,
        chat_id: ChatId,
        permission: GroupPermission,
        enabled: bool,
    ) -> BackendResult<()> {
        let permissions = &mut self.demo_group(chat_id)?.permissions;
        match permission {
            GroupPermission::MemberAddAdminsOnly => {
                permissions.member_add_admins_only = Some(enabled);
            }
            GroupPermission::MemberLinkAdminsOnly => {
                permissions.member_link_admins_only = Some(enabled);
            }
            GroupPermission::NoFrequentlyForwarded => {
                permissions.no_frequently_forwarded = Some(enabled);
            }
            GroupPermission::AllowAdminReports => {
                permissions.allow_admin_reports = Some(enabled);
            }
            GroupPermission::LimitSharing => permissions.limit_sharing = Some(enabled),
        }
        self.settle_group(Some(chat_id), GroupActionKind::SetPermission, true, None);
        Ok(())
    }

    fn add_group_participants_with_history(
        &mut self,
        chat_id: ChatId,
        participants: &[ChatId],
    ) -> BackendResult<()> {
        // The plain add's local filing, then the share
        // outcome spoken the wire's way: the seeded
        // text messages this device holds, capped at
        // the newest 100 the caption promises.
        self.add_group_participants(chat_id, participants)?;
        let shared = self
            .model
            .messages_for(chat_id)
            .iter()
            .filter(|message| {
                message.kind == crate::model::MessageKind::Text && !message.body.trim().is_empty()
            })
            .count()
            .min(100);
        if let Some(info) = self.groups.get_mut(&chat_id) {
            info.history_retry = false;
        }
        self.settle_group(
            Some(chat_id),
            GroupActionKind::AddWithHistory,
            true,
            Some(format!(
                "Added {} member(s). Shared {shared} recent messages with them.",
                participants.len()
            )),
        );
        Ok(())
    }

    fn retry_group_history_share(&mut self, chat_id: ChatId) -> BackendResult<()> {
        let info = self.demo_group(chat_id)?;
        if !info.history_retry {
            return Err(BackendError::Invalid("backend.history_share_none"));
        }
        info.history_retry = false;
        self.settle_group(Some(chat_id), GroupActionKind::RetryHistory, true, None);
        Ok(())
    }

    fn set_own_member_label(&mut self, chat_id: ChatId, label: &str) -> BackendResult<()> {
        let label = label.trim();
        let info = self.demo_group(chat_id)?;
        info.own_label = (!label.is_empty()).then(|| label.to_owned());
        for member in &mut info.members {
            if member.is_self {
                member.member_label = info.own_label.clone();
            }
        }
        self.settle_group(Some(chat_id), GroupActionKind::SetMemberLabel, true, None);
        Ok(())
    }

    fn request_join_requests(&mut self, chat_id: ChatId) -> BackendResult<()> {
        let info = self.demo_group(chat_id)?;
        if info.join_requests.is_none() {
            info.join_requests = Some(Vec::new());
        }
        Ok(())
    }

    fn review_join_request(
        &mut self,
        chat_id: ChatId,
        address: &str,
        approve: bool,
    ) -> BackendResult<()> {
        let info = self.demo_group(chat_id)?;
        let requests = info.join_requests.get_or_insert_with(Vec::new);
        let Some(at) = requests.iter().position(|request| request.address == address) else {
            return Err(BackendError::Invalid("backend.request_not_pending"));
        };
        let request = requests.remove(at);
        if approve && !info.members.iter().any(|member| member.address == request.address) {
            info.members.push(GroupMember {
                address: request.address,
                label: request.label,
                admin: false,
                member_label: None,
                chat_id: None,
                is_self: false,
            });
        }
        self.settle_group(Some(chat_id), GroupActionKind::ReviewJoinRequest, true, None);
        Ok(())
    }

    fn request_reported_messages(&mut self, chat_id: ChatId) -> BackendResult<()> {
        let info = self.demo_group(chat_id)?;
        info.reported_error = None;
        if info.reported.is_none() {
            info.reported = Some(Vec::new());
        }
        Ok(())
    }

    fn report_message_to_admins(
        &mut self,
        chat_id: ChatId,
        message_id: crate::model::MessageId,
    ) -> BackendResult<()> {
        if !self.require_chat(chat_id)?.is_group() {
            return Err(BackendError::Invalid("backend.group_admins_report_only_group"));
        }
        let snippet = self
            .model
            .messages_for(chat_id)
            .iter()
            .find(|message| message.id == message_id)
            .map(|message| {
                let sender = match &message.sender {
                    crate::model::Sender::Other(name) => name.clone(),
                    crate::model::Sender::Me => "You".to_owned(),
                };
                (sender, message.body.clone())
            })
            .ok_or(BackendError::UnknownMessage(message_id))?;
        let info = self.demo_group(chat_id)?;
        info.reported.get_or_insert_with(Vec::new).push(GroupReportedMessage {
            snippet: Some(snippet),
            reporters: vec!["You".to_owned()],
        });
        self.settle_group(
            Some(chat_id),
            GroupActionKind::ReportToAdmins,
            true,
            Some("Reported to the group admins.".to_owned()),
        );
        Ok(())
    }

    fn set_group_picture(&mut self, chat_id: ChatId, image: Vec<u8>) -> BackendResult<()> {
        let chat = self.require_chat(chat_id)?;
        if !chat.is_group() {
            return Err(BackendError::Invalid("backend.group_photo_only_group"));
        }
        if image.is_empty() {
            return Err(BackendError::Invalid("shell.image_unusable"));
        }
        self.model.set_chat_photo(chat_id, std::sync::Arc::from(image));
        self.push_chat_upsert(chat_id);
        Ok(())
    }

    fn remove_group_picture(&mut self, chat_id: ChatId) -> BackendResult<()> {
        if !self.require_chat(chat_id)?.is_group() {
            return Err(BackendError::Invalid("backend.group_photo_only_group"));
        }
        self.model.clear_chat_photo(chat_id);
        self.push_chat_upsert(chat_id);
        Ok(())
    }

    fn report_chat(&mut self, chat_id: ChatId) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        let reportable = self
            .model
            .messages_for(chat_id)
            .iter()
            .any(|message| message.sender != crate::model::Sender::Me);
        if !reportable {
            return Err(BackendError::Invalid("notice.report_unavailable"));
        }
        self.events.push(BackendEvent::ChatReported { chat_id });
        Ok(())
    }

    fn communities(&self) -> Vec<Community> {
        self.model.communities().to_vec()
    }

    fn mark_community_read(&mut self, id: CommunityId) -> BackendResult<()> {
        if !self.model.mark_community_read(id) {
            return Err(BackendError::UnknownCommunity(id));
        }
        if let Some(community) =
            self.model.communities().iter().find(|community| community.id == id)
        {
            self.events.push(BackendEvent::CommunityUpdated(community.clone()));
        }
        Ok(())
    }

    fn own_addresses(&self) -> Vec<String> {
        vec!["you@s.whatsapp.net".to_owned()]
    }

    fn create_community(&mut self, name: &str, description: Option<&str>) -> BackendResult<()> {
        let id = self
            .model
            .create_community(name, description)
            .ok_or(BackendError::Invalid("backend.community_name_required"))?;
        self.push_community_update(id);
        self.settle_community(Some(id), CommunityActionKind::Create, true, None);
        Ok(())
    }

    fn create_community_subgroup(&mut self, id: CommunityId, name: &str) -> BackendResult<()> {
        if name.trim().is_empty() {
            return Err(BackendError::Invalid("backend.subgroup_name_required"));
        }
        let group = self
            .model
            .create_community_subgroup(id, name)
            .ok_or(BackendError::UnknownCommunity(id))?;
        self.push_chat_upsert(group);
        self.push_community_update(id);
        self.settle_community(Some(id), CommunityActionKind::CreateSubgroup, true, None);
        Ok(())
    }

    fn join_community_group(&mut self, id: CommunityId, group: ChatId) -> BackendResult<()> {
        if !self.model.communities().iter().any(|community| community.id == id) {
            return Err(BackendError::UnknownCommunity(id));
        }
        if !self.model.join_community_group(id, group) {
            return Err(BackendError::UnknownChat(group));
        }
        self.push_chat_upsert(group);
        self.push_community_update(id);
        self.settle_community(Some(id), CommunityActionKind::JoinGroup(group), true, None);
        Ok(())
    }

    fn link_community_group(&mut self, id: CommunityId, group: ChatId) -> BackendResult<()> {
        if !self.model.communities().iter().any(|community| community.id == id) {
            return Err(BackendError::UnknownCommunity(id));
        }
        if !self.model.link_community_group(id, group) {
            return Err(BackendError::UnknownChat(group));
        }
        self.push_community_update(id);
        self.settle_community(Some(id), CommunityActionKind::LinkGroup, true, None);
        Ok(())
    }

    fn unlink_community_group(&mut self, id: CommunityId, group: ChatId) -> BackendResult<()> {
        if !self.model.unlink_community_group(id, group) {
            return Err(BackendError::UnknownCommunity(id));
        }
        self.push_community_update(id);
        self.settle_community(Some(id), CommunityActionKind::UnlinkGroup, true, None);
        Ok(())
    }

    fn remove_community_member(&mut self, id: CommunityId, address: &str) -> BackendResult<()> {
        if !self.model.remove_community_member(id, address) {
            return Err(BackendError::UnknownCommunity(id));
        }
        self.push_community_update(id);
        self.settle_community(Some(id), CommunityActionKind::RemoveMember, true, None);
        Ok(())
    }

    fn set_community_member_admin(
        &mut self,
        id: CommunityId,
        address: &str,
        admin: bool,
    ) -> BackendResult<()> {
        if !self.model.set_community_member_admin(id, address, admin) {
            return Err(BackendError::UnknownCommunity(id));
        }
        self.push_community_update(id);
        self.settle_community(Some(id), CommunityActionKind::MemberAdmin, true, None);
        Ok(())
    }

    fn fetch_community_invite(&mut self, id: CommunityId, reset: bool) -> BackendResult<()> {
        if self.model.fetch_community_invite(id, reset).is_none() {
            return Err(BackendError::UnknownCommunity(id));
        }
        self.push_community_update(id);
        let kind =
            if reset { CommunityActionKind::ResetInvite } else { CommunityActionKind::FetchInvite };
        self.settle_community(Some(id), kind, true, None);
        Ok(())
    }

    fn deactivate_community(&mut self, id: CommunityId) -> BackendResult<()> {
        if !self.model.deactivate_community(id) {
            return Err(BackendError::UnknownCommunity(id));
        }
        self.settle_community(Some(id), CommunityActionKind::Deactivate, true, None);
        Ok(())
    }

    fn exit_community(&mut self, id: CommunityId) -> BackendResult<()> {
        if !self.model.exit_community(id) {
            return Err(BackendError::UnknownCommunity(id));
        }
        self.settle_community(Some(id), CommunityActionKind::Exit, true, None);
        Ok(())
    }

    fn preview_invite_link(&mut self, _link: &str) -> BackendResult<()> {
        // Joining by link is live only, the egui dialog
        // rule; the demo backend invents no preview.
        Err(BackendError::Unsupported("join by link"))
    }

    fn join_by_invite_link(&mut self, _link: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("join by link"))
    }

    fn calls(&self) -> Vec<Call> {
        self.model.calls().into_iter().cloned().collect()
    }

    fn missed_call_count(&self) -> usize {
        self.model.missed_call_count()
    }

    // Calls are live only, the egui live-mode rule: the
    // offline demo has no peer, no media path and no
    // link server, so every call action refuses instead
    // of staging a fake call. The shell speaks the
    // live-mode wording; the history above is the demo
    // log and stands as data.
    fn start_call(&mut self, chat_id: ChatId, _video: bool) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        Err(BackendError::Unsupported("calls"))
    }

    fn start_group_call(&mut self, chat_id: ChatId, _video: bool) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        Err(BackendError::Unsupported("calls"))
    }

    fn accept_call(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn reject_call(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn end_call(&mut self) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn set_call_muted(&mut self, _muted: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn set_call_speaker(&mut self, _speaker: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn set_call_video(&mut self, _on: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn set_call_hand_raised(&mut self, _raised: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn send_call_reaction(&mut self, _emoji: Option<&str>) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn invite_call_participant(&mut self, chat_id: ChatId) -> BackendResult<String> {
        self.require_chat(chat_id)?;
        Err(BackendError::Unsupported("calls"))
    }

    fn admit_waiting_user(&mut self, _address: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn deny_waiting_user(&mut self, _address: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn set_call_approval(&mut self, _enabled: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn create_call_link(&mut self, _video: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn preview_call_link(&mut self, _link: &str) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn join_call_link(&mut self, _link: &str, _video: bool) -> BackendResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    fn labels(&self) -> Vec<Label> {
        self.model.labels().into_iter().cloned().collect()
    }

    fn save_label(&mut self, id: Option<&str>, name: &str, color: i32) -> BackendResult<String> {
        let name = validate_label_name(&self.labels(), id, name)?;
        let id = match id {
            Some(id) => {
                if !self.model.labels().iter().any(|label| label.id == id) {
                    return Err(BackendError::UnknownLabel(id.to_owned()));
                }
                id.to_owned()
            }
            None => {
                let minted = format!("demo-label-{}", self.next_label_id);
                self.next_label_id = self.next_label_id.saturating_add(1);
                minted
            }
        };
        self.model.save_label(&id, &name, color);
        self.events.push(BackendEvent::LabelsChanged);
        Ok(id)
    }

    fn create_list(&mut self, name: &str) -> BackendResult<String> {
        let id = self.save_label(None, name, 5)?;
        self.model.stamp_custom_list(&id);
        Ok(id)
    }

    fn delete_label(&mut self, id: &str) -> BackendResult<()> {
        if !self.model.delete_label(id) {
            return Err(BackendError::UnknownLabel(id.to_owned()));
        }
        self.events.push(BackendEvent::LabelsChanged);
        Ok(())
    }

    fn set_chat_label(
        &mut self,
        label_id: &str,
        chat_id: ChatId,
        labeled: bool,
    ) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        if !self.model.labels().iter().any(|label| label.id == label_id) {
            return Err(BackendError::UnknownLabel(label_id.to_owned()));
        }
        let standing = self
            .model
            .labels()
            .iter()
            .find(|label| label.id == label_id)
            .is_some_and(|label| label.chat_ids.contains(&chat_id));
        if standing == labeled {
            return Ok(());
        }
        self.model.set_chat_label(label_id, chat_id, labeled);
        self.events.push(BackendEvent::LabelsChanged);
        Ok(())
    }

    fn set_message_label(
        &mut self,
        label_id: &str,
        message_id: MessageId,
        labeled: bool,
    ) -> BackendResult<()> {
        if !self.model.labels().iter().any(|label| label.id == label_id) {
            return Err(BackendError::UnknownLabel(label_id.to_owned()));
        }
        let standing = self
            .model
            .labels()
            .iter()
            .find(|label| label.id == label_id)
            .is_some_and(|label| label.message_ids.contains(&message_id));
        if standing == labeled {
            return Ok(());
        }
        if !self.model.set_message_label(label_id, message_id, labeled) {
            return Err(BackendError::UnknownMessage(message_id));
        }
        self.events.push(BackendEvent::LabelsChanged);
        Ok(())
    }

    fn resolve_contact(&mut self, identity: &str) -> BackendResult<()> {
        // The demo roster is the whole directory: an
        // identity naming a roster chat resolves to it,
        // anything else refuses instead of inventing an
        // answer about a number demo never checked.
        let chat_id = identity
            .trim()
            .parse::<u32>()
            .ok()
            .map(ChatId)
            .filter(|id| self.model.chat(*id).is_some())
            .ok_or(BackendError::Unsupported("contact lookup"))?;
        self.events.push(BackendEvent::ContactResolved(chat_id));
        Ok(())
    }

    fn own_business_profile(&self) -> BusinessProfileState {
        self.business.own_profile.clone()
    }

    fn request_own_business_profile(&mut self, _force: bool) -> BackendResult<()> {
        Ok(())
    }

    fn business_profile(&self, chat_id: ChatId) -> BusinessProfileState {
        // One labelled demo shop stands behind the first
        // direct chat; every other chat answers the fetched
        // non-business it is.
        if self.business.chat_id == Some(chat_id) {
            self.business.chat_profile.clone()
        } else if self.model.chat(chat_id).is_some() {
            BusinessProfileState::NotBusiness
        } else {
            BusinessProfileState::Failed("That chat is no longer available.".to_owned())
        }
    }

    fn request_business_profile(&mut self, chat_id: ChatId, _force: bool) -> BackendResult<()> {
        self.require_chat(chat_id)?;
        Ok(())
    }

    fn save_own_business_profile(&mut self, update: BusinessProfileUpdate) -> BackendResult<()> {
        self.business.apply_update(update);
        self.events.push(BackendEvent::BusinessChanged);
        self.events.push(BackendEvent::BusinessSaveSettled { success: true, message: None });
        Ok(())
    }

    fn business_categories(&self) -> BusinessCategories {
        self.business.categories.clone()
    }

    fn request_business_categories(&mut self) -> BackendResult<()> {
        Ok(())
    }

    fn business_catalog(&self, chat_id: Option<ChatId>) -> BusinessCatalog {
        match chat_id {
            None => self.business.catalog.clone(),
            Some(id) if self.business.chat_id == Some(id) => self.business.chat_catalog.clone(),
            // A chat with no demo shop has an empty catalog,
            // landed: browsing it paints the empty state.
            Some(_) => BusinessCatalog { landed: true, ..BusinessCatalog::default() },
        }
    }

    fn request_business_catalog(
        &mut self,
        chat_id: Option<ChatId>,
        _next: bool,
    ) -> BackendResult<()> {
        if let Some(id) = chat_id {
            self.require_chat(id)?;
        }
        Ok(())
    }

    fn request_business_collections(&mut self, chat_id: Option<ChatId>) -> BackendResult<()> {
        if let Some(id) = chat_id {
            self.require_chat(id)?;
        }
        Ok(())
    }

    fn quick_replies(&self) -> Vec<QuickReply> {
        self.business.quick_replies.clone()
    }

    fn save_quick_reply(
        &mut self,
        id: Option<&str>,
        shortcut: &str,
        message: &str,
        keywords: &[String],
    ) -> BackendResult<String> {
        let (shortcut, message) = validate_quick_reply(shortcut, message)?;
        let id = match id {
            Some(id) => {
                let Some(reply) =
                    self.business.quick_replies.iter_mut().find(|reply| reply.id == id)
                else {
                    return Err(BackendError::Invalid("backend.quick_reply_unavailable"));
                };
                reply.shortcut = shortcut;
                reply.message = message;
                reply.keywords = keywords.to_vec();
                id.to_owned()
            }
            None => {
                let minted = format!("demo-quick-{}", self.business.next_quick_reply_id);
                self.business.next_quick_reply_id = self.business.next_quick_reply_id.saturating_add(1);
                self.business.quick_replies.push(QuickReply {
                    id: minted.clone(),
                    shortcut,
                    message,
                    keywords: keywords.to_vec(),
                    count: 0,
                });
                minted
            }
        };
        self.events.push(BackendEvent::BusinessChanged);
        Ok(id)
    }

    fn delete_quick_reply(&mut self, id: &str) -> BackendResult<()> {
        let before = self.business.quick_replies.len();
        self.business.quick_replies.retain(|reply| reply.id != id);
        if self.business.quick_replies.len() == before {
            return Err(BackendError::Invalid("backend.quick_reply_unavailable"));
        }
        self.events.push(BackendEvent::BusinessChanged);
        self.events.push(BackendEvent::BusinessSaveSettled { success: true, message: None });
        Ok(())
    }

    fn business_orders(&self) -> Vec<BusinessOrderSummary> {
        self.business.orders.clone()
    }

    fn business_order_load(&self, _chat_id: ChatId, order_id: &str) -> Option<BusinessOrderLoad> {
        self.business.order_loads.get(order_id).cloned()
    }

    fn request_business_order(&mut self, _chat_id: ChatId, order_id: &str) -> BackendResult<()> {
        if !self.business.orders.iter().any(|order| order.order_id == order_id) {
            return Err(BackendError::Invalid("backend.order_unavailable"));
        }
        let item = |name: &str, price: i64, quantity: i64| BusinessOrderItem {
            name: Some(name.to_owned()),
            price_amount_1000: Some(price),
            price_currency: Some("USD".to_owned()),
            quantity: Some(quantity),
            variant: Vec::new(),
        };
        self.business.order_loads.insert(
            order_id.to_owned(),
            BusinessOrderLoad::Loaded(BusinessOrder {
                items: vec![
                    item("Demo Arabica Beans 200g", 18_000, 2),
                    item("Demo Cold Brew Bottle 250ml", 6_000, 1),
                ],
                subtotal_amount_1000: Some(42_000),
                total_amount_1000: Some(42_000),
                currency: Some("USD".to_owned()),
            }),
        );
        self.events.push(BackendEvent::BusinessChanged);
        Ok(())
    }

    fn request_verified_name(&mut self, _chat_id: Option<ChatId>) -> BackendResult<()> {
        // Demo holds no certified name and invents none.
        Ok(())
    }

    fn settings(&self) -> Settings {
        self.model.settings.clone()
    }

    fn request_own_profile(&mut self) -> BackendResult<()> {
        // The demo profile stands locally; nothing to fetch.
        Ok(())
    }

    fn update_settings(&mut self, settings: Settings) -> BackendResult<()> {
        if self.model.settings == settings {
            return Ok(());
        }
        let profile_changed = settings.profile_name != self.model.settings.profile_name
            || settings.about != self.model.settings.about
            || settings.about_emoji != self.model.settings.about_emoji
            || settings.about_expiry_secs != self.model.settings.about_expiry_secs
            || settings.own_photo != self.model.settings.own_photo;
        self.model.settings = settings;
        self.events.push(BackendEvent::SettingsChanged(Box::new(self.model.settings.clone())));
        if profile_changed {
            // No account stands behind the demo data, so
            // the local apply is the settlement.
            self.events.push(BackendEvent::OwnProfileSaveSettled { success: true, message: None });
        }
        Ok(())
    }

    fn sweep_expired_messages(&mut self, now: i64) -> bool {
        // Ahead of the deadline the answer is the
        // deadline alone; the model scan stands only
        // once a timer falls due (or before the first
        // sweep has read the model at all).
        if self.next_expiry_at != 0 && now < self.next_expiry_at {
            return false;
        }
        let swept = self.model.expire_messages(now);
        self.next_expiry_at = self.model.next_message_expiry().unwrap_or(i64::MAX);
        if swept.is_empty() {
            return false;
        }
        let mut touched: Vec<ChatId> = Vec::new();
        for (chat_id, message_id) in swept {
            self.receipts.remove(&message_id);
            self.events.push(BackendEvent::MessageDeleted { chat_id, message_id });
            if !touched.contains(&chat_id) {
                touched.push(chat_id);
            }
        }
        for chat_id in touched {
            self.push_chat_upsert(chat_id);
        }
        true
    }

    fn next_expiry_at(&self) -> Option<i64> {
        (self.next_expiry_at != 0 && self.next_expiry_at != i64::MAX)
            .then_some(self.next_expiry_at)
    }

    fn drain_events(&mut self) -> Vec<BackendEvent> {
        std::mem::take(&mut self.events)
    }

    fn queued_events(&self) -> usize {
        self.events.len()
    }

    fn park_session(&mut self) -> BackendResult<()> {
        // No worker stands behind the demo data; parking
        // it for an account switch is a no-op the shell
        // may always perform.
        Ok(())
    }

    /// The exact demo model, demo clock included, so demo
    /// renders and headless shots stay byte-stable.
    fn snapshot(&self) -> DemoModel {
        self.model.clone()
    }
}

impl DemoBackend {
    fn require_channel(&self, id: ChannelId) -> BackendResult<&Channel> {
        self.model
            .channels()
            .iter()
            .find(|channel| channel.id == id)
            .ok_or(BackendError::UnknownChannel(id))
    }

    fn push_community_update(&mut self, id: CommunityId) {
        if let Some(community) =
            self.model.communities().iter().find(|community| community.id == id)
        {
            self.events.push(BackendEvent::CommunityUpdated(community.clone()));
        }
    }

    fn settle_community(
        &mut self,
        community_id: Option<CommunityId>,
        action: CommunityActionKind,
        success: bool,
        message: Option<String>,
    ) {
        self.events.push(BackendEvent::CommunityActionSettled {
            community_id,
            action,
            success,
            message,
        });
    }

    fn settle_channel(
        &mut self,
        channel_id: Option<ChannelId>,
        action: ChannelActionKind,
        success: bool,
        message: Option<String>,
    ) {
        self.events.push(BackendEvent::ChannelActionSettled {
            channel_id,
            action,
            success,
            message,
        });
    }

    /// The demo group record for a write, seeding a
    /// group created after the backend stood up.
    fn demo_group(&mut self, chat_id: ChatId) -> BackendResult<&mut GroupInfo> {
        if !self.require_chat(chat_id)?.is_group() {
            return Err(BackendError::Invalid("backend.group_settings_only_group"));
        }
        Ok(self.groups.entry(chat_id).or_insert_with(|| GroupInfo {
            members_loaded: true,
            own_admin: true,
            permissions: GroupPermissions {
                approval: Some(false),
                announce: Some(false),
                locked: Some(false),
                member_add_admins_only: Some(false),
                member_link_admins_only: Some(false),
                no_frequently_forwarded: Some(false),
                allow_admin_reports: Some(false),
                limit_sharing: Some(false),
            },
            ..GroupInfo::default()
        }))
    }

    fn settle_group(
        &mut self,
        chat_id: Option<ChatId>,
        action: GroupActionKind,
        success: bool,
        message: Option<String>,
    ) {
        self.events.push(BackendEvent::GroupActionSettled { chat_id, action, success, message });
    }

    fn push_channel_update(&mut self, id: ChannelId) {
        if let Some(channel) = self.model.channels().iter().find(|channel| channel.id == id) {
            self.events.push(BackendEvent::ChannelUpdated(channel.clone()));
        }
    }
}

/// Whether `user_jid` names one account the way the
/// channel admin target field resolves it: a phone or
/// LID address with a numeric local part. The live
/// adapter validates the same shape before dispatch;
/// the server remains the authority on the account.
pub(crate) fn valid_user_jid(user_jid: &str) -> bool {
    let Some((local, domain)) = user_jid.trim().split_once('@') else {
        return false;
    };
    if !matches!(domain, "s.whatsapp.net" | "lid") {
        return false;
    }
    let number = local.split(':').next().unwrap_or_default();
    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MessageStatus, Sender, Theme};

    fn chat_ids(chats: &[Chat]) -> Vec<u32> {
        chats.iter().map(|chat| chat.id.0).collect()
    }

    #[test]
    fn demo_backend_starts_connected_and_drain_clears() {
        let mut backend = DemoBackend::demo();
        assert_eq!(backend.drain_events(), vec![BackendEvent::Connected]);
        assert!(backend.drain_events().is_empty());
        // The default is empty and claims no
        // connection, never the demo dataset, so a
        // stand-in taken on the live path paints no
        // sample chats as the account.
        let mut empty = DemoBackend::default();
        assert_eq!(empty.model(), &DemoModel::empty());
        assert!(empty.drain_events().is_empty());
        assert_eq!(empty.own_business_profile(), BusinessProfileState::Loading);
    }

    #[test]
    fn demo_common_groups_read_the_seeded_member_records() {
        let mut backend = DemoBackend::demo();
        // Emma stands in Weekend Hikers by the seeded
        // first-name record, with its member line whole.
        assert_eq!(
            backend.common_groups(ChatId(1)),
            vec![CommonGroup {
                chat_id: ChatId(2),
                members_line: "Emma, Liam, Sofia, You".to_owned(),
            }]
        );
        // Noah stands in Family; Ava in no demo
        // group, and a group chat itself carries no
        // section.
        assert_eq!(
            backend.common_groups(ChatId(6)),
            vec![CommonGroup {
                chat_id: ChatId(5),
                members_line: "Mom, Dad, Noah, You".to_owned(),
            }]
        );
        assert!(backend.common_groups(ChatId(7)).is_empty(), "Ava shares no group");
        assert!(backend.common_groups(ChatId(2)).is_empty(), "a group carries no section");
        // A member added locally stands by chat id, and
        // removing her takes the row away again.
        backend.add_group_participants(ChatId(5), &[ChatId(7)]).unwrap();
        assert_eq!(
            backend.common_groups(ChatId(7)),
            vec![CommonGroup {
                chat_id: ChatId(5),
                members_line: "Mom, Dad, Noah, You, Ava Thompson".to_owned(),
            }]
        );
        backend.remove_group_member(ChatId(5), "demo:Ava Thompson").unwrap();
        assert!(backend.common_groups(ChatId(7)).is_empty(), "the removal drops the row");
    }

    #[test]
    fn demo_save_contact_answers_locally_and_invents_no_lookup() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        backend.save_contact("6281200000099", "Alex Rivera", "Alex", true).unwrap();
        assert_eq!(
            backend.drain_events(),
            vec![BackendEvent::ContactSaved { phone: "6281200000099".to_owned() }]
        );
        assert_eq!(
            backend.saved_contacts.get("6281200000099").map(String::as_str),
            Some("Alex Rivera")
        );
        // The save invents no directory answer: the
        // lookup after it still refuses, the demo rule.
        assert!(matches!(
            backend.lookup_contact(&ContactLookup::Phone("6281200000099".to_owned())),
            Err(BackendError::Unsupported(_))
        ));
    }

    #[test]
    fn demo_labels_save_delete_and_associate() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        let names: Vec<String> = backend.labels().iter().map(|label| label.name.clone()).collect();
        assert_eq!(names, vec!["Family", "Work"]);
        // Duplicate and empty names refuse before any change.
        assert!(matches!(backend.save_label(None, " work ", 1), Err(BackendError::Invalid(_))));
        assert!(matches!(backend.save_label(None, "  ", 1), Err(BackendError::Invalid(_))));
        backend.next_label_id = u64::MAX;
        let id = backend.save_label(None, "Travel", 4).unwrap();
        assert_eq!(id, format!("demo-label-{}", u64::MAX));
        assert_eq!(backend.drain_events(), vec![BackendEvent::LabelsChanged]);
        backend.set_chat_label(&id, ChatId(3), true).unwrap();
        // Standing value is a no-op with no event.
        backend.drain_events();
        backend.set_chat_label(&id, ChatId(3), true).unwrap();
        assert!(backend.drain_events().is_empty());
        backend.set_chat_label(&id, ChatId(3), false).unwrap();
        // Message associations toggle the same way; the
        // demo Work tag stands on message 3.
        assert!(backend
            .labels()
            .iter()
            .find(|label| label.id == "demo-label-work")
            .is_some_and(|label| label.message_ids == vec![MessageId(3)]));
        backend.set_message_label(&id, MessageId(3), true).unwrap();
        backend.drain_events();
        backend.set_message_label(&id, MessageId(3), true).unwrap();
        assert!(backend.drain_events().is_empty(), "standing value is a no-op");
        assert_eq!(
            backend.set_message_label(&id, MessageId(99), true),
            Err(BackendError::UnknownMessage(MessageId(99)))
        );
        assert_eq!(
            backend.delete_label("missing"),
            Err(BackendError::UnknownLabel("missing".to_owned()))
        );
        backend.delete_label(&id).unwrap();
        assert!(backend.labels().iter().all(|label| label.id != id));
        // A created list stamps its kind and color at once.
        let list = backend.create_list("Campus").unwrap();
        let created = backend.labels().into_iter().find(|label| label.id == list).unwrap();
        assert_eq!(created.color, 5);
        assert_eq!(created.list_type, Some(5));
        assert!(created.is_custom_list());
        // The snapshot carries the same label set.
        assert_eq!(backend.snapshot().labels().len(), backend.labels().len());
    }

    #[test]
    fn demo_lookup_refuses_and_resolve_reads_the_roster() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        assert_eq!(
            backend.lookup_contact(&ContactLookup::Phone("6281200000000".to_owned())),
            Err(BackendError::Unsupported("contact lookup"))
        );
        backend.resolve_contact("3").unwrap();
        assert_eq!(backend.drain_events(), vec![BackendEvent::ContactResolved(ChatId(3))]);
        assert_eq!(
            backend.resolve_contact("6281200000000"),
            Err(BackendError::Unsupported("contact lookup"))
        );
    }

    #[test]
    fn chats_match_model_order_filter_and_search() {
        let backend = DemoBackend::demo();
        // Parity with DemoModel::visible_chats for the default view:
        // pinned first, then recent, archived hidden.
        let model_ids: Vec<u32> =
            backend.model().visible_chats().iter().map(|chat| chat.id.0).collect();
        assert_eq!(chat_ids(&backend.chats(ChatFilter::All, "")), model_ids);
        assert_eq!(chat_ids(&backend.chats(ChatFilter::All, "")), vec![1, 2, 8, 3, 4, 5, 7]);
        assert_eq!(chat_ids(&backend.chats(ChatFilter::Archived, "")), vec![6]);
        assert_eq!(chat_ids(&backend.chats(ChatFilter::Groups, "")), vec![2, 5]);
        // Name search and message-body search, case-insensitive.
        assert_eq!(chat_ids(&backend.chats(ChatFilter::All, " EMMA ")), vec![1]);
        assert_eq!(chat_ids(&backend.chats(ChatFilter::All, "shaded route")), vec![2]);
        assert!(backend.chats(ChatFilter::All, "no such text").is_empty());
        // A read never disturbs the model's own filter or query.
        assert_eq!(backend.model().filter(), ChatFilter::All);
        assert_eq!(backend.model().search_query(), "");
    }

    #[test]
    fn chat_reads_and_badge_counts() {
        let backend = DemoBackend::demo();
        assert_eq!(backend.chat(ChatId(1)).unwrap().name, "Emma Wilson");
        assert_eq!(backend.chat(ChatId(99)), Err(BackendError::UnknownChat(ChatId(99))));
        assert_eq!(backend.unread_badge_count(), 8);
        assert_eq!(backend.archived_count(), 1);
    }

    #[test]
    fn messages_are_oldest_first_and_unknown_chat_errors() {
        let backend = DemoBackend::demo();
        let messages = backend.messages(ChatId(1)).unwrap();
        assert_eq!(messages.len(), 6);
        assert!(messages.windows(2).all(|pair| pair[0].sent_at <= pair[1].sent_at));
        assert_eq!(backend.messages(ChatId(99)), Err(BackendError::UnknownChat(ChatId(99))));
    }

    #[test]
    fn demo_receipt_history_seeds_the_own_read_message_only() {
        let backend = DemoBackend::demo();
        // The seeded own read message in the first
        // direct chat carries its labelled history.
        let receipts = backend.message_receipts(MessageId(2));
        assert_eq!(
            receipts.iter().map(|receipt| receipt.kind).collect::<Vec<_>>(),
            [ReceiptKind::Sent, ReceiptKind::Delivered, ReceiptKind::Read]
        );
        assert!(receipts.iter().all(|receipt| receipt.actor.is_none()));
        assert!(receipts.windows(2).all(|pair| pair[0].at_minutes < pair[1].at_minutes));
        // Every other message answers honestly empty.
        assert!(backend.message_receipts(MessageId(1)).is_empty());
        assert!(backend.message_receipts(MessageId(999)).is_empty());
    }

    #[test]
    fn demo_media_carries_its_thumbnail_and_fetch_is_a_no_op() {
        let mut backend = DemoBackend::demo();
        let messages = backend.messages(ChatId(1)).unwrap();
        let photo = messages
            .iter()
            .find(|message| message.kind == crate::model::MessageKind::Image)
            .expect("demo dataset carries a photo");
        // The labelled thumbnail fixture stands on the
        // message, so the tile paints a scenic preview
        // the native way, and asking for full bytes
        // changes nothing and queues nothing: no fuller
        // demo bytes stand behind the thumbnail.
        assert_eq!(
            photo.paintable_media_bytes().map(|bytes| &bytes[..]),
            Some(crate::model::DEMO_MEDIA_PHOTO_JPEG)
        );
        backend.drain_events();
        backend.request_photo_bytes(&[photo.id]).unwrap();
        backend.retry_photo_bytes(&[photo.id]).unwrap();
        assert!(backend.drain_events().is_empty());
        let after = backend.messages(ChatId(1)).unwrap();
        let after = after.iter().find(|message| message.id == photo.id).unwrap();
        assert_eq!(after.media_bytes, photo.media_bytes, "thumbnail stands");
        // fetch_video refuses a photo by kind, and the
        // demo video fixture by test mode, queueing
        // nothing either way.
        let refused = backend.fetch_video(photo.id).unwrap_err();
        assert!(refused.to_string().contains("not a video"), "{refused}");
        let video = messages
            .iter()
            .find(|message| message.kind == crate::model::MessageKind::Video)
            .expect("demo dataset carries a video");
        assert_eq!(
            video.paintable_media_bytes().map(|bytes| &bytes[..]),
            Some(crate::model::DEMO_MEDIA_VIDEO_POSTER_JPEG)
        );
        let refused = backend.fetch_video(video.id).unwrap_err();
        assert!(refused.to_string().contains("test mode"), "{refused}");
        assert!(backend.drain_events().is_empty());
    }

    #[test]
    fn send_message_emits_events_and_unarchives() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        let id = backend.send_message(ChatId(6), "  Back again.  ", None, &[]).unwrap();
        let events = backend.drain_events();
        assert_eq!(events[0], BackendEvent::MessageSent { chat_id: ChatId(6), message_id: id });
        match &events[1] {
            BackendEvent::ChatUpserted(chat) => {
                assert_eq!(chat.id, ChatId(6));
                assert!(!chat.archived);
                assert_eq!(chat.unread_count, 0);
            }
            other => panic!("expected chat upsert, got {other:?}"),
        }
        let last = backend.messages(ChatId(6)).unwrap().pop().unwrap();
        assert_eq!(last.body, "Back again.");
        assert_eq!(last.sender, Sender::Me);
        assert_eq!(last.status, MessageStatus::Sent);
    }

    #[test]
    fn send_with_mentions_paints_the_picked_span() {
        // The demo echo resolves the picked address to
        // its roster label and paints only that
        // occurrence, the live display rule.
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        let mentions = vec!["demo:Emma".to_owned()];
        let id = backend.send_message(ChatId(2), "hi @Emma and @Emma", None, &mentions).unwrap();
        let sent = backend.messages(ChatId(2)).unwrap().into_iter().find(|m| m.id == id).unwrap();
        assert_eq!(sent.mention_spans.len(), 1);
        assert_eq!(sent.mention_spans[0].text, "@Emma");
        assert_eq!(sent.mention_spans[0].range, 3..8);
    }

    #[test]
    fn send_refusals_do_not_mutate_or_emit() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        assert_eq!(
            backend.send_message(ChatId(1), "   ", None, &[]),
            Err(BackendError::EmptyMessage)
        );
        assert_eq!(
            backend.send_message(ChatId(99), "hello", None, &[]),
            Err(BackendError::UnknownChat(ChatId(99)))
        );
        assert!(backend.drain_events().is_empty());
        assert_eq!(backend.model(), &DemoModel::demo());
    }

    #[test]
    fn send_comment_echoes_parented_under_its_post() {
        let mut backend = DemoBackend::demo();
        backend.create_community("Morning Class", None).unwrap();
        let announcement = backend.communities()[0].announcement_chat.unwrap();
        let post = backend.send_message(announcement, "Hall booking is open.", None, &[]).unwrap();
        backend.drain_events();
        let id = backend.send_comment(announcement, post, "  First comment.  ").unwrap();
        // The returned id is the echo's own, never the
        // parent post's.
        assert_ne!(id, post);
        let events = backend.drain_events();
        assert_eq!(events[0], BackendEvent::MessageSent { chat_id: announcement, message_id: id });
        assert!(matches!(events[1], BackendEvent::ChatUpserted(_)));
        let sent =
            backend.messages(announcement).unwrap().into_iter().find(|m| m.id == id).unwrap();
        assert_eq!(sent.body, "First comment.");
        assert_eq!(sent.sender, Sender::Me);
        assert_eq!(sent.status, MessageStatus::Sent);
        assert_eq!(sent.comment_parent, Some(post));
        // Threaded under the post, not quoting it.
        assert_eq!(sent.reply_to, None);
        assert_eq!(sent.quoted_body, None);
    }

    #[test]
    fn send_comment_outside_an_announcement_group_is_refused() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // A plain group and a direct chat refuse by
        // name, and no ordinary message files instead.
        for (chat_id, parent) in [(ChatId(2), MessageId(6)), (ChatId(1), MessageId(1))] {
            assert_eq!(
                backend.send_comment(chat_id, parent, "first"),
                Err(BackendError::Invalid("backend.comments_community_announcement"))
            );
        }
        assert_eq!(
            backend.send_comment(ChatId(99), MessageId(1), "first"),
            Err(BackendError::UnknownChat(ChatId(99)))
        );
        assert!(backend.drain_events().is_empty());
        assert_eq!(backend.model(), &DemoModel::demo());
        // Inside an announcement group, a parent from
        // another chat, a missing parent and a blank
        // body refuse the same honest way.
        backend.create_community("Morning Class", None).unwrap();
        let announcement = backend.communities()[0].announcement_chat.unwrap();
        let post = backend.send_message(announcement, "Hall booking is open.", None, &[]).unwrap();
        backend.drain_events();
        assert_eq!(
            backend.send_comment(announcement, MessageId(6), "wrong chat"),
            Err(BackendError::UnknownMessage(MessageId(6)))
        );
        assert_eq!(
            backend.send_comment(announcement, MessageId(99), "gone"),
            Err(BackendError::UnknownMessage(MessageId(99)))
        );
        assert_eq!(
            backend.send_comment(announcement, post, "   "),
            Err(BackendError::EmptyMessage)
        );
        assert!(backend.drain_events().is_empty());
        assert_eq!(backend.messages(announcement).unwrap().len(), 1);
    }

    #[test]
    fn archive_mute_favorite_and_read_flags() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();

        backend.set_archived(ChatId(3), true).unwrap();
        assert!(!chat_ids(&backend.chats(ChatFilter::All, "")).contains(&3));
        // Setting the same value again is a no-op, not an event.
        backend.set_archived(ChatId(3), true).unwrap();
        assert_eq!(backend.drain_events().len(), 1);
        backend.set_archived(ChatId(3), false).unwrap();

        backend.set_muted(ChatId(1), true).unwrap();
        assert_eq!(backend.unread_badge_count(), 6);
        backend.mark_read(ChatId(1)).unwrap();
        assert_eq!(backend.chat(ChatId(1)).unwrap().unread_count, 0);
        backend.mark_unread(ChatId(1)).unwrap();
        assert_eq!(backend.chat(ChatId(1)).unwrap().unread_count, 1);

        backend.set_favorite(ChatId(4), true).unwrap();
        assert!(chat_ids(&backend.chats(ChatFilter::Favorites, "")).contains(&4));

        backend.mute_chat_for(ChatId(3), crate::rowmenu::MuteChoice::Week).unwrap();
        assert!(backend.chat(ChatId(3)).unwrap().muted);
        assert_eq!(
            backend.mute_chat_for(ChatId(99), crate::rowmenu::MuteChoice::Always),
            Err(BackendError::UnknownChat(ChatId(99)))
        );
        assert_eq!(backend.set_muted(ChatId(99), true), Err(BackendError::UnknownChat(ChatId(99))));
        assert_eq!(backend.mark_read(ChatId(99)), Err(BackendError::UnknownChat(ChatId(99))));
    }

    #[test]
    fn pin_limit_is_a_typed_error() {
        let mut backend = DemoBackend::demo();
        backend.set_pinned(ChatId(3), true).unwrap(); // third pin
        assert_eq!(backend.set_pinned(ChatId(4), true), Err(BackendError::PinLimitReached));
        assert!(!backend.chat(ChatId(4)).unwrap().pinned);
        backend.set_pinned(ChatId(3), false).unwrap();
        backend.set_pinned(ChatId(4), true).unwrap();
        assert_eq!(chat_ids(&backend.chats(ChatFilter::All, ""))[..3], [1, 2, 4]);
    }

    #[test]
    fn delete_message_emits_and_unknown_errors() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        backend.delete_message(MessageId(5)).unwrap();
        let events = backend.drain_events();
        assert_eq!(
            events[0],
            BackendEvent::MessageDeleted { chat_id: ChatId(1), message_id: MessageId(5) }
        );
        assert!(matches!(events[1], BackendEvent::ChatUpserted(_)));
        assert_eq!(backend.messages(ChatId(1)).unwrap().len(), 5);
        assert_eq!(
            backend.delete_message(MessageId(5)),
            Err(BackendError::UnknownMessage(MessageId(5)))
        );
    }

    #[test]
    fn channel_reaction_writes_the_one_backend_tally() {
        let mut backend = DemoBackend::demo();
        let channel_id = backend.channels()[0].id;
        assert_eq!(backend.channel_posts(channel_id)[0].my_reaction, None);
        let post_id = backend.channel_posts(channel_id)[0].id.clone();
        backend.set_channel_reaction(channel_id, &post_id, "\u{2764}").unwrap();
        let post = &backend.channel_posts(channel_id)[0];
        assert_eq!(post.my_reaction.as_deref(), Some("\u{2764}"));
        assert_eq!(post.reactions, vec![("\u{2764}".to_owned(), 1)]);
        backend.set_channel_reaction(channel_id, &post_id, "").unwrap();
        assert_eq!(backend.channel_posts(channel_id)[0].my_reaction, None);
    }

    #[test]
    fn keep_write_mutates_the_disappearing_demo_message_only() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // Message 5 is the demo disappearing message.
        backend.set_message_kept(MessageId(5), true).unwrap();
        assert_eq!(
            backend.drain_events(),
            vec![BackendEvent::MessageKeepChanged {
                chat_id: ChatId(1),
                message_id: MessageId(5),
                kept: true,
            }]
        );
        let kept = backend
            .messages(ChatId(1))
            .unwrap()
            .into_iter()
            .find(|message| message.id == MessageId(5))
            .unwrap();
        assert!(kept.kept && kept.expires_at != 0);
        // Same value again: no mutation, no event.
        backend.set_message_kept(MessageId(5), true).unwrap();
        assert!(backend.drain_events().is_empty());
        backend.set_message_kept(MessageId(5), false).unwrap();
        // A message with no expiry refuses honestly.
        assert_eq!(
            backend.set_message_kept(MessageId(1), true),
            Err(BackendError::Invalid("backend.message_not_disappearing"))
        );
        assert_eq!(
            backend.set_message_kept(MessageId(99), true),
            Err(BackendError::UnknownMessage(MessageId(99)))
        );
    }

    #[test]
    fn expiry_sweep_removes_due_demo_message_and_spares_kept() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // Message 5 expires at the demo stamp; ahead
        // of it the sweep answers from the deadline
        // and queues nothing.
        assert!(!backend.sweep_expired_messages(4_102_444_799));
        assert!(backend.drain_events().is_empty());
        assert_eq!(backend.next_expiry_at(), Some(4_102_444_800));
        // Kept, it stands past the stamp whole.
        backend.set_message_kept(MessageId(5), true).unwrap();
        backend.drain_events();
        assert!(!backend.sweep_expired_messages(4_102_444_800));
        assert!(backend.messages(ChatId(1)).unwrap().iter().any(|m| m.id == MessageId(5)));
        // Unkept, the same second sweeps it in-session
        // and announces the deletion plus the chat row.
        backend.set_message_kept(MessageId(5), false).unwrap();
        backend.drain_events();
        assert!(backend.sweep_expired_messages(4_102_444_800));
        let events = backend.drain_events();
        assert_eq!(
            events[0],
            BackendEvent::MessageDeleted { chat_id: ChatId(1), message_id: MessageId(5) }
        );
        assert!(matches!(events[1], BackendEvent::ChatUpserted(_)));
        assert!(backend.messages(ChatId(1)).unwrap().iter().all(|m| m.id != MessageId(5)));
        assert_eq!(backend.next_expiry_at(), None);
        // A send into a disappearing chat stamps the
        // timer, so it joins the sweep standing.
        backend.set_disappearing_timer(ChatId(1), 86_400).unwrap();
        let id = backend.send_message(ChatId(1), "gone tomorrow", None, &[]).unwrap();
        let sent = backend.model.message(id).unwrap();
        assert!(sent.expires_at > 1_700_000_000, "the demo send carries a real expiry");
        assert_eq!(backend.next_expiry_at(), Some(sent.expires_at));
    }

    #[test]
    fn star_and_reaction_writes_mutate_and_emit() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // Message 1 starts unstarred with no reaction.
        backend.set_message_starred(MessageId(1), true).unwrap();
        backend.set_message_reaction(MessageId(1), Some("\u{1f44d}")).unwrap();
        assert_eq!(
            backend.drain_events(),
            vec![
                BackendEvent::MessageStarChanged {
                    chat_id: ChatId(1),
                    message_id: MessageId(1),
                    starred: true,
                },
                BackendEvent::MessageReactionChanged {
                    chat_id: ChatId(1),
                    message_id: MessageId(1),
                    reaction: Some("\u{1f44d}".to_owned()),
                },
            ]
        );
        let message = &backend.messages(ChatId(1)).unwrap()[0];
        assert!(message.starred);
        assert_eq!(message.my_reaction.as_deref(), Some("\u{1f44d}"));
        assert_eq!(message.reactions, vec![("\u{1f44d}".to_owned(), 1)]);
        // Same values again: no mutation, no event.
        backend.set_message_starred(MessageId(1), true).unwrap();
        backend.set_message_reaction(MessageId(1), Some("\u{1f44d}")).unwrap();
        assert!(backend.drain_events().is_empty());
        // Clearing the reaction and unstar round-trip.
        backend.set_message_reaction(MessageId(1), None).unwrap();
        backend.set_message_starred(MessageId(1), false).unwrap();
        let message = &backend.messages(ChatId(1)).unwrap()[0];
        assert!(!message.starred);
        assert_eq!(message.my_reaction, None);
        assert!(message.reactions.is_empty());
        assert_eq!(
            backend.set_message_starred(MessageId(99), true),
            Err(BackendError::UnknownMessage(MessageId(99)))
        );
        assert_eq!(
            backend.set_message_reaction(MessageId(99), None),
            Err(BackendError::UnknownMessage(MessageId(99)))
        );
    }

    #[test]
    fn reply_pin_and_revoke_writes_mutate_and_emit() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        let id = backend.send_message(ChatId(1), "quoted", Some(MessageId(1)), &[]).unwrap();
        let sent = backend.messages(ChatId(1)).unwrap().into_iter().find(|m| m.id == id).unwrap();
        assert_eq!(sent.reply_to, Some(MessageId(1)));
        assert!(sent.quoted_body.is_some());
        // A foreign reply target refuses the send whole.
        assert_eq!(
            backend.send_message(ChatId(1), "wrong", Some(MessageId(6)), &[]),
            Err(BackendError::UnknownMessage(MessageId(6)))
        );
        backend.set_message_pinned(MessageId(1), true, PinDuration::Days7).unwrap();
        backend.set_message_pinned(MessageId(1), true, PinDuration::Days7).unwrap();
        backend.delete_message_for_everyone(MessageId(1)).unwrap();
        let events = backend.drain_events();
        assert!(events.contains(&BackendEvent::MessagePinChanged {
            chat_id: ChatId(1),
            message_id: MessageId(1),
            pinned: true,
        }));
        assert!(events.contains(&BackendEvent::MessageRevoked {
            chat_id: ChatId(1),
            message_id: MessageId(1),
        }));
        let tombstone = &backend.messages(ChatId(1)).unwrap()[0];
        assert!(tombstone.deleted && tombstone.body.is_empty());
        // Forwarding the tombstone refuses.
        assert!(backend.forward_message(MessageId(1), ChatId(2)).is_err());
        assert_eq!(
            backend.set_message_pinned(MessageId(99), true, PinDuration::Hours24),
            Err(BackendError::UnknownMessage(MessageId(99)))
        );
    }

    #[test]
    fn drafts_park_per_chat_and_preview_in_the_snapshot() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        assert_eq!(backend.draft(ChatId(1)).unwrap(), "");
        backend.set_draft(ChatId(1), "half typed").unwrap();
        backend.set_draft(ChatId(3), "other chat").unwrap();
        assert_eq!(
            backend.drain_events(),
            vec![
                BackendEvent::DraftChanged { chat_id: ChatId(1), draft: "half typed".to_owned() },
                BackendEvent::DraftChanged { chat_id: ChatId(3), draft: "other chat".to_owned() },
            ]
        );
        assert_eq!(backend.draft(ChatId(1)).unwrap(), "half typed");
        // Same value again: no event.
        backend.set_draft(ChatId(1), "half typed").unwrap();
        assert!(backend.drain_events().is_empty());
        // The snapshot carries drafts as port data, and the
        // row preview reads the standing text.
        let snapshot = backend.snapshot();
        assert_eq!(snapshot.draft_preview(ChatId(1)), Some("half typed"));
        assert_eq!(snapshot.drafts().len(), 2);
        // Sending clears only that chat's draft.
        backend.send_message(ChatId(1), "half typed, finished", None, &[]).unwrap();
        assert_eq!(backend.draft(ChatId(1)).unwrap(), "");
        assert_eq!(backend.draft(ChatId(3)).unwrap(), "other chat");
        assert!(backend
            .drain_events()
            .contains(&BackendEvent::DraftChanged { chat_id: ChatId(1), draft: String::new() }));
        // Empty clears, unknown chats refuse, blank never previews.
        backend.set_draft(ChatId(3), "").unwrap();
        assert!(backend.drafts().is_empty());
        backend.set_draft(ChatId(3), "   ").unwrap();
        assert_eq!(backend.snapshot().draft_preview(ChatId(3)), None);
        assert_eq!(backend.draft(ChatId(99)), Err(BackendError::UnknownChat(ChatId(99))));
        assert_eq!(
            backend.set_draft(ChatId(99), "ghost"),
            Err(BackendError::UnknownChat(ChatId(99)))
        );
    }

    #[test]
    fn clear_delete_and_leave_chats() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // Chat 2 is a group with a starred message in the
        // demo set or not; the keep rule is checked by
        // count either way.
        let before = backend.messages(ChatId(1)).unwrap().len();
        assert!(before > 0);
        backend.clear_chat(ChatId(1), false).unwrap();
        assert!(backend.messages(ChatId(1)).unwrap().is_empty());
        assert!(backend.chat(ChatId(1)).is_ok(), "the row stays");
        assert!(backend.drain_events().contains(&BackendEvent::ChatCleared(ChatId(1))));

        backend.leave_group(ChatId(2)).unwrap();
        assert!(backend.chat(ChatId(2)).unwrap().archived);
        assert_eq!(
            backend.leave_group(ChatId(1)),
            Err(BackendError::Unsupported("leave group")),
            "a direct chat cannot be left"
        );

        backend.set_draft(ChatId(3), "parked").unwrap();
        backend.delete_chat(ChatId(3)).unwrap();
        assert_eq!(backend.chat(ChatId(3)), Err(BackendError::UnknownChat(ChatId(3))));
        assert!(backend.drafts().is_empty(), "the draft goes with the chat");
        assert!(backend.drain_events().contains(&BackendEvent::ChatDeleted(ChatId(3))));
        assert_eq!(
            backend.clear_chat(ChatId(99), false),
            Err(BackendError::UnknownChat(ChatId(99)))
        );
        assert_eq!(backend.delete_chat(ChatId(99)), Err(BackendError::UnknownChat(ChatId(99))));
    }

    #[test]
    fn poll_and_event_file_and_validate() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        backend
            .send_poll(ChatId(1), "Lunch?", &["Sushi".to_owned(), "Ramen".to_owned()], false)
            .unwrap();
        assert_eq!(backend.messages(ChatId(1)).unwrap().last().unwrap().body, "Lunch?");
        assert_eq!(
            backend.send_poll(ChatId(1), "Q", &["only".to_owned()], false),
            Err(BackendError::Invalid("poll.error_needs_question_and_options"))
        );
        let fields = EventDraftFields {
            name: "Demo day".to_owned(),
            description: String::new(),
            start_wall_minutes: 100,
            end_wall_minutes: Some(50),
            location: String::new(),
            link: String::new(),
            extra_guests: false,
        };
        assert_eq!(
            backend.create_event(ChatId(1), &fields),
            Err(BackendError::Invalid("event.error_end"))
        );
        let fields = EventDraftFields { end_wall_minutes: Some(160), ..fields };
        backend.create_event(ChatId(1), &fields).unwrap();
        assert_eq!(backend.messages(ChatId(1)).unwrap().last().unwrap().body, "Demo day");
    }

    #[test]
    fn voice_send_edit_recording_and_played() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // A recorded note files the voice bubble with
        // its length and waveform, no stored bytes.
        let note = OutgoingMedia {
            kind: OutgoingMediaKind::Voice,
            data: vec![1, 2, 3],
            mime: "audio/ogg; codecs=opus".to_owned(),
            caption: String::new(),
            file_name: None,
            seconds: 7,
            view_once: false,
            waveform: Some(vec![10, 50, 100]),
        };
        let id = backend.send_media(ChatId(1), &note).unwrap();
        let sent = backend.messages(ChatId(1)).unwrap().pop().unwrap();
        assert_eq!(sent.id, id);
        assert_eq!(sent.kind, crate::model::MessageKind::Voice);
        assert_eq!(sent.voice_secs, 7);
        assert_eq!(sent.voice_waveform.as_deref(), Some([10, 50, 100].as_slice()));
        assert!(sent.media_bytes.is_none());
        assert_eq!(sent.preview(), "Voice message: 0:07");
        // Recording state accepts; the demo fetch
        // refuses in the test-mode wording.
        backend.set_recording(ChatId(1), true).unwrap();
        backend.set_recording(ChatId(1), false).unwrap();
        assert!(backend.set_recording(ChatId(999), true).is_err());
        assert_eq!(
            backend.fetch_voice(id),
            Err(BackendError::Invalid("voice.demo_unavailable"))
        );
        // Prefetch is a no-op in demo, never a dispatch
        // mark: the tap still reaches the test-mode
        // refusal above.
        assert_eq!(backend.prefetch_voice(id), Ok(false));
        // The incoming demo note takes the played
        // record.
        let incoming = backend
            .messages(ChatId(4))
            .unwrap()
            .into_iter()
            .find(|message| message.kind == crate::model::MessageKind::Voice)
            .unwrap();
        assert!(!incoming.voice_played);
        backend.mark_voice_played(incoming.id).unwrap();
        assert!(
            backend
                .messages(ChatId(4))
                .unwrap()
                .into_iter()
                .find(|message| message.id == incoming.id)
                .unwrap()
                .voice_played
        );
        // Editing applies the body and the mark, and
        // answers the edited event.
        let own = backend
            .messages(ChatId(1))
            .unwrap()
            .into_iter()
            .find(|message| {
                message.is_outgoing() && message.kind == crate::model::MessageKind::Text
            })
            .unwrap();
        backend.drain_events();
        backend.edit_message(own.id, "edited body").unwrap();
        let edited = backend
            .messages(ChatId(1))
            .unwrap()
            .into_iter()
            .find(|message| message.id == own.id)
            .unwrap();
        assert_eq!(edited.body, "edited body");
        assert!(edited.edited);
        assert!(backend
            .drain_events()
            .contains(&BackendEvent::MessageEdited { chat_id: ChatId(1), message_id: own.id }));
        assert_eq!(backend.edit_message(own.id, "  "), Err(BackendError::EmptyMessage));
    }

    #[test]
    fn media_location_contact_forward_and_download() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        let photo = OutgoingMedia {
            kind: OutgoingMediaKind::Photo,
            data: vec![1, 2, 3],
            mime: "image/png".to_owned(),
            caption: "look".to_owned(),
            file_name: Some("look.png".to_owned()),
            seconds: 0,
            view_once: false,
            waveform: None,
        };
        let id = backend.send_media(ChatId(1), &photo).unwrap();
        let sent = backend.messages(ChatId(1)).unwrap().pop().unwrap();
        assert_eq!(sent.id, id);
        assert_eq!(sent.kind, crate::model::MessageKind::Image);
        assert_eq!(sent.body, "look");
        assert_eq!(sent.media_bytes.as_deref(), Some([1, 2, 3].as_slice()));
        // A sent sticker files as a sticker with no
        // caption, its pixels standing for the bubble.
        let sticker = OutgoingMedia {
            kind: OutgoingMediaKind::Sticker,
            caption: "never a caption".to_owned(),
            ..photo.clone()
        };
        backend.send_media(ChatId(1), &sticker).unwrap();
        let sent = backend.messages(ChatId(1)).unwrap().pop().unwrap();
        assert_eq!(sent.kind, crate::model::MessageKind::Sticker);
        assert_eq!(sent.body, "");
        assert_eq!(sent.preview(), "Sticker");
        assert_eq!(sent.media_bytes.as_deref(), Some([1, 2, 3].as_slice()));
        let empty = OutgoingMedia { data: Vec::new(), ..photo.clone() };
        assert!(backend.send_media(ChatId(1), &empty).is_err());
        // View-once stores no bytes.
        let once = OutgoingMedia { view_once: true, ..photo };
        backend.send_media(ChatId(1), &once).unwrap();
        let sent = backend.messages(ChatId(1)).unwrap().pop().unwrap();
        assert!(sent.view_once && sent.media_bytes.is_none());
        assert!(backend.forward_message(sent.id, ChatId(3)).is_err());
        assert!(backend.download_media(sent.id).is_err());

        backend.send_location(ChatId(1), "Campus", -1.2, 116.8).unwrap();
        let sent = backend.messages(ChatId(1)).unwrap().pop().unwrap();
        assert_eq!(sent.kind, crate::model::MessageKind::Location);
        assert_eq!(sent.body, "Campus");
        assert!(backend.send_location(ChatId(1), "Nowhere", 91.0, 0.0).is_err());

        // The demo roster carries no phone numbers.
        assert!(backend.contacts().is_empty());
        backend.send_contact(ChatId(1), "Emma", "628123456789").unwrap();
        let sent = backend.messages(ChatId(1)).unwrap().pop().unwrap();
        assert_eq!(sent.kind, crate::model::MessageKind::Contact);
        assert_eq!(sent.body, "Emma");
        assert_eq!(
            sent.contact.as_ref().map(|contact| contact.phone.as_str()),
            Some("628123456789"),
            "the card keeps the number, not just the name"
        );
        assert!(backend.send_contact(ChatId(1), "Emma", "no digits").is_err());

        backend.forward_message(id, ChatId(3)).unwrap();
        let copy = backend.messages(ChatId(3)).unwrap().pop().unwrap();
        assert_eq!(copy.body, "look");
        assert_eq!(copy.sender, Sender::Me);
        // Demo download refuses in the session wording.
        assert_eq!(
            backend.download_media(id),
            Err(BackendError::Invalid("backend.media_unavailable_session"))
        );
    }

    #[test]
    fn search_hits_carry_chat_context() {
        let backend = DemoBackend::demo();
        let hits = backend.search_messages("market");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chat_id, ChatId(6));
        assert_eq!(hits[0].chat_name, "Noah Brooks");
        assert!(backend.search_messages("  ").is_empty());
    }

    #[test]
    fn simulate_incoming_grows_unread_and_emits() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        let id = backend.simulate_incoming(ChatId(3), "Liam Carter", "Ping.").unwrap();
        assert_eq!(backend.chat(ChatId(3)).unwrap().unread_count, 1);
        let events = backend.drain_events();
        match &events[0] {
            BackendEvent::MessageReceived { message, live, mentions_me } => {
                assert!(*live && !*mentions_me, "a simulated arrival is live");
                assert_eq!(message.id, id);
                assert_eq!(message.body, "Ping.");
            }
            other => panic!("expected message received, got {other:?}"),
        }
        assert!(matches!(events[1], BackendEvent::ChatUpserted(_)));
        assert_eq!(
            backend.simulate_incoming(ChatId(99), "Ghost", "Boo."),
            Err(BackendError::UnknownChat(ChatId(99)))
        );
        assert_eq!(
            backend.simulate_incoming(ChatId(3), "Liam Carter", " "),
            Err(BackendError::EmptyMessage)
        );
    }

    #[test]
    fn status_channels_communities_and_calls() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();

        assert_eq!(backend.unseen_status_count(), 2);
        backend.mark_status_seen(StatusId(1)).unwrap();
        assert_eq!(backend.unseen_status_count(), 1);
        assert_eq!(backend.statuses()[0].id, StatusId(2));
        assert_eq!(
            backend.mark_status_seen(StatusId(99)),
            Err(BackendError::UnknownStatus(StatusId(99)))
        );

        assert_eq!(backend.channel_unread_count(), 2);
        backend.set_channel_muted(ChannelId(1), true).unwrap();
        assert_eq!(backend.channel_unread_count(), 0);
        backend.mark_channel_read(ChannelId(1)).unwrap();
        backend.set_channel_muted(ChannelId(1), false).unwrap();
        assert_eq!(backend.channel_unread_count(), 0);
        assert_eq!(
            backend.mark_channel_read(ChannelId(99)),
            Err(BackendError::UnknownChannel(ChannelId(99)))
        );

        assert_eq!(backend.communities()[0].unread_count, 4);
        backend.mark_community_read(CommunityId(1)).unwrap();
        assert_eq!(backend.communities()[0].unread_count, 0);
        assert_eq!(
            backend.mark_community_read(CommunityId(99)),
            Err(BackendError::UnknownCommunity(CommunityId(99)))
        );

        let calls = backend.calls();
        assert_eq!(calls.len(), 3);
        assert!(calls.windows(2).all(|pair| pair[0].started_at >= pair[1].started_at));
        assert_eq!(backend.missed_call_count(), 1);

        // Calls are live only: every call action refuses
        // in demo and queues nothing, never a fake call.
        // The history retry is the one no-op, because the
        // demo log stands already.
        let refused = Err(BackendError::Unsupported("calls"));
        assert_eq!(backend.start_call(ChatId(1), false), refused);
        assert_eq!(backend.start_group_call(ChatId(1), true), refused);
        assert_eq!(
            backend.start_call(ChatId(99), false),
            Err(BackendError::UnknownChat(ChatId(99)))
        );
        assert_eq!(backend.accept_call(), refused);
        assert_eq!(backend.reject_call(), refused);
        assert_eq!(backend.end_call(), refused);
        assert_eq!(backend.set_call_muted(true), refused);
        assert_eq!(backend.set_call_speaker(true), refused);
        assert_eq!(backend.set_call_video(true), refused);
        assert_eq!(backend.set_call_hand_raised(true), refused);
        assert_eq!(backend.send_call_reaction(Some("\u{1f44d}")), refused);
        assert_eq!(
            backend.invite_call_participant(ChatId(1)),
            Err(BackendError::Unsupported("calls"))
        );
        assert_eq!(backend.admit_waiting_user("10000000001@s.whatsapp.net"), refused);
        assert_eq!(backend.deny_waiting_user("10000000001@s.whatsapp.net"), refused);
        assert_eq!(backend.set_call_approval(true), refused);
        assert_eq!(backend.create_call_link(true), refused);
        assert_eq!(backend.preview_call_link("https://call.whatsapp.com/video/x"), refused);
        assert_eq!(backend.join_call_link("https://call.whatsapp.com/video/x", true), refused);
        assert_eq!(backend.request_call_history(), Ok(()));
        assert_eq!(backend.calls().len(), 3, "a refused call files no history");

        let events = backend.drain_events();
        assert!(events.contains(&BackendEvent::StatusSeen(StatusId(1))));
        assert!(events.iter().any(|e| matches!(e, BackendEvent::ChannelUpdated(_))));
        assert!(events.iter().any(|e| matches!(e, BackendEvent::CommunityUpdated(_))));
    }

    #[test]
    fn channel_admin_and_post_writes_validate_and_apply() {
        let mut model = DemoModel::demo();
        model.channels_mut()[0].role = ChannelRole::Owner;
        let mut backend = DemoBackend::from_model(model);
        let id = ChannelId(1);

        // The demo stream is the one standing post.
        let posts = backend.channel_posts(id);
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].id, "1-post");

        backend.demote_channel_admin(id, "10000000001@s.whatsapp.net").unwrap();
        assert!(backend.demote_channel_admin(id, "not-an-address").is_err());
        backend.remove_channel_picture(id).unwrap();
        backend.transfer_channel_ownership(id, "10000000002@s.whatsapp.net").unwrap();
        assert_eq!(backend.channels()[0].role, ChannelRole::Admin);
        // No longer owner: demote and transfer refuse.
        assert!(backend.demote_channel_admin(id, "10000000001@s.whatsapp.net").is_err());
        assert!(backend.transfer_channel_ownership(id, "10000000002@s.whatsapp.net").is_err());

        // A follower channel refuses every admin write.
        let follower = ChannelId(2);
        assert!(backend.remove_channel_picture(follower).is_err());
        assert!(backend.demote_channel_admin(follower, "10000000001@s.whatsapp.net").is_err());

        // Delete clears the standing post; a repeat and
        // a poll vote on a text post refuse honestly.
        backend.delete_channel_post(id, "1-post").unwrap();
        assert!(backend.channel_posts(id).is_empty());
        assert!(backend.delete_channel_post(id, "1-post").is_err());
        assert_eq!(
            backend.vote_channel_poll(id, "1-post", 0),
            Err(BackendError::Unsupported("channel poll voting"))
        );
        assert_eq!(
            backend.delete_channel_post(ChannelId(99), "99-post"),
            Err(BackendError::UnknownChannel(ChannelId(99)))
        );
    }

    #[test]
    fn owned_channel_stream_follows_media_edit_delete_and_rename() {
        let mut backend = DemoBackend::demo();
        backend.create_channel("Morning Class", "Class info").unwrap();
        let created = backend.channels()[0].clone();
        let roster = created.chat_id.expect("the roster chat files at create");
        let stream = |backend: &DemoBackend| {
            backend
                .channel_posts(created.id)
                .first()
                .map(|post| post.body.clone())
        };

        // A caption-less media post stands in the stream
        // by its preview label, and a captioned one by
        // its caption, never blanking the stream.
        let text = backend.send_message(roster, "First update", None, &[]).unwrap();
        assert_eq!(stream(&backend).as_deref(), Some("First update"));
        let photo = OutgoingMedia {
            kind: OutgoingMediaKind::Photo,
            data: vec![1, 2, 3],
            mime: "image/png".to_owned(),
            caption: String::new(),
            file_name: None,
            seconds: 0,
            view_once: false,
            waveform: None,
        };
        let bare = backend.send_media(roster, &photo).unwrap();
        assert_eq!(stream(&backend).as_deref(), Some("Photo"));
        let captioned = backend
            .send_media(
                roster,
                &OutgoingMedia { caption: "Sunset".to_owned(), ..photo.clone() },
            )
            .unwrap();
        assert_eq!(stream(&backend).as_deref(), Some("Sunset"));

        // Editing the standing post moves the stream;
        // editing an older post leaves it whole.
        backend.edit_message(captioned, "Sunset over campus").unwrap();
        assert_eq!(stream(&backend).as_deref(), Some("Sunset over campus"));
        backend.edit_message(text, "First update, revised").unwrap();
        assert_eq!(
            stream(&backend).as_deref(),
            Some("Sunset over campus"),
            "an older post's edit never moves the standing post"
        );

        // A rename renames the roster chat with the
        // channel, the one title both rows carry.
        backend
            .update_channel_info(created.id, Some("Morning Class Renamed"), None)
            .unwrap();
        assert_eq!(backend.channels()[0].name, "Morning Class Renamed");
        assert_eq!(backend.chat(roster).unwrap().name, "Morning Class Renamed");

        // Deleting the standing post falls back to the
        // previous post still standing, with its edited
        // words; deleting the last one clears the stream.
        backend.delete_message(captioned).unwrap();
        assert_eq!(stream(&backend).as_deref(), Some("Photo"));
        backend.delete_message_for_everyone(bare).unwrap();
        assert_eq!(stream(&backend).as_deref(), Some("First update, revised"));
        backend.delete_message(text).unwrap();
        assert_eq!(stream(&backend), None);
        assert!(backend.channel_posts(created.id).is_empty());

        // The channel-side edit and delete write the
        // same post the conversation carries, never a
        // second copy that drifts from it.
        let again = backend.send_message(roster, "Again", None, &[]).unwrap();
        let post_id = backend.channel_posts(created.id)[0].id.clone();
        backend.edit_channel_post(created.id, &post_id, "Again, edited").unwrap();
        let carried = backend
            .messages(roster)
            .unwrap()
            .into_iter()
            .find(|message| message.id == again)
            .expect("the roster message stands");
        assert_eq!(carried.body, "Again, edited");
        backend.delete_channel_post(created.id, &post_id).unwrap();
        assert_eq!(stream(&backend), None);
        assert!(
            backend.messages(roster).unwrap().iter().all(|message| message.id != again),
            "the channel-side delete removes the roster message"
        );
    }

    #[test]
    fn channel_create_edit_picture_poll_post_and_report() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();

        // Create lands owned at the head and settles.
        assert!(backend.create_channel("  ", "").is_err());
        backend.create_channel("Morning Class", "Class info").unwrap();
        let created = backend.channels()[0].clone();
        assert_eq!(created.name, "Morning Class");
        assert_eq!(created.role, ChannelRole::Owner);
        // The roster chat files at create, the live
        // create's order, so the owner posts from the
        // channel view through its composer; the row
        // itself stays off the chat lists, channels
        // living in their own list.
        let roster = created.chat_id.expect("the roster chat files at create");
        assert_eq!(backend.chat(roster).unwrap().kind, ChatKind::Channel);
        assert!(
            !chat_ids(&backend.chats(ChatFilter::All, "")).contains(&roster.0),
            "the roster row never rides the chat list"
        );
        backend.send_message(roster, "First update", None, &[]).unwrap();
        assert_eq!(
            backend.channel_posts(created.id)[0].body,
            "First update",
            "the sent post stands in the channel stream"
        );
        backend
            .send_poll(roster, "Lunch?", &["Yes".into(), "No".into()], false)
            .unwrap();
        assert_eq!(
            backend.channel_posts(created.id)[0].body,
            "Lunch?",
            "the composer poll stands in the stream too"
        );
        assert!(backend.drain_events().iter().any(|event| matches!(
            event,
            BackendEvent::ChannelActionSettled {
                channel_id: Some(id),
                action: ChannelActionKind::Create,
                success: true,
                ..
            } if *id == created.id
        )));

        // Edit applies the delta; an untouched field keeps
        // its value and a blank name refuses.
        backend.update_channel_info(created.id, None, Some("Info baru")).unwrap();
        assert_eq!(backend.channels()[0].name, "Morning Class");
        assert_eq!(backend.channels()[0].description, "Info baru");
        assert!(backend.update_channel_info(created.id, Some(" "), None).is_err());
        // A follower channel refuses every admin write.
        let follower = ChannelId(1);
        assert!(backend.update_channel_info(follower, Some("Baru"), None).is_err());
        assert!(backend.set_channel_picture(follower, vec![0xff, 0xd8, 0xff]).is_err());
        assert!(backend
            .create_channel_poll(follower, "Q?", &["A".into(), "B".into()], false)
            .is_err());
        assert!(backend.edit_channel_post(follower, "1-post", "Baru").is_err());

        // Picture, poll and post edit settle on the owned
        // channel; the poll question stands as its post.
        assert!(backend.set_channel_picture(created.id, Vec::new()).is_err());
        backend.set_channel_picture(created.id, vec![0xff, 0xd8, 0xff]).unwrap();
        assert!(backend
            .create_channel_poll(created.id, "Weekend?", &["Saturday".into()], false)
            .is_err());
        backend
            .create_channel_poll(
                created.id,
                "Weekend?",
                &["Saturday".into(), "Sunday".into()],
                false,
            )
            .unwrap();
        let posts = backend.channel_posts(created.id);
        assert_eq!(posts[0].body, "Weekend?");
        backend.edit_channel_post(created.id, &posts[0].id, "Weekend plan?").unwrap();
        assert_eq!(backend.channel_posts(created.id)[0].body, "Weekend plan?");
        assert!(backend.edit_channel_post(created.id, "nope", "Baru").is_err());
        let events = backend.drain_events();
        for kind in [
            ChannelActionKind::UpdateInfo,
            ChannelActionKind::SetPicture,
            ChannelActionKind::CreatePoll,
            ChannelActionKind::EditPost,
        ] {
            assert!(
                events.iter().any(|event| matches!(
                    event,
                    BackendEvent::ChannelActionSettled { action, success: true, .. }
                        if *action == kind
                )),
                "settled {kind:?}"
            );
        }

        // Group picture files on the group row only.
        let group = backend
            .chats(ChatFilter::All, "")
            .into_iter()
            .find(|chat| chat.is_group())
            .expect("demo group");
        backend.set_group_picture(group.id, vec![0xff, 0xd8, 0xff]).unwrap();
        let group = backend.chats(ChatFilter::All, "").into_iter().find(|chat| chat.id == group.id);
        let seeded_group_id = group.as_ref().map(|chat| chat.id);
        assert!(group.is_some_and(|chat| chat.photo.is_some()));
        assert!(backend.set_group_picture(ChatId(1), vec![0xff, 0xd8, 0xff]).is_err());

        // Group create files the group over the picked
        // direct chats and settles; blank subjects, no
        // picks and non-contact picks refuse.
        assert!(backend.create_group("  ", &[ChatId(1)]).is_err());
        assert!(backend.create_group("Baru", &[]).is_err());
        assert!(backend.create_group("Baru", &[seeded_group_id.unwrap()]).is_err());
        backend.create_group("New Class", &[ChatId(1)]).unwrap();
        let created = backend
            .chats(ChatFilter::Groups, "")
            .into_iter()
            .find(|chat| chat.name == "New Class")
            .expect("created group");
        assert!(created.subtitle.ends_with(", You"));
        assert!(backend.drain_events().iter().any(|event| matches!(
            event,
            BackendEvent::GroupActionSettled {
                chat_id: Some(id),
                action: GroupActionKind::Create,
                success: true,
                ..
            } if *id == created.id
        )));

        // Group management applies locally: members,
        // info, invite and permissions read back whole.
        let info = backend.group_info(created.id).expect("group info");
        assert!(info.members_loaded && info.own_admin);
        assert_eq!(info.members.len(), 2);
        assert!(info.members.iter().any(|member| member.is_self && member.admin));
        backend.update_group_info(created.id, Some("Morning Class"), Some("Class info")).unwrap();
        assert_eq!(backend.chat(created.id).unwrap().name, "Morning Class");
        assert_eq!(
            backend.group_info(created.id).unwrap().description.as_deref(),
            Some("Class info")
        );
        assert!(backend.update_group_info(created.id, Some(" "), None).is_err());
        let member = info.members.iter().find(|member| !member.is_self).unwrap().clone();
        backend.set_group_member_admin(created.id, &member.address, true).unwrap();
        assert!(backend
            .group_info(created.id)
            .unwrap()
            .members
            .iter()
            .find(|standing| standing.address == member.address)
            .is_some_and(|standing| standing.admin));
        backend.remove_group_member(created.id, &member.address).unwrap();
        assert_eq!(backend.group_info(created.id).unwrap().members.len(), 1);
        assert!(backend.remove_group_member(created.id, &member.address).is_err());
        backend.add_group_participants(created.id, &[ChatId(1)]).unwrap();
        assert_eq!(backend.group_info(created.id).unwrap().members.len(), 2);
        backend.fetch_group_invite(created.id, false).unwrap();
        let link = backend.group_info(created.id).unwrap().invite_link.unwrap();
        backend.fetch_group_invite(created.id, true).unwrap();
        assert_ne!(
            backend.group_info(created.id).unwrap().invite_link.as_deref(),
            Some(link.as_str())
        );
        backend.set_group_approval(created.id, true).unwrap();
        backend.set_group_announce(created.id, true).unwrap();
        backend.set_group_locked(created.id, true).unwrap();
        backend.set_group_permission(created.id, GroupPermission::LimitSharing, true).unwrap();
        let permissions = backend.group_info(created.id).unwrap().permissions;
        assert_eq!(permissions.approval, Some(true));
        assert_eq!(permissions.announce, Some(true));
        assert_eq!(permissions.locked, Some(true));
        assert_eq!(permissions.limit_sharing, Some(true));
        assert!(backend.group_info(ChatId(1)).is_none());

        // Requests, reported, label and history apply
        // locally over the seeded first group.
        let seeded = seeded_group_id.unwrap();
        let info = backend.group_info(seeded).expect("seeded group info");
        assert_eq!(info.permissions.approval, Some(true));
        let requests = info.join_requests.clone().expect("seeded requests");
        assert_eq!(requests.len(), 2);
        assert!(info.reported.as_ref().is_some_and(|rows| rows.len() == 1));
        backend.review_join_request(seeded, &requests[0].address, true).unwrap();
        let info = backend.group_info(seeded).unwrap();
        assert_eq!(info.join_requests.as_ref().map(Vec::len), Some(1));
        assert!(info.members.iter().any(|member| member.label == requests[0].label));
        backend.review_join_request(seeded, &requests[1].address, false).unwrap();
        assert_eq!(
            backend.group_info(seeded).unwrap().join_requests.as_ref().map(Vec::len),
            Some(0)
        );
        assert!(backend.review_join_request(seeded, &requests[1].address, false).is_err());
        backend.set_own_member_label(seeded, " Chair ").unwrap();
        assert_eq!(backend.group_info(seeded).unwrap().own_label.as_deref(), Some("Chair"));
        backend.set_own_member_label(seeded, "").unwrap();
        assert_eq!(backend.group_info(seeded).unwrap().own_label, None);
        let incoming = backend
            .messages(seeded)
            .unwrap()
            .into_iter()
            .find(|message| message.sender != crate::model::Sender::Me)
            .expect("seeded incoming");
        backend.report_message_to_admins(seeded, incoming.id).unwrap();
        assert_eq!(backend.group_info(seeded).unwrap().reported.as_ref().map(Vec::len), Some(2));
        assert!(backend.retry_group_history_share(seeded).is_err());
        backend.add_group_participants_with_history(created.id, &[ChatId(1)]).unwrap();
        assert!(backend.drain_events().iter().any(|event| matches!(
            event,
            BackendEvent::GroupActionSettled {
                action: GroupActionKind::AddWithHistory,
                success: true,
                message: Some(message),
                ..
            } if message.contains("Shared")
        )));

        // Report accepts over a standing incoming message
        // and refuses a chat with nothing reportable.
        backend.report_chat(ChatId(1)).unwrap();
        assert!(backend
            .drain_events()
            .contains(&BackendEvent::ChatReported { chat_id: ChatId(1) }));
        assert_eq!(backend.report_chat(ChatId(99)), Err(BackendError::UnknownChat(ChatId(99))));
    }

    #[test]
    fn community_actions_settle_through_the_port() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();

        backend.create_community("Morning Class", Some("Class info")).unwrap();
        let events = backend.drain_events();
        assert!(events.iter().any(|event| matches!(
            event,
            BackendEvent::CommunityActionSettled {
                action: CommunityActionKind::Create,
                success: true,
                ..
            }
        )));
        let created = backend.communities()[0].id;
        assert!(backend.communities()[0].announcement_chat.is_some());

        backend.create_community_subgroup(created, "Homework").unwrap();
        backend.join_community_group(CommunityId(1), ChatId(201)).unwrap();
        backend.link_community_group(CommunityId(1), ChatId(5)).unwrap();
        backend.unlink_community_group(CommunityId(1), ChatId(5)).unwrap();
        backend.set_community_member_admin(CommunityId(1), "liam@s.whatsapp.net", true).unwrap();
        backend.remove_community_member(CommunityId(1), "liam@s.whatsapp.net").unwrap();
        backend.fetch_community_invite(CommunityId(1), false).unwrap();
        let invite_of = |backend: &DemoBackend| {
            backend
                .communities()
                .iter()
                .find(|community| community.id == CommunityId(1))
                .unwrap()
                .invite_link
                .clone()
        };
        let link = invite_of(&backend).unwrap();
        backend.fetch_community_invite(CommunityId(1), true).unwrap();
        assert_ne!(invite_of(&backend).as_deref(), Some(link.as_str()));
        backend.deactivate_community(created).unwrap();
        backend.exit_community(CommunityId(2)).unwrap();
        let events = backend.drain_events();
        for kind in [
            CommunityActionKind::CreateSubgroup,
            CommunityActionKind::JoinGroup(ChatId(201)),
            CommunityActionKind::LinkGroup,
            CommunityActionKind::UnlinkGroup,
            CommunityActionKind::MemberAdmin,
            CommunityActionKind::RemoveMember,
            CommunityActionKind::FetchInvite,
            CommunityActionKind::ResetInvite,
            CommunityActionKind::Deactivate,
            CommunityActionKind::Exit,
        ] {
            assert!(
                events.iter().any(|event| matches!(
                    event,
                    BackendEvent::CommunityActionSettled { action, success: true, .. }
                        if *action == kind
                )),
                "missing settlement for {kind:?}"
            );
        }
        assert_eq!(backend.communities().len(), 1);

        // Join by link is live only in demo, and unknown
        // communities refuse without settling.
        assert!(backend.preview_invite_link("https://chat.whatsapp.com/x").is_err());
        assert!(backend.join_by_invite_link("https://chat.whatsapp.com/x").is_err());
        assert_eq!(
            backend.deactivate_community(CommunityId(99)),
            Err(BackendError::UnknownCommunity(CommunityId(99)))
        );
    }

    #[test]
    fn own_statuses_stand_apart_from_the_feed() {
        let backend = DemoBackend::demo();
        let feed = backend.statuses();
        assert_eq!(feed.len(), 4);
        assert!(feed.iter().all(|status| !status.own));
        let own = backend.own_statuses();
        assert_eq!(own.len(), 1);
        assert!(own[0].own);
        assert_eq!(own[0].author, "You");
        // Own updates never inflate the unseen badge.
        assert_eq!(backend.unseen_status_count(), 2);
        let snapshot = backend.snapshot();
        assert_eq!(snapshot.statuses().len(), 4);
        assert_eq!(snapshot.own_statuses().len(), 1);
        assert_eq!(snapshot.own_statuses()[0].id, own[0].id);
    }

    #[test]
    fn demo_broadcast_privacy_and_date_search_apply_locally() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // Demo writes land locally, so the door stands
        // open; the trait default a live port inherits
        // stands shut.
        assert!(backend.broadcast_write_available());
        // Broadcast create, edit, send, delete.
        assert!(backend.create_broadcast_list("Emma", &[]).is_err());
        let id =
            backend.create_broadcast_list("Emma, Liam", &["1".to_owned(), "3".to_owned()]).unwrap();
        let lists = backend.broadcast_lists();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].recipient_count, Some(2));
        let chat_id = lists[0].chat_id.unwrap();
        assert!(backend.snapshot().chat(chat_id).unwrap().is_broadcast());
        backend.update_broadcast_list(&id, "Emma", &["1".to_owned()]).unwrap();
        assert_eq!(backend.broadcast_lists()[0].recipient_count, Some(1));
        assert_eq!(backend.snapshot().chat(chat_id).unwrap().name, "Emma");
        backend.send_broadcast_message(chat_id, "hello everyone").unwrap();
        assert_eq!(backend.messages(chat_id).unwrap().len(), 1);
        assert!(backend.send_broadcast_message(ChatId(1), "hello").is_err());
        backend.delete_broadcast_list(&id).unwrap();
        assert!(backend.broadcast_lists().is_empty());
        assert!(backend.snapshot().chat(chat_id).is_none());
        assert!(backend.drain_events().contains(&BackendEvent::BroadcastChanged));

        // Privacy audiences and exception lists.
        assert_eq!(backend.privacy_records().len(), 6);
        backend.set_privacy_value(PrivacyCategory::ProfilePhoto, "contacts").unwrap();
        backend.set_privacy_exceptions(PrivacyCategory::LastSeen, &["Emma".to_owned()]).unwrap();
        let records = backend.privacy_records();
        let last = records.iter().find(|r| r.category == PrivacyCategory::LastSeen).unwrap();
        assert_eq!(last.value, "contact_blacklist");
        assert_eq!(last.exceptions, vec!["Emma".to_owned()]);
        assert!(backend.set_privacy_value(PrivacyCategory::LastSeen, "contact_blacklist").is_err());
        assert!(backend.set_privacy_exceptions(PrivacyCategory::Calls, &[]).is_err());
        assert!(backend.drain_events().contains(&BackendEvent::PrivacyChanged));

        // Date search: a query narrows to the day, a
        // blank query reads the day whole.
        let today = backend.snapshot().now_minutes().div_euclid(24 * 60);
        let day_hits = backend.search_messages_on("", Some(today));
        assert!(!day_hits.is_empty());
        assert!(day_hits.iter().all(|hit| hit.message.sent_at.div_euclid(24 * 60) == today));
        assert!(backend.search_messages_on("", Some(today - 30)).is_empty());
        assert!(backend.search_messages_on("", None).is_empty());
        let all = backend.search_messages("garden");
        let narrowed = backend.search_messages_on("garden", Some(today));
        assert!(narrowed.len() <= all.len());
        assert!(narrowed.iter().all(|hit| hit.message.sent_at.div_euclid(24 * 60) == today));
    }

    #[test]
    fn demo_status_post_privacy_mute_and_delete() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // The picker set is the direct-chat partners; the
        // record stands at the contacts default.
        let contacts = backend.status_contacts();
        assert!(contacts.iter().any(|contact| contact.name == "Emma Wilson"));
        assert_eq!(backend.status_audience().unwrap().mode, StatusAudienceMode::Contacts);
        // A text post files in My status at once and
        // answers the posted event; the feed is untouched.
        backend.post_text_status("  Hello status  ", 0xff21_c063, 2).unwrap();
        let events = backend.drain_events();
        assert!(matches!(
            &events[..],
            [BackendEvent::StatusPosted(status)]
                if status.caption == "Hello status"
                    && status.kind
                        == StatusKind::Text { background_argb: Some(0xff21_c063), font: 2 }
        ));
        assert_eq!(backend.own_statuses().len(), 2);
        assert_eq!(backend.statuses().len(), 4);
        // Empty text and an empty audience refuse.
        assert!(matches!(
            backend.post_text_status("   ", 0, 0),
            Err(BackendError::Invalid("updates.empty_error"))
        ));
        backend.set_status_privacy(StatusAudienceMode::ShareWith, &[], None, Some(true)).unwrap();
        assert!(backend.drain_events().contains(&BackendEvent::StatusAudienceChanged));
        assert!(matches!(
            backend.post_text_status("Hello", 0, 0),
            Err(BackendError::Invalid("updates.no_recipients"))
        ));
        // Naming one contact reopens the post; the
        // cross-post flag named earlier survives.
        backend
            .set_status_privacy(
                StatusAudienceMode::ShareWith,
                &["Emma Wilson".to_owned()],
                None,
                None,
            )
            .unwrap();
        let record = backend.status_audience().unwrap();
        assert_eq!(record.list, vec!["Emma Wilson".to_owned()]);
        assert!(record.share_instagram);
        backend.drain_events();
        // A media post carries its bytes as the local copy.
        backend
            .post_media_status(&OutgoingStatusMedia {
                video: false,
                data: vec![0xff, 0xd8, 0xff, 1],
                mime: "image/jpeg".to_owned(),
                caption: "Foto".to_owned(),
                thumbnail: vec![0xff, 0xd8, 0xff, 2],
                seconds: 0,
            })
            .unwrap();
        let own = backend.own_statuses();
        assert_eq!(own.len(), 3);
        assert_eq!(own[0].kind, StatusKind::Photo);
        assert_eq!(own[0].media_bytes.as_deref(), Some(&[0xff, 0xd8, 0xff, 1][..]));
        backend.drain_events();
        // Mute flips the author's feed rows; an unknown
        // author refuses.
        backend.set_status_author_muted("Emma Wilson", true).unwrap();
        assert!(backend
            .statuses()
            .iter()
            .filter(|status| status.author_address == "Emma Wilson")
            .all(|status| status.author_muted));
        assert!(backend.set_status_author_muted("Nobody", true).is_err());
        backend.drain_events();
        // Delete removes an own update only.
        let posted = own[0].id;
        backend.delete_status(posted).unwrap();
        assert_eq!(backend.drain_events(), vec![BackendEvent::OwnStatusDeleted(posted)]);
        assert_eq!(backend.own_statuses().len(), 2);
        assert_eq!(
            backend.delete_status(StatusId(1)),
            Err(BackendError::UnknownStatus(StatusId(1)))
        );
        // The standing own update carries its demo
        // viewers and tally for the sheet.
        let standing =
            backend.own_statuses().into_iter().find(|status| status.id == StatusId(5)).unwrap();
        assert_eq!(standing.viewers.len(), 2);
        assert_eq!(standing.viewers[0].address, "Emma Wilson");
        assert_eq!(standing.reactions, vec![("\u{2764}".to_owned(), 1)]);
        // A reply lands in the author's direct chat;
        // blank, own and unknown replies refuse.
        let reply_id = backend.reply_to_status(StatusId(1), "  Setuju  ").unwrap();
        let emma = backend
            .chats(ChatFilter::All, "")
            .into_iter()
            .find(|chat| chat.name == "Emma Wilson")
            .unwrap();
        let landed = backend.messages(emma.id).unwrap();
        assert_eq!(landed.last().unwrap().id, reply_id);
        assert_eq!(landed.last().unwrap().body, "Setuju");
        assert!(backend
            .drain_events()
            .contains(&BackendEvent::MessageSent { chat_id: emma.id, message_id: reply_id }));
        assert_eq!(backend.reply_to_status(StatusId(1), "  "), Err(BackendError::EmptyMessage));
        assert_eq!(
            backend.reply_to_status(StatusId(5), "hello"),
            Err(BackendError::UnknownStatus(StatusId(5)))
        );
    }

    #[test]
    fn demo_status_forward_files_a_copy_and_download_refuses() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // A feed text status forwards into a picked chat
        // as my sent copy carrying its words.
        backend.forward_status(StatusId(1), ChatId(2)).unwrap();
        let landed = backend.messages(ChatId(2)).unwrap();
        assert_eq!(landed.last().unwrap().body, "Morning light, no filter");
        assert!(backend
            .drain_events()
            .iter()
            .any(|event| matches!(event, BackendEvent::MessageSent { chat_id: ChatId(2), .. })));
        // My own status forwards the same way; unknown
        // status and unknown chat refuse.
        backend.forward_status(StatusId(5), ChatId(2)).unwrap();
        assert_eq!(
            backend.forward_status(StatusId(99), ChatId(2)),
            Err(BackendError::UnknownStatus(StatusId(99)))
        );
        assert!(backend.forward_status(StatusId(1), ChatId(99)).is_err());
        backend.drain_events();
        // A text status has nothing to save; a posted
        // photo status reaches the demo session refusal.
        assert_eq!(
            backend.download_status_media(StatusId(1)),
            Err(BackendError::Invalid("backend.status_no_media_to_save"))
        );
        backend
            .post_media_status(&OutgoingStatusMedia {
                video: false,
                data: vec![0xff, 0xd8, 0xff, 1],
                mime: "image/jpeg".to_owned(),
                caption: "Foto".to_owned(),
                thumbnail: Vec::new(),
                seconds: 0,
            })
            .unwrap();
        let posted = backend.own_statuses()[0].id;
        assert_eq!(
            backend.download_status_media(posted),
            Err(BackendError::Invalid("backend.media_unavailable_session"))
        );
        assert_eq!(
            backend.download_status_media(StatusId(99)),
            Err(BackendError::UnknownStatus(StatusId(99)))
        );
    }

    #[test]
    fn settings_round_trip_emits_only_on_change() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        let mut settings = backend.settings();
        assert_eq!(settings.theme, Theme::Dark);
        backend.update_settings(settings.clone()).unwrap();
        assert!(backend.drain_events().is_empty());

        settings.theme = Theme::Light;
        settings.profile_name = "Alex".to_owned();
        backend.update_settings(settings).unwrap();
        assert_eq!(backend.settings().theme, Theme::Light);
        match &backend.drain_events()[..] {
            [BackendEvent::SettingsChanged(changed), BackendEvent::OwnProfileSaveSettled { success: true, message: None }] =>
            {
                assert_eq!(changed.profile_name, "Alex");
            }
            other => panic!("expected settings and settled events, got {other:?}"),
        }
    }

    #[test]
    fn port_is_usable_as_a_trait_object() {
        let mut backend: Box<dyn BackendPort> = Box::new(DemoBackend::demo());
        assert_eq!(backend.chats(ChatFilter::All, "").len(), 7);
        assert!(backend.send_message(ChatId(1), "via the port", None, &[]).is_ok());
        assert!(!backend.drain_events().is_empty());
    }

    #[test]
    fn demo_snapshot_is_the_exact_demo_model() {
        let backend: Box<dyn BackendPort> = Box::new(DemoBackend::demo());
        assert_eq!(backend.snapshot(), DemoModel::demo());
    }

    #[test]
    fn default_snapshot_assembles_every_row_kind() {
        // A port wrapper that hides the demo override proves the
        // default assembly path a foreign backend would get.
        struct Wrapped(DemoBackend);
        impl BackendPort for Wrapped {
            fn chats(&self, filter: ChatFilter, query: &str) -> Vec<Chat> {
                self.0.chats(filter, query)
            }
            fn chat(&self, id: ChatId) -> BackendResult<Chat> {
                self.0.chat(id)
            }
            fn unread_badge_count(&self) -> u32 {
                self.0.unread_badge_count()
            }
            fn archived_count(&self) -> usize {
                self.0.archived_count()
            }
            fn mark_read(&mut self, id: ChatId) -> BackendResult<()> {
                self.0.mark_read(id)
            }
            fn mark_unread(&mut self, id: ChatId) -> BackendResult<()> {
                self.0.mark_unread(id)
            }
            fn set_archived(&mut self, id: ChatId, archived: bool) -> BackendResult<()> {
                self.0.set_archived(id, archived)
            }
            fn set_muted(&mut self, id: ChatId, muted: bool) -> BackendResult<()> {
                self.0.set_muted(id, muted)
            }
            fn set_pinned(&mut self, id: ChatId, pinned: bool) -> BackendResult<()> {
                self.0.set_pinned(id, pinned)
            }
            fn set_favorite(&mut self, id: ChatId, favorite: bool) -> BackendResult<()> {
                self.0.set_favorite(id, favorite)
            }
            fn set_locked(&mut self, id: ChatId, locked: bool) -> BackendResult<()> {
                self.0.set_locked(id, locked)
            }
            fn messages(&self, chat_id: ChatId) -> BackendResult<Vec<Message>> {
                self.0.messages(chat_id)
            }
            fn send_message(
                &mut self,
                chat_id: ChatId,
                body: &str,
                reply_to: Option<MessageId>,
                mentions: &[String],
            ) -> BackendResult<MessageId> {
                self.0.send_message(chat_id, body, reply_to, mentions)
            }
            fn delete_message(&mut self, id: MessageId) -> BackendResult<()> {
                self.0.delete_message(id)
            }
            fn search_messages(&self, query: &str) -> Vec<SearchHit> {
                self.0.search_messages(query)
            }
            fn statuses(&self) -> Vec<StatusUpdate> {
                self.0.statuses()
            }
            fn unseen_status_count(&self) -> usize {
                self.0.unseen_status_count()
            }
            fn mark_status_seen(&mut self, id: StatusId) -> BackendResult<()> {
                self.0.mark_status_seen(id)
            }
            fn channels(&self) -> Vec<Channel> {
                self.0.channels()
            }
            fn channel_unread_count(&self) -> u32 {
                self.0.channel_unread_count()
            }
            fn mark_channel_read(&mut self, id: ChannelId) -> BackendResult<()> {
                self.0.mark_channel_read(id)
            }
            fn set_channel_muted(&mut self, id: ChannelId, muted: bool) -> BackendResult<()> {
                self.0.set_channel_muted(id, muted)
            }
            fn communities(&self) -> Vec<Community> {
                self.0.communities()
            }
            fn mark_community_read(&mut self, id: CommunityId) -> BackendResult<()> {
                self.0.mark_community_read(id)
            }
            fn calls(&self) -> Vec<Call> {
                self.0.calls()
            }
            fn missed_call_count(&self) -> usize {
                self.0.missed_call_count()
            }
            fn settings(&self) -> Settings {
                self.0.settings()
            }
            fn update_settings(&mut self, settings: Settings) -> BackendResult<()> {
                self.0.update_settings(settings)
            }
            fn drain_events(&mut self) -> Vec<BackendEvent> {
                self.0.drain_events()
            }
            fn queued_events(&self) -> usize {
                self.0.queued_events()
            }
        }
        let backend = Wrapped(DemoBackend::demo());
        let snapshot = backend.snapshot();
        // Archived chats ride along, messages cover every chat,
        // and the secondary row kinds are all present.
        assert_eq!(snapshot.chats().len(), 8);
        assert_eq!(snapshot.archived_count(), 1);
        assert_eq!(snapshot.messages_for(ChatId(1)).len(), 6);
        assert_eq!(snapshot.statuses().len(), 4);
        assert_eq!(snapshot.channels().len(), 3);
        assert_eq!(snapshot.communities().len(), 2);
        assert_eq!(snapshot.calls().len(), 3);
        // The demo snapshot carries the labelled demo
        // identity over the otherwise default settings;
        // the default itself stands unnamed.
        assert_eq!(
            snapshot.settings,
            Settings {
                profile_name: "You".to_owned(),
                about: "Hey there! I am using WhatNext.".to_owned(),
                username: Some("whatnext".to_owned()),
                username_reserved: true,
                ..Settings::default()
            }
        );
        // The assembled clock is the newest row, never invented.
        let newest = snapshot.chats().iter().map(|chat| chat.last_activity).max().unwrap();
        assert_eq!(snapshot.now_minutes(), newest);
        // Selection starts empty; the shell stamps its own.
        assert_eq!(snapshot.selected_chat(), None);
    }

    #[test]
    fn demo_business_profile_catalog_orders_and_quick_replies() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // Labelled demo fixtures stand behind every read.
        let BusinessProfileState::Loaded(profile) = backend.own_business_profile() else {
            panic!("demo own profile loads");
        };
        assert!(profile.description.contains("Demo"));
        assert_eq!(backend.business_categories().categories.len(), 2);
        let catalog = backend.business_catalog(None);
        assert!(catalog.landed);
        assert_eq!(catalog.products.len(), 2);
        assert_eq!(catalog.collections.as_ref().map(Vec::len), Some(1));
        // The first direct chat is the labelled demo shop:
        // its profile and catalog answer the customer-side
        // reads, hidden item included for the browsing
        // filter to drop; other chats are not businesses.
        let orders_chat = backend.business_orders()[0].chat_id;
        let BusinessProfileState::Loaded(shop) = backend.business_profile(orders_chat) else {
            panic!("demo shop profile loads");
        };
        assert!(shop.description.contains("Demo shop"));
        let shop_catalog = backend.business_catalog(Some(orders_chat));
        assert!(shop_catalog.landed);
        assert_eq!(shop_catalog.products.len(), 2);
        assert!(shop_catalog.products.iter().any(|product| product.hidden));
        assert_eq!(backend.business_catalog(Some(ChatId(999))).products.len(), 0);
        assert!(backend.request_business_catalog(Some(ChatId(999)), false).is_err());
        let other = backend
            .model()
            .chats()
            .iter()
            .find(|chat| chat.kind == crate::model::ChatKind::Direct && chat.id != orders_chat)
            .map(|chat| chat.id)
            .expect("a second direct chat");
        assert_eq!(backend.business_profile(other), BusinessProfileState::NotBusiness);
        assert_eq!(backend.verified_name(None), None);
        // A profile delta merges and settles at once.
        backend
            .save_own_business_profile(BusinessProfileUpdate {
                description: Some(Some("Updated demo shop.".to_owned())),
                email: Some(None),
                ..BusinessProfileUpdate::default()
            })
            .unwrap();
        assert_eq!(
            backend.drain_events(),
            vec![
                BackendEvent::BusinessChanged,
                BackendEvent::BusinessSaveSettled { success: true, message: None },
            ]
        );
        let BusinessProfileState::Loaded(profile) = backend.own_business_profile() else {
            panic!("demo own profile still loads");
        };
        assert_eq!(profile.description, "Updated demo shop.");
        assert_eq!(profile.email, None);
        // Quick replies validate, save, and delete locally.
        assert!(matches!(
            backend.save_quick_reply(None, "two words", "Hi", &[]),
            Err(BackendError::Invalid(_))
        ));
        let id = backend.save_quick_reply(None, "hours", "Open 9 to 5.", &[]).unwrap();
        assert_eq!(backend.quick_replies().len(), 2);
        backend.delete_quick_reply(&id).unwrap();
        assert_eq!(backend.quick_replies().len(), 1);
        assert!(backend.delete_quick_reply(&id).is_err());
        // The demo order resolves its details.
        let orders = backend.business_orders();
        assert_eq!(orders.len(), 1);
        backend.request_business_order(orders[0].chat_id, &orders[0].order_id).unwrap();
        assert!(matches!(
            backend.business_order_load(orders[0].chat_id, &orders[0].order_id),
            Some(BusinessOrderLoad::Loaded(order)) if order.items.len() == 2
        ));
    }

    #[test]
    fn error_display_is_human_readable() {
        assert_eq!(BackendError::EmptyMessage.to_string(), "message body is empty");
        assert_eq!(BackendError::UnknownChat(ChatId(7)).to_string(), "unknown chat 7");
        assert!(BackendError::PinLimitReached.to_string().contains('3'));
    }

    #[test]
    fn gpui_slots_stay_in_their_own_namespace() {
        assert!(is_gpui_slot("gpui"));
        assert!(is_gpui_slot("gpui-2"));
        assert!(!is_gpui_slot("default"));
        assert!(!is_gpui_slot("account-2"));
        assert!(!is_gpui_slot("gpui-"));
        assert!(!is_gpui_slot("gpui-x"));
        // The namespace folds case on every platform,
        // the egui `is_gpui_slot_id` rule, so these are
        // this binary's slots wherever they stand.
        assert!(is_gpui_slot("GPUI"));
        assert!(is_gpui_slot("Gpui-2"));
        // Slot identity is the platform question, the
        // egui `same_slot_id_on` rule: a folding file
        // system reads the case twins as one folder, a
        // case-sensitive one keeps two stores.
        assert!(same_gpui_slot_on("GPUI-2", "gpui-2", true));
        assert!(!same_gpui_slot_on("GPUI-2", "gpui-2", false));
        assert!(same_gpui_slot_on("gpui-2", "gpui-2", false));
        assert_eq!(same_gpui_slot("GPUI-2", "gpui-2"), CASE_INSENSITIVE_SLOT_FS);
        // The mint follows the same rule: a taken
        // `GPUI-2` blocks `gpui-2` only where the file
        // system folds them into one folder.
        let minted = next_gpui_slot(&["GPUI-2".to_owned()]);
        assert_eq!(minted, if CASE_INSENSITIVE_SLOT_FS { "gpui-3" } else { "gpui-2" });
        assert_eq!(next_gpui_slot(&["gpui".to_owned()]), "gpui-2");
        assert_eq!(
            next_gpui_slot(&["gpui".to_owned(), "gpui-2".to_owned(), "gpui-4".to_owned()]),
            "gpui-3"
        );
    }

    #[test]
    fn registry_parse_and_record_preserve_the_other_binary() {
        let text = "default\tEgui Account\ngpui\tMain\ngpui-2\tWork\ngpui\tDupe\nbad line\n";
        let slots = parse_gpui_registry(text);
        assert_eq!(
            slots,
            [
                AccountSlotInfo { id: "gpui".to_owned(), label: "Main".to_owned() },
                AccountSlotInfo { id: "gpui-2".to_owned(), label: "Work".to_owned() },
            ]
        );
        let recorded = record_registry_label(text, "gpui-2", "Work\tPhone");
        assert!(recorded.starts_with("default\tEgui Account\n"));
        assert!(recorded.contains("gpui-2\tWork Phone\n"));
        assert_eq!(recorded.matches("gpui-2\t").count(), 1);
        let added = record_registry_label(&recorded, "gpui-3", "New");
        assert!(added.ends_with("gpui-3\tNew\n"));
    }

    #[test]
    fn stranded_move_scopes_the_key_to_its_namespace() {
        let dir = std::env::temp_dir().join(format!("gpui-stranded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let slot = dir.join("accounts").join("gpui");
        std::fs::create_dir_all(&slot).unwrap();
        for name in ["session.db", "session.db-wal", "archive.db"] {
            std::fs::write(slot.join(name), b"x").unwrap();
        }
        std::fs::write(dir.join("db.key"), b"key").unwrap();
        std::fs::write(
            dir.join("accounts-registry.txt"),
            "default\tEgui\ngpui\tMain\ngpui-2\tWork\n",
        )
        .unwrap();
        // An egui store stands under the shared key: the
        // key must stay, or that account strands.
        let egui = dir.join("accounts").join("default");
        std::fs::create_dir_all(&egui).unwrap();
        std::fs::write(egui.join("session.db"), b"x").unwrap();
        assert!(other_database_stands(&dir, "gpui"));
        let files = stranded_gpui_files(&dir, "gpui");
        assert_eq!(files.len(), 3);
        assert!(!files.iter().any(|f| f.ends_with("db.key")));
        let backup = move_stranded_gpui_slot(&dir, "gpui").unwrap();
        assert!(backup.join("session.db").is_file());
        assert!(backup.join("archive.db").is_file());
        assert!(!slot.join("session.db").exists());
        assert!(dir.join("db.key").is_file(), "the shared key stays for the egui slot");
        assert!(egui.join("session.db").is_file(), "the egui store is untouched");
        let registry = std::fs::read_to_string(dir.join("accounts-registry.txt")).unwrap();
        assert_eq!(registry, "default\tEgui\ngpui-2\tWork\n", "only the slot label clears");
        // With nothing else standing, the key moves with
        // the stores it stranded.
        std::fs::remove_dir_all(&egui).unwrap();
        std::fs::write(slot.join("session.db"), b"x").unwrap();
        assert!(!other_database_stands(&dir, "gpui"));
        let backup = move_stranded_gpui_slot(&dir, "gpui").unwrap();
        assert!(backup.join("db.key").is_file());
        assert!(!dir.join("db.key").exists());
        // An archive-only other slot (no session store)
        // still stands on the shared key: moving the key
        // would orphan its archive, so the key stays.
        std::fs::write(dir.join("db.key"), b"key").unwrap();
        std::fs::write(slot.join("session.db"), b"x").unwrap();
        let archive_only = dir.join("accounts").join("account-2");
        std::fs::create_dir_all(&archive_only).unwrap();
        std::fs::write(archive_only.join("archive.db"), b"x").unwrap();
        assert!(other_database_stands(&dir, "gpui"), "the archive-only slot stands");
        let files = stranded_gpui_files(&dir, "gpui");
        assert!(!files.iter().any(|f| f.ends_with("db.key")), "the key stays for it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stranded_move_failure_is_an_error_not_a_spawn() {
        // A backup folder that cannot be created (the
        // slot path is a file) fails the move whole, so
        // the caller aborts instead of spawning over the
        // stranded store.
        let dir = std::env::temp_dir().join(format!("gpui-stranded-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("accounts")).unwrap();
        std::fs::write(dir.join("accounts").join("gpui"), b"not a folder").unwrap();
        assert!(move_stranded_gpui_slot(&dir, "gpui").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_key_decision_fails_closed_except_for_the_fake() {
        assert_eq!(live_key_decision(Ok([7; 32]), false), Ok([7; 32]));
        assert_eq!(live_key_decision(Err("locked".to_owned()), true), Ok([0; 32]));
        let abort = live_key_decision(Err("locked".to_owned()), false).unwrap_err();
        assert!(abort.contains("did not connect"));
        assert!(abort.contains("locked"));
    }

    #[test]
    fn live_launch_decision_refuses_a_build_without_whatsapp() {
        assert_eq!(live_launch_decision(true), Ok(()));
        let abort = live_launch_decision(false).unwrap_err();
        assert!(abort.contains("does not include a real WhatsApp session"));
        assert!(abort.contains("did not connect"));
        assert!(abort.contains("--demo"));
    }

    #[test]
    fn discover_slots_merges_registry_disk_and_current() {
        let dir = std::env::temp_dir().join(format!("gpui-slots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for slot in ["gpui", "gpui-2", "default"] {
            let slot_dir = dir.join("accounts").join(slot);
            std::fs::create_dir_all(&slot_dir).unwrap();
            std::fs::write(slot_dir.join("session.db"), b"x").unwrap();
        }
        std::fs::write(
            dir.join("accounts-registry.txt"),
            "gpui\tMain\ngpui-9\tGone\ndefault\tEgui\n",
        )
        .unwrap();
        let slots = discover_gpui_slots(&dir, Some("gpui-3"));
        let ids: Vec<&str> = slots.iter().map(|slot| slot.id.as_str()).collect();
        assert_eq!(ids, ["gpui", "gpui-2", "gpui-3"]);
        assert_eq!(slots[0].label, "Main");
        assert_eq!(slots[1].label, "");
        // A directory holding only an archive is not
        // switchable, but it is taken: minting over it
        // would inherit the previous account's files.
        let archive_only = dir.join("accounts").join("gpui-3");
        std::fs::create_dir_all(&archive_only).unwrap();
        std::fs::write(archive_only.join("archive.db"), b"x").unwrap();
        assert_eq!(next_gpui_slot(&taken_gpui_slots(&dir)), "gpui-4");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slot_identity_follows_the_platform_file_system() {
        // The egui `same_slot_id` rule across registry,
        // disk and current: on a folding file system a
        // `GPUI-2` folder and a `gpui-2` registry line
        // are one account, one switcher row under the
        // folder casing with the registry label kept;
        // on a case-sensitive one the twins are two
        // stores, two rows with their own labels, and
        // neither label nor key check may merge them.
        let dir = std::env::temp_dir().join(format!("gpui-slots-fold-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for slot in ["GPUI", "GPUI-2"] {
            let slot_dir = dir.join("accounts").join(slot);
            std::fs::create_dir_all(&slot_dir).unwrap();
            std::fs::write(slot_dir.join("session.db"), b"x").unwrap();
        }
        std::fs::write(
            dir.join("accounts-registry.txt"),
            "gpui-2\tWork\nGPUI-2\tDupe\ngpui\tMain\n",
        )
        .unwrap();
        let parsed = parse_gpui_registry("gpui-2\tWork\nGPUI-2\tDupe\n");
        let slots = discover_gpui_slots(&dir, Some("gpui-2"));
        let ids: Vec<&str> = slots.iter().map(|slot| slot.id.as_str()).collect();
        let labels: Vec<&str> = slots.iter().map(|slot| slot.label.as_str()).collect();
        if CASE_INSENSITIVE_SLOT_FS {
            assert_eq!(parsed.len(), 1, "the registry parse folds its duplicates");
            assert_eq!(parsed[0].label, "Work");
            assert_eq!(ids, ["GPUI", "GPUI-2"], "one row per store, first slot first");
            assert_eq!(labels, ["Main", "Work"]);
        } else {
            assert_eq!(parsed.len(), 2, "case twins keep both registry lines");
            assert_eq!(ids, ["GPUI", "GPUI-2", "gpui-2"], "two twin stores, two rows");
            assert_eq!(labels, ["", "Dupe", "Work"], "no label crosses to the twin");
        }
        // Taken names every standing spelling, so the
        // mint skips the roster whole either way.
        assert_eq!(next_gpui_slot(&taken_gpui_slots(&dir)), "gpui-3");
        // Recording and clearing a label land on the
        // slot's own line: folded onto the standing
        // line where the file system folds, appended
        // beside the twin's line where it does not.
        let recorded = record_registry_label("GPUI-2\tOld\ndefault\tEgui\n", "gpui-2", "Work");
        if CASE_INSENSITIVE_SLOT_FS {
            assert_eq!(recorded, "gpui-2\tWork\ndefault\tEgui\n");
            assert_eq!(clear_registry_label(&recorded, "GPUI-2"), "default\tEgui\n");
        } else {
            assert_eq!(recorded, "GPUI-2\tOld\ndefault\tEgui\ngpui-2\tWork\n");
            assert_eq!(
                clear_registry_label(&recorded, "GPUI-2"),
                "default\tEgui\ngpui-2\tWork\n",
                "clearing the twin leaves this slot's label standing"
            );
        }
        // The shared-key check follows the same rule:
        // with the first slot gone, the `GPUI-2` store
        // is this slot's own folder on a folding file
        // system, and another database standing on the
        // key where the twins are distinct, so a start
        // fresh of `gpui-2` never moves the key away
        // from the twin store.
        std::fs::remove_dir_all(dir.join("accounts").join("GPUI")).unwrap();
        assert_eq!(other_database_stands(&dir, "gpui-2"), !CASE_INSENSITIVE_SLOT_FS);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn demo_local_settlements_live_in_the_port() {
        let mut backend = DemoBackend::demo();
        let chat_id = backend.chats(ChatFilter::All, "")[0].id;
        backend.set_blocked(chat_id, true).unwrap();
        assert!(backend.chat(chat_id).unwrap().blocked);
        backend.set_disappearing_timer(chat_id, 604_800).unwrap();
        assert_eq!(backend.chat(chat_id).unwrap().disappearing_secs, 604_800);
        backend.set_typing(chat_id, true).unwrap();
        backend.set_own_presence(true).unwrap();
        backend.set_presence_watch(Some(chat_id)).unwrap();
        assert_eq!(
            backend.set_blocked(ChatId(99), true),
            Err(BackendError::UnknownChat(ChatId(99)))
        );

        let channel_id = backend.channels()[0].id;
        backend.set_channel_follower_muted(channel_id, true).unwrap();
        backend.set_channel_favorite(channel_id, true).unwrap();
        backend.set_channel_blocked(channel_id, true).unwrap();
        let channel = &backend.channels()[0];
        assert!(channel.follower_muted && channel.favorite && channel.blocked);
        let post_id = backend.channel_posts(channel_id)[0].id.clone();
        backend.set_channel_reaction(channel_id, &post_id, "\u{2764}").unwrap();
        assert_eq!(backend.channel_posts(channel_id)[0].my_reaction.as_deref(), Some("\u{2764}"));
        backend.set_channel_reaction(channel_id, &post_id, "").unwrap();
        assert_eq!(backend.channel_posts(channel_id)[0].my_reaction, None);

        backend.set_local_sticker_favorite(3, true).unwrap();
        assert_eq!(backend.local_sticker_favorites(), vec![3]);
        assert!(backend.synced_sticker_favorites().is_empty());
    }

    #[test]
    fn demo_interactive_choices_answer_with_quoted_echo() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        // The seeded buttons, list and carousel stand
        // in chat 2 with their choice ids whole.
        let messages = backend.model().messages_for(ChatId(2));
        let find = |kind| {
            messages
                .iter()
                .find(|message| message.kind == kind)
                .map(|message| message.id)
                .unwrap()
        };
        let buttons = find(crate::model::MessageKind::Buttons);
        let list = find(crate::model::MessageKind::ListMsg);
        let carousel = find(crate::model::MessageKind::Carousel);
        // Every seeded carousel card carries an
        // English image label, so each card paints
        // its image tile in the demo; the first row
        // carries thumbnail bytes too, so its tiles
        // paint the picture, and the second row
        // stands byte-less and fetchable on the
        // placeholder until the card picture fetch
        // lands its picture.
        let carousel_message = backend.model().message(carousel).unwrap();
        let Some(crate::model::InteractiveMessage::Carousel { cards }) =
            &carousel_message.interactive
        else {
            panic!("the seeded carousel carries its cards");
        };
        let labels: Vec<Option<&str>> = cards.iter().map(|card| card.image.as_deref()).collect();
        assert_eq!(
            labels,
            [
                Some("Ridge at sunrise"),
                Some("Lake in shade"),
                Some("Pines by the stream"),
                Some("Summit above the clouds"),
            ]
        );
        let thumbnails: Vec<Option<&[u8]>> =
            cards.iter().map(|card| card.thumbnail.as_deref()).collect();
        assert_eq!(
            thumbnails,
            [
                Some(crate::model::DEMO_MEDIA_PHOTO_JPEG),
                Some(crate::model::DEMO_MEDIA_VIDEO_POSTER_JPEG),
                None,
                None,
            ]
        );
        let fetchable: Vec<bool> = cards.iter().map(|card| card.image_fetchable).collect();
        assert_eq!(fetchable, [false, false, true, true]);
        // The shown-row fetch lands the second row's
        // pictures whole, fetch-once: a second ask
        // changes nothing and queues no event.
        backend.request_carousel_card_images(&[carousel]).unwrap();
        let landed = backend.model().message(carousel).unwrap();
        let Some(crate::model::InteractiveMessage::Carousel { cards }) = &landed.interactive
        else {
            panic!("the seeded carousel carries its cards");
        };
        assert!(cards.iter().all(|card| card.thumbnail.is_some()));
        assert!(backend
            .drain_events()
            .iter()
            .any(|event| matches!(event, BackendEvent::MessageChanged { message_id, .. } if *message_id == carousel)));
        backend.request_carousel_card_images(&[carousel]).unwrap();
        assert!(backend.drain_events().is_empty(), "a landed card is never asked again");
        let echo = backend.answer_interactive(buttons, 0).unwrap();
        let echo_row = backend.model().message(echo).unwrap();
        assert_eq!(echo_row.body, "Book it");
        assert_eq!(echo_row.reply_to, Some(buttons));
        let echo = backend.answer_interactive(list, 1).unwrap();
        assert_eq!(backend.model().message(echo).unwrap().body, "Lake loop");
        let echo = backend.answer_interactive(carousel, 0).unwrap();
        assert_eq!(backend.model().message(echo).unwrap().body, "Ridge loop");
        // The seeded carousel stands two cards per
        // row, so the second row's labels answer at
        // flat indices 2 and 3, card by card.
        let echo = backend.answer_interactive(carousel, 2).unwrap();
        assert_eq!(backend.model().message(echo).unwrap().body, "Forest loop");
        assert_eq!(backend.model().message(echo).unwrap().reply_to, Some(carousel));
        let echo = backend.answer_interactive(carousel, 3).unwrap();
        assert_eq!(backend.model().message(echo).unwrap().body, "Summit loop");
        assert!(matches!(
            backend.answer_interactive(carousel, 4),
            Err(BackendError::Invalid(_))
        ));
        assert!(matches!(
            backend.answer_interactive(buttons, 9),
            Err(BackendError::Invalid(_))
        ));
    }

    #[test]
    fn demo_poll_and_event_carry_standing() {
        let mut backend = DemoBackend::demo();
        backend.drain_events();
        backend
            .send_poll(ChatId(1), "Ship it?", &["Yes".to_owned(), "No".to_owned()], false)
            .unwrap();
        let poll_id =
            backend.model().messages_for(ChatId(1)).last().map(|message| message.id).unwrap();
        let message = backend.model().message(poll_id).unwrap();
        assert_eq!(message.kind, crate::model::MessageKind::Poll);
        assert_eq!(message.poll.as_ref().unwrap().options.len(), 2);
        backend.vote_poll(poll_id, 0).unwrap();
        assert!(backend.drain_events().iter().any(|event| matches!(
            event,
            BackendEvent::MessageChanged { message_id, .. } if *message_id == poll_id
        )));
        assert_eq!(
            backend.model().message(poll_id).unwrap().poll.as_ref().unwrap().my_votes,
            vec![0]
        );
        assert!(matches!(backend.vote_poll(poll_id, 9), Err(BackendError::Invalid(_))));

        let fields = EventDraftFields {
            name: "Review".to_owned(),
            description: String::new(),
            start_wall_minutes: 1_000_000,
            end_wall_minutes: Some(1_000_120),
            location: "Studio".to_owned(),
            link: String::new(),
            extra_guests: true,
        };
        backend.create_event(ChatId(1), &fields).unwrap();
        let event_id =
            backend.model().messages_for(ChatId(1)).last().map(|message| message.id).unwrap();
        backend.respond_event(event_id, EventRsvp::Going, 2).unwrap();
        let event = backend.model().message(event_id).unwrap().event.clone().unwrap();
        assert_eq!((event.my_rsvp, event.my_guests, event.going), (Some(EventRsvp::Going), 2, 1));
        backend.edit_event(event_id, &fields, true).unwrap();
        let event = backend.model().message(event_id).unwrap().event.clone().unwrap();
        assert!(event.canceled);
        assert!(matches!(
            backend.respond_event(event_id, EventRsvp::Maybe, 0),
            Err(BackendError::Invalid(_))
        ));
    }
}
