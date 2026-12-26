//! The keys of end-to-end encryption that are no secret (migrations 0018 and
//! 0020).

use async_trait::async_trait;

use crate::model::{OwnKey, PeerKey};
use crate::{AccountId, CoreResult, EmailAddress};

/// Public keys: the user's own and other people's. All go with their
/// account.
#[async_trait]
pub trait KeyRepo: Send + Sync {
    /// The user's key of `account`, if encryption is switched on there.
    async fn own_key(&self, account: AccountId) -> CoreResult<Option<OwnKey>>;
    /// Stores the user's key of an account. `Validation` if it has one: a
    /// key is never replaced by accident, the mail encrypted for it could
    /// not be read any more. The lock of each conversation of the account
    /// that holds encrypted mail closes, unless the user chose for it.
    /// `NotFound` if the account is not stored.
    async fn add_own_key(&self, key: &OwnKey) -> CoreResult<()>;
    /// Puts another key in the place of the user's own one. `NotFound` if the
    /// account has none.
    async fn replace_own_key(&self, key: &OwnKey) -> CoreResult<()>;
    /// The key `account` knows for `address`.
    async fn peer_key(
        &self,
        account: AccountId,
        address: &EmailAddress,
    ) -> CoreResult<Option<PeerKey>>;
    /// Stores the key of an address, in place of the one that was there. Read
    /// it, change it and store it in one go: only
    /// [`KeyService`](crate::services::KeyService) calls this. `NotFound` if
    /// the account is not stored.
    async fn save_peer_key(&self, key: &PeerKey) -> CoreResult<()>;
}
