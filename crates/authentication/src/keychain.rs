//! [`SecretStore`] over the OS keychain through `keyring-core`.

use std::sync::Arc;

use async_trait::async_trait;
use keyring_core::{CredentialStore, Entry, Error};
use pulse_core::model::SecretRef;
use pulse_core::ports::SecretStore;
use pulse_core::{CoreResult, Secret};

use crate::AuthError;

/// Secrets as generic passwords: service [`Self::SERVICE`], account the
/// opaque [`SecretRef`] (never an address, spec §6).
///
/// Keychain calls block (and may show a system prompt), so each runs on
/// tokio's blocking pool.
pub struct KeyringSecretStore {
    store: Arc<CredentialStore>,
    service: String,
}

impl KeyringSecretStore {
    /// The service name Pulse's items carry; Keychain Access lists them
    /// under it.
    pub const SERVICE: &'static str = "Pulse";

    /// A store over any `keyring-core` backend, e.g. its mock in tests.
    #[must_use]
    pub fn new(store: Arc<CredentialStore>, service: &str) -> Self {
        Self {
            store,
            service: service.to_owned(),
        }
    }

    /// The macOS login keychain. Not the data-protection keychain: that one
    /// needs code-signing entitlements, which development builds lack.
    #[cfg(target_os = "macos")]
    pub fn login_keychain(service: &str) -> CoreResult<Self> {
        let store: Arc<CredentialStore> =
            apple_native_keyring_store::keychain::Store::new().map_err(|error| map(&error))?;
        Ok(Self::new(store, service))
    }

    async fn run<T: Send + 'static>(
        &self,
        name: &SecretRef,
        action: impl FnOnce(Entry) -> Result<T, AuthError> + Send + 'static,
    ) -> CoreResult<T> {
        let store = Arc::clone(&self.store);
        let service = self.service.clone();
        let user = name.as_str().to_owned();
        let result = tokio::task::spawn_blocking(move || {
            let entry =
                Entry::new_in_store(&store, &service, &user).map_err(|error| map(&error))?;
            action(entry)
        })
        .await
        .map_err(|_| AuthError::Task)?;
        Ok(result?)
    }
}

/// Never formats `error`: `BadEncoding` and `BadDataFormat` carry the
/// secret's bytes.
fn map(error: &Error) -> AuthError {
    match error {
        Error::NoStorageAccess(_) => AuthError::KeychainDenied,
        _ => AuthError::Keychain,
    }
}

#[async_trait]
impl SecretStore for KeyringSecretStore {
    async fn get(&self, name: &SecretRef) -> CoreResult<Option<Secret>> {
        self.run(name, |entry| match entry.get_secret() {
            Ok(bytes) => Ok(Some(Secret::new(bytes))),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(map(&error)),
        })
        .await
    }

    async fn put(&self, name: &SecretRef, secret: &Secret) -> CoreResult<()> {
        let secret = secret.clone();
        self.run(name, move |entry| {
            entry
                .set_secret(secret.expose())
                .map_err(|error| map(&error))
        })
        .await
    }

    async fn delete(&self, name: &SecretRef) -> CoreResult<()> {
        self.run(name, |entry| match entry.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(map(&error)),
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_core::CoreError;

    fn mock() -> Arc<KeyringSecretStore> {
        let store: Arc<CredentialStore> = keyring_core::mock::Store::new().unwrap();
        Arc::new(KeyringSecretStore::new(store, KeyringSecretStore::SERVICE))
    }

    pulse_core::secret_store_contract_tests!(mock());

    #[tokio::test]
    async fn keyring_errors_never_carry_the_secret() {
        let secrets = mock();
        let name = SecretRef::master_key();
        let entry = Entry::new_in_store(&secrets.store, KeyringSecretStore::SERVICE, name.as_str())
            .unwrap();
        let mock: &keyring_core::mock::Cred = entry.as_any().downcast_ref().unwrap();
        mock.set_error(Error::BadEncoding(b"hunter2".to_vec()));
        let error = secrets.get(&name).await.unwrap_err();
        assert!(matches!(error, CoreError::Storage(_)));
        assert!(!format!("{error:?}").contains("hunter2"));
    }

    /// The real login keychain; run by hand on macOS:
    /// `cargo test -p pulse-auth real_keychain -- --ignored`.
    /// `cargo xtask test-integration` skips these (CI has no keychain).
    #[cfg(target_os = "macos")]
    mod real_keychain {
        use super::*;

        pulse_core::secret_store_contract_tests!(
            ignore = "writes to the login keychain",
            Arc::new(KeyringSecretStore::login_keychain("Pulse tests").unwrap())
        );
    }
}
