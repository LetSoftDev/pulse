//! The store port of the addresses the user joined into one chat (ADR 0036).

use async_trait::async_trait;

use crate::model::JoinedAddress;
use crate::{ConversationId, CoreResult, EmailAddress};

/// Which addresses are one person's, on every account at once.
///
/// The person's chats are kept under one of them
/// ([`main_address`](crate::rules::main_address)). Every other method of the
/// store that takes the key of, or files mail into, a direct conversation
/// means the chat of that address's person, so there is never one with a
/// joined address. What a peer's name does to a title counts only for the
/// main one. Contacts stay one for each address, as long as there is a chat
/// with the person.
///
/// All addresses of a person are blocked or none is
/// ([`BlockedSenderRepo`](super::BlockedSenderRepo) takes them together). One
/// of the user's own is never joined: storing an account with it, or giving
/// it to one, separates it first. The list outlives the chats, as it is what the
/// user decided; it goes with the last account.
#[async_trait]
pub trait JoinedAddressRepo: Send + Sync {
    /// Every joined address, in the order they were joined.
    async fn joined_addresses(&self) -> CoreResult<Vec<JoinedAddress>>;

    /// Makes the person with `other` the one with `address`
    /// ([`join_addresses`](crate::rules::join_addresses)), in one
    /// transaction. Returns the conversations it changed; nothing happens if
    /// they are one already.
    ///
    /// - If only one of them is blocked, both are unblocked.
    /// - In every account not being deleted that has a chat with `other`,
    ///   its messages, their outbox jobs and its draft
    ///   ([`Draft::merged_with`](crate::model::Draft::merged_with)) move to
    ///   the chat with `address`, which is made if there is none; that takes
    ///   over what the user set
    ///   ([`Conversation::join`](crate::model::Conversation::join)), and the
    ///   other chat is deleted.
    /// - The drafts of both go where they would have gone
    ///   ([`Draft::to`](crate::model::Draft::to)).
    /// - What waits for a chat that does not exist
    ///   ([`PendingChoice`](crate::model::PendingChoice)) waits for the
    ///   joined one.
    ///
    /// `Validation` if one of them is the user's own.
    async fn join_addresses(
        &self,
        address: &EmailAddress,
        other: &EmailAddress,
    ) -> CoreResult<Vec<ConversationId>>;

    /// Makes `address` a person of its own
    /// ([`separate_address`](crate::rules::separate_address)), in one
    /// transaction. Returns the conversations it changed; nothing happens if
    /// it is not joined.
    ///
    /// In every account not being deleted, the messages from and to the
    /// addresses that do not stay with the chat's key
    /// ([`correspondent`](crate::rules::correspondent)) move to a new chat,
    /// their outbox jobs with them; it goes on as the joined one did
    /// ([`Conversation::split_from`](crate::model::Conversation::split_from)).
    /// The draft goes to the chat with whom it would have gone to; one that
    /// answers a message of the other chat answers none. The chat is deleted
    /// if nothing is left in it. A closed lock stays closed for both, also
    /// where one has no chat.
    async fn separate_address(&self, address: &EmailAddress) -> CoreResult<Vec<ConversationId>>;
}
