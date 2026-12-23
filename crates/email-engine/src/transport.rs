//! [`MailTransport`] over IMAP and SMTP.

use async_trait::async_trait;
use pulse_core::CoreResult;
use pulse_core::model::{Account, Credentials, Envelope, SendOutcome};
use pulse_core::ports::{MailSession, MailTransport, SendAttempt};

use crate::imap::{ImapSession, Watched, log_in, open};
use crate::{TransportConfig, smtp};

/// IMAP sessions and SMTP sends for any account. Holds no connection:
/// each `connect` opens one IMAP session, each `send` one SMTP
/// connection.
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
}

#[async_trait]
impl MailTransport for EmailTransport {
    async fn connect(
        &self,
        account: &Account,
        credentials: &Credentials,
    ) -> CoreResult<Box<dyn MailSession>> {
        let (stream, greeting_pending) = open(&account.imap, &self.config).await?;
        let (stream, progress) = Watched::new(stream);
        let login = tokio::time::timeout(
            self.config.command_timeout,
            log_in(stream, greeting_pending, account.login_name(), credentials),
        )
        .await
        .map_err(|_| crate::EmailError::Timeout)??;
        let session = ImapSession::start(login, progress, self.config.command_timeout).await?;
        Ok(Box::new(session))
    }

    async fn check_sending(&self, account: &Account, credentials: &Credentials) -> CoreResult<()> {
        let login = account.login_name();
        Ok(smtp::check(&account.smtp, login, credentials, &self.config).await?)
    }

    async fn send(
        &self,
        account: &Account,
        credentials: &Credentials,
        envelope: &Envelope,
        mime: &[u8],
        attempt: &SendAttempt,
    ) -> CoreResult<SendOutcome> {
        Ok(smtp::send(
            &account.smtp,
            account.login_name(),
            credentials,
            envelope,
            mime,
            attempt,
            &self.config,
        )
        .await?)
    }
}
