//! Regression tests for the contact identity fix in the
//! chat store, kept in a dedicated test file so the host
//! file's fence ceiling is untouched (see
//! scripts/module-fences.conf).

use super::{Store, SCHEMA_VERSION};
use backend::LiveChat;
use rusqlite::Connection;

fn titled_chat(jid: &str, title: &str) -> LiveChat {
    LiveChat {
        jid: jid.to_owned(),
        title: title.to_owned(),
        kind: backend::LiveChatKind::Group,
        preview: String::new(),
        preview_sender: None,
        timestamp: 1_700_000_000,
        unread: 0,
        unread_reported: false,
        archived: false,
        locked: false,
        pinned: false,
        ephemeral_secs: 0,
        muted: false,
        mute_until: 0,
        parent_jid: None,
        is_parent: false,
        from_history: false,
    }
}

/// The bogus formatted label (`+0`, minted by formatting a
/// system address as a phone number) is the same unresolved
/// placeholder as the raw and masked forms: a chat stuck
/// with it heals to its real name, the bogus form is refused
/// as a rename input, a bogus upsert never stamps over a
/// resolved name, and a resolved name always lands over
/// the bogus form.
#[test]
fn renames_heal_bogus_phone_labels_too() {
    let store = Store::open_in_memory().unwrap();
    let sys = "0@s.whatsapp.net";
    store.upsert_chat(&titled_chat(sys, "+0")).unwrap();
    assert!(store.rename_chat(sys, "WhatsApp").unwrap(), "a bogus title heals");
    assert!(!store.rename_chat(sys, "+0").unwrap(), "a bogus label is refused as a rename input");
    store.upsert_chat(&titled_chat(sys, "+0")).unwrap();
    let chats = store.chats().unwrap();
    let row = chats.iter().find(|c| c.jid == sys).unwrap();
    assert_eq!(row.title, "WhatsApp", "a bogus upsert never stamps over a name");

    let fresh = Store::open_in_memory().unwrap();
    fresh.upsert_chat(&titled_chat(sys, "+0")).unwrap();
    fresh.upsert_chat(&titled_chat(sys, "WhatsApp")).unwrap();
    let chats = fresh.chats().unwrap();
    let row = chats.iter().find(|c| c.jid == sys).unwrap();
    assert_eq!(row.title, "WhatsApp", "a name always lands over a bogus label");
}

/// A group or channel subject is the literal text its owner
/// typed, so a numeric or masked-looking subject stores and
/// reads back whole through both rename paths, the roster
/// rule. The same shapes for a direct chat name nobody: they
/// stay refused over a resolved title and over a standing
/// placeholder alike, and the placeholder stays healable.
#[test]
fn renames_store_literal_group_and_channel_subjects() {
    let store = Store::open_in_memory().unwrap();
    let title_of = |store: &Store, jid: &str| {
        store.chats().unwrap().into_iter().find(|c| c.jid == jid).unwrap().title
    };

    let group = "120207000000000000@g.us";
    store.upsert_chat(&titled_chat(group, "Weekend Hikers")).unwrap();
    for subject in ["12345", "123456789012", "+0", "+100 \u{2022}\u{2022}\u{2022} 0001"] {
        assert!(
            store.rename_chat_authoritative(group, subject).unwrap(),
            "a literal group subject lands: {subject}"
        );
        assert_eq!(title_of(&store, group), subject);
    }
    assert!(!store.rename_chat_authoritative(group, "").unwrap(), "a blank subject is refused");
    assert_eq!(title_of(&store, group), "+100 \u{2022}\u{2022}\u{2022} 0001");

    // The heal path lands a literal subject over the digit-id
    // placeholder a group rests at before its subject arrives.
    let fresh_group = "120207111111111111@g.us";
    store.upsert_chat(&titled_chat(fresh_group, "120207111111111111")).unwrap();
    assert!(store.rename_chat(fresh_group, "123456789012").unwrap());
    assert_eq!(title_of(&store, fresh_group), "123456789012");

    let channel = "120207222222222222@newsletter";
    let mut channel_chat = titled_chat(channel, "Daily News");
    channel_chat.kind = backend::LiveChatKind::Channel;
    store.upsert_chat(&channel_chat).unwrap();
    for subject in ["12345", "+100 \u{2022}\u{2022}\u{2022} 0001"] {
        assert!(
            store.rename_chat_authoritative(channel, subject).unwrap(),
            "a literal channel subject lands: {subject}"
        );
        assert_eq!(title_of(&store, channel), subject);
    }

    let dm = "10000000001@s.whatsapp.net";
    let mut dm_chat = titled_chat(dm, "+100 \u{2022}\u{2022}\u{2022} 0001");
    dm_chat.kind = backend::LiveChatKind::Dm;
    store.upsert_chat(&dm_chat).unwrap();
    for placeholder in ["99988877766", "+0", "+100 \u{2022}\u{2022}\u{2022} 0001"] {
        assert!(
            !store.rename_chat(dm, placeholder).unwrap(),
            "a direct placeholder is refused: {placeholder}"
        );
        assert!(
            !store.rename_chat_authoritative(dm, placeholder).unwrap(),
            "an authoritative direct placeholder is refused: {placeholder}"
        );
    }
    assert_eq!(
        title_of(&store, dm),
        "+100 \u{2022}\u{2022}\u{2022} 0001",
        "the standing placeholder is untouched"
    );
    assert!(store.rename_chat(dm, "Sarah Miller").unwrap(), "the placeholder stays healable");
    assert!(
        !store.rename_chat_authoritative(dm, "99988877766").unwrap(),
        "a placeholder never downgrades a resolved direct title"
    );
    assert_eq!(title_of(&store, dm), "Sarah Miller");
}

fn labeled_store() -> (Store, String) {
    let store = Store::open_in_memory().unwrap();
    let jid = "123@s.whatsapp.net".to_owned();
    store.upsert_chat(&titled_chat(&jid, "Ada")).unwrap();
    for id in ["m1", "m2"] {
        let msg = backend::LiveMessage::text(id, jid.clone(), None, "hello", 100, false);
        store.upsert_message(&msg, 0).unwrap();
        store.set_message_label("7", &jid, id, true).unwrap();
    }
    store.set_chat_label("7", &jid, true).unwrap();
    (store, jid)
}

/// Label associations name a chat and a message; when the
/// named row is deleted the association must go with it in
/// the same step, or the archive keeps pointing at rows it
/// no longer holds (and a later row reusing the id would
/// inherit a label nobody gave it).
#[test]
fn label_associations_follow_message_and_chat_deletion() {
    let (store, jid) = labeled_store();
    assert!(store.delete_message(&jid, "m1").unwrap());
    assert_eq!(
        store.message_labels().unwrap(),
        vec![("7".to_owned(), jid.clone(), "m2".to_owned())],
        "deleting one message prunes only its association"
    );
    assert!(store.delete_chat(&jid).unwrap());
    assert!(store.chat_labels().unwrap().is_empty(), "chat association goes with the chat");
    assert!(store.message_labels().unwrap().is_empty(), "message associations go with the chat");
}

#[test]
fn label_associations_follow_bulk_and_expiry_deletion() {
    let (store, jid) = labeled_store();
    let mut timed = backend::LiveMessage::text("m3", jid.clone(), None, "timed", 100, false);
    timed.expires_at = 50;
    store.upsert_message(&timed, 0).unwrap();
    store.set_message_label("7", &jid, "m3", true).unwrap();
    let removed = store.delete_expired_messages(100).unwrap();
    assert_eq!(removed, vec![(jid.clone(), "m3".to_owned())]);
    assert!(
        store.message_labels().unwrap().iter().all(|(_, _, id)| id != "m3"),
        "expiry prunes the expired row's association"
    );
    assert_eq!(store.delete_messages(&[(jid.clone(), "m1".to_owned())]).unwrap(), 1);
    assert_eq!(
        store.message_labels().unwrap(),
        vec![("7".to_owned(), jid.clone(), "m2".to_owned())],
        "bulk deletion prunes each removed row's association"
    );
    let cleared = store.delete_chat_messages(&jid, false, None).unwrap();
    assert_eq!(cleared, vec!["m2".to_owned()]);
    assert!(store.message_labels().unwrap().is_empty(), "clearing prunes associations");
    assert_eq!(store.chat_labels().unwrap().len(), 1, "the chat row itself survives a clear");
}

/// A rekeyed message keeps its label under the assigned id,
/// in both shapes: the pending row renamed, and the pending
/// row dropped because the confirmed row already landed.
#[test]
fn label_associations_follow_message_rekey() {
    let (store, jid) = labeled_store();
    assert!(store.rekey_message(&jid, "m1", "assigned-1").unwrap());
    assert!(
        store.message_labels().unwrap().contains(&(
            "7".to_owned(),
            jid.clone(),
            "assigned-1".to_owned()
        )),
        "the association moves to the assigned id"
    );
    let confirmed =
        backend::LiveMessage::text("assigned-2", jid.clone(), None, "hello", 100, false);
    store.upsert_message(&confirmed, 0).unwrap();
    assert!(store.rekey_message(&jid, "m2", "assigned-2").unwrap());
    let labels = store.message_labels().unwrap();
    assert!(labels.contains(&("7".to_owned(), jid.clone(), "assigned-2".to_owned())));
    assert!(labels.iter().all(|(_, _, id)| id != "m2"), "no association keeps the minted id");
}

/// An association may already name the assigned id before
/// the confirmed message row lands (associations do not
/// require a message row). Rekeying the pending row into
/// that id merges the associations instead of violating
/// their primary key and failing the rename.
#[test]
fn rekey_merges_an_association_already_on_the_assigned_id() {
    let (store, jid) = labeled_store();
    store.set_message_label("7", &jid, "assigned-1", true).unwrap();
    assert!(store.rekey_message(&jid, "m1", "assigned-1").unwrap());
    let labels = store.message_labels().unwrap();
    assert_eq!(
        labels.iter().filter(|(_, _, id)| id == "assigned-1").count(),
        1,
        "the duplicate association merges into one"
    );
    assert!(labels.iter().all(|(_, _, id)| id != "m1"));
}

/// Chats sharing a timestamp (every chat that has not
/// exchanged a message yet sits at zero) read back in a
/// stable order: the timestamp alone leaves ties to the
/// query plan, so the chat list could reshuffle between
/// launches with no data change.
#[test]
fn chats_with_equal_timestamps_read_in_jid_order() {
    let store = Store::open_in_memory().unwrap();
    for jid in ["333@s.whatsapp.net", "111@s.whatsapp.net", "222@s.whatsapp.net"] {
        let mut chat = titled_chat(jid, "Same");
        chat.timestamp = 0;
        store.upsert_chat(&chat).unwrap();
    }
    let mut newer = titled_chat("000@s.whatsapp.net", "Newer");
    newer.timestamp = 10;
    store.upsert_chat(&newer).unwrap();
    let order: Vec<String> = store.chats().unwrap().into_iter().map(|c| c.jid).collect();
    assert_eq!(
        order,
        vec![
            "000@s.whatsapp.net".to_owned(),
            "111@s.whatsapp.net".to_owned(),
            "222@s.whatsapp.net".to_owned(),
            "333@s.whatsapp.net".to_owned(),
        ]
    );
}

/// Community parentage round-trips through the archive:
/// a subgroup reads back under its parent, the parent
/// group reads back with its standing, and an unlink
/// written whole clears the link again, so the restart
/// seed stands on the archive alone.
#[test]
fn chat_parentage_round_trips_through_the_archive() {
    let store = Store::open_in_memory().unwrap();
    let community = "120207222222222222@g.us";
    let subgroup = "120207000000000000@g.us";
    let mut parent = titled_chat(community, "Computer Science 26");
    parent.parent_jid = Some(community.to_owned());
    parent.is_parent = true;
    store.upsert_chat(&parent).unwrap();
    let mut child = titled_chat(subgroup, "General");
    child.parent_jid = Some(community.to_owned());
    store.upsert_chat(&child).unwrap();

    let chats = store.chats().unwrap();
    let row = chats.iter().find(|c| c.jid == community).unwrap();
    assert_eq!(row.parent_jid.as_deref(), Some(community));
    assert!(row.is_parent, "the parent standing reads back");
    let row = chats.iter().find(|c| c.jid == subgroup).unwrap();
    assert_eq!(row.parent_jid.as_deref(), Some(community));
    assert!(!row.is_parent);

    // The unlink lands whole: the store takes the row it
    // is given, and keeping a stale link is the caller's
    // merge rule, never the archive's guess.
    store.upsert_chat(&titled_chat(subgroup, "General")).unwrap();
    let chats = store.chats().unwrap();
    let row = chats.iter().find(|c| c.jid == subgroup).unwrap();
    assert_eq!(row.parent_jid, None, "a written unlink clears the link");
}

/// A v22 archive file migrates to v23: its rows survive
/// unlinked, the version lands current, and the migrated
/// archive takes parentage from then on.
#[test]
fn migration_from_v22_adds_chat_parentage() {
    let path = std::env::temp_dir().join(format!("whatnext-v22-parent-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE chats (
                jid TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                kind TEXT NOT NULL,
                preview TEXT NOT NULL DEFAULT '',
                preview_sender TEXT,
                timestamp INTEGER NOT NULL DEFAULT 0,
                unread INTEGER NOT NULL DEFAULT 0,
                archived INTEGER NOT NULL DEFAULT 0,
                pinned INTEGER NOT NULL DEFAULT 0,
                ephemeral_secs INTEGER NOT NULL DEFAULT 0,
                muted INTEGER NOT NULL DEFAULT 0,
                mute_until INTEGER NOT NULL DEFAULT 0,
                locked INTEGER NOT NULL DEFAULT 0,
                favorite INTEGER NOT NULL DEFAULT 0
            );
            INSERT INTO chats (jid, title, kind)
                VALUES ('120207000000000000@g.us', 'General', 'group');
            PRAGMA user_version = 22;",
        )
        .unwrap();
    }
    let store = Store {
        conn: Connection::open(&path).unwrap(),
        write_commits: std::sync::atomic::AtomicU64::new(0),
        revision: std::sync::atomic::AtomicU64::new(0),
    };
    store.migrate().unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(SCHEMA_VERSION, 23);
    let chats = store.chats().unwrap();
    assert_eq!(chats.len(), 1, "the v22 row survived the migration");
    assert_eq!(chats[0].parent_jid, None, "pre-v23 rows read back unlinked");
    assert!(!chats[0].is_parent);
    let mut child = titled_chat("120207000000000000@g.us", "General");
    child.parent_jid = Some("120207222222222222@g.us".to_owned());
    store.upsert_chat(&child).unwrap();
    let chats = store.chats().unwrap();
    assert_eq!(
        chats[0].parent_jid.as_deref(),
        Some("120207222222222222@g.us"),
        "the migrated archive takes parentage"
    );
    drop(store);
    let _ = std::fs::remove_file(&path);
}
