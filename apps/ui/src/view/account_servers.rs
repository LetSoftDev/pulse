//! The servers of the add-account form: the usual names for the address
//! (plan U12), what a search found (ADR 0018), and what the user typed,
//! which always stays.

use pulse_core::EmailAddress;
use pulse_core::model::{Endpoint, FoundServers, MailServers, ProviderKind, Security};

use super::account_form::AccountForm;

impl AccountForm {
    /// Changes the address. What Pulse filled in for the old one is
    /// emptied, so the new one gets its own; what the user typed stays.
    pub(super) fn set_address(&mut self, value: String) {
        let old = self.suggested();
        self.address = value;
        self.found = None;
        let Some(old) = old else { return };
        let empty = Self::for_provider(self.provider);
        if self.imap_host == old.imap.host {
            self.imap_host.clear();
            if is_port(&self.imap_port, self.imap_security, &old.imap) {
                self.imap_port = empty.imap_port;
                self.imap_security = empty.imap_security;
            }
        }
        if self.smtp_host == old.smtp.host {
            self.smtp_host.clear();
            if is_port(&self.smtp_port, self.smtp_security, &old.smtp) {
                self.smtp_port = empty.smtp_port;
                self.smtp_security = empty.smtp_security;
            }
        }
        if old.login.is_some_and(|login| login == self.login) {
            self.login.clear();
        }
    }

    /// Fills empty host fields for another server: with the hosts found,
    /// else with the usual names (`imap.<domain>`, `smtp.<domain>`). Never
    /// overwrites what the user typed.
    pub fn suggest_servers(&mut self) {
        let Some(servers) = self.suggested() else {
            return;
        };
        if self.imap_host.trim().is_empty() {
            self.imap_host = servers.imap.host;
        }
        if self.smtp_host.trim().is_empty() {
            self.smtp_host = servers.smtp.host;
        }
    }

    /// Whether to look for the address's servers: none are found yet, and
    /// the user has typed none. After a search in vain it is worth another
    /// try: the network may have been down.
    #[must_use]
    pub fn wants_search(&self) -> bool {
        let Some(usual) = self.usual_servers().filter(|_| self.found.is_none()) else {
            return false;
        };
        let empty = Self::for_provider(self.provider);
        let host = |typed: &str, usual: &str| typed.trim().is_empty() || typed == usual;
        host(&self.imap_host, &usual.imap.host)
            && host(&self.smtp_host, &usual.smtp.host)
            && (&self.imap_port, self.imap_security) == (&empty.imap_port, empty.imap_security)
            && (&self.smtp_port, self.smtp_security) == (&empty.smtp_port, empty.smtp_security)
    }

    /// Whether a search found the servers of the address.
    #[must_use]
    pub const fn has_found_servers(&self) -> bool {
        self.found.is_some()
    }

    /// Puts what a search `found` in place of the usual names, unless the
    /// user typed servers meanwhile. Returns whether the user should look
    /// at them before the password goes there.
    pub fn apply_search(&mut self, found: Option<FoundServers>) -> bool {
        let found = found.filter(|_| self.wants_search());
        let Some(FoundServers { servers, confirm }) = found else {
            return false;
        };
        self.imap_host.clone_from(&servers.imap.host);
        self.imap_port = servers.imap.port.to_string();
        self.imap_security = servers.imap.security;
        self.smtp_host.clone_from(&servers.smtp.host);
        self.smtp_port = servers.smtp.port.to_string();
        self.smtp_security = servers.smtp.security;
        if self.login.trim().is_empty() {
            self.login = servers.login.clone().unwrap_or_default();
        }
        self.found = Some(servers);
        confirm
    }

    /// The IMAP and SMTP hosts signing in would use now, suggested ones
    /// included; `None` while one is missing.
    #[must_use]
    pub fn servers(&self) -> Option<(String, String)> {
        let mut form = self.clone();
        form.suggest_servers();
        let hosts = (form.imap_host.trim(), form.smtp_host.trim());
        (!hosts.0.is_empty() && !hosts.1.is_empty())
            .then(|| (hosts.0.to_owned(), hosts.1.to_owned()))
    }

    /// What Pulse has for the address.
    fn suggested(&self) -> Option<MailServers> {
        self.found.clone().or_else(|| self.usual_servers())
    }

    fn usual_servers(&self) -> Option<MailServers> {
        if self.provider != ProviderKind::Generic {
            return None;
        }
        let address = EmailAddress::parse(self.address.trim()).ok()?;
        let endpoint = |name: &str, port| Endpoint {
            host: format!("{name}.{}", address.domain()),
            port,
            security: Security::Tls,
        };
        Some(MailServers {
            imap: endpoint("imap", 993),
            smtp: endpoint("smtp", 465),
            login: None,
        })
    }
}

/// Whether the typed `port` and `security` are those of `server`.
fn is_port(port: &str, security: Security, server: &Endpoint) -> bool {
    port == server.port.to_string() && security == server.security
}

#[cfg(test)]
#[path = "account_servers_tests.rs"]
mod tests;
