use super::translate_event;
use crate::{BackendEvent, EventSink};
use whatsapp_rust::wacore::types::events::{
    ClientOutdated, ConnectFailure, ConnectFailureReason, Event, PairError, StreamError,
    StreamReplaced,
};
use whatsapp_rust::wacore_binary::Jid;

fn sink() -> (EventSink, std::sync::mpsc::Receiver<BackendEvent>) {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    (EventSink { tx, wake: std::sync::Arc::new(|| {}) }, rx)
}

fn lost_reason(event: &Event) -> String {
    let (sink, rx) = sink();
    translate_event(event, &sink, &[], &mut super::IdentityBook::default());
    match rx.try_recv() {
        Ok(BackendEvent::ConnectionLost { reason }) => reason,
        other => panic!("expected ConnectionLost, got {other:?}"),
    }
}

/// A connect failure the library does not split into its own
/// event must still reach the app: its disconnect is expected,
/// so no `Disconnected` follows to speak for it, and a silent
/// drop left the app painting a dead session as online. The
/// wording states the reconnect truth for the reason.
#[test]
fn connect_failure_surfaces_with_its_reconnect_truth() {
    let transient = Event::ConnectFailure(
        ConnectFailure::builder().reason(ConnectFailureReason::ServiceUnavailable).build(),
    );
    assert!(lost_reason(&transient).contains("will reconnect"));

    let terminal = Event::ConnectFailure(
        ConnectFailure::builder().reason(ConnectFailureReason::Generic).build(),
    );
    assert!(lost_reason(&terminal).contains("will not reconnect"));

    let unknown = Event::ConnectFailure(
        ConnectFailure::builder().reason(ConnectFailureReason::Unknown(600)).build(),
    );
    assert!(lost_reason(&unknown).contains("will not reconnect"));
}

/// A replaced session is terminal and not a log-out: it
/// surfaces as a lost connection naming the replacement, so
/// the roster stands and the user knows a restart takes the
/// session back.
#[test]
fn stream_replaced_surfaces_as_a_lost_connection() {
    let event = Event::StreamReplaced(StreamReplaced::builder().build());
    let reason = lost_reason(&event);
    assert!(reason.contains("replaced"), "{reason}");
    assert!(reason.contains("will not reconnect"), "{reason}");
}

/// A rate-limit stream error names the throttle and the
/// reconnect; an unclassified one names its code when it
/// carries one.
#[test]
fn stream_error_surfaces_with_its_code() {
    let throttled =
        Event::StreamError(StreamError::builder().code("429".to_owned()).build());
    assert!(lost_reason(&throttled).contains("rate limiting"));

    let coded = Event::StreamError(StreamError::builder().code("500".to_owned()).build());
    assert!(lost_reason(&coded).contains("(500)"));

    let codeless = Event::StreamError(StreamError::builder().code(String::new()).build());
    assert!(lost_reason(&codeless).contains("stream error"));
}

/// The outdated-client rejection must reach the app as an
/// update instruction, not vanish behind a pairing code or a
/// roster that can never come online.
#[test]
fn client_outdated_surfaces_as_an_update_instruction() {
    let event = Event::ClientOutdated(ClientOutdated::builder().build());
    assert!(lost_reason(&event).contains("Update WhatNext"));
}

/// A pairing verification failure surfaces as a visible
/// error the connect surface settles the attempt with; the
/// raw library error never reaches the banner.
#[test]
fn pair_error_surfaces_without_the_raw_error() {
    let (sink, rx) = sink();
    let jid: Jid = "6281234567890@s.whatsapp.net".parse().expect("valid jid");
    let event = Event::PairError(
        PairError::builder()
            .id(jid.clone())
            .lid(jid)
            .business_name(String::new())
            .platform(String::new())
            .error("crypto detail that must not surface".to_owned())
            .build(),
    );
    translate_event(&event, &sink, &[], &mut super::IdentityBook::default());
    match rx.try_recv() {
        Ok(BackendEvent::Error { message }) => {
            assert!(message.contains("Pairing failed"), "{message}");
            assert!(!message.contains("crypto detail"), "{message}");
        }
        other => panic!("expected Error, got {other:?}"),
    }
}
