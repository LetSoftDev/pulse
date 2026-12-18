//! Server settings of the providers Pulse knows (spec FR-01). Pure data:
//! the add-account screen fills them in so the user types only an address.

use super::{Endpoint, ProviderKind, Security};

/// The IMAP and SMTP servers of a provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerPreset {
    /// Where mail is read.
    pub imap: Endpoint,
    /// Where mail is submitted.
    pub smtp: Endpoint,
}

impl ProviderKind {
    /// The provider's servers; `None` for `Generic`, whose servers the user
    /// enters. Documented by the providers for OAuth clients:
    /// Gmail <https://developers.google.com/gmail/imap/imap-smtp>,
    /// Outlook <https://learn.microsoft.com/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth>.
    #[must_use]
    pub fn preset(self) -> Option<ServerPreset> {
        let endpoint = |host: &str, port, security| Endpoint {
            host: host.to_owned(),
            port,
            security,
        };
        match self {
            Self::Gmail => Some(ServerPreset {
                imap: endpoint("imap.gmail.com", 993, Security::Tls),
                smtp: endpoint("smtp.gmail.com", 465, Security::Tls),
            }),
            Self::Outlook => Some(ServerPreset {
                imap: endpoint("outlook.office365.com", 993, Security::Tls),
                smtp: endpoint("smtp.office365.com", 587, Security::StartTls),
            }),
            Self::Generic => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_providers_have_tls_servers_and_generic_has_none() {
        for provider in [ProviderKind::Gmail, ProviderKind::Outlook] {
            let preset = provider.preset().unwrap();
            assert_eq!(preset.imap.port, 993);
            assert_eq!(preset.imap.security, Security::Tls);
            assert!(preset.smtp.port == 465 || preset.smtp.security == Security::StartTls);
        }
        assert_eq!(ProviderKind::Generic.preset(), None);
    }
}
