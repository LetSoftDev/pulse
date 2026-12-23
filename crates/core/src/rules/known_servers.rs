//! The servers of large mail services whose names do not follow from the
//! address (ADR 0018). Only facts the services document themselves.

use crate::model::{Endpoint, MailServers, ProviderKind, Security};

/// The service that serves an address domain: its IMAP host, and its SMTP
/// host with the port (465: TLS, 587: STARTTLS). IMAP is on 993 everywhere.
type Service = (&'static str, &'static str, u16);

const APPLE: Service = ("imap.mail.me.com", "smtp.mail.me.com", 587);
const YAHOO: Service = ("imap.mail.yahoo.com", "smtp.mail.yahoo.com", 465);
const AOL: Service = ("imap.aol.com", "smtp.aol.com", 465);
const MAIL_RU: Service = ("imap.mail.ru", "smtp.mail.ru", 465);
const YANDEX: Service = ("imap.yandex.ru", "smtp.yandex.ru", 465);
const RAMBLER: Service = ("imap.rambler.ru", "smtp.rambler.ru", 465);
const FASTMAIL: Service = ("imap.fastmail.com", "smtp.fastmail.com", 465);
const GMX: Service = ("imap.gmx.com", "mail.gmx.com", 465);
const GMX_NET: Service = ("imap.gmx.net", "mail.gmx.net", 465);
const ZOHO: Service = ("imap.zoho.com", "smtp.zoho.com", 465);

/// The servers of `domain` if it is one of a large service's.
#[must_use]
pub fn known_servers(domain: &str) -> Option<MailServers> {
    let service = match domain {
        "gmail.com" | "googlemail.com" => return preset(ProviderKind::Gmail),
        "outlook.com" | "hotmail.com" | "live.com" | "msn.com" => {
            return preset(ProviderKind::Outlook);
        }
        "icloud.com" | "me.com" | "mac.com" => APPLE,
        "yahoo.com" | "ymail.com" | "rocketmail.com" => YAHOO,
        "aol.com" => AOL,
        "mail.ru" | "inbox.ru" | "list.ru" | "bk.ru" | "internet.ru" => MAIL_RU,
        "yandex.ru" | "yandex.com" | "yandex.by" | "yandex.kz" | "ya.ru" => YANDEX,
        "rambler.ru" | "lenta.ru" | "autorambler.ru" | "myrambler.ru" | "ro.ru" => RAMBLER,
        "fastmail.com" | "fastmail.fm" => FASTMAIL,
        "gmx.com" => GMX,
        "gmx.net" | "gmx.de" | "gmx.at" | "gmx.ch" => GMX_NET,
        "zoho.com" | "zohomail.com" => ZOHO,
        _ => return None,
    };
    let (imap, smtp, smtp_port) = service;
    let endpoint = |host: &str, port| Endpoint {
        host: host.to_owned(),
        port,
        security: if port == 587 {
            Security::StartTls
        } else {
            Security::Tls
        },
    };
    Some(MailServers {
        imap: endpoint(imap, 993),
        smtp: endpoint(smtp, smtp_port),
        login: None,
    })
}

fn preset(provider: ProviderKind) -> Option<MailServers> {
    provider.preset().map(|preset| MailServers {
        imap: preset.imap,
        smtp: preset.smtp,
        login: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_is_known_by_each_of_its_domains() {
        for domain in ["icloud.com", "me.com"] {
            let servers = known_servers(domain).unwrap();
            assert_eq!(servers.imap.host, "imap.mail.me.com");
            assert_eq!(servers.smtp.port, 587);
            assert_eq!(servers.smtp.security, Security::StartTls);
        }
        let gmail = known_servers("gmail.com").unwrap();
        assert_eq!(gmail.imap.host, "imap.gmail.com");
        assert_eq!(known_servers("pulse.example"), None);
        assert_eq!(known_servers("mail.icloud.com"), None);
    }
}
