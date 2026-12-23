//! Trying the usual host names of a domain: which of them greet as a mail
//! server, over TLS with a certificate in their name. Nothing is sent but
//! the protocol's own hello.

use futures_util::stream::{FuturesOrdered, StreamExt};
use pulse_core::model::{Endpoint, MailServers, Security};

use crate::{TransportConfig, imap, smtp};

/// The IMAP and SMTP servers that answer under `domain`'s usual names.
pub(super) async fn servers(domain: &str, config: &TransportConfig) -> Option<MailServers> {
    // Each try owns what it needs: futures that borrow it are not `Send`
    // inside `FuturesOrdered`.
    let imap = candidates("imap", domain, (993, 143))
        .into_iter()
        .map(|endpoint| {
            let config = config.clone();
            async move {
                imap::greet(&endpoint, &config)
                    .await
                    .is_ok()
                    .then_some(endpoint)
            }
        });
    let smtp = candidates("smtp", domain, (465, 587))
        .into_iter()
        .map(|endpoint| {
            let config = config.clone();
            async move {
                smtp::greet(&endpoint, &config)
                    .await
                    .is_ok()
                    .then_some(endpoint)
            }
        });
    let (imap, smtp) = tokio::join!(first(imap), first(smtp));
    Some(MailServers {
        imap: imap?,
        smtp: smtp?,
        login: None,
    })
}

/// `<protocol>.<domain>`, `mail.<domain>` and the domain itself, each with
/// implicit TLS first (RFC 8314), then with STARTTLS.
fn candidates(protocol: &str, domain: &str, (tls, start_tls): (u16, u16)) -> Vec<Endpoint> {
    let hosts = [
        format!("{protocol}.{domain}"),
        format!("mail.{domain}"),
        domain.to_owned(),
    ];
    let kinds = [(tls, Security::Tls), (start_tls, Security::StartTls)];
    hosts
        .into_iter()
        .flat_map(|host| {
            kinds.map(|(port, security)| Endpoint {
                host: host.clone(),
                port,
                security,
            })
        })
        .collect()
}

/// The first of `tries`, in their order, that has a result; all run at once.
async fn first<T>(tries: impl Iterator<Item = impl Future<Output = Option<T>>>) -> Option<T> {
    let mut answers: FuturesOrdered<_> = tries.collect();
    while let Some(answer) = answers.next().await {
        if answer.is_some() {
            return answer;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_protocols_own_name_with_tls_comes_first() {
        let all = candidates("imap", "pulse.example", (993, 143));
        let named: Vec<_> = all
            .iter()
            .map(|endpoint| (endpoint.host.as_str(), endpoint.port))
            .collect();
        assert_eq!(
            named,
            [
                ("imap.pulse.example", 993),
                ("imap.pulse.example", 143),
                ("mail.pulse.example", 993),
                ("mail.pulse.example", 143),
                ("pulse.example", 993),
                ("pulse.example", 143),
            ]
        );
        assert_eq!(all[1].security, Security::StartTls);
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_in_order_that_answers_is_taken() {
        let answers = [(1, None), (3, Some("preferred")), (2, Some("faster"))];
        let tries = answers.map(|(seconds, answer)| async move {
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            answer
        });
        assert_eq!(first(tries.into_iter()).await, Some("preferred"));
        let none = [async { None::<&str> }];
        assert_eq!(first(none.into_iter()).await, None);
    }
}
