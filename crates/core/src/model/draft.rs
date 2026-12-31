//! Drafts (spec §2.3 `save_draft`, §5 `cancel_outbox`; ADR 0009): what a
//! conversation's composer holds. One per conversation. A draft is not a
//! message: it has no Message-ID, no status, and search does not see it.

use std::fmt;

use crate::{AccountId, BlobId, ConversationId, EmailAddress, Mailbox, MessageId, Timestamp};

/// The unsent text and files of one conversation.
///
/// `Debug` shows only ids, counts, sizes and the time: the text, the Bcc
/// addresses and the file names are the user's.
#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    /// The conversation; also the draft's identity.
    pub conversation_id: ConversationId,
    /// The conversation's account.
    pub account_id: AccountId,
    /// What the user typed.
    pub body_text: String,
    /// The message the draft replies to, if the reply bar is open. Cleared
    /// by the store when that message is deleted.
    pub reply_to: Option<MessageId>,
    /// Blind copy recipients the user added (spec §5): the composer's Bcc
    /// field. `To` and `Cc` come from the conversation, so only Bcc is kept.
    pub bcc: Vec<Mailbox>,
    /// Attached files, in order.
    pub attachments: Vec<DraftAttachment>,
    /// Which of their addresses the user chose to write from (ADR 0031);
    /// `None` for the one the conversation goes on with
    /// ([`sender`](crate::rules::sender)).
    pub from: Option<EmailAddress>,
    /// Which address of the person it goes to (ADR 0036), if the user chose,
    /// or the chats of two addresses became one; `None` for the one the
    /// conversation goes on with ([`receiver`](crate::rules::receiver)).
    pub to: Option<EmailAddress>,
    /// Whether the user took the signature off.
    pub unsigned: bool,
    /// When the draft was last saved. Also its revision: sending clears
    /// the draft only if it is still the one the send was made from.
    pub updated_at: Timestamp,
}

/// A file attached to a draft. The content is an encrypted blob.
///
/// `Debug` shows the type and size only.
#[derive(Clone, PartialEq, Eq)]
pub struct DraftAttachment {
    /// The name recipients will see (cleaned by the codec when sending).
    pub file_name: String,
    /// MIME type.
    pub mime_type: String,
    /// Size in bytes.
    pub size: u64,
    /// The content in the [`BlobStore`](crate::ports::BlobStore).
    pub blob: BlobId,
}

impl Draft {
    /// Whether there is nothing to keep: no text (blank counts as none),
    /// no Bcc and no files. How it would be sent is nothing by itself. Saving an empty draft deletes it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.body_text.trim().is_empty() && self.bcc.is_empty() && self.attachments.is_empty()
    }

    /// `self` with `returned` added after it: the text of a cancelled send
    /// coming back to a composer that already holds text. Nothing is lost:
    /// the texts are joined by a blank line, the files appended, and the
    /// reply target, the sender and the receiver kept unless `self` has none.
    /// With the reply target of `returned` comes its receiver: the answer goes
    /// to who wrote that message.
    #[must_use]
    pub fn merged_with(mut self, returned: Self) -> Self {
        self.body_text = match (
            self.body_text.trim().is_empty(),
            returned.body_text.trim().is_empty(),
        ) {
            (true, _) => returned.body_text,
            (false, true) => self.body_text,
            (false, false) => format!("{}\n\n{}", self.body_text, returned.body_text),
        };
        if self.reply_to.is_none() && returned.reply_to.is_some() {
            self.reply_to = returned.reply_to;
            self.to = None;
        }
        for mailbox in returned.bcc {
            if !self.bcc.iter().any(|m| m.address == mailbox.address) {
                self.bcc.push(mailbox);
            }
        }
        self.attachments.extend(returned.attachments);
        self.from = self.from.or(returned.from);
        self.to = self.to.or(returned.to);
        self.unsigned |= returned.unsigned;
        self.updated_at = self.updated_at.max(returned.updated_at);
        self
    }
}

impl fmt::Debug for Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Draft")
            .field("conversation_id", &self.conversation_id)
            .field("text_len", &self.body_text.len())
            .field("reply_to", &self.reply_to)
            .field("bcc", &self.bcc.len())
            .field("attachments", &self.attachments)
            .field("updated_at", &self.updated_at)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for DraftAttachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DraftAttachment")
            .field("mime_type", &self.mime_type)
            .field("size", &self.size)
            .field("blob", &self.blob)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(text: &str, files: usize) -> Draft {
        Draft {
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            body_text: text.into(),
            reply_to: None,
            bcc: Vec::new(),
            attachments: (0..files)
                .map(|_| DraftAttachment {
                    file_name: "anna-salary.pdf".into(),
                    mime_type: "application/pdf".into(),
                    size: 3,
                    blob: BlobId::new(),
                })
                .collect(),
            from: None,
            to: None,
            unsigned: false,
            updated_at: Timestamp::from_millis(1),
        }
    }

    #[test]
    fn blank_text_without_files_is_empty() {
        assert!(draft(" \n", 0).is_empty());
        assert!(!draft(" ", 1).is_empty());
        assert!(!draft("hi", 0).is_empty());
    }

    #[test]
    fn a_returned_send_is_appended_and_nothing_is_lost() {
        let merged = draft("typing", 1).merged_with(draft("sent text", 1));
        assert_eq!(merged.body_text, "typing\n\nsent text");
        assert_eq!(merged.attachments.len(), 2);
        assert_eq!(draft("", 0).merged_with(draft("sent", 0)).body_text, "sent");
    }

    #[test]
    fn merging_keeps_every_bcc_once() {
        let dana = |name: Option<&str>| {
            Mailbox::new(
                crate::EmailAddress::parse("dana@pulse.example").unwrap(),
                name.map(str::to_owned),
            )
        };
        let mut typing = draft("typing", 0);
        typing.bcc = vec![dana(None)];
        let mut returned = draft("sent", 0);
        returned.bcc = vec![dana(Some("Dana"))];
        assert_eq!(typing.merged_with(returned).bcc.len(), 1);
        let mut only_bcc = draft("", 0);
        only_bcc.bcc = vec![dana(None)];
        assert!(!only_bcc.is_empty());
    }

    #[test]
    fn merging_keeps_how_it_was_to_be_sent() {
        let address = |text| Some(EmailAddress::parse(text).unwrap());
        let mut returned = draft("sent", 0);
        returned.from = address("work@pulse.example");
        returned.to = address("anna@work.example");
        returned.unsigned = true;
        let merged = draft("typing", 0).merged_with(returned.clone());
        assert_eq!(
            (merged.from, merged.to),
            (returned.from.clone(), returned.to.clone())
        );
        assert!(merged.unsigned);
        let mut typing = draft("typing", 0);
        typing.from = address("shop@pulse.example");
        assert_eq!(typing.clone().merged_with(returned).from, typing.from);
    }

    #[test]
    fn debug_hides_text_and_file_names() {
        let mut secret = draft("secret plans", 1);
        secret.bcc = vec![Mailbox::new(
            crate::EmailAddress::parse("secret@pulse.example").unwrap(),
            None,
        )];
        secret.from = crate::EmailAddress::parse("anna@pulse.example").ok();
        let debug = format!("{secret:?}");
        assert!(
            !debug.contains("secret") && !debug.contains("anna"),
            "{debug}"
        );
    }
}
