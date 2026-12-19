//! Incoming translation: library events and messages become the
//! crate's own `LiveChat` / `LiveMessage` values, so nothing from
//! the library crosses the backend boundary.

pub(super) use super::util;

mod calls;
mod groups;
mod identity_book;
pub(super) use identity_book::IdentityBook;
// Crate-visible so the fake backend's scripted channel history
// can run through the production translate .
pub(crate) mod messages;
mod preview;
mod profile;

use calls::call_record_of;
pub(super) use groups::participant_name;
pub(super) use messages::*;
use messages::{now_millis, translate_history_conversation};
pub(super) use profile::*;

use crate::{
    BackendEvent, EventSink, LiveChatKind, LiveMessage, LiveMessageKind, LiveNoticeKind,
    ReceiptKind, SendFailure, SendFailureKind, SendFailureStage,
};

use whatsapp_rust::wacore::types::events::Event;

/// Chats whose titles translation could not resolve, reported
/// so the session can heal them from the client's own stores:
/// (chat JID, chat kind) pairs.
pub(super) type TitleHeals = Vec<(String, LiveChatKind)>;

/// LID-to-phone mappings one event taught the identity book for the first time, as (LID JID, phone JID) pairs: the
/// session re-runs title healing for these and feeds them to the library's own cache.
pub(super) type LearnedMappings = Vec<(String, String)>;

/// Media messages translation saw, reported so the session can
/// record where each can be re-addressed for the media-retry
/// flow: (chat JID, message ID, mark) triples.
pub(super) type RetryMarks = Vec<(String, String, super::util::RetryMark)>;

/// Maps a library event the typed handlers do not cover. `own_jids` are this account's own JIDs (phone number and
/// LID, non-AD spellings): the disappearing-mode notification uses the same event for per-chat timers and for the
/// account-wide default, told apart only by whose JID the change came from.
/// The user-facing wording for a pairing-code failure, by category: the library's structured rejection decides what
/// the user should do next (wait out a throttle, fall back to the QR code, fix the connection), and the raw error text
/// never reaches the banner.
pub(super) fn pairing_error_message(
    err: &whatsapp_rust::wacore::types::events::PairingCodeError,
) -> String {
    use whatsapp_rust::wacore::pair_code::PairCodeRejection;
    match &err.rejection {
        Some(PairCodeRejection::FeatureNotAvailable) => {
            "Pairing by code is not available for this account. Use the QR code instead.".to_owned()
        }
        Some(rejection) if rejection.is_throttled() => {
            let wait = err
                .backoff
                .map(|d| format!(" Wait about {} seconds before trying again.", d.as_secs()))
                .unwrap_or_default();
            format!("WhatsApp is limiting pairing attempts for this number right now.{wait}")
        }
        Some(PairCodeRejection::InternalServerError) => {
            "WhatsApp's server could not complete the pairing. Try again in a little while."
                .to_owned()
        }
        Some(_) => {
            "WhatsApp refused the pairing code. Request a new code and try again.".to_owned()
        }
        None => "The pairing code request did not complete. Check your connection and try again."
            .to_owned(),
    }
}

/// The user-facing wording for a connect failure, by reason: the
/// library stops auto-reconnecting for every reason except the two
/// transient server ones, and its disconnect for these is expected,
/// so no `Disconnected` event follows to speak for it. This wording
/// is therefore the only signal the app gets, and it must say
/// whether a reconnect is coming or the session is over. The raw
/// server message never reaches the banner, the pairing-error rule.
pub(super) fn connect_failure_message(
    reason: whatsapp_rust::wacore::types::events::ConnectFailureReason,
) -> String {
    use whatsapp_rust::wacore::types::events::ConnectFailureReason as Reason;
    match reason {
        Reason::ServiceUnavailable | Reason::InternalServerError => {
            "WhatsApp's server is unavailable right now. The client will reconnect.".to_owned()
        }
        Reason::TempBanned => {
            "WhatsApp has temporarily restricted this account. The client will not reconnect."
                .to_owned()
        }
        Reason::ClientOutdated | Reason::BadUserAgent | Reason::ClientUnknown => {
            "WhatsApp no longer accepts this version of WhatNext. Update WhatNext, then restart \
             it to reconnect."
                .to_owned()
        }
        Reason::LoggedOut | Reason::AccountLocked | Reason::UnknownLogout => {
            "This device was logged out by WhatsApp. Link it again to reconnect.".to_owned()
        }
        Reason::CatExpired | Reason::CatInvalid | Reason::NotFound => {
            "WhatsApp refused this session's credentials. Link the device again to reconnect."
                .to_owned()
        }
        Reason::Generic | Reason::Experimental | Reason::Unknown(_) => {
            "WhatsApp refused the connection. The client will not reconnect; restart WhatNext \
             to try again."
                .to_owned()
        }
    }
}

pub(super) fn translate_event(
    event: &Event,
    sink: &EventSink,
    own_jids: &[String],
    book: &mut IdentityBook,
) -> (TitleHeals, RetryMarks, LearnedMappings) {
    let mut unresolved_titles: TitleHeals = Vec::new();
    let mut retry_marks: RetryMarks = Vec::new();
    let mut learned_mappings: LearnedMappings = Vec::new();
    match event {
        Event::Receipt(receipt) => {
            use whatsapp_rust::wacore::types::presence::ReceiptType;
            // Every wire kind is named here, so none drops
            // silently. Two fold into the rung they prove:
            // `sender` (a copy of an own send reached another
            // own device) proves only server acceptance, and
            // `inactive` (the recipient device received while
            // passive) is a delivery like any other. A
            // `server-error` receipt is the server reporting
            // it could not deliver an accepted message, so
            // each named send fails by name instead of
            // sitting at one tick. The rest are internal
            // sync signals with no chat meaning (retry and
            // rekey are the library's own resend machinery,
            // peer and history-sync acknowledge self-synced
            // traffic); they are logged, never surfaced.
            let kind = match &receipt.r#type {
                ReceiptType::Delivered | ReceiptType::Inactive => Some(ReceiptKind::Delivered),
                ReceiptType::Sent | ReceiptType::Sender => Some(ReceiptKind::Sent),
                ReceiptType::Read => Some(ReceiptKind::Read),
                ReceiptType::ReadSelf => Some(ReceiptKind::ReadSelf),
                ReceiptType::Played => Some(ReceiptKind::Played),
                ReceiptType::PlayedSelf => Some(ReceiptKind::PlayedSelf),
                ReceiptType::ServerError => {
                    let chat_jid = receipt.source.chat.to_string();
                    if chat_jid == STATUS_BROADCAST_JID {
                        tracing::debug!(
                            "server-error receipt for a status post; no chat send to fail"
                        );
                    } else {
                        for message_id in &receipt.message_ids {
                            sink.emit(BackendEvent::MessageSendFailed {
                                chat_jid: chat_jid.clone(),
                                message_id: message_id.to_string(),
                                failure: SendFailure {
                                    kind: SendFailureKind::Rejected,
                                    stage: SendFailureStage::Other,
                                },
                            });
                        }
                    }
                    None
                }
                other => {
                    tracing::debug!(
                        receipt_type = other.as_wire_str(),
                        "receipt kind has no chat meaning; not surfaced"
                    );
                    None
                }
            };
            if let Some(kind) = kind {
                sink.emit(BackendEvent::Receipt {
                    chat_jid: receipt.source.chat.to_string(),
                    message_ids: receipt.message_ids.iter().map(ToString::to_string).collect(),
                    kind,
                    at: receipt.timestamp.as_secs(),
                    actor: Some(receipt.source.sender.to_string()),
                });
            }
        }
        Event::DisappearingModeChanged(change) => {
            // Group timer changes arrive as notifications (direct chats come through the protocol-message path in
            // translate_special instead). The same notification carries the account-wide default timer when it comes
            // from our own JID (an account_sync change made on another device, the phone included); that is not a
            // per-chat change and must not land on a chat keyed by our own JID.
            let from = change.from.to_string();
            if own_jids.iter().any(|own| own == &from) {
                sink.emit(BackendEvent::DefaultDisappearingTimerChanged {
                    duration_secs: change.duration,
                });
            } else {
                sink.emit(BackendEvent::DisappearingChanged {
                    chat_jid: from,
                    duration_secs: change.duration,
                });
            }
        }
        Event::DisableLinkPreviewsUpdate(update) => {
            // App-state sync reporting the account's link preview preference: previews disabled on another
            // device, or the state as a full sync delivers it.
            // The library resolves the flag before dispatching, so the inversion here is exact. This is the only
            // wire path that knows the setting; a change set from this client goes out as a command and applies
            // locally at once.
            sink.emit(BackendEvent::LinkPreviewsChanged { enabled: !update.previews_disabled });
        }
        Event::IdentityChange(change) => {
            // The contact's identity key rotated (a reinstall
            // or a new primary device), so their security
            // code changed. This event is the whole wire
            // path: the phone's security-notifications switch
            // never syncs to a linked device in the pinned
            // library, so the client decides locally whether
            // it speaks. Our own rotation is not a contact
            // change and stays silent here.
            let chat_jid = change
                .lid_user
                .as_ref()
                .unwrap_or(&change.user)
                .to_string();
            if !own_jids.iter().any(|own| own == &chat_jid || own == &change.user.to_string()) {
                sink.emit(BackendEvent::SecurityCodeChanged { chat_jid });
            }
        }
        Event::MuteUpdate(update) => {
            // App-state sync reporting the account's mute state for one chat: a mute or unmute from another device,
            // or the state as a full sync delivers it. This is the only wire path that knows mute; message arrivals
            // do not carry it.
            sink.emit(BackendEvent::MuteChanged {
                chat_jid: update.jid.to_string(),
                muted: mute_action_state(&update.action, now_millis()),
                mute_until: mute_action_until(&update.action),
            });
        }
        Event::UserStatusMuteUpdate(update) => {
            // App-state sync reporting the account's status mute state for one author: a mute or unmute from
            // another device, or the state as a full sync delivers it. The library resolves the action's
            // muted flag before dispatching, so the state read is exact. This is the only wire path that knows
            // status mute; a mute set from this client goes out as a command and applies locally at once.
            sink.emit(BackendEvent::StatusMuteChanged {
                author_jid: update.jid.to_string(),
                muted: update.muted,
            });
        }
        Event::PinUpdate(update) => {
            // App-state sync reporting the account's pin state
            // for one chat: a pin or unpin from another device,
            // or the state as a full sync delivers it. This is
            // the only wire path that knows pin; message arrivals
            // do not carry it.
            sink.emit(BackendEvent::PinChanged {
                chat_jid: update.jid.to_string(),
                pinned: pin_action_state(&update.action),
            });
        }
        Event::ArchiveUpdate(update) => {
            // App-state sync reporting the account's archive
            // state for one chat: an archive or unarchive from
            // another device, or the state as a full sync
            // delivers it. This is the only wire path that knows
            // archive; message arrivals do not carry it. The
            // action's message range (which messages the archive
            // spans) is not chat-list state and has no
            // counterpart in the app's model, so only the flag
            // crosses the boundary.
            sink.emit(BackendEvent::ArchiveChanged {
                chat_jid: update.jid.to_string(),
                archived: archive_action_state(&update.action),
            });
        }
        Event::LockChatUpdate(update) => {
            // App-state sync reporting the account's chat-lock
            // state for one chat: a lock or unlock from another
            // device, or the state as a full sync delivers it
            // (the link-time import of the phone's locked set
            // rides this path). This is the only wire path that
            // knows lock; message arrivals do not carry it. The
            // library's dispatcher only fires this event when
            // the action's locked field is present (an omitted
            // field is malformed there, not an unlock), so the
            // state read is exact.
            sink.emit(BackendEvent::LockChanged {
                chat_jid: update.jid.to_string(),
                locked: update.action.locked.unwrap_or(false),
            });
        }
        Event::StarUpdate(update) => {
            // App-state sync reporting the account's star state
            // for one message: a star or unstar from another
            // device, or the state as a full sync delivers it
            // (the link-time import of the phone's pre-existing
            // stars rides this path). History-sync arrivals carry
            // the same state per message (WebMessageInfo.starred,
            // read in history_message); live arrivals do not.
            sink.emit(BackendEvent::StarChanged {
                chat_jid: update.chat_jid.to_string(),
                message_id: update.message_id.clone(),
                starred: star_action_state(&update.action),
            });
        }
        Event::MarkChatAsReadUpdate(update) => {
            // App-state sync reporting the account's read state
            // for one chat: marked read or unread from another
            // device, or the state as a full sync delivers it.
            // The device that made the change already sent its
            // read receipts (this sync action is distinct from
            // the receipt IQ), so the app adopts the state and
            // sends nothing.
            let (read, unread_count) = mark_read_action_state(&update.action);
            sink.emit(BackendEvent::ChatReadChanged {
                chat_jid: update.jid.to_string(),
                read,
                unread_count,
            });
        }
        Event::DeleteChatUpdate(update) => {
            // App-state sync reporting a chat deleted on
            // another device. The action carries only a message
            // range (the messages the deletion spans, on the
            // phone the whole conversation) and the event adds a
            // delete-media flag; neither crosses the boundary.
            // The app has no partial-delete concept (clearing a
            // chat is a separate sync action), so a deletion here
            // removes the chat and its archive whole, and the app
            // does not track downloaded media per chat, so there
            // is nothing for the media flag to delete.
            sink.emit(BackendEvent::ChatDeleted { chat_jid: update.jid.to_string() });
        }
        Event::ClearChatUpdate(update) => {
            // App-state sync reporting a chat cleared on
            // another device: the messages go, the chat stays.
            // The starred policy lives in the mutation index,
            // not the action, and the event carries it as a
            // flag. The deletion bound is the action's message
            // range (its last-message timestamp); the range's
            // message list enumerates what the clearing device
            // held and does not narrow the bound further. The
            // delete-media flag does not cross: the app does
            // not track downloaded media per chat, so there is
            // nothing for it to delete (the same call as chat
            // deletion). One wire nuance cannot cross either:
            // the mutation timestamp, which WA Web reads only
            // to spare a message starred after the clear was
            // made; the app keeps no star times, so it cannot
            // tell such a message from one starred before.
            sink.emit(BackendEvent::ChatCleared {
                chat_jid: update.jid.to_string(),
                delete_starred: update.delete_starred,
                last_message_timestamp: clear_chat_bound(&update.action),
            });
        }
        Event::DeleteMessageForMeUpdate(update) => {
            // App-state sync reporting one message deleted
            // for the account on another device. The identity
            // is the (chat, protocol ID) pair every other
            // per-message sync uses; the participant and
            // from-me fields stay behind, as with star. The
            // action's delete-media flag does not cross: the
            // app keeps no per-message media registry to
            // delete from, and its message timestamp is not
            // needed once the message is identified.
            sink.emit(BackendEvent::MessageDeletedForMe {
                chat_jid: update.chat_jid.to_string(),
                message_id: update.message_id.clone(),
            });
        }
        Event::ChatPresence(update) => {
            use whatsapp_rust::wacore::types::presence::ChatActivity;
            sink.emit(BackendEvent::TypingReceived {
                chat_jid: update.source.chat.to_string(),
                typing: !matches!(update.state, ChatActivity::Idle),
            });
        }
        Event::Presence(update) => {
            use whatsapp_rust::wacore::types::presence::PresenceStatus;
            // The library delivers these for contacts this
            // client subscribed to (plus its own resubscribes
            // after a reconnect), so a report is live data
            // about a watched contact, never a cached guess.
            // A report can still land after the app
            // unsubscribed (it was already in flight), so the
            // contract does not promise the contact is the
            // one currently watched. The wire may carry a
            // last-seen stamp beside an available report;
            // online now supersedes it, and the contract
            // states `last_seen` is `None` while online, so
            // the stamp is dropped here rather than leaking
            // a stale instant beside the online flag.
            let online = matches!(update.status, PresenceStatus::Available);
            sink.emit(BackendEvent::PresenceReceived {
                chat_jid: update.from.to_string(),
                online,
                last_seen: if online {
                    None
                } else {
                    update.last_seen.map(|at| at.as_secs())
                },
            });
        }
        Event::TemporaryBan(ban) => {
            sink.emit(BackendEvent::TemporaryBan {
                code: u32::try_from(ban.code.code()).unwrap_or(0),
            });
        }
        Event::Disconnected(_) => {
            sink.emit(BackendEvent::ConnectionLost {
                reason: "Connection lost, the client will reconnect.".to_owned(),
            });
        }
        Event::ConnectFailure(failure) => {
            // The server refused the connection itself. The
            // library splits the logged-out, temporary-ban
            // and outdated reasons into their own events and
            // stops auto-reconnecting for the rest except
            // the transient server reasons; its disconnect
            // here is expected, so no `Disconnected` follows.
            // Without this arm the refusal vanished and the
            // app sat believing a dead session was online.
            tracing::warn!(
                reason = ?failure.reason,
                "connect failure reported to the app as a lost connection"
            );
            sink.emit(BackendEvent::ConnectionLost {
                reason: connect_failure_message(failure.reason),
            });
        }
        Event::StreamReplaced(_) => {
            // Another session took this device's place (the
            // conflict the library stops auto-reconnecting
            // for, permanently, so the two sessions do not
            // fight). Its disconnect is expected, so no
            // `Disconnected` follows; without this arm the
            // app sat believing a replaced session was
            // online. The roster stands: the account is not
            // logged out, and a restart takes the session
            // back.
            sink.emit(BackendEvent::ConnectionLost {
                reason: "WhatsApp was opened in another session, so this one was replaced and \
                         will not reconnect. Restart WhatNext to take it back."
                    .to_owned(),
            });
        }
        Event::StreamError(error) => {
            // A stream error the library does not settle
            // itself: a rate limit (429, reconnect follows
            // after a longer backoff) or an unclassified
            // stream error, after which the server recycles
            // the stream. The code is the one fact worth
            // naming; the raw stanza never reaches the
            // banner. Without this arm both vanished and
            // the app kept painting a throttled or dying
            // session as online.
            let reason = if error.code == "429" {
                "WhatsApp is rate limiting this session. The client will reconnect after a \
                 longer wait."
                    .to_owned()
            } else if error.code.is_empty() {
                "WhatsApp reported a stream error. The client will reconnect.".to_owned()
            } else {
                format!(
                    "WhatsApp reported a stream error ({}). The client will reconnect.",
                    error.code
                )
            };
            sink.emit(BackendEvent::ConnectionLost { reason });
        }
        Event::ClientOutdated(_) => {
            // The server rejected this client's version and
            // the library stops auto-reconnecting; its
            // disconnect is expected, so no `Disconnected`
            // follows. Without this arm the rejection
            // vanished and the app sat on a pairing code or
            // a roster that could never come online.
            sink.emit(BackendEvent::ConnectionLost {
                reason: "WhatsApp no longer accepts this version of WhatNext. Update WhatNext, \
                         then restart it to reconnect."
                    .to_owned(),
            });
        }
        Event::PairError(error) => {
            // Pairing reached the server but the identity
            // verification failed, so no link was made. The
            // raw error (crypto detail, the account's own
            // addresses) stays in the log; the banner gets
            // the one fact the user can act on. Without this
            // arm the failure vanished and the scanned code
            // sat on screen as if it might still work.
            tracing::warn!(error = %error.error, "pairing verification failed");
            sink.emit(BackendEvent::Error {
                message: "Pairing failed: WhatsApp could not verify this device. Request a \
                          new code and try again."
                    .to_owned(),
            });
        }
        Event::PairingCodeError(err) => {
            sink.emit(BackendEvent::Error { message: pairing_error_message(err) });
        }
        Event::PairingQrCodesExhausted(_) => {
            // The library issues no further codes for this session
            // and (unless a pair-code flow is outstanding) closes
            // the connection: a QR still on screen is dead, and the
            // app must stop presenting it as scannable.
            sink.emit(BackendEvent::QrExpired);
        }
        Event::PairPasskeyRequest(request) => {
            // The server gated this link behind a passkey check:
            // the app must obtain an assertion for these request
            // options and answer with SubmitPasskeyAssertion.
            sink.emit(BackendEvent::PasskeyRequired {
                request_options_json: request.request_options_json.clone(),
            });
        }
        Event::PairPasskeyConfirmation(confirmation) => {
            sink.emit(BackendEvent::PasskeyConfirmation {
                code: confirmation.code.clone(),
                skip_handoff_ux: confirmation.skip_handoff_ux,
            });
        }
        Event::PairPasskeyError(error) => {
            sink.emit(BackendEvent::PasskeyFailed {
                message: error.error.clone(),
                continuation: error.continuation,
            });
        }
        Event::HistorySync(lazy) => {
            // The roster itself: after pairing, the phone sends
            // the account's conversations and their recent
            // messages as history sync chunks. This event is the
            // ONLY channel that carries them; without a handler
            // the list stays empty except for chats a live message
            // happens to create. Progress rides the same event.
            sink.emit(BackendEvent::SyncProgress { percent: lazy.progress() });
            if let Some(sync) = lazy.get() {
                (unresolved_titles, retry_marks) = translate_history_sync(sync, sink, book);
            }
        }
        Event::ContactUpdate(update) => {
            // App-state sync reporting a saved contact's name
            // (set or changed on any device, or delivered by a
            // full sync). The action carries the name plus both
            // of the contact's JID forms, so the resolution is
            // broadcast for both: the host rewrites raw sender
            // labels and a raw chat title wherever they are still
            // stored, and its guards keep resolved names safe.
            let action = &update.action;
            let usable = |n: &String| !n.trim().is_empty() && !is_masked_phone_title(n);
            let name = action
                .full_name
                .clone()
                .filter(|n| usable(n))
                .or_else(|| action.first_name.clone().filter(|n| usable(n)))
                .or_else(|| action.username.clone().filter(|n| usable(n)));
            // The action's JID windows (its own JID plus the
            // lid/pn fields) name the contact's two forms, and
            // the pairing is an identity fact the book resolves
            // through: it is learned whether or not the action
            // carries a name. Only the saved name below stays
            // gated on a name actually being present, so a
            // name-less action teaches the pair and nothing else.
            let mut jids = vec![update.jid.to_string()];
            if let Some(lid) = &action.lid_jid {
                if !jids.contains(lid) {
                    jids.push(lid.clone());
                }
            }
            if let Some(pn) = &action.pn_jid {
                if !jids.contains(pn) {
                    jids.push(pn.clone());
                }
            }
            for pair in jids.windows(2) {
                if let Some(learned) = book.note_mapping(&pair[0], &pair[1]) {
                    learned_mappings.push(learned);
                }
            }
            if let Some(name) = name {
                // The name joins the session identity book as a
                // saved name under every JID form, so live traffic
                // from this contact resolves from here on.
                for jid in &jids {
                    book.note_saved(jid, &name);
                }
                for jid in jids {
                    sink.emit(BackendEvent::SenderNamed {
                        sender_jid: jid.clone(),
                        name: name.clone(),
                    });
                    // A saved name set or changed on a device is
                    // an authoritative rename: it replaces even a
                    // resolved title, it does not only heal a raw
                    // one.
                    sink.emit(BackendEvent::ChatRenamed {
                        chat_jid: jid,
                        title: name.clone(),
                        authoritative: true,
                    });
                }
            }
        }
        Event::ContactRemoved(removed) => {
            // A contact deleted on the phone or another device:
            // the book forgets the saved entries under both of
            // the contact's JID forms, and the report hook at
            // the end of this funnel re-reports the shrunken
            // set, so the app's copy (and with it the status
            // audience) stops including them in this session
            // instead of only at the next restart.
            book.forget_saved(&removed.jid.to_string());
        }
        Event::OfflineSyncPreview(_) => {
            sink.emit(BackendEvent::SyncProgress { percent: None });
        }
        Event::OfflineSyncCompleted(_) => {
            sink.emit(BackendEvent::SyncCompleted);
        }
        Event::OfflineSyncInterrupted(_) => {
            // The library contract is explicit: the drain did
            // not finish and the client is not caught up. This
            // is never a completion.
            sink.emit(BackendEvent::SyncInterrupted);
        }
        Event::PictureUpdate(update) => {
            // A picture was set, changed, or removed: any cached
            // copy for this identity is stale.
            sink.emit(BackendEvent::AvatarChanged { jid: update.jid.to_string() });
        }
        Event::ContactUpdated(update) => {
            // The signal WA Web refreshes the profile picture
            // on (the library's own docs say so).
            sink.emit(BackendEvent::AvatarChanged { jid: update.jid.to_string() });
        }
        Event::UserAboutUpdate(update) => {
            // A contact changed their About on their phone:
            // the same fact a FetchContactAbout answer
            // carries, pushed. Without this arm an open
            // contact page kept the old About until the
            // next fetch happened to run.
            sink.emit(BackendEvent::ContactAbout {
                chat_jid: update.jid.to_string(),
                about: update.status.clone(),
            });
        }
        Event::ContactNumberChanged(change) => {
            // A contact moved to a new number. The LID is
            // the stable identity, so the pairings the
            // stanza names are learned through the book
            // (which retires the old number's edge and
            // moves a saved entry to the new number) and
            // reported as learned mappings, so the session
            // re-heals titles and feeds the library cache.
            // Dropping this left the person filed under
            // the old number for the rest of the session.
            if let Some(old_lid) = &change.old_lid {
                if let Some(learned) =
                    book.note_mapping(&old_lid.to_string(), &change.old_jid.to_string())
                {
                    learned_mappings.push(learned);
                }
            }
            if let Some(new_lid) = &change.new_lid {
                if let Some(learned) =
                    book.note_mapping(&new_lid.to_string(), &change.new_jid.to_string())
                {
                    learned_mappings.push(learned);
                }
            }
        }
        Event::DeviceListUpdate(update) => {
            // The stanza names the user's two JID forms
            // beside the device change: that pairing is an
            // identity fact the book resolves through, the
            // same learning a contact update's JID pair
            // gets. The device list itself is the
            // library's own store; nothing app-facing
            // rides it.
            if let Some(lid_user) = &update.lid_user {
                if let Some(learned) =
                    book.note_mapping(&lid_user.to_string(), &update.user.to_string())
                {
                    learned_mappings.push(learned);
                }
            }
        }
        Event::SelfPushNameUpdated(update) => {
            // The account's own display name changed (on
            // the phone, or a set this session made): the
            // book learns it under both own forms so own
            // sender labels resolve, and the host rewrites
            // stored labels that still show the raw
            // identifier. The session separately re-reads
            // the own profile for the account surfaces.
            let name = update.new_name.trim();
            if !name.is_empty() && !is_masked_phone_title(name) {
                for own_jid in own_jids {
                    book.note_push(own_jid, name);
                    sink.emit(BackendEvent::SenderNamed {
                        sender_jid: own_jid.clone(),
                        name: name.to_owned(),
                    });
                }
            }
        }
        Event::BusinessStatusUpdate(update) => {
            // A business account's verified name or profile
            // changed: any cached picture is stale, and a
            // stated verified name is the chat's current
            // name, so it renames authoritatively like a
            // group subject change. Dropping this kept a
            // renamed business filed under its old name
            // until a history sync happened to rename it.
            sink.emit(BackendEvent::AvatarChanged { jid: update.jid.to_string() });
            if let Some(name) = &update.verified_name {
                if !name.trim().is_empty() {
                    sink.emit(BackendEvent::ChatRenamed {
                        chat_jid: update.jid.to_string(),
                        title: name.clone(),
                        authoritative: true,
                    });
                }
            }
        }
        Event::ReachoutTimelockUpdate(update) => {
            // The server pushed the account's reachout
            // restriction state: the same confirmed state
            // the connect and nack checks read back, here
            // without waiting for either. Only an active
            // timelock is reported, the restriction
            // module's rule; an inactive push asserts no
            // restriction and the contract has no
            // unrestricted event to clear one with.
            if let Some(restriction) = super::restriction::restriction_from_timelock(&update.state)
            {
                sink.emit(BackendEvent::AccountRestricted { restriction });
            }
        }
        Event::ClientExpirationChanged(change) => {
            // The server set a retirement deadline for
            // this build: the user hears about it while
            // there is still time to update, instead of
            // meeting it as a refused connection later. A
            // withdrawn deadline is silent, and the raw
            // version triple never reaches the banner.
            if !change.withdrawn {
                if let Some(expires_at) = change.expires_at {
                    let days =
                        (expires_at - util::unix_now()).div_euclid(86_400).max(0);
                    sink.emit(BackendEvent::Error {
                        message: format!(
                            "WhatsApp will stop accepting this version of WhatNext in \
                             about {days} days. Update WhatNext before then to stay \
                             connected."
                        ),
                    });
                }
            }
        }
        Event::GroupUpdate(update) => {
            use whatsapp_rust::wacore::stanza::groups::GroupNotificationAction;
            let chat_jid = update.group_jid.to_string();
            if let GroupNotificationAction::Subject { subject, .. } = &*update.action {
                if !subject.trim().is_empty() {
                    // A subject change on the wire is an
                    // authoritative rename: the group's current
                    // subject replaces whatever title the chat
                    // carries, resolved ones included.
                    sink.emit(BackendEvent::ChatRenamed {
                        chat_jid: chat_jid.clone(),
                        title: subject.clone(),
                        authoritative: true,
                    });
                }
            }
            // Whatever changed (members, modes, subject), the
            // app's cached member list for this group is stale.
            sink.emit(BackendEvent::GroupChanged { chat_jid });
        }
        Event::CallLogSync(sync) => {
            if let Some(record) = call_record_of(
                &sync.record,
                Some(sync.call_id.clone()),
                Some(sync.from_me),
                Some(sync.call_creator_jid.to_string()),
                sync.record.start_time.filter(|t| *t > 0).or(Some(sync.timestamp.as_secs())),
            ) {
                sink.emit(BackendEvent::CallHistoryRecord { record });
            }
        }
        Event::CallLogHistory(history) => {
            if let Some(record) = call_record_of(
                &history.record,
                None,
                history.from_me,
                history.call_creator_jid.as_ref().map(ToString::to_string),
                history.timestamp.map(|t| t.as_secs()),
            ) {
                sink.emit(BackendEvent::CallHistoryRecord { record });
            }
        }
        Event::FavoritesUpdate(update) => {
            // The phone's favorite chats, complete: the app's
            // favorite set is replaced, not merged.
            let chat_jids = update
                .action
                .favorites
                .iter()
                .filter_map(|entry| entry.id.clone())
                .filter(|id| !id.is_empty())
                .collect();
            sink.emit(BackendEvent::FavoritesSync { chat_jids });
        }
        Event::FavoriteStickerUpdate(update) => {
            // Favorite-sticker sync: the events are public
            // variants on the bus this match already consumes.
            sink.emit(BackendEvent::StickerFavoriteChanged {
                filehash: update.filehash.clone(),
                favorite: update.action.is_favorite.unwrap_or(false),
            });
        }
        Event::RemoveRecentStickerUpdate(update) => {
            sink.emit(BackendEvent::RecentStickerRemoved { filehash: update.filehash.clone() });
        }
        Event::LabelEditUpdate(update) => {
            // Label definitions sync through app state, the
            // pairing-time full sync included: the phone's
            // whole label set replays through this arm, one
            // label per mutation.
            let deleted = update.action.deleted.unwrap_or(false);
            sink.emit(BackendEvent::LabelEdited {
                label_id: update.label_id.clone(),
                name: if deleted { None } else { update.action.name.clone() },
                color: if deleted { None } else { update.action.color },
                predefined_id: update.action.predefined_id,
                list_type: update.action.r#type.map(|kind| {
                    use whatsapp_rust::protobuf::Enumeration as _;
                    kind.to_i32()
                }),
                deleted,
            });
        }
        Event::LabelAssociationUpdate(update) => {
            sink.emit(BackendEvent::ChatLabelChanged {
                label_id: update.label_id.clone(),
                chat_jid: update.chat_jid.to_string(),
                labeled: update.action.labeled.unwrap_or(false),
            });
        }
        Event::MessageLabelAssociationUpdate(update) => {
            sink.emit(BackendEvent::MessageLabelChanged {
                label_id: update.label_id.clone(),
                chat_jid: update.chat_jid.to_string(),
                message_id: update.message_id.clone(),
                labeled: update.action.labeled.unwrap_or(false),
            });
        }
        Event::QuickReplyUpdate(update) => {
            // Deletion is the same mutation with the deleted
            // flag set, never a separate removal: check the
            // flag rather than assuming a live reply.
            let deleted = update.action.deleted.unwrap_or(false);
            sink.emit(BackendEvent::QuickReplyEdited {
                id: update.id.clone(),
                shortcut: update.action.shortcut.clone().unwrap_or_default(),
                message: update.action.message.clone().unwrap_or_default(),
                keywords: update.action.keywords.clone(),
                count: update.action.count.unwrap_or(0),
                deleted,
            });
        }
        Event::AppStateSyncFailed(failed) => {
            // A fatal collection refusal is the case WA Web
            // treats as grounds to tell the user (the library
            // deliberately keeps the session alive); retryable
            // and skipped collections stay silent.
            if !failed.fatal.is_empty() {
                sink.emit(BackendEvent::Error {
                    message: "Some account data could not sync from your phone. If chats or \
                         settings look out of date, check the WhatsApp app on your phone."
                        .to_owned(),
                });
            }
        }
        Event::NewsletterLiveUpdate(update) => {
            // Channel live updates carry counters only
            // (reactions, poll tallies, forwards), keyed by
            // the update's server ID; post bodies arrive
            // through the message path. Forward each counter
            // set as its own event so the app can settle the
            // one update it names.
            let jid = update.newsletter_jid.to_string();
            for counters in &update.messages {
                sink.emit(BackendEvent::ChannelCountersUpdated {
                    counters: crate::LiveChannelCounters {
                        jid: jid.clone(),
                        server_id: counters.server_id,
                        reactions: counters
                            .reactions
                            .iter()
                            .map(|r| (r.code.clone(), u32::try_from(r.count).unwrap_or(u32::MAX)))
                            .collect(),
                        poll_votes: counters
                            .votes
                            .iter()
                            .map(|v| (v.option_hash, u32::try_from(v.count).unwrap_or(u32::MAX)))
                            .collect(),
                    },
                });
            }
        }
        Event::UndecryptableMessage(failed) => {
            use whatsapp_rust::wacore::types::wire_enums::DecryptFailMode;
            // Only the wire's show mode renders a placeholder;
            // hide mode means the sender's client expects the
            // gap to stay invisible.
            if failed.decrypt_fail_mode == DecryptFailMode::Show {
                let info = &failed.info;
                sink.emit(BackendEvent::MessageUnavailable {
                    chat_jid: info.source.chat.to_string(),
                    message_id: info.id.to_string(),
                    sender_jid: Some(info.source.sender.to_string()),
                    from_me: info.source.is_from_me,
                    timestamp: info.timestamp.as_secs(),
                });
            }
        }
        // Kinds with no arm here are handled by the typed
        // callbacks (connected, logged out, pairing codes,
        // messages), by the session funnel (pairing-code
        // refresh, status privacy, the own-profile re-read),
        // by the call funnel, inside the library itself
        // (dirty-state resync), or are internal library
        // signals with no app meaning (raw stanzas, MEX
        // notifications the library already parses into
        // typed events, gated payload observers this
        // backend never arms). The rest have no contract
        // event to carry them yet: the keep-chats-archived
        // setting, label sublists, and contact-sync
        // requests. They are logged by kind so a kind that
        // should surface is visible in the log instead of
        // dropping silently.
        other => {
            tracing::debug!(
                kind = ?other.kind(),
                "library event has no backend translation"
            );
        }
    }
    // Every book mutation in this funnel that changes what
    // the saved-contacts report carries (a history payload's
    // absorb, a contact update's saved name, a mapping
    // learned for a saved contact) reports the saved contacts
    // whole, so the app's copy is replaced with the backend's
    // current address book.
    book.report_saved_contacts(sink);
    (unresolved_titles, retry_marks, learned_mappings)
}

/// Whether a history DM conversation is a phantom: its
/// carried entries are only encryption notices (or nothing)
/// and no real signal rides along. The phone's history
/// payload also carries conversation records for people who
/// were never messaged (encryption established, chat opened,
/// group member surfaced); filing each one put a phantom row
/// previewing the encryption notice into the chat list
/// (owner report 9 Dec 2026). Native lists only real
/// conversations. Real signals keep the row: any
/// non-encryption message, unread, pinned, archived, or the
/// more-on-phone marker (older real messages the payload did
/// not carry). Groups and channels are real by membership
/// and never take this exit. A phantom emits nothing, so no
/// chat row and no orphan notices reach the archive; a later
/// real message creates the chat through the live path.
pub(super) fn phantom_history_dm(
    conv: &whatsapp_rust::prelude::wa::Conversation,
    kind: LiveChatKind,
    messages: &[LiveMessage],
) -> bool {
    use whatsapp_rust::prelude::wa::conversation::EndOfHistoryTransferType as End;
    kind == LiveChatKind::Dm
        && messages
            .iter()
            .all(|m| matches!(m.kind, LiveMessageKind::Notice(LiveNoticeKind::Encryption)))
        && conv.unread_count.unwrap_or(0) == 0
        && !conv.pinned.is_some_and(|p| p > 0)
        && !conv.archived.unwrap_or(false)
        && !matches!(
            conv.end_of_history_transfer_type,
            Some(
                End::CompleteButMoreMessagesRemainOnPrimary
                    | End::CompleteOnDemandSyncButMoreMsgRemainOnPrimary
                    | End::CompleteOnDemandSyncWithMoreMsgOnPrimaryButNoAccess
            )
        )
}

/// Translates one decoded history sync payload into chat and message upserts: the roster as the phone reported it, with each
/// conversation's carried messages translated by the same classifier and body rules as live traffic, so history and live
/// messages are indistinguishable downstream.
///
/// Every identity source the payload carries is gathered first into an [`IdentityBook`]: the saved contact names from the
/// inline contacts, the push names, and the LID-to-phone-number mappings in both directions. Names resolve against all of
/// them, never just one. The return value lists the chats whose titles still fell back to the raw identifier, so the session
/// can heal them from the client's own stores (group metadata, the learned LID-to-phone cache).
pub(super) fn translate_history_sync(
    sync: &whatsapp_rust::prelude::wa::HistorySync,
    sink: &EventSink,
    book: &mut IdentityBook,
) -> (TitleHeals, RetryMarks) {
    // The payload's own sources join the session book first, so
    // this payload resolves against everything the session has
    // learned so far, and later payloads and live messages
    // resolve against this payload in turn.
    book.absorb(IdentityBook::from_sync(sync));
    let mut resolved_senders: Vec<(String, String)> = Vec::new();
    let mut unresolved: TitleHeals = Vec::new();
    let mut retry_marks: RetryMarks = Vec::new();
    // Existing statuses do not ride a conversation: the
    // INITIAL_STATUS_V3 sync carries them in the payload's
    // own status list, each keyed to status@broadcast with
    // the author as participant. Draining only conversations
    // dropped every status that already existed at link
    // time, so the feed stayed empty until someone posted
    // live. Each entry feeds the Updates feed exactly like
    // the status conversation path does.
    for info in &sync.status_v3_messages {
        if let Some(status) = messages::history_status(info, book) {
            sink.emit(BackendEvent::StatusReceived { status: Box::new(status) });
        }
    }
    for conv in &sync.conversations {
        if let Some(item) = translate_history_conversation(
            conv,
            book,
            &mut resolved_senders,
            &mut retry_marks,
            sink,
        ) {
            unresolved.push(item);
        }
    }
    // A name learned for a sender in this payload is valid in
    // every chat, including ones other payloads delivered: tell
    // the host, which rewrites any stored labels that still show
    // the raw identifier. Resolved labels are never downgraded
    // (the host's store guards enforce that), so broadcasting is
    // safe.
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for (sender_jid, name) in &resolved_senders {
        if seen.insert(sender_jid.as_str()) {
            sink.emit(BackendEvent::SenderNamed {
                sender_jid: sender_jid.clone(),
                name: name.clone(),
            });
        }
    }
    // The payload's inline contacts joined the book above:
    // when they changed the saved set, the new address book is
    // reported whole so the app's copy stays the backend's.
    book.report_saved_contacts(sink);
    (unresolved, retry_marks)
}

#[cfg(test)]
#[path = "tests/bot_reply_tests.rs"]
mod bot_reply_tests;
#[cfg(test)]
#[path = "tests/clear_chat_action_tests.rs"]
mod clear_chat_action_tests;
#[cfg(test)]
#[path = "tests/connection_failure_translate_tests.rs"]
mod connection_failure_translate_tests;
#[cfg(test)]
#[path = "tests/contact_identity_tests.rs"]
mod contact_identity_tests;
#[cfg(test)]
#[path = "tests/creation_upsert_tests.rs"]
mod creation_upsert_tests;
#[cfg(test)]
#[path = "tests/embedded_link_preview_tests.rs"]
mod embedded_link_preview_tests;
#[cfg(test)]
#[path = "tests/identity_change_translate_tests.rs"]
mod identity_change_translate_tests;
#[cfg(test)]
#[path = "tests/link_previews_translate_tests.rs"]
mod link_previews_translate_tests;
#[cfg(test)]
#[path = "tests/live_pairing_fix_tests.rs"]
mod live_pairing_fix_tests;
#[cfg(test)]
#[path = "tests/meta_ai_classic_tests.rs"]
mod meta_ai_classic_tests;
#[cfg(test)]
#[path = "tests/mute_action_tests.rs"]
mod mute_action_tests;
#[cfg(test)]
#[path = "tests/mute_until_tests.rs"]
mod mute_until_tests;
#[cfg(test)]
#[path = "tests/newsletter_translate_tests.rs"]
mod newsletter_translate_tests;
#[cfg(test)]
#[path = "tests/notice_translate_tests.rs"]
mod notice_translate_tests;
#[cfg(test)]
#[path = "tests/passkey_translate_tests.rs"]
mod passkey_translate_tests;
#[cfg(test)]
#[path = "tests/pin_archive_action_tests.rs"]
mod pin_archive_action_tests;
#[cfg(test)]
#[path = "tests/presence_translate_tests.rs"]
mod presence_translate_tests;
#[cfg(test)]
#[path = "tests/qr_expiry_translate_tests.rs"]
mod qr_expiry_translate_tests;
#[cfg(test)]
#[path = "tests/receipt_translate_tests.rs"]
mod receipt_translate_tests;
#[cfg(test)]
#[cfg(test)]
#[path = "tests/saved_contacts_translate_tests.rs"]
mod saved_contacts_translate_tests;
#[cfg(test)]
#[path = "tests/star_mark_read_action_tests.rs"]
mod star_mark_read_action_tests;
#[cfg(test)]
#[path = "tests/status_mute_translate_tests.rs"]
mod status_mute_translate_tests;
#[cfg(test)]
#[path = "tests/sticker_sync_translate_tests.rs"]
mod sticker_sync_translate_tests;
#[cfg(test)]
#[path = "tests/session_events_translate_tests.rs"]
mod session_events_translate_tests;
