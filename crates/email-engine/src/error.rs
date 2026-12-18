//! Errors of `pulse-email`, and how they reach the UI.
//!
//! No variant keeps a server reply, an `io::Error` message or a protocol
//! crate's error: async-imap puts raw server bytes into its parse errors
//! and server text into `No`/`Bad`, which can hold addresses and subjects
//! (`docs/ENGINEERING.md` §2). IMAP's and SMTP's own mappings are in
//! `imap/error.rs` and `smtp/classify.rs`.
//!
//! One rule for both protocols: a certificate failure is final
//! (`Protocol`), any other TLS failure is transient (`Network`).

use std::io;

use pulse_core::CoreError;

/// What went wrong talking to a mail server.
#[derive(Debug, thiserror::Error)]
pub enum EmailError {
    /// The host could not be reached (DNS, refused, unreachable).
    #[error("the mail server could not be reached")]
    Unreachable,
    /// The connection broke.
    #[error("the connection to the mail server was lost")]
    ConnectionLost,
    /// The server did not answer in time.
    #[error("the mail server did not answer in time")]
    Timeout,
    /// An earlier failure closed this session.
    #[error("the mail session is closed")]
    SessionClosed,
    /// The server's certificate is not trusted.
    #[error("the mail server's certificate is not trusted")]
    UntrustedCertificate,
    /// The TLS handshake failed for a reason other than the certificate
    /// (often a connection cut mid-handshake), or TLS could not be set up.
    #[error("a secure connection to the mail server failed")]
    Tls,
    /// The server does not offer STARTTLS on a STARTTLS endpoint.
    #[error("the mail server does not offer STARTTLS")]
    NoStartTls,
    /// The host name is not a valid DNS name or IP address.
    #[error("the mail server's host name is invalid")]
    InvalidHost,
    /// The server is temporarily unable to serve the request (an SMTP 4xx
    /// before the transaction, an IMAP `[UNAVAILABLE]`, `[INUSE]`,
    /// `[LIMIT]` or `[SERVERBUG]`).
    #[error("the mail server is busy; try again later")]
    ServerBusy,
    /// The server offers no sign-in method Pulse supports.
    #[error("the mail server offers no supported sign-in method")]
    NoSignInMethod,
    /// The server refused the credentials.
    #[error("the mail server refused the credentials")]
    AuthFailed,
    /// The server refused a command (IMAP `NO`/`BAD`).
    #[error("the mail server refused a command")]
    Refused,
    /// The server's answer could not be understood.
    #[error("the mail server answered something unexpected")]
    Malformed,
    /// The folder does not exist.
    #[error("the folder does not exist")]
    NoSuchFolder,
    /// The folder's UIDVALIDITY is not the one given: its UIDs are void.
    #[error("the folder was rebuilt on the server")]
    UidValidityChanged,
    /// The message or part is not on the server.
    #[error("the message is not on the server")]
    MessageNotFound,
    /// An argument cannot be sent (fixed text naming which).
    #[error("invalid request: {0}")]
    InvalidInput(&'static str),
}

impl EmailError {
    /// Classifies an I/O error by its kind and TLS cause only; the message
    /// is never read (async-imap's carry raw server bytes).
    pub(crate) fn from_io(error: &io::Error) -> Self {
        let tls = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>());
        match tls {
            Some(rustls::Error::InvalidCertificate(_)) => return Self::UntrustedCertificate,
            Some(_) => return Self::Tls,
            None => {}
        }
        match error.kind() {
            io::ErrorKind::TimedOut => Self::Timeout,
            io::ErrorKind::ConnectionRefused
            | io::ErrorKind::HostUnreachable
            | io::ErrorKind::NetworkUnreachable
            | io::ErrorKind::AddrNotAvailable
            | io::ErrorKind::NotFound => Self::Unreachable,
            io::ErrorKind::InvalidData => Self::Malformed,
            _ => Self::ConnectionLost,
        }
    }
}

impl From<EmailError> for CoreError {
    fn from(error: EmailError) -> Self {
        let message = error.to_string();
        match error {
            EmailError::Unreachable
            | EmailError::ConnectionLost
            | EmailError::Timeout
            | EmailError::SessionClosed
            | EmailError::ServerBusy
            // Not the certificate: a cut or garbled handshake, worth a
            // retry. A certificate failure is final (ADR 0007).
            | EmailError::Tls => Self::Network(message),
            EmailError::AuthFailed => Self::Auth(message),
            EmailError::UntrustedCertificate
            | EmailError::NoStartTls
            | EmailError::NoSignInMethod
            | EmailError::Refused
            | EmailError::Malformed => Self::Protocol(message),
            EmailError::NoSuchFolder
            | EmailError::UidValidityChanged
            | EmailError::MessageNotFound => Self::NotFound(message),
            EmailError::InvalidHost | EmailError::InvalidInput(_) => Self::Validation(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_tell_the_ui_what_to_do() {
        assert!(CoreError::from(EmailError::Timeout).is_transient());
        assert!(matches!(
            CoreError::from(EmailError::AuthFailed),
            CoreError::Auth(_)
        ));
        assert!(matches!(
            CoreError::from(EmailError::UntrustedCertificate),
            CoreError::Protocol(_)
        ));
        assert!(matches!(
            CoreError::from(EmailError::UidValidityChanged),
            CoreError::NotFound(_)
        ));
        assert!(matches!(
            CoreError::from(EmailError::InvalidInput("x")),
            CoreError::Validation(_)
        ));
    }

    #[test]
    fn an_untrusted_certificate_is_recognised_inside_an_io_error() {
        let error = io::Error::new(
            io::ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer),
        );
        assert!(matches!(
            EmailError::from_io(&error),
            EmailError::UntrustedCertificate
        ));
        assert!(matches!(
            EmailError::from_io(&io::ErrorKind::ConnectionRefused.into()),
            EmailError::Unreachable
        ));
    }

    #[test]
    fn only_certificate_failures_are_final() {
        assert!(CoreError::from(EmailError::Tls).is_transient());
        assert!(!CoreError::from(EmailError::UntrustedCertificate).is_transient());
        assert!(CoreError::from(EmailError::ServerBusy).is_transient());
    }
}
