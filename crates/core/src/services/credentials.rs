//! Account credentials: stored in the keychain, handed to the transport
//! fresh for each connection (spec §1 FR-01, §6).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::model::{Account, AuthMethod, Credentials, OAuthGrant, ProviderKind};
use crate::ports::{Authenticator, Clock, SecretStore};
use crate::services::cancel::unless;
use crate::{CoreError, CoreResult, Secret};

/// Saves an account's password or OAuth tokens and produces the
/// [`Credentials`] the transport logs in with, refreshing the access token
/// when it is about to expire.
///
/// Calls for one account run one at a time, so when two workers (sync
/// and outbox) find the token expired, the second sees the first one's
/// refresh instead of refreshing again: a provider that rotates refresh
/// tokens would otherwise void the one the other worker just used. Every
/// write takes the same lock, so a refresh in flight cannot write its
/// tokens back after [`Self::forget`] or over a newer [`Self::authorize`].
pub struct CredentialService {
    secrets: Arc<dyn SecretStore>,
    authenticator: Arc<dyn Authenticator>,
    clock: Arc<dyn Clock>,
    /// One lock per account, by secret name. Entries are tiny and live as
    /// long as the service.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// A sign-in the user has just given that the keychain does not hold yet: a
/// new account is checked with it first. No `Debug`: it is a secret.
pub struct FreshSignIn {
    /// What the keychain is to keep.
    secret: Secret,
    credentials: Credentials,
}

impl FreshSignIn {
    /// With a password. `Validation` for an OAuth account or an empty one.
    pub fn with_password(account: &Account, password: &Secret) -> CoreResult<Self> {
        let AuthMethod::Password(_) = &account.auth else {
            return Err(CoreError::Validation(
                "this account signs in with OAuth".into(),
            ));
        };
        if password.is_empty() {
            return Err(CoreError::Validation("the password is empty".into()));
        }
        let copy = || Secret::new(password.expose().to_vec());
        Ok(Self {
            secret: copy(),
            credentials: Credentials::Password(copy()),
        })
    }

    /// What to connect with.
    #[must_use]
    pub const fn credentials(&self) -> &Credentials {
        &self.credentials
    }
}

impl CredentialService {
    /// Creates the service.
    #[must_use]
    pub fn new(
        secrets: Arc<dyn SecretStore>,
        authenticator: Arc<dyn Authenticator>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            secrets,
            authenticator,
            clock,
            locks: Mutex::default(),
        }
    }

    /// Stores the password of a password account. `Validation` for an
    /// OAuth account or an empty password.
    pub async fn save_password(&self, account: &Account, password: &Secret) -> CoreResult<()> {
        self.store(account, &FreshSignIn::with_password(account, password)?)
            .await
    }

    /// Stores `sign_in` as the account's secret, replacing what was there.
    pub async fn store(&self, account: &Account, sign_in: &FreshSignIn) -> CoreResult<()> {
        let lock = self.lock_for(account);
        let _guard = lock.lock().await;
        self.secrets
            .put(account.auth.secret(), &sign_in.secret)
            .await
    }

    /// Whether accounts at `provider` can sign in with OAuth in this build.
    #[must_use]
    pub fn supports_oauth(&self, provider: ProviderKind) -> bool {
        self.authenticator.supports(provider)
    }

    /// Runs the provider's sign-in for an OAuth account and stores the
    /// tokens; errors as [`Self::sign_in`].
    pub async fn authorize(
        &self,
        account: &Account,
        cancelled: impl Future<Output = ()> + Send,
    ) -> CoreResult<()> {
        // Not locked meanwhile: a sign-in can take minutes, and other
        // workers must not wait for it.
        let sign_in = self.sign_in(account, cancelled).await?;
        self.store(account, &sign_in).await
    }

    /// Runs the provider's sign-in for an OAuth account and stores nothing.
    /// `Validation` for a password account; `Auth` if `cancelled` finishes
    /// before the user has signed in.
    pub async fn sign_in(
        &self,
        account: &Account,
        cancelled: impl Future<Output = ()> + Send,
    ) -> CoreResult<FreshSignIn> {
        let AuthMethod::OAuth2(_) = &account.auth else {
            return Err(CoreError::Validation(
                "this account signs in with a password".into(),
            ));
        };
        let sign_in = self
            .authenticator
            .authorize(account.provider, &account.address);
        let response = unless(cancelled, sign_in)
            .await
            .ok_or_else(|| CoreError::Auth("the sign-in was cancelled".into()))??;
        let grant = OAuthGrant::from_authorization(response, self.clock.now())?;
        Ok(FreshSignIn {
            secret: grant.encode(),
            credentials: Credentials::OAuth2 {
                access_token: grant.access_token,
            },
        })
    }

    /// The credentials to connect with now. An OAuth access token that
    /// expires within [`OAuthGrant::REFRESH_MARGIN`] is refreshed and the
    /// new tokens stored first. `Auth` if nothing is stored (the user must
    /// sign in again) or the provider refused the refresh token; `Storage`
    /// if the keychain refused access or failed; the refresh's own errors
    /// otherwise (see [`Authenticator`]).
    pub async fn credentials(&self, account: &Account) -> CoreResult<Credentials> {
        self.resolve(account, None).await
    }

    /// Like [`Self::credentials`], but refreshes the OAuth token even if it
    /// looks valid: call it once after the server refused `refused` with
    /// `Auth`, before asking the user. If another worker already replaced
    /// that token, its replacement is returned without a second refresh.
    /// For a password account it returns the stored password.
    pub async fn refresh_now(
        &self,
        account: &Account,
        refused: &Credentials,
    ) -> CoreResult<Credentials> {
        let refused = match refused {
            Credentials::OAuth2 { access_token } => Some(access_token),
            Credentials::Password(_) => None,
        };
        self.resolve(account, refused).await
    }

    /// Deletes the account's secret (account removal, spec §6).
    pub async fn forget(&self, account: &Account) -> CoreResult<()> {
        let lock = self.lock_for(account);
        let _guard = lock.lock().await;
        self.secrets.delete(account.auth.secret()).await
    }

    /// The account's lock: held while its grant is read, refreshed and
    /// written back, and for every other write of its secret.
    fn lock_for(&self, account: &Account) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(
            locks
                .entry(account.auth.secret().as_str().to_owned())
                .or_default(),
        )
    }

    /// `refused`: the access token a server refused, which must be replaced
    /// even if it has not expired.
    async fn resolve(
        &self,
        account: &Account,
        refused: Option<&Secret>,
    ) -> CoreResult<Credentials> {
        let lock = self.lock_for(account);
        let _guard = lock.lock().await;
        let name = account.auth.secret();
        let stored =
            self.secrets.get(name).await?.ok_or_else(|| {
                CoreError::Auth("no credentials are stored for this account".into())
            })?;
        match &account.auth {
            AuthMethod::Password(_) => Ok(Credentials::Password(stored)),
            AuthMethod::OAuth2(_) => {
                let mut grant = OAuthGrant::decode(&stored)?;
                let now = self.clock.now();
                let was_refused =
                    refused.is_some_and(|token| token.expose() == grant.access_token.expose());
                if was_refused || grant.needs_refresh(now) {
                    let response = self
                        .authenticator
                        .refresh(account.provider, &grant.refresh_token)
                        .await?;
                    grant = grant.refreshed(response, now)?;
                    self.secrets.put(name, &grant.encode()).await?;
                }
                Ok(Credentials::OAuth2 {
                    access_token: grant.access_token,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::time::Duration;

    use super::*;
    use crate::Timestamp;
    use crate::model::SecretRef;
    use crate::testing::fixtures::account;
    use crate::testing::{FakeAuthenticator, FixedClock, InMemorySecretStore};

    struct Setup {
        secrets: Arc<InMemorySecretStore>,
        auth: Arc<FakeAuthenticator>,
        clock: Arc<FixedClock>,
        service: CredentialService,
    }

    fn setup() -> Setup {
        let secrets = Arc::new(InMemorySecretStore::new());
        let auth = Arc::new(FakeAuthenticator::new());
        let clock = Arc::new(FixedClock::new(Timestamp::from_millis(0)));
        let service = CredentialService::new(secrets.clone(), auth.clone(), clock.clone());
        Setup {
            secrets,
            auth,
            clock,
            service,
        }
    }

    fn oauth_account() -> Account {
        let mut account = account();
        account.provider = ProviderKind::Gmail;
        account.auth = AuthMethod::OAuth2(SecretRef::for_account(account.id));
        account
    }

    fn access_token(credentials: &Credentials) -> Vec<u8> {
        match credentials {
            Credentials::OAuth2 { access_token } => access_token.expose().to_vec(),
            Credentials::Password(_) => panic!("expected OAuth"),
        }
    }

    #[tokio::test]
    async fn password_accounts_get_their_stored_password() {
        let s = setup();
        let account = account();
        assert!(matches!(
            s.service.credentials(&account).await,
            Err(CoreError::Auth(_))
        ));
        s.service
            .save_password(&account, &Secret::from("app-pw".to_owned()))
            .await
            .unwrap();
        let Credentials::Password(password) = s.service.credentials(&account).await.unwrap() else {
            panic!("expected a password");
        };
        assert_eq!(password.expose(), b"app-pw");
        assert!(matches!(
            s.service
                .save_password(&oauth_account(), &Secret::from("x".to_owned()))
                .await,
            Err(CoreError::Validation(_))
        ));
    }

    #[tokio::test]
    async fn oauth_tokens_are_stored_and_refreshed_before_they_expire() {
        let s = setup();
        let account = oauth_account();
        s.auth
            .push(Ok(FakeAuthenticator::tokens("at-1", Some("rt-1"), 3600)));
        s.service.authorize(&account, pending()).await.unwrap();
        assert_eq!(
            access_token(&s.service.credentials(&account).await.unwrap()),
            b"at-1"
        );
        assert!(s.auth.refresh_tokens().is_empty());

        s.clock.advance(Duration::from_secs(3600 - 300));
        s.auth
            .push(Ok(FakeAuthenticator::tokens("at-2", None, 3600)));
        assert_eq!(
            access_token(&s.service.credentials(&account).await.unwrap()),
            b"at-2"
        );
        assert_eq!(s.auth.refresh_tokens()[0].expose(), b"rt-1");
        // The refreshed grant was stored, with the old refresh token.
        let stored = s.secrets.get(account.auth.secret()).await.unwrap().unwrap();
        let grant = OAuthGrant::decode(&stored).unwrap();
        assert_eq!(grant.access_token.expose(), b"at-2");
        assert_eq!(grant.refresh_token.expose(), b"rt-1");
    }

    #[tokio::test]
    async fn refresh_now_ignores_the_expiry_and_errors_pass_through() {
        let s = setup();
        let account = oauth_account();
        s.auth
            .push(Ok(FakeAuthenticator::tokens("at-1", Some("rt-1"), 3600)));
        s.service.authorize(&account, pending()).await.unwrap();
        let refused = s.service.credentials(&account).await.unwrap();
        s.auth.push(Err(CoreError::Auth("invalid_grant".into())));
        assert!(matches!(
            s.service.refresh_now(&account, &refused).await,
            Err(CoreError::Auth(_))
        ));
        // A failed refresh leaves the stored tokens alone.
        assert_eq!(
            access_token(&s.service.credentials(&account).await.unwrap()),
            b"at-1"
        );
    }

    #[tokio::test]
    async fn concurrent_callers_share_one_refresh() {
        let s = setup();
        let account = oauth_account();
        s.auth
            .push(Ok(FakeAuthenticator::tokens("at-1", Some("rt-1"), 3600)));
        s.service.authorize(&account, pending()).await.unwrap();
        let refused = s.service.credentials(&account).await.unwrap();

        // Expired: two workers ask at once; only one refreshes.
        s.clock.advance(Duration::from_secs(3600));
        s.auth
            .push(Ok(FakeAuthenticator::tokens("at-2", None, 3600)));
        let (first, second) = tokio::join!(
            s.service.credentials(&account),
            s.service.credentials(&account)
        );
        assert_eq!(access_token(&first.unwrap()), b"at-2");
        assert_eq!(access_token(&second.unwrap()), b"at-2");
        assert_eq!(s.auth.refresh_tokens().len(), 1);

        // Both had at-1 refused: the second gets the first one's token.
        s.auth
            .push(Ok(FakeAuthenticator::tokens("at-3", None, 3600)));
        let current = s.service.credentials(&account).await.unwrap();
        let (first, second) = tokio::join!(
            s.service.refresh_now(&account, &current),
            s.service.refresh_now(&account, &current)
        );
        assert_eq!(access_token(&first.unwrap()), b"at-3");
        assert_eq!(access_token(&second.unwrap()), b"at-3");
        assert_eq!(s.auth.refresh_tokens().len(), 2);
        // A token that was already replaced is not refreshed again.
        let replaced = s.service.refresh_now(&account, &refused).await.unwrap();
        assert_eq!(access_token(&replaced), b"at-3");
        assert_eq!(s.auth.refresh_tokens().len(), 2);
    }

    /// A refresh in flight must not write the tokens back after the
    /// account was forgotten: writes take the account's lock too.
    #[tokio::test]
    async fn forget_during_a_refresh_leaves_nothing_behind() {
        let s = setup();
        let account = oauth_account();
        s.auth
            .push(Ok(FakeAuthenticator::tokens("at-1", Some("rt-1"), 3600)));
        s.service.authorize(&account, pending()).await.unwrap();
        s.clock.advance(Duration::from_secs(3600));
        s.auth
            .push(Ok(FakeAuthenticator::tokens("at-2", None, 3600)));
        let (refreshed, forgotten) =
            tokio::join!(s.service.credentials(&account), s.service.forget(&account));
        refreshed.unwrap();
        forgotten.unwrap();
        assert!(
            s.secrets
                .get(account.auth.secret())
                .await
                .unwrap()
                .is_none(),
            "the refresh wrote the tokens back after forget"
        );
    }

    #[tokio::test]
    async fn forget_deletes_the_secret() {
        let s = setup();
        let account = account();
        s.service
            .save_password(&account, &Secret::from("pw".to_owned()))
            .await
            .unwrap();
        s.service.forget(&account).await.unwrap();
        assert!(
            s.secrets
                .get(account.auth.secret())
                .await
                .unwrap()
                .is_none()
        );
    }
}
