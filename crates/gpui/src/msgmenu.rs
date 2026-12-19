//! The message context menu's row set, pure: which rows
//! stand, in which order, for one message in one chat.
//! The order and gating copy the egui menu
//! (`crates/app/src/rich_ui/menus.rs` `draw_context_menu`)
//! row for row, which itself copies the native menu: the
//! quick-reaction strip paints above these rows, then
//! Reply, Comment (an announcement post alone), React,
//! Copy text, Edit, Edit event, Cancel event,
//! Forward, Star, Pin
//! message, Keep (a disappearing message alone),
//! Message info, Report, Report to admins,
//! Download, and the Delete form last. Report to admins
//! is the one row the egui menu does not carry; it
//! stands in the Report position the group surface
//! already shipped. The failed-send disc carries its
//! own two-row menu instead (`failed_menu_rows`), the
//! egui `draw_failed_menu`: Resend and Delete, no
//! reaction strip and no other rows. A system row (an
//! official notice or the unsupported line) carries no
//! menu at all: the egui stream intercepts both before
//! the bubble path, no selection, no reply and no
//! context menu, the native treatment, so this seam
//! answers no rows, no strip and no delete forms for
//! them however the menu was opened.
//!
//! The shell paints these rows and runs the picks; this
//! module only decides, so the menu order per context is
//! testable without a window.

use crate::model::{Message, MessageKind, MessageStatus, Sender};

/// One pickable row of the message menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageMenuRow {
    Reply,
    /// Comment on one community announcement post,
    /// arming the composer comment target: the row
    /// stands only in the announcement group, on a
    /// post that is not itself a comment.
    Comment,
    React,
    CopyText,
    Edit,
    /// Edit one of my own events, the egui row after
    /// the text Edit position.
    EditEvent,
    /// Cancel one of my own events, danger ink,
    /// behind its confirm.
    CancelEvent,
    Forward,
    Star,
    Unstar,
    Pin,
    Unpin,
    /// Keep a disappearing message in the chat, the
    /// native row on a message carrying an expiry.
    Keep,
    /// Stop keeping it: it rejoins the timer.
    Unkeep,
    /// The receipt panel for one of my own messages,
    /// the egui row after Pin.
    MessageInfo,
    Report,
    ReportToAdmins,
    Download,
    /// One Delete row opening the forms dialog with both
    /// forms (mine, or an admin deleting a member's).
    Delete,
    /// The single-form row a received message carries;
    /// the dialog behind it names only this form.
    DeleteForMe,
    /// The single-form row a channel's own post carries.
    DeleteForEveryone,
    /// Re-dispatch one failed own send, the failed
    /// disc menu's first row. The context menu never
    /// carries it: resending lives on the disc, the
    /// egui exclusion.
    Resend,
}

impl MessageMenuRow {
    /// The i18n key the row's label resolves through.
    #[must_use]
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Reply => "menu.reply",
            Self::Comment => "menu.comment",
            Self::React => "menu.react",
            Self::CopyText => "menu.copy_text",
            Self::Edit => "common.edit",
            Self::EditEvent => "event.edit",
            Self::CancelEvent => "event.cancel",
            Self::Forward => "menu.forward",
            Self::Star => "menu.star",
            Self::Unstar => "menu.unstar",
            Self::Pin => "menu.pin_message",
            Self::Unpin => "menu.unpin_message",
            Self::Keep => "menu.keep",
            Self::Unkeep => "menu.unkeep",
            Self::MessageInfo => "menu.message_info",
            Self::Report => "menu.report",
            Self::ReportToAdmins => "menu.report_to_admins",
            Self::Download => "menu.save_to_device",
            Self::Delete => "common.delete",
            Self::DeleteForMe => "menu.delete_for_me",
            Self::DeleteForEveryone => "menu.delete_for_everyone",
            Self::Resend => "menu.resend",
        }
    }

    /// Destructive ink: the delete forms and Report, the
    /// egui danger rows.
    #[must_use]
    pub fn danger(self) -> bool {
        matches!(
            self,
            Self::Report
                | Self::CancelEvent
                | Self::Delete
                | Self::DeleteForMe
                | Self::DeleteForEveryone
        )
    }
}

/// The chat facts the menu gating reads beside the
/// message itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MessageMenuContext {
    /// The open chat is a channel: the subset menu the
    /// channel contract backs (react, copy, own edit,
    /// download, own delete for everyone).
    pub in_channel: bool,
    /// A live session stands behind the shell: Report
    /// and Download are live-only rows in egui, never
    /// offered in demo where nothing could settle them.
    pub live: bool,
    /// My account is an admin of this group, so another
    /// member's message can be deleted for everyone.
    /// Unknown never offers it.
    pub admin_can_delete: bool,
    /// The group allows member reports to its admins.
    pub admin_reports_allowed: bool,
    /// The message is inside the native edit window and
    /// settled, the shell's `can_edit` verdict.
    pub editable: bool,
    /// The open chat is a community announcement
    /// group: the one chat whose posts carry the
    /// Comment row.
    pub in_announcement: bool,
}

/// A system row, never a participant bubble: an
/// official notice, the unsupported line or a typed
/// summary (pin, album, channel comment). The egui
/// stream paints both as centered rows and continues
/// before the bubble path, so neither carries a menu,
/// a reaction strip or a delete form, the native
/// treatment whole.
fn system_row(message: &Message) -> bool {
    matches!(message.kind, MessageKind::Notice | MessageKind::Unsupported | MessageKind::System)
}

/// Whether Delete for everyone may stand on one
/// message: a settled own message, or a group member's
/// message under an admin. An own echo still Sending
/// has not landed on the server and a Failed one never
/// did, so revoking either would name a message the
/// server does not hold yet (or race the queued send),
/// the same settled gate the Edit row carries and the
/// failed disc menu states for its for-me-only Delete.
/// A tombstone is already deleted for everyone, so the
/// form never stands on it again; only clearing it
/// locally remains.
fn delete_everyone_allowed(message: &Message, context: MessageMenuContext) -> bool {
    if message.deleted {
        return false;
    }
    if message.sender == Sender::Me {
        !matches!(message.status, MessageStatus::Sending | MessageStatus::Failed)
    } else {
        context.admin_can_delete
    }
}

/// The rows for one message, top to bottom, the egui
/// draw order. A system row carries none. A deleted
/// tombstone keeps only the rows that still mean
/// something on it (react and the delete
/// forms leave with the content: the native tombstone
/// menu offers neither, and quoting, copying or
/// forwarding a placeholder would relay nothing).
#[must_use]
pub fn message_menu_rows(message: &Message, context: MessageMenuContext) -> Vec<MessageMenuRow> {
    let mine = message.sender == Sender::Me;
    let is_text = message.kind == MessageKind::Text;
    let is_media = matches!(
        message.kind,
        MessageKind::Image
            | MessageKind::Video
            | MessageKind::Voice
            | MessageKind::Audio
            | MessageKind::Document
            | MessageKind::Sticker
    );
    let mut rows = Vec::new();
    if system_row(message) {
        return rows;
    }
    if message.deleted {
        // The tombstone: it already stands deleted for
        // everyone, whoever deleted it, so the one row
        // left clears it locally. A channel tombstone
        // carries no row: the channel contract has no
        // delete-for-me form behind it.
        if !context.in_channel {
            rows.push(MessageMenuRow::DeleteForMe);
        }
        return rows;
    }
    // The undecryptable placeholder has no content to
    // quote, so no Reply row stands on it, the egui
    // reply gate whole; Copy and Edit already leave
    // with the text kind it is not.
    if !context.in_channel && message.kind != MessageKind::Unavailable {
        rows.push(MessageMenuRow::Reply);
    }
    // Comment stands beside Reply in the announcement
    // group alone, on a post: a comment itself, the
    // undecryptable placeholder and every other chat
    // carry no row, and the tombstone and system rows
    // already returned above.
    if context.in_announcement
        && !context.in_channel
        && message.kind != MessageKind::Unavailable
        && message.comment_parent.is_none()
    {
        rows.push(MessageMenuRow::Comment);
    }
    rows.push(MessageMenuRow::React);
    if is_text {
        rows.push(MessageMenuRow::CopyText);
    }
    if mine && is_text && context.editable {
        rows.push(MessageMenuRow::Edit);
    }
    // My own uncanceled event carries its edit and
    // cancel rows in the same position, the egui
    // menu; a canceled event offers neither.
    if mine && !context.in_channel && message.event.as_ref().is_some_and(|event| !event.canceled) {
        rows.push(MessageMenuRow::EditEvent);
        rows.push(MessageMenuRow::CancelEvent);
    }
    // View-once media is viewed once, in place: no
    // Forward row ever stands on it, and the
    // undecryptable placeholder has no content to
    // relay either, the egui forward gate whole.
    if !message.view_once && message.kind != MessageKind::Unavailable && !context.in_channel {
        rows.push(MessageMenuRow::Forward);
    }
    if !context.in_channel {
        rows.push(if message.starred { MessageMenuRow::Unstar } else { MessageMenuRow::Star });
        rows.push(if message.pinned { MessageMenuRow::Unpin } else { MessageMenuRow::Pin });
        // Keep stands on a disappearing message alone:
        // the expiry the message itself carries gates
        // it, not the chat's standing timer, so a
        // message sent before the timer started offers
        // nothing and one still expiring after the
        // timer stopped keeps its row. View-once media
        // is never kept, the forward gate's reason.
        if message.expires_at != 0 && !message.view_once {
            rows.push(if message.kept { MessageMenuRow::Unkeep } else { MessageMenuRow::Keep });
        }
    }
    // Message info reads my own message's receipts:
    // a received message has none of mine to show, and
    // a channel post's aggregate views are not receipts,
    // the egui gate whole.
    if mine && !context.in_channel {
        rows.push(MessageMenuRow::MessageInfo);
    }
    if !mine && !context.in_channel && context.live {
        rows.push(MessageMenuRow::Report);
    }
    if !mine && !context.in_channel && context.live && context.admin_reports_allowed {
        rows.push(MessageMenuRow::ReportToAdmins);
    }
    if is_media && !message.view_once && context.live {
        rows.push(MessageMenuRow::Download);
    }
    // An unsettled own echo collapses to the for-me
    // form alone outside a channel; inside one it
    // carries no delete row until it settles, and a
    // failed post keeps the failed disc menu's
    // for-me Delete as its door.
    let can_delete_everyone = delete_everyone_allowed(message, context);
    let can_delete_for_me = !context.in_channel;
    if can_delete_everyone && can_delete_for_me {
        rows.push(MessageMenuRow::Delete);
    } else if can_delete_everyone {
        rows.push(MessageMenuRow::DeleteForEveryone);
    } else if can_delete_for_me {
        rows.push(MessageMenuRow::DeleteForMe);
    }
    rows
}

/// Whether the quick-reaction strip may stand over one
/// message: a tombstone and a system row carry no react
/// affordance, the same rule their row sets state.
#[must_use]
pub fn reaction_strip_allowed(message: &Message) -> bool {
    !message.deleted && !system_row(message)
}

/// The failed disc menu's rows, the egui
/// `draw_failed_menu` whole: Resend, then the plain
/// Delete row whose follow-up dialog names the
/// for-me form alone (a failed message never landed
/// on the server, so Delete for everyone is not
/// offered). Only a failed own message that still
/// stands carries the menu; anything else answers
/// no rows, so a stale disc tap after the send
/// settled or the message left opens nothing.
#[must_use]
pub fn failed_menu_rows(message: &Message) -> Vec<MessageMenuRow> {
    if message.sender == Sender::Me
        && message.status == MessageStatus::Failed
        && !message.deleted
        && !system_row(message)
    {
        vec![MessageMenuRow::Resend, MessageMenuRow::Delete]
    } else {
        Vec::new()
    }
}

/// The menu origin anchored to the bubble point that
/// opened it, the native placement: below the point,
/// aligned to the sender side, flipping above the point
/// when the menu would leave the viewport bottom, then
/// clamped inside an 8 point margin on every side.
#[must_use]
pub fn menu_anchor_origin(
    point: (f32, f32),
    outgoing: bool,
    size: (f32, f32),
    viewport: (f32, f32),
) -> (f32, f32) {
    // A stray non-finite read rests at the margin instead
    // of painting the menu at NaN geometry.
    let clean = |value: f32, fallback: f32| {
        if value.is_finite() { value.clamp(-16_384.0, 16_384.0) } else { fallback }
    };
    let size = (clean(size.0, 0.0).max(0.0), clean(size.1, 0.0).max(0.0));
    let viewport = (
        clean(viewport.0, size.0 + 16.0).max(16.0),
        clean(viewport.1, size.1 + 16.0).max(16.0),
    );
    let point = (clean(point.0, 40.0), clean(point.1, 0.0));
    let x = if outgoing { point.0 - size.0 + 32.0 } else { point.0 - 32.0 };
    let mut y = point.1 + 8.0;
    if y + size.1 > viewport.1 - 8.0 {
        y = point.1 - size.1 - 8.0;
    }
    (
        x.clamp(8.0, (viewport.0 - size.0 - 8.0).max(8.0)),
        y.clamp(8.0, (viewport.1 - size.1 - 8.0).max(8.0)),
    )
}

/// One keyboard step over a flat choice list (the strip,
/// the picker grid, the choice dialog rows): wraps at
/// both ends, an unset highlight enters at the edge the
/// step came from.
#[must_use]
pub fn stepped_highlight(current: Option<usize>, delta: i32, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match current {
        Some(index) => {
            // Reduce the seat into the list first, so
            // a stray huge index wraps inside instead
            // of saturating at the i64 ceiling.
            let index = i64::try_from(index % len).unwrap_or(0);
            let len = i64::try_from(len).unwrap_or(i64::MAX);
            usize::try_from(index.saturating_add(i64::from(delta)).rem_euclid(len)).unwrap_or(0)
        }
        None if delta < 0 => len - 1,
        None => 0,
    })
}

/// The delete forms the follow-up dialog stacks for one
/// message, in dialog order: everyone first, then for
/// me, the egui alert. The everyone form reads the
/// same gate the menu row does, so the dialog never
/// stacks a form the row did not name: an unsettled
/// own echo and a tombstone stack for-me alone.
/// Empty when neither form stands (a channel post
/// that is not mine, an unsettled or tombstoned
/// channel post, or a system row, which no delete
/// form names).
#[must_use]
pub fn delete_forms(message: &Message, context: MessageMenuContext) -> (bool, bool) {
    if system_row(message) {
        return (false, false);
    }
    (delete_everyone_allowed(message, context), !context.in_channel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ChatId, MessageId, MessageStatus};

    fn message(mine: bool, kind: MessageKind) -> Message {
        Message {
            id: MessageId(1),
            chat_id: ChatId(1),
            sender: if mine { Sender::Me } else { Sender::Other("Emma".to_owned()) },
            sender_jid: None,
            kind,
            body: "hello".to_owned(),
            sent_at: 0,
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
            video_fetch: crate::model::StatusMediaFetch::Ready,
            poll: None,
            contact: None,
            display_body: None,
            mention_spans: Vec::new(),
            document_name: None,
            document_size_bytes: 0,
            document_page_count: None,
            event: None,
            order: None,
            product: None,
            link_preview: None,
            interactive: None,
            notice: None,
        }
    }

    #[test]
    fn received_text_rows_match_the_egui_menu() {
        // The egui test's exact row list for a received
        // text message in demo (Report is live-only).
        let rows = message_menu_rows(&message(false, MessageKind::Text), Default::default());
        assert_eq!(
            rows,
            [
                MessageMenuRow::Reply,
                MessageMenuRow::React,
                MessageMenuRow::CopyText,
                MessageMenuRow::Forward,
                MessageMenuRow::Star,
                MessageMenuRow::Pin,
                MessageMenuRow::DeleteForMe,
            ]
        );
    }

    #[test]
    fn comment_row_stands_only_on_an_announcement_post() {
        let announcement = MessageMenuContext { in_announcement: true, ..Default::default() };
        let rows = message_menu_rows(&message(false, MessageKind::Text), announcement);
        assert_eq!(rows[1], MessageMenuRow::Comment, "beside Reply: {rows:?}");
        assert_eq!(MessageMenuRow::Comment.label_key(), "menu.comment");
        // Every other chat carries no Comment row.
        let rows = message_menu_rows(&message(false, MessageKind::Text), Default::default());
        assert!(!rows.contains(&MessageMenuRow::Comment));
        // A comment itself, a tombstone, a system row
        // and the undecryptable placeholder carry none
        // even in the announcement group.
        let mut comment = message(false, MessageKind::Text);
        comment.comment_parent = Some(MessageId(9));
        assert!(!message_menu_rows(&comment, announcement).contains(&MessageMenuRow::Comment));
        let mut tombstone = message(false, MessageKind::Text);
        tombstone.deleted = true;
        assert!(!message_menu_rows(&tombstone, announcement).contains(&MessageMenuRow::Comment));
        for kind in [
            MessageKind::Notice,
            MessageKind::Unsupported,
            MessageKind::Unavailable,
            MessageKind::System,
        ] {
            assert!(
                !message_menu_rows(&message(false, kind), announcement)
                    .contains(&MessageMenuRow::Comment),
                "{kind:?}"
            );
        }
        // A channel never carries it either.
        let channel =
            MessageMenuContext { in_announcement: true, in_channel: true, ..Default::default() };
        assert!(!message_menu_rows(&message(false, MessageKind::Text), channel)
            .contains(&MessageMenuRow::Comment));
    }

    #[test]
    fn own_text_rows_carry_edit_and_one_delete() {
        let context = MessageMenuContext { editable: true, ..Default::default() };
        let rows = message_menu_rows(&message(true, MessageKind::Text), context);
        assert_eq!(
            rows,
            [
                MessageMenuRow::Reply,
                MessageMenuRow::React,
                MessageMenuRow::CopyText,
                MessageMenuRow::Edit,
                MessageMenuRow::Forward,
                MessageMenuRow::Star,
                MessageMenuRow::Pin,
                MessageMenuRow::MessageInfo,
                MessageMenuRow::Delete,
            ]
        );
        // Outside the edit window the Edit row leaves.
        let rows = message_menu_rows(&message(true, MessageKind::Text), Default::default());
        assert!(!rows.contains(&MessageMenuRow::Edit));
    }

    #[test]
    fn live_received_media_carries_report_and_download() {
        let context = MessageMenuContext { live: true, ..Default::default() };
        let rows = message_menu_rows(&message(false, MessageKind::Image), context);
        assert_eq!(
            rows,
            [
                MessageMenuRow::Reply,
                MessageMenuRow::React,
                MessageMenuRow::Forward,
                MessageMenuRow::Star,
                MessageMenuRow::Pin,
                MessageMenuRow::Report,
                MessageMenuRow::Download,
                MessageMenuRow::DeleteForMe,
            ]
        );
    }

    #[test]
    fn view_once_never_forwards_or_downloads() {
        let context = MessageMenuContext { live: true, ..Default::default() };
        let mut sealed = message(false, MessageKind::Image);
        sealed.view_once = true;
        let rows = message_menu_rows(&sealed, context);
        assert!(!rows.contains(&MessageMenuRow::Forward));
        assert!(!rows.contains(&MessageMenuRow::Download));
        assert!(rows.contains(&MessageMenuRow::Reply), "reply stands, sealed-safe");
    }

    #[test]
    fn channel_rows_are_the_channel_subset() {
        let context = MessageMenuContext {
            in_channel: true,
            live: true,
            editable: true,
            ..Default::default()
        };
        assert_eq!(
            message_menu_rows(&message(true, MessageKind::Text), context),
            [
                MessageMenuRow::React,
                MessageMenuRow::CopyText,
                MessageMenuRow::Edit,
                MessageMenuRow::DeleteForEveryone,
            ]
        );
        assert_eq!(
            message_menu_rows(&message(false, MessageKind::Text), context),
            [MessageMenuRow::React, MessageMenuRow::CopyText]
        );
    }

    #[test]
    fn group_admin_and_report_rows_gate_on_role() {
        let context = MessageMenuContext {
            live: true,
            admin_can_delete: true,
            admin_reports_allowed: true,
            ..Default::default()
        };
        let rows = message_menu_rows(&message(false, MessageKind::Text), context);
        assert!(rows.contains(&MessageMenuRow::Report));
        assert!(rows.contains(&MessageMenuRow::ReportToAdmins));
        assert_eq!(rows.last(), Some(&MessageMenuRow::Delete), "admin delete opens both forms");
        assert_eq!(delete_forms(&message(false, MessageKind::Text), context), (true, true));
        // Without the role the same message is for-me only.
        let rows = message_menu_rows(&message(false, MessageKind::Text), Default::default());
        assert_eq!(rows.last(), Some(&MessageMenuRow::DeleteForMe));
    }

    #[test]
    fn starred_and_pinned_rows_flip() {
        let mut message = message(false, MessageKind::Text);
        message.starred = true;
        message.pinned = true;
        let rows = message_menu_rows(&message, Default::default());
        assert!(rows.contains(&MessageMenuRow::Unstar));
        assert!(rows.contains(&MessageMenuRow::Unpin));
    }

    #[test]
    fn keep_row_gates_on_the_message_expiry() {
        // No expiry, no row, whatever the chat timer
        // stands at; the expiry the message carries
        // is the gate.
        let rows = message_menu_rows(&message(false, MessageKind::Text), Default::default());
        assert!(!rows.contains(&MessageMenuRow::Keep));
        let mut disappearing = message(false, MessageKind::Text);
        disappearing.expires_at = 1_700_086_400;
        let rows = message_menu_rows(&disappearing, Default::default());
        let pin = rows.iter().position(|row| *row == MessageMenuRow::Pin).unwrap();
        assert_eq!(rows.get(pin + 1), Some(&MessageMenuRow::Keep), "Keep follows Pin");
        disappearing.kept = true;
        let rows = message_menu_rows(&disappearing, Default::default());
        assert!(rows.contains(&MessageMenuRow::Unkeep));
        assert!(!rows.contains(&MessageMenuRow::Keep));
        // View-once media is never kept, and a channel
        // post carries no keep row.
        disappearing.kept = false;
        disappearing.view_once = true;
        let rows = message_menu_rows(&disappearing, Default::default());
        assert!(!rows.contains(&MessageMenuRow::Keep));
        disappearing.view_once = false;
        let channel = MessageMenuContext { in_channel: true, ..Default::default() };
        let rows = message_menu_rows(&disappearing, channel);
        assert!(!rows.contains(&MessageMenuRow::Keep));
    }

    #[test]
    fn undecryptable_placeholder_offers_no_content_rows() {
        // The egui menu over the placeholder: the strip
        // and React, Star, Pin, Report and Delete stand,
        // but Reply, Copy and Forward leave with the
        // content that never decrypted.
        let context = MessageMenuContext { live: true, ..Default::default() };
        let mut placeholder = message(false, MessageKind::Unavailable);
        placeholder.body = String::new();
        assert_eq!(
            message_menu_rows(&placeholder, context),
            [
                MessageMenuRow::React,
                MessageMenuRow::Star,
                MessageMenuRow::Pin,
                MessageMenuRow::Report,
                MessageMenuRow::DeleteForMe,
            ]
        );
        assert!(reaction_strip_allowed(&placeholder), "the strip stands, the egui menu");
    }

    #[test]
    fn tombstone_keeps_only_delete_for_me() {
        // Already deleted for everyone, whoever deleted
        // it: the one row left clears it locally, and
        // the dialog behind it stacks that form alone,
        // for a member's tombstone under an admin and
        // for my own alike. A channel tombstone carries
        // no row and no form.
        let admin = MessageMenuContext { admin_can_delete: true, ..Default::default() };
        for mine in [false, true] {
            let mut message = message(mine, MessageKind::Text);
            message.deleted = true;
            assert_eq!(
                message_menu_rows(&message, admin),
                [MessageMenuRow::DeleteForMe],
                "mine={mine}"
            );
            assert_eq!(delete_forms(&message, admin), (false, true), "mine={mine}");
            let channel = MessageMenuContext { in_channel: true, ..admin };
            assert!(message_menu_rows(&message, channel).is_empty(), "mine={mine}");
            assert_eq!(delete_forms(&message, channel), (false, false), "mine={mine}");
        }
    }

    #[test]
    fn unsettled_own_message_offers_no_delete_for_everyone() {
        // An echo still Sending has not landed and a
        // Failed one never did: the context menu
        // collapses to Delete for me and the dialog
        // stacks that form alone, the failed disc
        // menu's rule whole. Message info still stands
        // on it; only the revoke form leaves. A settled
        // own message keeps both forms.
        for status in [MessageStatus::Sending, MessageStatus::Failed] {
            let mut own = message(true, MessageKind::Text);
            own.status = status;
            let rows = message_menu_rows(&own, Default::default());
            assert_eq!(rows.last(), Some(&MessageMenuRow::DeleteForMe), "{status:?}");
            assert!(rows.contains(&MessageMenuRow::MessageInfo), "{status:?}");
            assert_eq!(delete_forms(&own, Default::default()), (false, true), "{status:?}");
            // Inside a channel no delete row stands
            // until the post settles; a failed post
            // keeps the disc menu as its door.
            let channel = MessageMenuContext { in_channel: true, ..Default::default() };
            let rows = message_menu_rows(&own, channel);
            assert!(
                !rows.iter().any(|row| matches!(
                    row,
                    MessageMenuRow::Delete
                        | MessageMenuRow::DeleteForMe
                        | MessageMenuRow::DeleteForEveryone
                )),
                "{status:?}: {rows:?}"
            );
            assert_eq!(delete_forms(&own, channel), (false, false), "{status:?}");
        }
        let mut failed = message(true, MessageKind::Text);
        failed.status = MessageStatus::Failed;
        assert_eq!(failed_menu_rows(&failed), [MessageMenuRow::Resend, MessageMenuRow::Delete]);
        let mut settled = message(true, MessageKind::Text);
        settled.status = MessageStatus::Sent;
        assert_eq!(
            message_menu_rows(&settled, Default::default()).last(),
            Some(&MessageMenuRow::Delete)
        );
        assert_eq!(delete_forms(&settled, Default::default()), (true, true));
        let channel = MessageMenuContext { in_channel: true, ..Default::default() };
        assert_eq!(
            message_menu_rows(&settled, channel).last(),
            Some(&MessageMenuRow::DeleteForEveryone)
        );
        assert_eq!(delete_forms(&settled, channel), (true, false));
    }
    #[test]
    fn tombstone_carries_no_reaction_strip() {
        let mut message = message(false, MessageKind::Text);
        assert!(reaction_strip_allowed(&message));
        message.deleted = true;
        assert!(!reaction_strip_allowed(&message));
    }

    #[test]
    fn system_rows_carry_no_menu_strip_or_delete_forms() {
        // The egui stream intercepts the official notice
        // and the unsupported line before the bubble path:
        // no context menu, no reply, no reaction strip and
        // no delete form, in any chat context, whoever
        // the row is stamped from. A participant bubble
        // beside them keeps its rows.
        let contexts = [
            MessageMenuContext::default(),
            MessageMenuContext {
                live: true,
                admin_can_delete: true,
                admin_reports_allowed: true,
                editable: true,
                ..Default::default()
            },
            MessageMenuContext { in_channel: true, live: true, ..Default::default() },
        ];
        for kind in [MessageKind::Notice, MessageKind::Unsupported, MessageKind::System] {
            for mine in [false, true] {
                let mut row = message(mine, kind);
                row.status = MessageStatus::Failed;
                for context in contexts {
                    assert!(message_menu_rows(&row, context).is_empty(), "{kind:?} mine={mine}");
                    assert_eq!(delete_forms(&row, context), (false, false));
                }
                assert!(!reaction_strip_allowed(&row));
                assert!(failed_menu_rows(&row).is_empty());
            }
        }
        assert!(!message_menu_rows(&message(false, MessageKind::Text), contexts[0]).is_empty());
    }

    #[test]
    fn menu_anchor_flips_and_clamps_to_the_bubble() {
        let size = (240.0, 300.0);
        let viewport = (1200.0, 800.0);
        // Incoming bubble: menu below the point, left aligned.
        assert_eq!(menu_anchor_origin((500.0, 200.0), false, size, viewport), (468.0, 208.0));
        // Outgoing bubble: right edge near the point.
        assert_eq!(menu_anchor_origin((900.0, 200.0), true, size, viewport), (692.0, 208.0));
        // Near the bottom the menu flips above the point.
        assert_eq!(menu_anchor_origin((500.0, 700.0), false, size, viewport), (468.0, 392.0));
        // Corners clamp inside the margin.
        assert_eq!(menu_anchor_origin((10.0, 10.0), false, size, viewport), (8.0, 18.0));
        assert_eq!(menu_anchor_origin((1190.0, 790.0), true, size, viewport), (952.0, 482.0));
    }

    #[test]
    fn highlight_steps_wrap_and_enter_from_the_edge() {
        assert_eq!(stepped_highlight(None, 1, 7), Some(0));
        assert_eq!(stepped_highlight(None, -1, 7), Some(6));
        assert_eq!(stepped_highlight(Some(6), 1, 7), Some(0));
        assert_eq!(stepped_highlight(Some(0), -1, 7), Some(6));
        assert_eq!(stepped_highlight(Some(2), 8, 24), Some(10));
        assert_eq!(stepped_highlight(None, 1, 0), None);
    }

    #[test]
    fn own_event_rows_carry_edit_and_cancel() {
        let mut event_message = message(true, MessageKind::Event);
        event_message.event = Some(crate::model::EventMessage {
            name: "Review".to_owned(),
            description: String::new(),
            start_time: 60,
            end_time: 0,
            start_wall_minutes: 1,
            end_wall_minutes: 0,
            location: String::new(),
            join_link: String::new(),
            scheduled_call: false,
            extra_guests: false,
            canceled: false,
            my_rsvp: None,
            my_guests: 0,
            going: 0,
            maybe: 0,
            not_going: 0,
        });
        let rows = message_menu_rows(&event_message, Default::default());
        assert_eq!(
            rows,
            [
                MessageMenuRow::Reply,
                MessageMenuRow::React,
                MessageMenuRow::EditEvent,
                MessageMenuRow::CancelEvent,
                MessageMenuRow::Forward,
                MessageMenuRow::Star,
                MessageMenuRow::Pin,
                MessageMenuRow::MessageInfo,
                MessageMenuRow::Delete,
            ]
        );
        assert!(MessageMenuRow::CancelEvent.danger());
        // Canceled, received and channel events offer
        // neither row.
        let mut canceled = event_message.clone();
        canceled.event.as_mut().unwrap().canceled = true;
        let rows = message_menu_rows(&canceled, Default::default());
        assert!(!rows.contains(&MessageMenuRow::EditEvent));
        assert!(!rows.contains(&MessageMenuRow::CancelEvent));
        let mut received = event_message.clone();
        received.sender = Sender::Other("Emma".to_owned());
        let rows = message_menu_rows(&received, Default::default());
        assert!(!rows.contains(&MessageMenuRow::EditEvent));
        let context = MessageMenuContext { in_channel: true, ..Default::default() };
        let rows = message_menu_rows(&event_message, context);
        assert!(!rows.contains(&MessageMenuRow::CancelEvent));
    }

    #[test]
    fn message_info_gates_on_own_non_channel() {
        // Mine outside a channel carries it, after Pin;
        // received, channel-own and tombstone rows never do.
        let rows = message_menu_rows(&message(true, MessageKind::Image), Default::default());
        let pin = rows.iter().position(|row| *row == MessageMenuRow::Pin);
        let info = rows.iter().position(|row| *row == MessageMenuRow::MessageInfo);
        assert_eq!(info, pin.map(|index| index + 1));
        let rows = message_menu_rows(&message(false, MessageKind::Text), Default::default());
        assert!(!rows.contains(&MessageMenuRow::MessageInfo));
        let channel = MessageMenuContext { in_channel: true, ..Default::default() };
        let rows = message_menu_rows(&message(true, MessageKind::Text), channel);
        assert!(!rows.contains(&MessageMenuRow::MessageInfo));
        let mut tombstone = message(true, MessageKind::Text);
        tombstone.deleted = true;
        let rows = message_menu_rows(&tombstone, Default::default());
        assert!(!rows.contains(&MessageMenuRow::MessageInfo));
    }

    #[test]
    fn failed_disc_menu_carries_resend_and_delete_alone() {
        // The egui disc menu: two rows, Resend neutral
        // and Delete in the danger ink, and the context
        // menu over the same message never carries
        // Resend.
        let mut failed = message(true, MessageKind::Text);
        failed.status = MessageStatus::Failed;
        assert_eq!(failed_menu_rows(&failed), [MessageMenuRow::Resend, MessageMenuRow::Delete]);
        assert!(!MessageMenuRow::Resend.danger());
        assert!(MessageMenuRow::Delete.danger());
        assert!(
            !message_menu_rows(&failed, Default::default()).contains(&MessageMenuRow::Resend),
            "resend lives on the disc, not the context menu"
        );
        // A settled, received or tombstoned message
        // carries no disc menu.
        assert!(failed_menu_rows(&message(true, MessageKind::Text)).is_empty());
        let mut received = message(false, MessageKind::Text);
        received.status = MessageStatus::Failed;
        assert!(failed_menu_rows(&received).is_empty());
        failed.deleted = true;
        assert!(failed_menu_rows(&failed).is_empty());
    }
}

#[cfg(test)]
mod batch11_anchor_tests {
    use super::*;

    #[test]
    fn stray_anchor_rests_inside_the_viewport() {
        let origin =
            menu_anchor_origin((f32::NAN, f32::INFINITY), false, (200.0, 100.0), (800.0, 600.0));
        assert_eq!(origin, (8.0, 8.0));
        let origin = menu_anchor_origin((400.0, 580.0), true, (200.0, 100.0), (800.0, 600.0));
        assert_eq!(origin, (232.0, 472.0));
    }
}

#[cfg(test)]
mod batch12_highlight_tests {
    use super::*;

    #[test]
    fn huge_highlight_step_wraps_inside() {
        assert_eq!(stepped_highlight(Some(usize::MAX), 1, 4), Some(0));
        assert_eq!(stepped_highlight(Some(0), -1, 4), Some(3));
    }
}
