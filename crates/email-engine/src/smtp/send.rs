//! One message over one new SMTP connection.

use pulse_core::model::{Credentials, Endpoint, Envelope, SendOutcome};
use pulse_core::ports::SendAttempt;

use super::{connect, submit};
use crate::{EmailError, TransportConfig};

/// Sends one message over a new connection. An error means the
/// transaction never started; otherwise its result is classified.
pub(crate) async fn send(
    endpoint: &Endpoint,
    login: &str,
    credentials: &Credentials,
    envelope: &Envelope,
    mime: &[u8],
    attempt: &SendAttempt,
    config: &TransportConfig,
) -> Result<SendOutcome, EmailError> {
    let mut client = connect::connect(endpoint, login, credentials, config).await?;
    Ok(submit::submit(&mut client, envelope, mime, attempt, config).await)
}
