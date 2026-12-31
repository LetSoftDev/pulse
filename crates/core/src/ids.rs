//! Typed identifiers for every entity.

define_id!(
    /// Identifies an [`Account`](crate::model::Account).
    AccountId
);
define_id!(
    /// Identifies a [`Contact`](crate::model::Contact).
    ContactId
);
define_id!(
    /// Identifies a [`Conversation`](crate::model::Conversation).
    ConversationId
);
define_id!(
    /// Identifies a [`Message`](crate::model::Message) inside Pulse (not the `Message-ID` header).
    MessageId
);
define_id!(
    /// Identifies an [`Attachment`](crate::model::Attachment).
    AttachmentId
);
define_id!(
    /// Identifies an [`OutboxJob`](crate::model::OutboxJob).
    OutboxJobId
);
define_id!(
    /// Identifies an encrypted blob in the [`BlobStore`](crate::ports::BlobStore).
    BlobId
);
define_id!(
    /// Identifies a [`Template`](crate::model::Template).
    TemplateId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_roundtrip_through_strings() {
        let id = MessageId::new();
        let parsed: MessageId = id.to_string().parse().unwrap();
        assert_eq!(parsed, id);
        assert_ne!(MessageId::new(), id);
    }
}
