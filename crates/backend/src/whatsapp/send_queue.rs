//! The per-chat send queues: chat sends leave the serial
//! dispatch path and run one at a time per chat.

use std::collections::VecDeque;
use std::sync::Arc;

use whatsapp_rust::prelude::*;

use crate::{BackendCommand, BackendEvent, EventSink};

use super::util::{cache_proto, send_failure, ProtoCache};

/// How many of this session's own chat sends the nack
/// registry below remembers. A server ack arrives seconds
/// after its stanza, so the window only has to outlive the
/// ack's round trip, not the session; the cap keeps a long
/// session's registry bounded like every other session
/// cache here.
const OWN_SENDS_CAP: usize = 1024;

/// One registered own send and its settlement state. The
/// three flags are the exactly-once failure discipline
/// between the two paths that can settle a nacked send:
/// the send arm itself (when the nack landed first) and
/// the event funnel (when the send already reported
/// `MessageSent`). Whichever path claims the failure
/// first sets `failure_emitted` under the registry lock,
/// and the other path then stays silent, so the app hears
/// one `MessageSendFailed` per nacked send, never zero
/// and never two.
#[derive(Clone)]
struct OwnSend {
    chat_jid: String,
    nacked: bool,
    settled: bool,
    failure_emitted: bool,
}

#[derive(Default)]
struct OwnSendsInner {
    sends: std::collections::HashMap<String, OwnSend>,
    order: VecDeque<String>,
}

/// The session's registry of its own chat sends, by
/// protocol ID. A chat send's library call resolving `Ok`
/// only proves the stanza was written: the server can
/// still refuse it, and that refusal arrives later as a
/// `ServerAck` carrying an error code (the restriction
/// nack is the documented case; a malformed-stanza nack
/// is the same shape). Without this registry that refusal
/// reached nobody: the send had already reported
/// `MessageSent`, no delivered receipt would ever follow,
/// and the message sat at one tick forever while the
/// sender believed it went out. Registering every queued
/// send under its protocol ID before its stanza goes out
/// lets the event funnel name the exact chat and message
/// a nack refuses, and only those: an ack for a stanza
/// this registry does not hold (a reaction, a receipt, a
/// received message's ID colliding by chance) settles
/// nothing here.
#[derive(Clone, Default)]
pub(super) struct OwnSends {
    inner: Arc<std::sync::Mutex<OwnSendsInner>>,
}

impl OwnSends {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, OwnSendsInner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Records one own send before its stanza goes out. A
    /// retry reuses the failed send's protocol ID, so an
    /// entry whose failure already emitted is replaced by
    /// a fresh one for the new attempt; an entry still in
    /// flight is kept, because the first attempt's ack is
    /// the one that will name this ID.
    pub(super) fn register(&self, chat_jid: &str, message_id: &str) {
        let mut inner = self.lock();
        match inner.sends.get(message_id) {
            Some(existing) if !existing.failure_emitted => return,
            Some(_) => {
                inner.sends.insert(
                    message_id.to_owned(),
                    OwnSend {
                        chat_jid: chat_jid.to_owned(),
                        nacked: false,
                        settled: false,
                        failure_emitted: false,
                    },
                );
            }
            None => {
                inner.sends.insert(
                    message_id.to_owned(),
                    OwnSend {
                        chat_jid: chat_jid.to_owned(),
                        nacked: false,
                        settled: false,
                        failure_emitted: false,
                    },
                );
                inner.order.push_back(message_id.to_owned());
                while inner.order.len() > OWN_SENDS_CAP {
                    if let Some(oldest) = inner.order.pop_front() {
                        inner.sends.remove(&oldest);
                    }
                }
            }
        }
    }

    /// Records a server nack for `message_id`. Returns the
    /// chat whose send the caller must now fail, when the
    /// send already settled as sent and its failure has
    /// not emitted yet. A nack that lands before the send
    /// arm settles returns `None` here and is claimed by
    /// [`OwnSends::settle_sent`] instead; a nack for an
    /// unregistered ID, or a second nack for one already
    /// failed, settles nothing.
    pub(super) fn nack(&self, message_id: &str) -> Option<String> {
        let mut inner = self.lock();
        let send = inner.sends.get_mut(message_id)?;
        if send.failure_emitted {
            return None;
        }
        send.nacked = true;
        if send.settled {
            send.failure_emitted = true;
            Some(send.chat_jid.clone())
        } else {
            None
        }
    }

    /// Settles one own send whose library call returned
    /// `Ok`. Returns `true` when a nack for it already
    /// landed, in which case the caller emits the failure
    /// instead of `MessageSent`: reporting sent after the
    /// server refused the stanza would resurrect an echo
    /// the nack already failed. The failure claim is
    /// taken here, so the event funnel cannot emit it a
    /// second time.
    pub(super) fn settle_sent(&self, message_id: &str) -> bool {
        let mut inner = self.lock();
        match inner.sends.get_mut(message_id) {
            Some(send) => {
                send.settled = true;
                if send.nacked && !send.failure_emitted {
                    send.failure_emitted = true;
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    }
}

/// The failure event one library event carries when it is
/// the server refusing one of this session's own chat
/// sends: a `ServerAck` with an error code whose stanza
/// class is `message` (or unstated, the same acceptance
/// the restriction check applies) naming a registered
/// send that already settled. Every other ack (a plain
/// acknowledgement, another stanza class, an unregistered
/// ID) settles nothing and returns `None`. The kind is
/// `Rejected` at the write stage: the stanza reached the
/// server and the server refused it, which is the one
/// fact the ack proves.
pub(super) fn server_nack_failure(
    event: &whatsapp_rust::wacore::types::events::Event,
    own_sends: &OwnSends,
) -> Option<BackendEvent> {
    use whatsapp_rust::wacore::types::events::Event;
    let Event::ServerAck(ack) = event else {
        return None;
    };
    if ack.error.is_none() || !matches!(ack.class.as_deref(), Some("message") | None) {
        return None;
    }
    let chat_jid = own_sends.nack(&ack.id)?;
    tracing::warn!(
        "the server refused a sent message stanza (ack error {:?}); failing the send",
        ack.error
    );
    Some(BackendEvent::MessageSendFailed {
        chat_jid,
        message_id: ack.id.clone(),
        failure: crate::SendFailure {
            kind: crate::SendFailureKind::Rejected,
            stage: crate::SendFailureStage::Write,
        },
    })
}

/// Emits one own send's success settlement, or its failure
/// when a server nack for it already landed (see
/// [`OwnSends::settle_sent`]). `failure_id` names the
/// failure event: the protocol ID for a queued send,
/// whose echo is filed under it, and the caller-minted
/// echo ID for a comment, whose protocol ID the library
/// assigned and the echo does not know yet.
pub(super) fn emit_send_settlement(
    events: &EventSink,
    own_sends: &OwnSends,
    chat_jid: &str,
    message_id: &str,
    failure_id: &str,
    echo_id: Option<String>,
    link_preview: Option<crate::LivePreview>,
) {
    // The protocol ID the stanza actually carried joins
    // the registry before settlement: it is the registered
    // ID for a queued send, and a fresh one when the
    // library minted it (a comment, or a caller ID the
    // library refused and replaced), which is the ID a
    // later nack will name either way.
    own_sends.register(chat_jid, message_id);
    if own_sends.settle_sent(message_id) {
        events.emit(BackendEvent::MessageSendFailed {
            chat_jid: chat_jid.to_owned(),
            message_id: failure_id.to_owned(),
            failure: crate::SendFailure {
                kind: crate::SendFailureKind::Rejected,
                stage: crate::SendFailureStage::Write,
            },
        });
    } else {
        events.emit(BackendEvent::MessageSent {
            chat_jid: chat_jid.to_owned(),
            message_id: message_id.to_owned(),
            echo_id,
            link_preview,
        });
    }
}

/// Whether a JID addresses a broadcast list: any `@broadcast`
/// address except the status broadcast, which is not a list.
/// Creating and viewing broadcast lists are unsupported on
/// linked devices and the reference libraries refuse sends
/// addressed to them, so this backend refuses them too.
pub(super) fn is_broadcast_list(jid: &str) -> bool {
    jid != super::translate::STATUS_BROADCAST_JID && jid.ends_with("@broadcast")
}

/// The chat a command sends to, when the command is one of the
/// six chat-send kinds: those are the commands the dispatch loop
/// routes onto per-chat send queues. Everything else returns
/// `None` and keeps the serial dispatch path.
pub(super) fn chat_send_target(cmd: &BackendCommand) -> Option<&str> {
    match cmd {
        BackendCommand::SendText { chat_jid, .. }
        | BackendCommand::SendMedia { chat_jid, .. }
        | BackendCommand::SendLocation { chat_jid, .. }
        | BackendCommand::SendContact { chat_jid, .. }
        | BackendCommand::SendComment { chat_jid, .. }
        | BackendCommand::SendInteractiveResponse { chat_jid, .. } => Some(chat_jid),
        _ => None,
    }
}

/// One FIFO queue of pending sends per chat, plus the set of
/// chats that currently own a drain task. The discipline that
/// makes the split safe: a chat's drain flag is released only
/// when a pop finds the queue empty, never when the last item
/// is popped, so while a drain is executing a send, a fresh
/// enqueue for the same chat appends instead of spawning a
/// second drain (two drains on one chat would reorder its
/// sends). Enqueues for a chat with no drain report `true` so
/// the caller spawns one.
pub(super) struct ChatSendQueues {
    queues: std::collections::HashMap<String, VecDeque<BackendCommand>>,
    draining: std::collections::HashSet<String>,
    /// Set once when the owning session's dispatch loop ends.
    /// A closed queue never executes another send: drains check
    /// it before every execution (see the drain loop) because a
    /// detached drain task can outlive the dispatch loop, and
    /// executing a dead session's sends into whatever the
    /// client now belongs to would be worse than failing them.
    /// Closing also hands every still-queued send back to the
    /// caller so each one is failed explicitly instead of
    /// being dropped silently (a dropped send's echo would
    /// otherwise restore as Sending after a restart, with
    /// nothing ever reconciling it).
    closed: bool,
}

/// The chat and caller-minted send ID of one queued send, for
/// naming its failure event when the send itself cannot report
/// one (it panicked, or the session ended before it ran). Every
/// send kind carries both fields; anything else yields `None`.
pub(super) fn queued_send_identity(cmd: &BackendCommand) -> Option<(String, Option<String>)> {
    match cmd {
        BackendCommand::SendText { chat_jid, send_id, .. }
        | BackendCommand::SendMedia { chat_jid, send_id, .. }
        | BackendCommand::SendLocation { chat_jid, send_id, .. }
        | BackendCommand::SendContact { chat_jid, send_id, .. }
        | BackendCommand::SendComment { chat_jid, send_id, .. }
        | BackendCommand::SendInteractiveResponse { chat_jid, send_id, .. } => {
            Some((chat_jid.clone(), send_id.clone()))
        }
        _ => None,
    }
}

/// The failure event for a media send whose file is empty:
/// the send's own arguments refused it before anything was
/// transmitted, so it is a `Rejected` failure at no named
/// stage, and it names the send's own ID like every other
/// send failure in this module. The generic `Error` event
/// must not stand in for it: that path also fails unrelated
/// pending echoes, so the app could not attribute this
/// failure to the one message that actually failed.
pub(super) fn empty_media_failure(chat_jid: &str, message_id: &str) -> BackendEvent {
    BackendEvent::MessageSendFailed {
        chat_jid: chat_jid.to_owned(),
        message_id: message_id.to_owned(),
        failure: crate::SendFailure {
            kind: crate::SendFailureKind::Rejected,
            stage: crate::SendFailureStage::Other,
        },
    }
}

/// Fails sends that will never execute, one
/// `MessageSendFailed` each, so their echoes settle as failed
/// instead of restoring as Sending forever. The kind is
/// Offline: the session that owned the send is gone, which is
/// the honest reason it did not go out, and the stage stays
/// Other because no step of the send ever ran. A failure event
/// is emitted only when the queued send carries a send ID: a
/// fabricated ID would be rebound by the app to an unrelated
/// pending echo, orphaning that echo's real protocol ID, so an
/// id-less send is logged and skipped instead of failed by a
/// name it never carried.
pub(super) fn fail_queued_sends(events: &EventSink, cmds: Vec<BackendCommand>) {
    for cmd in &cmds {
        if let Some((chat_jid, send_id)) = queued_send_identity(cmd) {
            match send_id {
                Some(message_id) => {
                    events.emit(BackendEvent::MessageSendFailed {
                        chat_jid,
                        message_id,
                        failure: crate::SendFailure {
                            kind: crate::SendFailureKind::Offline,
                            stage: crate::SendFailureStage::Other,
                        },
                    });
                }
                None => {
                    tracing::warn!(
                        "an id-less queued send to {chat_jid} cannot be failed by name; \
                         skipping its failure event"
                    );
                }
            }
        }
    }
}

/// Fails every send stranded at session end: the ones still
/// in the per-chat queues (closed and taken here) and the
/// ones parked in the dispatch `pending` buffer, which never
/// reached the queues at all. Non-send commands in the
/// buffer carry no echo and are skipped by the same rule as
/// id-less sends (see `fail_queued_sends`).
pub(super) fn fail_stranded_sends(
    events: &EventSink,
    queues: &std::sync::Mutex<ChatSendQueues>,
    pending: &mut VecDeque<BackendCommand>,
) {
    let mut stranded =
        queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).close_and_take_all();
    stranded.extend(pending.drain(..));
    fail_queued_sends(events, stranded);
}

/// Executes one queued send with panic isolation: the send
/// runs on its own task, so a panic inside it is observed as a
/// join error here instead of killing the chat's drain task.
/// Without this, one panicking send would leave the chat's
/// draining flag set forever and every later send to that chat
/// would enqueue and never run or fail. The panicked send is
/// failed with kind Other (nothing about it can be claimed
/// honestly, not even which step it reached), and the drain
/// loop continues with the next queued send.
/// Runs one send future on its own task and reports the join
/// outcome, so a panic inside the future is an observed error
/// for the caller instead of a silently dead task. Split out
/// from the drain's guard so the isolation itself is testable
/// without a live client.
pub(super) async fn run_send_isolated(
    fut: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), tokio::task::JoinError> {
    tokio::spawn(fut).await
}

/// Sends one prepared non-media message inside the
/// session's send budget (see `SEND_MESSAGE_TIMEOUT`):
/// the library call resolving is the only settlement a
/// queued send gets, so an unbounded await on a silent
/// socket would wedge the chat's queue behind it. A
/// budget expiry is a timeout failure at no named stage,
/// the media arm's rule: which step was running is not
/// knowable here. A typed library error classifies
/// through `send_failure` as before.
async fn send_bounded(
    client: &whatsapp_rust::Client,
    jid: Jid,
    message: wa::Message,
    send_id: &str,
    is_group: bool,
) -> Result<SendResult, crate::SendFailure> {
    match tokio::time::timeout(
        super::session::SEND_MESSAGE_TIMEOUT,
        send_with_id(client, jid, message, Some(send_id)),
    )
    .await
    {
        Ok(Ok(sent)) => Ok(sent),
        Ok(Err(e)) => Err(send_failure(&e, is_group)),
        Err(_) => {
            tracing::warn!(
                "a chat send was abandoned after {} seconds at the backend budget",
                super::session::SEND_MESSAGE_TIMEOUT.as_secs()
            );
            Err(crate::SendFailure {
                kind: crate::SendFailureKind::Timeout,
                stage: crate::SendFailureStage::Other,
            })
        }
    }
}

pub(super) async fn execute_chat_send_guarded(
    client: &Arc<whatsapp_rust::Client>,
    events: &EventSink,
    link_previews_enabled: bool,
    bot_personas: super::bots::BotPersonas,
    proto_cache: ProtoCache,
    own_sends: OwnSends,
    cmd: BackendCommand,
) {
    let identity = queued_send_identity(&cmd);
    let client = client.clone();
    let events_owned = events.clone();
    let join = run_send_isolated(async move {
        execute_chat_send(
            &client,
            &events_owned,
            link_previews_enabled,
            &bot_personas,
            &proto_cache,
            &own_sends,
            cmd,
        )
        .await;
    })
    .await;
    if let Err(join_error) = join {
        tracing::error!("a chat send task failed to complete: {join_error}");
        if join_error.is_panic() {
            if let Some((chat_jid, send_id)) = identity {
                match send_id {
                    Some(message_id) => {
                        events.emit(BackendEvent::MessageSendFailed {
                            chat_jid,
                            message_id,
                            failure: crate::SendFailure {
                                kind: crate::SendFailureKind::Other,
                                stage: crate::SendFailureStage::Other,
                            },
                        });
                    }
                    None => {
                        // The executing send minted its own ID
                        // internally and nobody recorded it, so
                        // no honest failure event can be named
                        // for this send; a fabricated ID would be
                        // rebound to an unrelated pending echo.
                        tracing::warn!(
                            "a panicked id-less send to {chat_jid} cannot be failed by name; \
                             skipping its failure event"
                        );
                    }
                }
            }
        }
    }
}

/// Executes one chat send from a chat's send queue: the six
/// send kinds, with the same behavior (same cache warm,
/// same link preview, same 600-second media budget, same
/// outcome events),
/// except that each send now goes out under a known protocol
/// ID: the caller-minted `send_id` when the command carried
/// one, otherwise an ID minted here in the same format, so the
/// failure event can always name the exact ID the send carried
/// (a library-minted ID would be unknowable on the error path).
pub(super) async fn execute_chat_send(
    client: &Arc<whatsapp_rust::Client>,
    events: &EventSink,
    link_previews_enabled: bool,
    bot_personas: &super::bots::BotPersonas,
    proto_cache: &ProtoCache,
    own_sends: &OwnSends,
    cmd: BackendCommand,
) {
    match cmd {
        BackendCommand::SendText { chat_jid, send_id, body, mentions, quoted, ephemeral_secs } => {
            let send_id = send_id.unwrap_or_else(crate::mint_message_id);
            own_sends.register(&chat_jid, &send_id);
            // A send to the classic Meta AI chat goes out to
            // the offered bot chat instead (see
            // `bots::bot_retarget`): the legacy address is not
            // answered, and the persona stamp below keys on the
            // target, so the retargeted send carries the
            // persona like any bot send. The outcome events
            // keep naming the chat the composer addressed,
            // which is where the send's echo waits. A quote
            // names a message in the addressed chat; it does
            // not resolve in the retargeted one, so a
            // retargeted send goes out without it.
            // A classic Meta AI send with no recorded offer
            // refreshes the directory first: the connect-time
            // fetch can fail transiently or still be in flight,
            // and sending to the classic address anyway is
            // server-acked and never delivered (single check,
            // no reply, forever). If the directory still
            // offers nothing, the send fails honestly instead
            // of pretending it went out.
            let retarget = match super::bots::bot_send_route(bot_personas, &chat_jid) {
                super::bots::BotSendRoute::Direct => None,
                super::bots::BotSendRoute::Retarget(target) => Some(target),
                super::bots::BotSendRoute::NeedsOffer => {
                    match super::bots::refresh_meta_ai_offer(client, bot_personas).await {
                        Some(target) => Some(target),
                        None => {
                            tracing::warn!(
                                "Meta AI send refused: bot directory offers no assistant"
                            );
                            events.emit(BackendEvent::MessageSendFailed {
                                chat_jid: chat_jid.clone(),
                                message_id: send_id.clone(),
                                failure: crate::SendFailure {
                                    kind: crate::SendFailureKind::Rejected,
                                    stage: crate::SendFailureStage::Other,
                                },
                            });
                            return;
                        }
                    }
                }
            };
            let target_jid = retarget.as_deref().unwrap_or(&chat_jid);
            match target_jid.parse::<Jid>() {
                Ok(jid) => {
                    // Race the send's preparatory queries ahead
                    // in the background (see spawn_cache_warm):
                    // the drain itself never waits on them.
                    spawn_cache_warm(client, &jid);
                    let is_group = chat_jid.ends_with("@g.us");
                    let quoted = if retarget.is_some() { None } else { quoted };
                    let mut message =
                        outgoing_text_message(&body, quoted.as_ref(), &jid, &mentions);
                    stamp_ephemeral(&mut message, ephemeral_secs);
                    // The preview fetch is best-effort by
                    // construction: it returns the message
                    // unchanged on any failure, so a preview can
                    // never FAIL this send. It can delay it,
                    // though, because the preview runs inside
                    // this chat's ordered queue: the delay is
                    // bounded by the preview's total time budget
                    // (see `PREVIEW_TOTAL_BUDGET` in the send
                    // module), and other chats are unaffected
                    // because each chat has its own queue.
                    let (mut message, sent_preview) =
                        with_link_preview(message, &body, link_previews_enabled).await;
                    // A send to a bot the directory offered
                    // carries the bot's persona (see
                    // `stamp_bot_persona`): without it the
                    // server has no persona to answer as and
                    // the reply's secret is never minted.
                    if let Some(persona_id) = super::bots::persona_for(bot_personas, target_jid) {
                        stamp_bot_persona(&mut message, &persona_id);
                    }
                    match send_bounded(client, jid, message, &send_id, is_group).await {
                        Ok(sent) => {
                            // An own send joins the session
                            // proto cache under the chat the
                            // composer addressed, so it can be
                            // forwarded like a received message.
                            cache_proto(
                                proto_cache,
                                &chat_jid,
                                sent.message_id.as_ref(),
                                sent.message.clone(),
                            );
                            emit_send_settlement(
                                events,
                                own_sends,
                                &chat_jid,
                                sent.message_id.as_ref(),
                                &send_id,
                                None,
                                sent_preview,
                            );
                        }
                        Err(e) => events.emit(BackendEvent::MessageSendFailed {
                            chat_jid: chat_jid.clone(),
                            message_id: send_id.clone(),
                            failure: e,
                        }),
                    }
                }
                Err(e) => {
                    tracing::warn!("invalid chat address for the send: {e}");
                    events.emit(BackendEvent::MessageSendFailed {
                        chat_jid: chat_jid.clone(),
                        message_id: send_id.clone(),
                        failure: crate::SendFailure {
                            kind: crate::SendFailureKind::Rejected,
                            stage: crate::SendFailureStage::Other,
                        },
                    });
                }
            }
        }
        BackendCommand::SendMedia {
            chat_jid,
            send_id,
            kind,
            data,
            mime,
            caption,
            file_name,
            gif_playback,
            seconds,
            view_once,
            ephemeral_secs,
        } => {
            let send_id = send_id.unwrap_or_else(crate::mint_message_id);
            own_sends.register(&chat_jid, &send_id);
            if data.is_empty() {
                events.emit(empty_media_failure(&chat_jid, &send_id));
            } else {
                match chat_jid.parse::<Jid>() {
                    Ok(jid) => {
                        spawn_cache_warm(client, &jid);
                        let outgoing = OutgoingMedia {
                            kind,
                            send_id: Some(&send_id),
                            data,
                            mime: &mime,
                            caption: &caption,
                            file_name: file_name.as_deref(),
                            gif_playback,
                            seconds,
                            view_once,
                            ephemeral_secs,
                        };
                        // The upload's HTTP layer has no total
                        // timeout (see SEND_MEDIA_TIMEOUT), so
                        // the budget is enforced here.
                        match tokio::time::timeout(
                            SEND_MEDIA_TIMEOUT,
                            send_media(client, &jid, outgoing),
                        )
                        .await
                        {
                            Ok(Ok(sent)) => {
                                cache_proto(
                                    proto_cache,
                                    &chat_jid,
                                    sent.message_id.as_ref(),
                                    sent.message.clone(),
                                );
                                emit_send_settlement(
                                    events,
                                    own_sends,
                                    &chat_jid,
                                    sent.message_id.as_ref(),
                                    &send_id,
                                    None,
                                    None,
                                );
                            }
                            Ok(Err(failure)) => {
                                events.emit(BackendEvent::MessageSendFailed {
                                    chat_jid: chat_jid.clone(),
                                    message_id: send_id.clone(),
                                    failure,
                                });
                            }
                            Err(_) => {
                                // The budget expired mid upload or
                                // send; which step was running is
                                // not knowable here, so the stage
                                // stays Other instead of a guess.
                                tracing::warn!(
                                    "media send to {chat_jid} abandoned after \
                                     {} seconds at the backend budget",
                                    SEND_MEDIA_TIMEOUT.as_secs()
                                );
                                events.emit(BackendEvent::MessageSendFailed {
                                    chat_jid: chat_jid.clone(),
                                    message_id: send_id.clone(),
                                    failure: crate::SendFailure {
                                        kind: crate::SendFailureKind::Timeout,
                                        stage: crate::SendFailureStage::Other,
                                    },
                                });
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!("invalid chat address for the send: {e}");
                        events.emit(BackendEvent::MessageSendFailed {
                            chat_jid: chat_jid.clone(),
                            message_id: send_id.clone(),
                            failure: crate::SendFailure {
                                kind: crate::SendFailureKind::Rejected,
                                stage: crate::SendFailureStage::Other,
                            },
                        });
                    }
                }
            }
        }
        BackendCommand::SendLocation {
            chat_jid,
            send_id,
            name,
            latitude,
            longitude,
            ephemeral_secs,
        } => {
            let send_id = send_id.unwrap_or_else(crate::mint_message_id);
            own_sends.register(&chat_jid, &send_id);
            match chat_jid.parse::<Jid>() {
                Ok(jid) => {
                    spawn_cache_warm(client, &jid);
                    let is_group = chat_jid.ends_with("@g.us");
                    let mut message = outgoing_location_message(&name, latitude, longitude);
                    stamp_ephemeral(&mut message, ephemeral_secs);
                    match send_bounded(client, jid, message, &send_id, is_group).await {
                        Ok(sent) => {
                            cache_proto(
                                proto_cache,
                                &chat_jid,
                                sent.message_id.as_ref(),
                                sent.message.clone(),
                            );
                            emit_send_settlement(
                                events,
                                own_sends,
                                &chat_jid,
                                sent.message_id.as_ref(),
                                &send_id,
                                None,
                                None,
                            );
                        }
                        Err(e) => events.emit(BackendEvent::MessageSendFailed {
                            chat_jid: chat_jid.clone(),
                            message_id: send_id.clone(),
                            failure: e,
                        }),
                    }
                }
                Err(e) => {
                    tracing::warn!("invalid chat address for the send: {e}");
                    events.emit(BackendEvent::MessageSendFailed {
                        chat_jid: chat_jid.clone(),
                        message_id: send_id.clone(),
                        failure: crate::SendFailure {
                            kind: crate::SendFailureKind::Rejected,
                            stage: crate::SendFailureStage::Other,
                        },
                    });
                }
            }
        }
        BackendCommand::SendContact { chat_jid, send_id, name, phone, ephemeral_secs } => {
            let send_id = send_id.unwrap_or_else(crate::mint_message_id);
            own_sends.register(&chat_jid, &send_id);
            match chat_jid.parse::<Jid>() {
                Ok(jid) => {
                    spawn_cache_warm(client, &jid);
                    let is_group = chat_jid.ends_with("@g.us");
                    let mut message = outgoing_contact_message(&name, &phone);
                    stamp_ephemeral(&mut message, ephemeral_secs);
                    match send_bounded(client, jid, message, &send_id, is_group).await {
                        Ok(sent) => {
                            cache_proto(
                                proto_cache,
                                &chat_jid,
                                sent.message_id.as_ref(),
                                sent.message.clone(),
                            );
                            emit_send_settlement(
                                events,
                                own_sends,
                                &chat_jid,
                                sent.message_id.as_ref(),
                                &send_id,
                                None,
                                None,
                            );
                        }
                        Err(e) => events.emit(BackendEvent::MessageSendFailed {
                            chat_jid: chat_jid.clone(),
                            message_id: send_id.clone(),
                            failure: e,
                        }),
                    }
                }
                Err(e) => {
                    tracing::warn!("invalid chat address for the send: {e}");
                    events.emit(BackendEvent::MessageSendFailed {
                        chat_jid: chat_jid.clone(),
                        message_id: send_id.clone(),
                        failure: crate::SendFailure {
                            kind: crate::SendFailureKind::Rejected,
                            stage: crate::SendFailureStage::Other,
                        },
                    });
                }
            }
        }
        BackendCommand::SendInteractiveResponse {
            chat_jid,
            send_id,
            message_id,
            sender_jid,
            from_me: _,
            is_list,
            flavor,
            choice_index,
            choice_id,
            choice_text,
        } => {
            let send_id = send_id.unwrap_or_else(crate::mint_message_id);
            own_sends.register(&chat_jid, &send_id);
            match chat_jid.parse::<Jid>() {
                Ok(jid) => {
                    spawn_cache_warm(client, &jid);
                    let is_group = chat_jid.ends_with("@g.us");
                    let message = super::send::outgoing_interactive_response(
                        &jid,
                        &message_id,
                        sender_jid.as_deref(),
                        is_list,
                        flavor,
                        choice_index,
                        &choice_id,
                        &choice_text,
                    );
                    match send_bounded(client, jid, message, &send_id, is_group).await {
                        Ok(sent) => {
                            cache_proto(
                                proto_cache,
                                &chat_jid,
                                sent.message_id.as_ref(),
                                sent.message.clone(),
                            );
                            emit_send_settlement(
                                events,
                                own_sends,
                                &chat_jid,
                                sent.message_id.as_ref(),
                                &send_id,
                                None,
                                None,
                            );
                        }
                        Err(e) => events.emit(BackendEvent::MessageSendFailed {
                            chat_jid: chat_jid.clone(),
                            message_id: send_id.clone(),
                            failure: e,
                        }),
                    }
                }
                Err(e) => {
                    tracing::warn!("invalid chat address for the send: {e}");
                    events.emit(BackendEvent::MessageSendFailed {
                        chat_jid: chat_jid.clone(),
                        message_id: send_id.clone(),
                        failure: crate::SendFailure {
                            kind: crate::SendFailureKind::Rejected,
                            stage: crate::SendFailureStage::Other,
                        },
                    });
                }
            }
        }
        BackendCommand::SendComment {
            chat_jid,
            send_id,
            parent_id,
            parent_sender_jid,
            parent_from_me,
            body,
        } => {
            let send = super::comments::CommentSend {
                chat_jid,
                send_id,
                parent_id,
                parent_sender_jid,
                parent_from_me,
                body,
            };
            super::comments::execute_send_comment(
                client, events, proto_cache, own_sends, send,
            )
            .await;
        }
        // The dispatch loop routes only the six send kinds here;
        // anything else is a routing bug, and dropping it loudly
        // in the log beats silently losing a command.
        other => {
            tracing::warn!("a non-send command reached the chat send queue: {other:?}");
        }
    }
}

use super::session::SEND_MEDIA_TIMEOUT;

impl ChatSendQueues {
    pub(super) fn new() -> Self {
        Self {
            queues: std::collections::HashMap::new(),
            draining: std::collections::HashSet::new(),
            closed: false,
        }
    }

    /// Whether the owning session has ended and no queued send
    /// may execute any more.
    pub(super) fn is_closed(&self) -> bool {
        self.closed
    }

    /// Closes the queues and takes every still-queued send, in
    /// per-chat enqueue order (chats in no particular order
    /// relative to each other). The caller fails each taken
    /// send; after this call every drain finds its chat's queue
    /// gone and exits.
    pub(super) fn close_and_take_all(&mut self) -> Vec<BackendCommand> {
        self.closed = true;
        self.draining.clear();
        self.queues.drain().flat_map(|(_, queue)| queue).collect()
    }

    /// Takes one chat's still-queued sends and releases its
    /// drain slot, for a drain that observed the closed flag
    /// and must fail what remains instead of executing it.
    /// Whoever takes the sends owns failing them, so a send is
    /// failed exactly once: either the session-end path takes
    /// it via [`Self::close_and_take_all`], or a drain takes it
    /// here, never both, because both removals happen under
    /// the same lock.
    pub(super) fn take_chat(&mut self, chat: &str) -> Vec<BackendCommand> {
        self.draining.remove(chat);
        self.queues.remove(chat).map(|q| q.into_iter().collect()).unwrap_or_default()
    }

    /// Appends one send to its chat's queue. Returns `true`
    /// when the chat had no live drain and the caller must
    /// spawn one.
    pub(super) fn enqueue(&mut self, chat: String, cmd: BackendCommand) -> bool {
        self.queues.entry(chat.clone()).or_default().push_back(cmd);
        self.draining.insert(chat)
    }

    /// Pops the next send for a chat, in enqueue order. A pop
    /// that finds the queue empty releases the chat's drain
    /// slot and queue, so the next enqueue starts a fresh drain.
    pub(super) fn pop_next(&mut self, chat: &str) -> Option<BackendCommand> {
        let next = self.queues.get_mut(chat).and_then(VecDeque::pop_front);
        if next.is_none() {
            self.queues.remove(chat);
            self.draining.remove(chat);
        }
        next
    }
}

use super::send::{
    outgoing_contact_message, outgoing_location_message, outgoing_text_message, send_media,
    send_with_id, spawn_cache_warm, stamp_bot_persona, stamp_ephemeral, with_link_preview,
    OutgoingMedia,
};

#[cfg(test)]
mod tests {
    use super::{server_nack_failure, OwnSends};
    use crate::BackendEvent;
    use whatsapp_rust::wacore::types::events::{Event, ServerAck};

    fn ack(id: &str, class: Option<&str>, error: Option<&str>) -> Event {
        Event::ServerAck(
            ServerAck::builder()
                .id(id.to_owned())
                .maybe_class(class.map(ToOwned::to_owned))
                .maybe_error(error.map(ToOwned::to_owned))
                .build(),
        )
    }

    /// The ordinary nack order: the send settles as sent,
    /// then the server refuses the stanza. The failure
    /// names the registered chat and message exactly
    /// once; a second ack for the same ID settles nothing.
    #[test]
    fn a_nack_after_settlement_fails_the_send_once() {
        let own = OwnSends::new();
        own.register("628111@s.whatsapp.net", "m1");
        assert!(!own.settle_sent("m1"));
        let failure = server_nack_failure(&ack("m1", Some("message"), Some("479")), &own)
            .expect("the nack fails the settled send");
        assert!(matches!(
            failure,
            BackendEvent::MessageSendFailed { ref chat_jid, ref message_id, .. }
                if chat_jid == "628111@s.whatsapp.net" && message_id == "m1"
        ));
        assert!(server_nack_failure(&ack("m1", Some("message"), Some("479")), &own).is_none());
    }

    /// The racing nack order: the refusal lands before the
    /// send arm settles. The event funnel emits nothing
    /// yet, and settlement claims the failure instead of
    /// reporting sent, so the app still hears exactly one
    /// failure and never a resurrection.
    #[test]
    fn a_nack_before_settlement_is_claimed_by_the_send_arm() {
        let own = OwnSends::new();
        own.register("628111@s.whatsapp.net", "m1");
        assert!(server_nack_failure(&ack("m1", None, Some("463")), &own).is_none());
        assert!(own.settle_sent("m1"), "settlement reports the standing nack");
        assert!(server_nack_failure(&ack("m1", Some("message"), Some("463")), &own).is_none());
    }

    /// Acks that are not this session's refused chat sends
    /// settle nothing: a plain acknowledgement, another
    /// stanza class, and an ID the registry never held
    /// (a reaction's, or a received message's).
    #[test]
    fn other_acks_settle_nothing() {
        let own = OwnSends::new();
        own.register("628111@s.whatsapp.net", "m1");
        assert!(!own.settle_sent("m1"));
        assert!(server_nack_failure(&ack("m1", Some("message"), None), &own).is_none());
        assert!(server_nack_failure(&ack("m1", Some("receipt"), Some("479")), &own).is_none());
        assert!(server_nack_failure(&ack("other", Some("message"), Some("479")), &own).is_none());
        // The registered send is untouched by all three:
        // its own nack still fails it.
        assert!(server_nack_failure(&ack("m1", Some("message"), Some("479")), &own).is_some());
    }

    /// A retry reuses the failed send's protocol ID: the
    /// fresh registration replaces the failed entry, so
    /// the retry settles as sent and only its own nack
    /// can fail it.
    #[test]
    fn a_retry_reregisters_the_same_id_fresh() {
        let own = OwnSends::new();
        own.register("628111@s.whatsapp.net", "m1");
        assert!(!own.settle_sent("m1"));
        assert!(server_nack_failure(&ack("m1", Some("message"), Some("479")), &own).is_some());
        own.register("628111@s.whatsapp.net", "m1");
        assert!(!own.settle_sent("m1"), "the retry is not born nacked");
        assert!(server_nack_failure(&ack("m1", Some("message"), Some("479")), &own).is_some());
    }
}
