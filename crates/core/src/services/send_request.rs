//! What the composer of one conversation sends (`send_message`, spec §2.3).

use std::fmt;

use crate::model::DraftAttachment;
use crate::{ConversationId, EmailAddress, Mailbox, MessageId, Timestamp};

/// What the composer of one conversation sends. `To` and `Cc` come from
/// the conversation ([`recipients`](crate::rules::recipients)); the user
/// adds only `bcc`.
///
/// `Debug` shows the shape only.
#[derive(Clone)]
pub struct SendRequest {
    /// The conversation it is written in; decides `To` and `Cc`.
    pub conversation: ConversationId,
    /// What the user typed.
    pub body_text: String,
    /// Blind copy recipients: in the SMTP envelope only, never in the
    /// message, and never in a later reply-all.
    pub bcc: Vec<Mailbox>,
    /// Attached files; their content is in the blob store (attached
    /// through the draft). The blobs are deleted once the MIME holds them.
    pub attachments: Vec<DraftAttachment>,
    /// The message replied to (quote bar); must be in `conversation`.
    pub reply_to: Option<MessageId>,
    /// The message forwarded, with its files; any message of the same
    /// account. It is content enough: the user need not type anything.
    pub forward_of: Option<MessageId>,
    /// Whether the user saw a closed lock
    /// ([`LockState::closed`](crate::rules::LockState)) when they pressed
    /// *Send*. The message goes out as they saw it, or not at all.
    pub encrypted: bool,
    /// The user agreed that the forwarded message, which reached them
    /// encrypted, goes on for everyone on the way to read.
    pub reveals_encrypted: bool,
    /// The `updated_at` of the draft the composer showed when the user
    /// pressed Send; `None` if it showed none. That draft is deleted with
    /// the enqueue ([`QueuedSend::clears_draft`](crate::ports::QueuedSend));
    /// a draft saved after it (an autosave that raced the send) stays.
    pub draft_revision: Option<Timestamp>,
    /// When it goes out (*Send later*, ADR 0022); `None` for now.
    pub send_at: Option<Timestamp>,
    /// Which of their addresses the user saw it go out from (ADR 0031): it
    /// goes from there, or not at all. `None` for the one the conversation
    /// goes on with ([`sender`](crate::rules::sender)).
    pub from: Option<EmailAddress>,
    /// Which address of the person the user saw it go to (ADR 0036): it goes
    /// there, or not at all. `None` for the one the conversation goes on with
    /// ([`receiver`](crate::rules::receiver)), and in a thread.
    pub to: Option<EmailAddress>,
    /// Whether it goes without the signature it would have.
    pub unsigned: bool,
}

impl SendRequest {
    /// Whether there is something to send: text, a file or a forward.
    #[must_use]
    pub fn has_content(&self) -> bool {
        !self.body_text.trim().is_empty()
            || !self.attachments.is_empty()
            || self.forward_of.is_some()
    }
}

impl fmt::Debug for SendRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendRequest")
            .field("conversation", &self.conversation)
            .field("bcc", &self.bcc.len())
            .field("attachments", &self.attachments.len())
            .field("reply_to", &self.reply_to)
            .field("forward_of", &self.forward_of)
            .field("encrypted", &self.encrypted)
            .field("reveals_encrypted", &self.reveals_encrypted)
            .field("draft_revision", &self.draft_revision)
            .field("send_at", &self.send_at)
            .field("unsigned", &self.unsigned)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::mailbox;

    #[test]
    fn debug_hides_text_bcc_and_files() {
        let request = SendRequest {
            conversation: ConversationId::new(),
            body_text: "secret plans".into(),
            bcc: vec![mailbox("secret@pulse.example", Some("Secret"))],
            attachments: vec![DraftAttachment {
                file_name: "secret.pdf".into(),
                mime_type: "application/pdf".into(),
                size: 1,
                blob: crate::BlobId::new(),
            }],
            reply_to: None,
            forward_of: None,
            encrypted: false,
            reveals_encrypted: false,
            draft_revision: None,
            send_at: None,
            from: Some(crate::testing::fixtures::addr("secret@pulse.example")),
            to: Some(crate::testing::fixtures::addr("secret@pulse.example")),
            unsigned: false,
        };
        let debug = format!("{request:?}");
        assert!(
            !debug.contains("secret") && !debug.contains("Secret"),
            "{debug}"
        );
    }
}
