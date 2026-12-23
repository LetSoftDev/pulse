//! The mail servers for a new account's address (ADR 0018).

use crate::model::FoundServers;
use crate::ports::ServerFinder;
use crate::rules::known_servers;
use crate::{CoreResult, EmailAddress};

/// See [`Pulse::find_servers`](crate::facade::Pulse::find_servers).
pub async fn find_servers(
    finder: &dyn ServerFinder,
    address: &str,
) -> CoreResult<Option<FoundServers>> {
    let address = EmailAddress::parse(address)?;
    if let Some(servers) = known_servers(address.domain()) {
        return Ok(Some(FoundServers {
            servers,
            confirm: false,
        }));
    }
    let found = finder.find(&address).await;
    Ok(found.map(|servers| FoundServers {
        confirm: !servers.are_within(address.domain()),
        servers,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CoreError;
    use crate::testing::{FakeServerFinder, mail_servers};

    #[tokio::test]
    async fn a_known_service_needs_no_network() {
        let finder = FakeServerFinder::new();
        let found = find_servers(&finder, "anna@icloud.com").await.unwrap();
        assert!(!found.unwrap().confirm);
        assert_eq!(finder.asked(), 0);
    }

    /// A domain may name servers of another company. That is usual, but
    /// the password goes there, so the user sees it first.
    #[tokio::test]
    async fn servers_outside_the_domain_are_to_be_confirmed() {
        let finder = FakeServerFinder::new();
        for (host, confirm) in [("pulse.example", false), ("hosting.example", true)] {
            finder.announce("pulse.example", mail_servers(host));
            let found = find_servers(&finder, "anna@pulse.example").await.unwrap();
            assert_eq!(found.unwrap().confirm, confirm, "{host}");
        }
    }

    #[tokio::test]
    async fn an_unknown_domain_and_a_bad_address() {
        let finder = FakeServerFinder::new();
        let none = find_servers(&finder, "anna@studio.example").await;
        assert_eq!(none.unwrap(), None);
        let bad = find_servers(&finder, "anna").await;
        assert!(matches!(bad, Err(CoreError::Validation(_))));
    }
}
