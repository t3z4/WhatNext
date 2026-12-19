use super::translate_event;
use crate::{BackendEvent, EventSink};
use whatsapp_rust::wacore::types::events::{Event, IdentityChange};
use whatsapp_rust::wacore_binary::Jid;

fn sink_pair() -> (EventSink, std::sync::mpsc::Receiver<BackendEvent>) {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    (EventSink { tx, wake: std::sync::Arc::new(|| {}) }, rx)
}

fn jid(text: &str) -> Jid {
    text.parse().expect("valid jid")
}

/// A contact identity rotation crosses the boundary as a
/// security code change naming the chat, preferring the
/// LID address the roster keys by when the library
/// reports one beside the phone-number form.
#[test]
fn identity_change_crosses_as_security_code_changed() {
    let (sink, rx) = sink_pair();
    let event = Event::IdentityChange(
        IdentityChange::builder()
            .user(jid("6281234567890@s.whatsapp.net"))
            .lid_user(jid("123456789012345@lid"))
            .implicit(false)
            .build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    assert!(matches!(
        rx.try_recv(),
        Ok(BackendEvent::SecurityCodeChanged { ref chat_jid })
            if chat_jid == "123456789012345@lid"
    ));

    let (sink, rx) = sink_pair();
    let event = Event::IdentityChange(
        IdentityChange::builder()
            .user(jid("6281234567890@s.whatsapp.net"))
            .implicit(true)
            .build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    assert!(matches!(
        rx.try_recv(),
        Ok(BackendEvent::SecurityCodeChanged { ref chat_jid })
            if chat_jid == "6281234567890@s.whatsapp.net"
    ));
}

/// Our own identity rotation is not a contact change:
/// it crosses as nothing, in either address form.
#[test]
fn own_identity_change_stays_silent() {
    let (sink, rx) = sink_pair();
    let event = Event::IdentityChange(
        IdentityChange::builder()
            .user(jid("6281234567890@s.whatsapp.net"))
            .lid_user(jid("123456789012345@lid"))
            .implicit(false)
            .build(),
    );
    let own = vec!["6281234567890@s.whatsapp.net".to_owned()];
    translate_event(&event, &sink, &own, &mut super::IdentityBook::default());
    assert!(rx.try_recv().is_err());
}
