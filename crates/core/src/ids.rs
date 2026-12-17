//! Typed identifiers for every entity.

define_id!(
    /// Identifies an `Account`.
    AccountId
);
define_id!(
    /// Identifies a `Contact`.
    ContactId
);
define_id!(
    /// Identifies a `Conversation`.
    ConversationId
);
define_id!(
    /// Identifies a `Message` inside Pulse (not the `Message-ID` header).
    MessageId
);
define_id!(
    /// Identifies an `Attachment`.
    AttachmentId
);
define_id!(
    /// Identifies an `OutboxJob`.
    OutboxJobId
);
define_id!(
    /// Identifies an encrypted blob in the `BlobStore`.
    BlobId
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
