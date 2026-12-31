//! The composer's state: text, files, the reply target and the draft it
//! came from (plan U22: autosave after a pause, only if nothing changed
//! meanwhile).

use pulse_core::model::{Draft, DraftAttachment};
use pulse_core::services::SendRequest;
use pulse_core::{AccountId, ConversationId, EmailAddress, Mailbox, MessageId, Timestamp};

/// What the user is writing in one conversation. No `Debug`: it holds the
/// text.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Composer {
    /// The text.
    pub text: String,
    /// The attached files (already in the blob store).
    pub files: Vec<DraftAttachment>,
    /// The message replied to.
    pub reply_to: Option<MessageId>,
    /// Bcc recipients of a cancelled send; no field shows them in M3.1,
    /// they are kept so a cancelled send loses nothing.
    pub bcc: Vec<Mailbox>,
    /// The address the user chose to write from; `None` for the one the
    /// core takes.
    pub from: Option<EmailAddress>,
    /// Which address of the person the user chose to write to; `None` for the
    /// one the core takes.
    pub to: Option<EmailAddress>,
    /// Whether the user took the signature off.
    pub unsigned: bool,
    /// The `updated_at` of the draft last loaded or saved; sent with the
    /// message so the core deletes exactly that draft.
    pub revision: Option<Timestamp>,
    /// Bumped on every change; an autosave that finds it changed after
    /// its pause does not save.
    pub generation: u64,
    /// The conversation whose draft this is; `None` until one is loaded.
    /// The composer is shared, so every save and send checks it: text
    /// written in one conversation never goes into another.
    pub conversation: Option<ConversationId>,
    /// A send is in flight: nothing may save the draft meanwhile (the
    /// core deletes exactly the draft the send was made from).
    pub sending: bool,
}

/// What decides how a message goes out, besides its conversation. No
/// `Debug`: it holds addresses.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Addressed {
    /// The message replied to.
    pub reply_to: Option<MessageId>,
    /// Bcc recipients.
    pub bcc: Vec<Mailbox>,
    /// The address the user chose to write from.
    pub from: Option<EmailAddress>,
    /// The address the user chose to write to.
    pub to: Option<EmailAddress>,
}

impl Composer {
    /// What decides how the message in `conversation` goes out; nothing
    /// until its draft is loaded.
    #[must_use]
    pub fn addressed(&self, conversation: ConversationId) -> Addressed {
        if !self.is_for(conversation) {
            return Addressed::default();
        }
        Addressed {
            reply_to: self.reply_to,
            bcc: self.bcc.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
        }
    }

    /// The composer for `conversation` with its draft (empty without
    /// one).
    #[must_use]
    pub fn load(conversation: ConversationId, draft: Option<Draft>) -> Self {
        let loaded = draft.map_or_else(Self::default, |draft| Self {
            text: draft.body_text,
            files: draft.attachments,
            reply_to: draft.reply_to,
            bcc: draft.bcc,
            from: draft.from,
            to: draft.to,
            unsigned: draft.unsigned,
            revision: Some(draft.updated_at),
            ..Self::default()
        });
        Self {
            conversation: Some(conversation),
            ..loaded
        }
    }

    /// Whether this is the loaded draft of `conversation`.
    #[must_use]
    pub fn is_for(&self, conversation: ConversationId) -> bool {
        self.conversation == Some(conversation)
    }

    /// Whether the draft of `conversation` may be saved now: it is
    /// loaded, and no send is in flight.
    #[must_use]
    pub fn may_save(&self, conversation: ConversationId) -> bool {
        self.is_for(conversation) && !self.sending
    }

    /// The draft to save, stamped `now`.
    #[must_use]
    pub fn to_draft(
        &self,
        conversation: ConversationId,
        account: AccountId,
        now: Timestamp,
    ) -> Draft {
        Draft {
            conversation_id: conversation,
            account_id: account,
            body_text: self.text.clone(),
            reply_to: self.reply_to,
            bcc: self.bcc.clone(),
            attachments: self.files.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
            unsigned: self.unsigned,
            updated_at: now,
        }
    }

    /// The message to send, `encrypted` or not, or `None` when there is
    /// nothing to send (no text and no files).
    #[must_use]
    pub fn send_request(
        &self,
        conversation: ConversationId,
        encrypted: bool,
    ) -> Option<SendRequest> {
        let request = SendRequest {
            conversation,
            body_text: self.text.trim_end().to_owned(),
            bcc: self.bcc.clone(),
            attachments: self.files.clone(),
            reply_to: self.reply_to,
            forward_of: None,
            reveals_encrypted: false,
            encrypted,
            draft_revision: self.revision,
            send_at: None,
            from: self.from.clone(),
            to: self.to.clone(),
            unsigned: self.unsigned,
        };
        request.has_content().then_some(request)
    }

    /// Whether the send button is enabled.
    #[must_use]
    pub fn can_send(&self) -> bool {
        !self.text.trim().is_empty() || !self.files.is_empty()
    }

    /// Records a change by the user.
    pub fn edited(&mut self) {
        self.generation += 1;
    }

    /// Records that the draft stamped `at` was saved.
    pub fn saved(&mut self, at: Timestamp) {
        self.revision = Some(at);
    }

    /// Empties the composer after a send.
    pub fn sent(&mut self) {
        *self = Self {
            generation: self.generation + 1,
            conversation: self.conversation,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::BlobId;

    use super::*;

    fn file() -> DraftAttachment {
        DraftAttachment {
            file_name: "plan.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 4,
            blob: BlobId::new(),
        }
    }

    #[test]
    fn an_empty_composer_sends_nothing() {
        let mut composer = Composer::default();
        assert!(
            composer
                .send_request(ConversationId::new(), false)
                .is_none()
        );
        composer.text = " \n ".into();
        assert!(
            composer
                .send_request(ConversationId::new(), false)
                .is_none()
        );
        assert!(!composer.can_send());
    }

    #[test]
    fn files_alone_can_be_sent() {
        let composer = Composer {
            files: vec![file()],
            ..Composer::default()
        };
        assert!(composer.can_send());
        let request = composer.send_request(ConversationId::new(), false);
        assert_eq!(request.map(|r| r.attachments.len()), Some(1));
    }

    #[test]
    fn send_request_carries_reply_and_revision() {
        let reply = MessageId::new();
        let composer = Composer {
            text: "Yes \n".into(),
            reply_to: Some(reply),
            revision: Some(Timestamp::from_millis(7)),
            ..Composer::default()
        };
        let conversation = ConversationId::new();
        let request = composer
            .send_request(conversation, true)
            .unwrap_or_else(|| panic!("a request"));
        assert_eq!(request.conversation, conversation);
        assert_eq!(request.body_text, "Yes");
        assert_eq!(request.reply_to, Some(reply));
        assert_eq!(request.draft_revision, Some(Timestamp::from_millis(7)));
        assert_eq!(request.forward_of, None);
        assert!(request.encrypted);
    }

    #[test]
    fn a_draft_round_trips_through_the_composer() {
        let bcc = Mailbox::new(
            EmailAddress::parse("boss@pulse.example").unwrap_or_else(|_| panic!()),
            None,
        );
        let draft = Draft {
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            body_text: "Draft".into(),
            reply_to: Some(MessageId::new()),
            bcc: vec![bcc],
            attachments: vec![file()],
            from: EmailAddress::parse("me@work.example").ok(),
            to: EmailAddress::parse("anna@home.example").ok(),
            unsigned: true,
            updated_at: Timestamp::from_millis(5),
        };
        let composer = Composer::load(draft.conversation_id, Some(draft.clone()));
        assert_eq!(composer.revision, Some(Timestamp::from_millis(5)));
        let again = composer.to_draft(draft.conversation_id, draft.account_id, draft.updated_at);
        assert_eq!(again, draft);
        let request = composer.send_request(draft.conversation_id, false);
        assert_eq!(
            request.map(|r| r.bcc.len()),
            Some(1),
            "Bcc is passed through"
        );
        let request = composer.send_request(draft.conversation_id, false);
        assert_eq!(
            request.map(|r| (r.from, r.to, r.unsigned)),
            Some((draft.from, draft.to, true))
        );
        let empty = Composer::load(draft.conversation_id, None);
        assert!(empty.text.is_empty() && empty.revision.is_none());
    }

    #[test]
    fn only_the_loaded_conversation_may_save_and_not_while_sending() {
        let (mine, other) = (ConversationId::new(), ConversationId::new());
        assert!(!Composer::default().may_save(mine), "nothing loaded yet");
        let mut composer = Composer::load(mine, None);
        assert!(composer.may_save(mine));
        assert!(!composer.may_save(other));
        composer.sending = true;
        assert!(!composer.may_save(mine));
        composer.sent();
        assert!(composer.is_for(mine), "a sent composer stays with its chat");
        assert!(composer.may_save(mine));
    }

    #[test]
    fn edits_bump_the_generation() {
        let mut composer = Composer::default();
        composer.edited();
        composer.edited();
        assert_eq!(composer.generation, 2);
        composer.text = "x".into();
        composer.saved(Timestamp::from_millis(9));
        assert_eq!(composer.revision, Some(Timestamp::from_millis(9)));
        composer.sent();
        assert_eq!(composer.generation, 3);
        assert!(composer.text.is_empty());
        assert_eq!(composer.revision, None);
    }
}
