//! Deleting an account in steps (spec §3.1): each step is one short
//! transaction, so a large account never holds the writer for long.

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
