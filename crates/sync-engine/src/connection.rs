//! One account's IMAP session, opened when first needed and dropped after
//! an error that may have ended it.

use std::sync::Arc;

use pulse_core::model::{Account, AuthMethod};
use pulse_core::ports::MailSession;
use pulse_core::{CoreError, CoreResult};

use crate::SyncContext;

/// A lazily opened session. Use [`Self::session`] for each command and
/// pass its result through [`Self::after`].
pub(crate) struct Connection {
    ctx: Arc<SyncContext>,
    account: Account,
    session: Option<Box<dyn MailSession>>,
}

impl Connection {
    pub(crate) fn new(ctx: Arc<SyncContext>, account: Account) -> Self {
        Self {
            ctx,
            account,
            session: None,
        }
    }

    pub(crate) fn account(&self) -> &Account {
        &self.account
    }

    /// The open session, connecting and signing in first if needed. An
    /// OAuth token the server refuses is refreshed once
    /// (`CredentialService::refresh_now`) before `Auth` is returned.
    pub(crate) async fn session(&mut self) -> CoreResult<&mut dyn MailSession> {
        if self.session.is_none() {
            self.session = Some(connect(&self.ctx, &self.account).await?);
        }
        match self.session.as_deref_mut() {
            Some(session) => Ok(session),
            None => Err(CoreError::Network("not connected".into())),
        }
    }

    /// Passes `result` on, dropping the session after `Network` or when
    /// the session says the error ended it (`MailSession::is_closed`); the
    /// next command then connects again. A refusal keeps the session:
    /// reconnecting after each one would hammer a busy server.
    pub(crate) fn after<T>(&mut self, result: CoreResult<T>) -> CoreResult<T> {
        let closed = self.session.as_ref().is_some_and(|s| s.is_closed());
        if closed || matches!(result, Err(CoreError::Network(_))) {
            self.session = None;
        }
        result
    }

    /// Whether a session is open: `false` after an error ended it (see
    /// [`Self::after`]) or before the first command.
    pub(crate) fn is_open(&self) -> bool {
        self.session.is_some()
    }

    /// Logs out, if connected. Errors are ignored: the connection closes
    /// either way.
    pub(crate) async fn close(&mut self) {
        if let Some(mut session) = self.session.take() {
            let _ = session.logout().await;
        }
    }
}

/// Connects and signs in. A free function: `Connection` holds a session,
/// which is `Send` but not `Sync`, so `&Connection` cannot cross an await
/// in a spawned task.
async fn connect(ctx: &SyncContext, account: &Account) -> CoreResult<Box<dyn MailSession>> {
    let credentials = ctx.credentials.credentials(account).await?;
    match ctx.transport.connect(account, &credentials).await {
        Err(CoreError::Auth(_)) if matches!(account.auth, AuthMethod::OAuth2(_)) => {
            let fresh = ctx.credentials.refresh_now(account, &credentials).await?;
            ctx.transport.connect(account, &fresh).await
        }
        other => other,
    }
}
