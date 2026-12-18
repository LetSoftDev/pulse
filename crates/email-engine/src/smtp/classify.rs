//! SMTP failures that sent nothing. Before the transaction (connect, TLS,
//! sign-in) they are errors of `send`; during it, up to the end of DATA,
//! they are `Transient` (a retry may work) or `Permanent` (it will not).

use pulse_core::model::SendOutcome;

use crate::EmailError;

/// Classifies a failure to connect, secure the connection or sign in.
/// The transaction never started: the caller reports an error, not an
/// outcome (ADR 0007).
pub(crate) fn connect_error(error: &mail_send::Error) -> EmailError {
    use mail_send::Error as E;
    let temporary = |code: u16| (400..500).contains(&code);
    match error {
        E::Io(io) => EmailError::from_io(io),
        E::Timeout => EmailError::Timeout,
        E::Tls(tls) if matches!(**tls, rustls::Error::InvalidCertificate(_)) => {
            EmailError::UntrustedCertificate
        }
        E::Tls(_) => EmailError::Tls,
        E::MissingStartTls => EmailError::NoStartTls,
        E::AuthenticationFailed(reply) | E::UnexpectedReply(reply) if temporary(reply.code()) => {
            EmailError::ServerBusy
        }
        E::AuthenticationFailed(_) => EmailError::AuthFailed,
        E::UnexpectedReply(_) => EmailError::Refused,
        E::UnsupportedAuthMechanism | E::MissingCredentials | E::Auth(_) => {
            EmailError::NoSignInMethod
        }
        E::InvalidTLSName => EmailError::InvalidHost,
        E::UnparseableReply | E::Base64(_) | E::MissingMailFrom | E::MissingRcptTo => {
            EmailError::Malformed
        }
    }
}

/// Classifies a `mail-send` error raised during the transaction, before
/// the end-of-data marker. (The TLS and sign-in arms cannot happen there;
/// the match is exhaustive so a new `mail-send` variant breaks the build.)
pub(crate) fn before_data(error: &mail_send::Error) -> SendOutcome {
    use mail_send::Error as E;
    match error {
        E::UnexpectedReply(reply) | E::AuthenticationFailed(reply) => {
            by_code(reply.code(), &reply.to_string())
        }
        E::Tls(tls) if matches!(**tls, rustls::Error::InvalidCertificate(_)) => {
            SendOutcome::Permanent("the mail server's certificate is not trusted".into())
        }
        E::MissingStartTls => {
            SendOutcome::Permanent("the mail server does not offer STARTTLS".into())
        }
        E::UnsupportedAuthMechanism | E::MissingCredentials | E::Auth(_) => {
            SendOutcome::Permanent("the mail server offers no supported sign-in method".into())
        }
        E::InvalidTLSName => {
            SendOutcome::Permanent("the mail server's host name is invalid".into())
        }
        E::MissingMailFrom | E::MissingRcptTo => {
            SendOutcome::Permanent("the message has no sender or recipient".into())
        }
        E::Io(_) | E::Timeout | E::UnparseableReply | E::Tls(_) | E::Base64(_) => {
            SendOutcome::Transient("the connection failed before the message was sent".into())
        }
    }
}

/// A server reply by its code. The reply text is kept: it is shown to the
/// user and stored as the outbox job's error, never logged.
pub(crate) fn by_code(code: u16, reply: &str) -> SendOutcome {
    match code {
        400..=499 => SendOutcome::Transient(reply.to_owned()),
        500..=599 => SendOutcome::Permanent(reply.to_owned()),
        _ => SendOutcome::Transient(format!(
            "unexpected reply {code} before the message was sent"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_errors_are_classified() {
        assert!(matches!(
            by_code(451, "451 later"),
            SendOutcome::Transient(_)
        ));
        assert!(matches!(by_code(554, "554 no"), SendOutcome::Permanent(_)));
        assert!(matches!(
            before_data(&mail_send::Error::Timeout),
            SendOutcome::Transient(_)
        ));
        assert!(matches!(
            before_data(&mail_send::Error::MissingStartTls),
            SendOutcome::Permanent(_)
        ));
        let untrusted = mail_send::Error::Tls(Box::new(rustls::Error::InvalidCertificate(
            rustls::CertificateError::UnknownIssuer,
        )));
        assert!(matches!(before_data(&untrusted), SendOutcome::Permanent(_)));
    }

    #[test]
    fn connect_failures_are_errors_by_cause() {
        let untrusted = mail_send::Error::Tls(Box::new(rustls::Error::InvalidCertificate(
            rustls::CertificateError::UnknownIssuer,
        )));
        assert!(matches!(
            connect_error(&untrusted),
            EmailError::UntrustedCertificate
        ));
        let cut = mail_send::Error::Tls(Box::new(rustls::Error::HandshakeNotComplete));
        assert!(matches!(connect_error(&cut), EmailError::Tls));
        assert!(matches!(
            connect_error(&mail_send::Error::Timeout),
            EmailError::Timeout
        ));
        assert!(matches!(
            connect_error(&mail_send::Error::MissingStartTls),
            EmailError::NoStartTls
        ));
    }
}
