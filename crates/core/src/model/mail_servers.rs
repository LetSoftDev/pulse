//! The servers of a mailbox, as found from its address (ADR 0018).

use std::fmt;

use super::Endpoint;

/// Where an address's mail is read and sent.
///
/// `Debug` hides the login; [`Endpoint`] hides its host.
#[derive(Clone, PartialEq, Eq)]
pub struct MailServers {
    /// The IMAP server.
    pub imap: Endpoint,
    /// The SMTP server.
    pub smtp: Endpoint,
    /// The user name, when it is not the address.
    pub login: Option<String>,
}

impl MailServers {
    /// Whether both servers belong to `domain`: it is their own name, or
    /// they are under it.
    #[must_use]
    pub fn are_within(&self, domain: &str) -> bool {
        [&self.imap, &self.smtp].into_iter().all(|server| {
            let host = server.host.trim_end_matches('.').to_lowercase();
            host.strip_suffix(&domain.to_lowercase())
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        })
    }
}

impl fmt::Debug for MailServers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailServers")
            .field("imap", &self.imap)
            .field("smtp", &self.smtp)
            .field("login", &self.login.is_some())
            .finish()
    }
}

/// Servers found for an address, and whether the user should look at them
/// before a password goes there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundServers {
    /// The servers.
    pub servers: MailServers,
    /// They belong neither to the address's own domain nor to a service
    /// Pulse knows.
    pub confirm: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Security;

    fn servers(imap: &str, smtp: &str) -> MailServers {
        let endpoint = |host: &str| Endpoint {
            host: host.into(),
            port: 993,
            security: Security::Tls,
        };
        MailServers {
            imap: endpoint(imap),
            smtp: endpoint(smtp),
            login: Some("anna".into()),
        }
    }

    #[test]
    fn only_a_domains_own_hosts_are_within_it() {
        let within = |imap, smtp| servers(imap, smtp).are_within("pulse.example");
        assert!(within("imap.pulse.example", "Pulse.example."));
        assert!(!within("imap.pulse.example", "smtp.host.example"));
        assert!(!within("evilpulse.example", "smtp.pulse.example"));
        assert!(!within("pulse.example.host.example", "smtp.pulse.example"));
    }

    #[test]
    fn debug_shows_no_host_and_no_login() {
        let text = format!("{:?}", servers("imap.pulse.example", "smtp.pulse.example"));
        assert!(!text.contains("pulse.example"), "{text}");
        assert!(!text.contains("anna"), "{text}");
    }
}
