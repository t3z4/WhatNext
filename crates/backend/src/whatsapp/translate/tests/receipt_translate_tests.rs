use super::translate_event;
use crate::{BackendEvent, EventSink, ReceiptKind};
use whatsapp_rust::wacore::types::events::{Event, Receipt};
use whatsapp_rust::wacore::types::message::MessageSource;
use whatsapp_rust::wacore::types::presence::ReceiptType;
use whatsapp_rust::wacore_binary::Jid;

fn sink() -> (EventSink, std::sync::mpsc::Receiver<BackendEvent>) {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    (EventSink { tx, wake: std::sync::Arc::new(|| {}) }, rx)
}

fn receipt(kind: ReceiptType, from_me: bool) -> Event {
    let chat: Jid = "6281234567890@s.whatsapp.net".parse().expect("valid jid");
    let own: Jid = "10000000000@s.whatsapp.net".parse().expect("valid jid");
    let at = whatsapp_rust::Timestamp::from_secs(1_700_000_000).expect("valid timestamp");
    Event::Receipt(
        Receipt::builder()
            .source(MessageSource {
                chat: chat.clone(),
                sender: if from_me { own } else { chat },
                is_from_me: from_me,
                ..Default::default()
            })
            .message_ids(vec!["m1".into()])
            .timestamp(at)
            .r#type(kind)
            .offline(false)
            .build(),
    )
}

/// The library classifies a read the account holder made
/// on another device as ReadSelf; the boundary must keep
/// that kind distinct, because it is the only signal an
/// ordinary cross-device read sends, and the app adopts
/// the named messages' unread state from it alone.
#[test]
fn read_self_receipt_keeps_its_kind_across_the_boundary() {
    let (sink, rx) = sink();
    translate_event(
        &receipt(ReceiptType::ReadSelf, true),
        &sink,
        &[],
        &mut super::IdentityBook::default(),
    );
    assert!(matches!(rx.try_recv(), Ok(BackendEvent::Receipt { kind: ReceiptKind::ReadSelf, .. })));
}

/// A partner's read receipt stays a plain Read: the two
/// directions must never merge, or a partner reading my
/// messages would clear my unread badges.
#[test]
fn partner_read_receipt_stays_a_plain_read() {
    let (sink, rx) = sink();
    translate_event(
        &receipt(ReceiptType::Read, false),
        &sink,
        &[],
        &mut super::IdentityBook::default(),
    );
    assert!(matches!(rx.try_recv(), Ok(BackendEvent::Receipt { kind: ReceiptKind::Read, .. })));
}

/// The played pair splits the same way as the read pair.
#[test]
fn played_self_receipt_keeps_its_kind_across_the_boundary() {
    let (sink, rx) = sink();
    translate_event(
        &receipt(ReceiptType::PlayedSelf, true),
        &sink,
        &[],
        &mut super::IdentityBook::default(),
    );
    assert!(matches!(
        rx.try_recv(),
        Ok(BackendEvent::Receipt { kind: ReceiptKind::PlayedSelf, .. })
    ));
}

/// An `inactive` receipt is a delivery by a passive device:
/// it folds into the delivered rung instead of dropping, or
/// the message sits at one tick though the device holds it.
#[test]
fn inactive_receipt_folds_into_delivered() {
    let (sink, rx) = sink();
    translate_event(
        &receipt(ReceiptType::Inactive, false),
        &sink,
        &[],
        &mut super::IdentityBook::default(),
    );
    assert!(matches!(
        rx.try_recv(),
        Ok(BackendEvent::Receipt { kind: ReceiptKind::Delivered, .. })
    ));
}

/// A `sender` receipt proves only that a copy of an own send
/// reached another own device: the sent rung, never a
/// delivery the recipient has not made.
#[test]
fn sender_receipt_folds_into_sent() {
    let (sink, rx) = sink();
    translate_event(
        &receipt(ReceiptType::Sender, true),
        &sink,
        &[],
        &mut super::IdentityBook::default(),
    );
    assert!(matches!(
        rx.try_recv(),
        Ok(BackendEvent::Receipt { kind: ReceiptKind::Sent, .. })
    ));
}

/// A `server-error` receipt is the server reporting it could
/// not deliver an accepted message: the named send fails by
/// name instead of sitting at one tick forever.
#[test]
fn server_error_receipt_fails_the_named_send() {
    let (sink, rx) = sink();
    translate_event(
        &receipt(ReceiptType::ServerError, false),
        &sink,
        &[],
        &mut super::IdentityBook::default(),
    );
    assert!(matches!(
        rx.try_recv(),
        Ok(BackendEvent::MessageSendFailed { ref chat_jid, ref message_id, .. })
            if chat_jid == "6281234567890@s.whatsapp.net" && message_id == "m1"
    ));
}

/// Internal sync kinds carry no chat meaning and surface
/// nothing (they are logged in the funnel, not emitted).
#[test]
fn internal_receipt_kinds_surface_nothing() {
    for kind in [
        ReceiptType::Retry,
        ReceiptType::EncRekeyRetry,
        ReceiptType::PeerMsg,
        ReceiptType::HistorySync,
        ReceiptType::Other("future-kind".to_owned()),
    ] {
        let (sink, rx) = sink();
        translate_event(&receipt(kind, false), &sink, &[], &mut super::IdentityBook::default());
        assert!(rx.try_recv().is_err(), "internal kind surfaced an event");
    }
}
