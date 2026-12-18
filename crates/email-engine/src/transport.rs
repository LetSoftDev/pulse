//! [`EmailTransport`]: SMTP sends now; IMAP sessions and the
//! `MailTransport` impl arrive in the next task.

use pulse_core::CoreResult;
use pulse_core::model::{Account, Credentials, Envelope, SendOutcome};

use crate::{TransportConfig, smtp};

/// IMAP sessions and SMTP sends for any account. Holds no connection:
/// each `send` opens one SMTP connection.
#[derive(Clone, Debug, Default)]
pub struct EmailTransport {
    config: TransportConfig,
}

impl EmailTransport {
    /// A transport with `config` (`TransportConfig::default()` in the app).
    #[must_use]
    pub fn new(config: TransportConfig) -> Self {
        Self { config }
    }

    /// Submits `mime` over a new SMTP connection to `account.smtp` and
    /// classifies the outcome (spec §5; the contract is
    /// `MailTransport::send`, which this becomes in the next task).
    ///
    /// # Errors
    ///
    /// Connecting, securing the connection or signing in failed; nothing
    /// was sent.
    pub async fn send(
        &self,
        account: &Account,
        credentials: &Credentials,
        envelope: &Envelope,
        mime: &[u8],
    ) -> CoreResult<SendOutcome> {
        Ok(smtp::send(
            &account.smtp,
            account.login_name(),
            credentials,
            envelope,
            mime,
            &self.config,
        )
        .await?)
    }
}
