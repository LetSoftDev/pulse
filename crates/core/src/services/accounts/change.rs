//! Changing a connected account: its name, addresses, signature, servers,
//! password and history.

use super::{AccountService, cancelled_error, changed};
use crate::facade::AccountChange;
use crate::model::{Account, AuthMethod};
use crate::services::credentials::FreshSignIn;
use crate::{CoreError, CoreResult, EmailAddress};

impl AccountService {
    /// See [`Pulse::update_account`](crate::facade::Pulse::update_account).
    pub async fn update(&self, change: AccountChange) -> CoreResult<()> {
        // First, so that a cancel at any later moment is seen.
        let mut cancels = self.cancels.subscribe();
        let ports = &self.ports;
        // Not `account`: that one also finds accounts being removed.
        let accounts = ports.store.accounts().await?;
        let (mut stored, others): (Vec<_>, Vec<_>) = accounts
            .into_iter()
            .partition(|account| account.id == change.account);
        let stored = stored
            .pop()
            .ok_or_else(|| CoreError::NotFound("account".into()))?;
        let (updated, password) = apply(&stored, change);
        for alias in &updated.aliases {
            if others.iter().any(|other| other.is_own(alias)) {
                return Err(CoreError::Validation(
                    "an address belongs to another connected account".into(),
                ));
            }
        }
        let moved = (&updated.imap, &updated.smtp, updated.login_name())
            != (&stored.imap, &stored.smtp, stored.login_name());
        if moved && matches!(stored.auth, AuthMethod::OAuth2(_)) {
            // Its tokens are for the provider's servers only.
            return Err(CoreError::Validation(
                "this account's servers are its provider's".into(),
            ));
        }
        let sign_in = password
            .map(|password| FreshSignIn::with_password(&updated, &password))
            .transpose()?;
        if moved || sign_in.is_some() {
            let current;
            let credentials = match &sign_in {
                Some(sign_in) => sign_in.credentials(),
                None => {
                    current = ports.credentials.credentials(&stored).await?;
                    &current
                }
            };
            self.check_sign_in(&updated, credentials, changed(&mut cancels))
                .await?;
            // A cancel in the moment the check ended counts too.
            if !matches!(cancels.has_changed(), Ok(false)) {
                return Err(cancelled_error());
            }
        }
        if updated != stored {
            self.restart_with(&updated).await?;
        }
        if let Some(sign_in) = &sign_in {
            ports.credentials.store(&updated, sign_in).await?;
        }
        self.wake(updated.id);
        self.announce(updated.id);
        Ok(())
    }

    /// Stores `account` while its worker is stopped: a running one would
    /// go on with the old servers, and could write its old sync progress
    /// over the new. It starts again whether or not the change was stored.
    async fn restart_with(&self, account: &Account) -> CoreResult<()> {
        let ports = &self.ports;
        ports.workers.stop_account(account.id).await?;
        let saved = ports.store.update_account(account).await;
        let started = ports.workers.start_account(account.id).await;
        saved.and(started)
    }
}

/// `stored` with the change applied, and the new password.
fn apply(stored: &Account, change: AccountChange) -> (Account, Option<crate::Secret>) {
    let updated = Account {
        display_name: change.display_name,
        imap: change.imap,
        smtp: change.smtp,
        login: change.login,
        history_days: change.history_days,
        aliases: other_addresses(&stored.address, change.aliases),
        signature: change.signature.and_then(tidy_signature),
        ..stored.clone()
    };
    (updated, change.password)
}

/// The addresses `named` besides the `main` one, each once.
pub(in crate::services) fn other_addresses(
    main: &EmailAddress,
    named: Vec<EmailAddress>,
) -> Vec<EmailAddress> {
    let mut others = Vec::with_capacity(named.len());
    for address in named {
        if address != *main && !others.contains(&address) {
            others.push(address);
        }
    }
    others
}

/// The signature without the space around it; `None` if nothing is left.
fn tidy_signature(typed: String) -> Option<String> {
    let text = typed.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
#[path = "change_tests.rs"]
mod tests;
