//! The outcomes of deleting an account or a conversation. An account goes
//! in steps (spec §3.1): each step is one short transaction, so a large
//! account never holds the writer for long.

use crate::BlobId;

/// One step of deleting an account
/// ([`AccountRepo::delete_account_batch`](crate::ports::AccountRepo::delete_account_batch)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletionStep {
    /// Blobs the deleted rows referred to, for the caller to delete.
    pub blobs: Vec<BlobId>,
    /// Messages of the account still stored.
    pub remaining: u32,
    /// Whether the account itself is gone.
    pub done: bool,
}

/// How deleting a conversation on the provider ended
/// ([`Pulse::delete_conversation_on_provider`](crate::facade::Pulse::delete_conversation_on_provider)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversationDeletion {
    /// The conversation is gone.
    Deleted,
    /// Its messages went to Trash, but a new one came meanwhile: the
    /// conversation stays with it.
    KeptNewMail,
}
