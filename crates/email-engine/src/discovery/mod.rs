//! Finding the mail servers of an address (ADR 0018): the settings file
//! its domain publishes (Mozilla's *autoconfig* format), else the usual
//! host names, tried out.

mod config_file;
mod fetch;
mod probe;

use std::pin::pin;
use std::time::Duration;

use async_trait::async_trait;
use pulse_core::EmailAddress;
use pulse_core::model::MailServers;
use pulse_core::ports::ServerFinder;

use crate::TransportConfig;

/// The longest any step may take: a domain without a mail server often
/// has hosts that never answer.
const STEP_TIMEOUT: Duration = Duration::from_secs(5);

/// Looks for servers on the network. Holds no connection.
#[derive(Clone, Debug)]
pub struct ServerDiscovery {
    config: TransportConfig,
}

impl ServerDiscovery {
    /// A discovery that trusts what `config` trusts and waits no longer
    /// than a few seconds for any host.
    #[must_use]
    pub fn new(config: TransportConfig) -> Self {
        Self {
            config: TransportConfig {
                connect_timeout: config.connect_timeout.min(STEP_TIMEOUT),
                command_timeout: config.command_timeout.min(STEP_TIMEOUT),
                ..config
            },
        }
    }
}

#[async_trait]
impl ServerFinder for ServerDiscovery {
    async fn find(&self, address: &EmailAddress) -> Option<MailServers> {
        let domain = searchable(address.domain())?;
        let announced = async {
            let file = fetch::config_file(domain, &self.config).await?;
            config_file::parse(&file, address)
        };
        let answering = probe::servers(domain, &self.config);
        let found = prefer(announced, answering).await;
        tracing::debug!(found = found.is_some(), "mail servers looked for");
        found
    }
}

/// `domain`, if it is a public host name: what the user typed becomes part
/// of a URL and of host names. Not `localhost`, not an IP address.
fn searchable(domain: &str) -> Option<&str> {
    let name = domain
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '.');
    let top_level = domain.rsplit_once('.')?.1;
    let numeric = top_level.chars().all(|c| c.is_ascii_digit());
    (name && !numeric && domain.len() <= 253).then_some(domain)
}

/// Runs both; the result of `first` if it has one, however late, else that
/// of `second`.
async fn prefer<T>(
    first: impl Future<Output = Option<T>>,
    second: impl Future<Output = Option<T>>,
) -> Option<T> {
    let (mut first, mut second) = (pin!(first), pin!(second));
    tokio::select! {
        found = &mut first => match found {
            Some(found) => Some(found),
            None => second.await,
        },
        fallback = &mut second => first.await.or(fallback),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_host_names_are_searched() {
        for domain in ["pulse.example", "mail.pulse-1.example", "пример.example"] {
            assert_eq!(searchable(domain), Some(domain));
        }
        for domain in [
            "localhost",
            "127.0.0.1",
            "pulse.example/x",
            "pulse.example:80",
            "pulse.example?x",
            "a%2f.example",
        ] {
            assert_eq!(searchable(domain), None, "{domain}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_wins_even_if_it_is_late() {
        let after = |seconds, value: Option<u8>| async move {
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            value
        };
        assert_eq!(prefer(after(2, Some(1)), after(1, Some(2))).await, Some(1));
        assert_eq!(prefer(after(1, None), after(2, Some(2))).await, Some(2));
        assert_eq!(prefer(after(2, None), after(1, Some(2))).await, Some(2));
        assert_eq!(prefer(after(1, None), after(2, None)).await, None);
    }
}
