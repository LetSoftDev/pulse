//! The keys of end-to-end encryption that are no secret (migration 0018).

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
    /// The key `account` knows for `address`.
    async fn peer_key(
        &self,
        account: AccountId,
        address: &EmailAddress,
    ) -> CoreResult<Option<PeerKey>>;
    /// Stores a key for an address that has none yet. If one is known,
    /// nothing changes: anyone can write someone else's address into a
    /// message with a key of their own. `NotFound` if the account is not
    /// stored.
    async fn add_peer_key(&self, key: &PeerKey) -> CoreResult<()>;
    /// Notes that the owner of the key known for `address` asks for
    /// encrypted mail ([`PeerKey::asks`]); it is never taken back. Nothing
    /// happens if no key is known.
    async fn set_peer_asks(&self, account: AccountId, address: &EmailAddress) -> CoreResult<()>;
}
