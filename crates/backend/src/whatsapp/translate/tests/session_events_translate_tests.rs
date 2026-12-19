use super::translate_event;
use crate::{AccountRestrictionKind, BackendEvent, EventSink};
use whatsapp_rust::wacore::types::events::{
    BusinessStatusUpdate, BusinessUpdateType, ClientExpirationChanged, ContactNumberChanged,
    DeviceListUpdate, DeviceListUpdateType, Event, ReachoutTimelockUpdate, SelfPushNameUpdated,
    UserAboutUpdate,
};
use whatsapp_rust::wacore_binary::Jid;

fn sink() -> (EventSink, std::sync::mpsc::Receiver<BackendEvent>) {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    (EventSink { tx, wake: std::sync::Arc::new(|| {}) }, rx)
}

fn jid(raw: &str) -> Jid {
    raw.parse().expect("valid jid")
}

fn at() -> whatsapp_rust::Timestamp {
    whatsapp_rust::Timestamp::from_secs(1_700_000_000).expect("valid timestamp")
}

/// A contact's About change is pushed by the server; it
/// must land as the same fact a fetch answer carries, not
/// wait for the next fetch to notice.
#[test]
fn user_about_update_surfaces_as_contact_about() {
    let (sink, rx) = sink();
    let event = Event::UserAboutUpdate(
        UserAboutUpdate::builder()
            .jid(jid("6281234567890@s.whatsapp.net"))
            .status("busy".to_owned())
            .timestamp(at())
            .build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    match rx.try_recv() {
        Ok(BackendEvent::ContactAbout { chat_jid, about }) => {
            assert_eq!(chat_jid, "6281234567890@s.whatsapp.net");
            assert_eq!(about, "busy");
        }
        other => panic!("expected ContactAbout, got {other:?}"),
    }
}

/// A number change teaches the book the new pairing and
/// reports it as a learned mapping, so the session
/// re-heals instead of filing the person under the old
/// number for the rest of the run.
#[test]
fn contact_number_changed_learns_the_new_pairing() {
    let (sink, rx) = sink();
    let event = Event::ContactNumberChanged(
        ContactNumberChanged::builder()
            .old_jid(jid("6281111111111@s.whatsapp.net"))
            .new_jid(jid("6282222222222@s.whatsapp.net"))
            .maybe_old_lid(Some(jid("100000000000001@lid")))
            .maybe_new_lid(Some(jid("100000000000001@lid")))
            .timestamp(at())
            .build(),
    );
    let (_, _, learned) =
        translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    assert!(
        learned.contains(&(
            "100000000000001@lid".to_owned(),
            "6282222222222@s.whatsapp.net".to_owned()
        )),
        "the new pairing is learned: {learned:?}"
    );
    assert!(rx.try_recv().is_err(), "no app event rides a number change");
}

/// A device-list stanza names both JID forms; that
/// pairing is learned the same way.
#[test]
fn device_list_update_learns_the_pairing() {
    let (sink, _rx) = sink();
    let event = Event::DeviceListUpdate(
        DeviceListUpdate::builder()
            .user(jid("6281234567890@s.whatsapp.net"))
            .maybe_lid_user(Some(jid("100000000000002@lid")))
            .update_type(DeviceListUpdateType::Add)
            .devices(Vec::new())
            .build(),
    );
    let (_, _, learned) =
        translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    assert_eq!(
        learned,
        [("100000000000002@lid".to_owned(), "6281234567890@s.whatsapp.net".to_owned())]
    );
}

/// The account's own name change names both own forms, so
/// stored sender labels stop showing the raw identifier.
#[test]
fn self_push_name_names_the_own_forms() {
    let (sink, rx) = sink();
    let event = Event::SelfPushNameUpdated(
        SelfPushNameUpdated::builder()
            .from_server(true)
            .old_name("Old".to_owned())
            .new_name("Rifan".to_owned())
            .build(),
    );
    let own = ["6281234567890@s.whatsapp.net".to_owned(), "100000000000003@lid".to_owned()];
    translate_event(&event, &sink, &own, &mut super::IdentityBook::default());
    let mut named = Vec::new();
    while let Ok(event) = rx.try_recv() {
        match event {
            BackendEvent::SenderNamed { sender_jid, name } => {
                assert_eq!(name, "Rifan");
                named.push(sender_jid);
            }
            other => panic!("expected SenderNamed, got {other:?}"),
        }
    }
    assert_eq!(named, own);
}

/// A business rename invalidates the cached picture and
/// renames the chat authoritatively.
#[test]
fn business_status_update_renames_and_invalidates() {
    let (sink, rx) = sink();
    let event = Event::BusinessStatusUpdate(
        BusinessStatusUpdate::builder()
            .jid(jid("6281234567890@s.whatsapp.net"))
            .update_type(BusinessUpdateType::VerifiedNameChanged)
            .timestamp(at())
            .maybe_verified_name(Some("Toko Baru".to_owned()))
            .product_ids(Vec::<String>::new())
            .collection_ids(Vec::<String>::new())
            .subscriptions(Vec::new())
            .build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    match rx.try_recv() {
        Ok(BackendEvent::AvatarChanged { jid }) => {
            assert_eq!(jid, "6281234567890@s.whatsapp.net");
        }
        other => panic!("expected AvatarChanged, got {other:?}"),
    }
    match rx.try_recv() {
        Ok(BackendEvent::ChatRenamed { chat_jid, title, authoritative }) => {
            assert_eq!(chat_jid, "6281234567890@s.whatsapp.net");
            assert_eq!(title, "Toko Baru");
            assert!(authoritative);
        }
        other => panic!("expected ChatRenamed, got {other:?}"),
    }
}

/// A pushed reachout restriction is the server's own
/// confirmed state: an active timelock surfaces at once,
/// an inactive one asserts nothing.
#[test]
fn reachout_timelock_push_surfaces_only_when_active() {
    let (sink, rx) = sink();
    let mut state = whatsapp_rust::ReachoutTimelock::default();
    state.is_active = Some(true);
    state.time_enforcement_ends = Some("1770000000".to_owned());
    let event = Event::ReachoutTimelockUpdate(
        ReachoutTimelockUpdate::builder().state(state).build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    match rx.try_recv() {
        Ok(BackendEvent::AccountRestricted { restriction }) => {
            assert_eq!(restriction.kind, AccountRestrictionKind::ReachoutTimelock);
            assert_eq!(restriction.ends_at, Some(1_770_000_000));
        }
        other => panic!("expected AccountRestricted, got {other:?}"),
    }

    let (sink, rx) = sink();
    let mut state = whatsapp_rust::ReachoutTimelock::default();
    state.is_active = Some(false);
    let event = Event::ReachoutTimelockUpdate(
        ReachoutTimelockUpdate::builder().state(state).build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    assert!(rx.try_recv().is_err(), "an inactive push asserts no restriction");
}

/// A build retirement deadline warns while updating is
/// still possible; a withdrawn one stays silent.
#[test]
fn client_expiration_warns_until_withdrawn() {
    let (sink, rx) = sink();
    let soon = super::util::unix_now() + 10 * 86_400;
    let event = Event::ClientExpirationChanged(
        ClientExpirationChanged::builder()
            .maybe_expires_at(Some(soon))
            .version((2, 3000, 1))
            .withdrawn(false)
            .build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    match rx.try_recv() {
        Ok(BackendEvent::Error { message }) => {
            assert!(message.contains("Update WhatNext"), "{message}");
        }
        other => panic!("expected Error, got {other:?}"),
    }

    let (sink, rx) = sink();
    let event = Event::ClientExpirationChanged(
        ClientExpirationChanged::builder()
            .maybe_expires_at(None)
            .version((2, 3000, 1))
            .withdrawn(true)
            .build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    assert!(rx.try_recv().is_err(), "a withdrawn deadline is silent");
}
