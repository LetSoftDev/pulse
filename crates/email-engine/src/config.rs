//! How `pulse-email` connects: whom to trust and how long to wait.

use std::time::Duration;

use crate::TlsTrust;

/// Connection settings shared by IMAP and SMTP.
#[derive(Clone, Debug)]
pub struct TransportConfig {
    /// Which server certificates are accepted.
    pub trust: TlsTrust,
    /// TCP connect plus TLS handshake.
    pub connect_timeout: Duration,
    /// One IMAP command, or one SMTP command and its reply
    /// (RFC 5321 §4.5.3.2: 5 minutes).
    pub command_timeout: Duration,
    /// The reply to SMTP's end of DATA (RFC 5321 §4.5.3.2: 10 minutes).
    /// Past it the send is `Unknown`.
    pub data_end_timeout: Duration,
}

impl Default for TransportConfig {
    /// The OS trust store and RFC 5321's timeouts.
    fn default() -> Self {
        Self {
            trust: TlsTrust::Platform,
            connect_timeout: Duration::from_secs(30),
            command_timeout: Duration::from_secs(5 * 60),
            data_end_timeout: Duration::from_secs(10 * 60),
        }
    }
}
