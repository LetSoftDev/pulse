//! The OS keychain (spec §6): account passwords, OAuth tokens and the
//! master key live there, never in the database.

use async_trait::async_trait;

use crate::model::SecretRef;
use crate::{CoreResult, Secret};

/// Stores secrets by name. Implemented by `pulse-auth` over the macOS
/// Keychain and by `testing::InMemorySecretStore`; both pass
/// `pulse_core::testing::contract::secrets`.
///
/// Errors are `Storage` and never contain the secret: a locked keychain or
/// denied access is reported, not retried (the user must act).
#[async_trait]
pub trait SecretStore: Send + Sync {
    /// The secret, or `None` if nothing is stored under `name`.
    async fn get(&self, name: &SecretRef) -> CoreResult<Option<Secret>>;
    /// Stores `secret` under `name`, replacing what was there.
    async fn put(&self, name: &SecretRef, secret: &Secret) -> CoreResult<()>;
    /// Removes the secret. Removing a missing secret is not an error.
    async fn delete(&self, name: &SecretRef) -> CoreResult<()>;
    /// Refuses every later write: from now on `put` fails with `Storage`
    /// and stores nothing; `get` and `delete` still work. A write already
    /// under way either lands before any `delete` that follows, or fails.
    /// The wipe (spec §6, U34) closes the store before deleting its
    /// entries, so a sign-in finishing late cannot leave a secret behind.
    /// Closing cannot be undone.
    fn close(&self);
}
