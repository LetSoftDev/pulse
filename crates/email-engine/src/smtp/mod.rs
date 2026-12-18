//! SMTP submission (spec §5): connect and authenticate with `mail-send`,
//! then run the transaction ourselves so every failure is classified
//! (ADR 0007).

mod classify;
mod connect;
mod submit;

use pulse_core::model::{Credentials, Endpoint, Envelope, SendOutcome};

use crate::{EmailError, TransportConfig};

/// Sends one message over a new connection. An error means the
/// transaction never started; otherwise its result is classified.
pub(crate) async fn send(
    endpoint: &Endpoint,
    login: &str,
    credentials: &Credentials,
    envelope: &Envelope,
    mime: &[u8],
    config: &TransportConfig,
) -> Result<SendOutcome, EmailError> {
    let mut client = connect::connect(endpoint, login, credentials, config).await?;
    Ok(submit::submit(&mut client, envelope, mime, config).await)
}
