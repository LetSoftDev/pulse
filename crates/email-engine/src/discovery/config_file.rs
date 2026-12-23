//! Reading the settings file a mail service publishes
//! (<https://wiki.mozilla.org/Thunderbird:Autoconfiguration:ConfigFileFormat>).
//!
//! The file is small, simple XML from an unknown server. `html5ever`'s
//! tokenizer reads it: it takes any input without failing and is already
//! part of Pulse. It lowercases names, which the format allows for.

use std::cell::RefCell;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use pulse_core::EmailAddress;
use pulse_core::model::{Endpoint, MailServers, Security};

/// The longest value read: longer ones are no host and no login.
const MAX_VALUE: usize = 253;

/// The servers `file` names for `address`: of each kind the first that is
/// reached over TLS with a password, as the format orders them by
/// preference. `None` if one is missing.
pub(super) fn parse(file: &str, address: &EmailAddress) -> Option<MailServers> {
    let servers = read(file);
    let first = |kind| {
        servers
            .iter()
            .filter(|server| server.kind == kind && server.takes_password())
            .find_map(|server| Some((server.endpoint(address)?, server)))
    };
    let (imap, incoming) = first(Kind::Imap)?;
    let (smtp, _) = first(Kind::Smtp)?;
    Some(MailServers {
        imap,
        smtp,
        login: incoming.login(address),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Imap,
    Smtp,
}

/// One `<incomingServer>` or `<outgoingServer>`, as written.
#[derive(Debug)]
struct Server {
    kind: Kind,
    host: String,
    port: String,
    socket: String,
    login: String,
    /// The sign-in methods it takes; empty if not said.
    methods: Vec<String>,
}

impl Server {
    fn takes_password(&self) -> bool {
        let password = |method: &String| {
            let method = method.to_ascii_lowercase();
            method.starts_with("password-") || method == "plain" || method == "secure"
        };
        self.methods.is_empty() || self.methods.iter().any(password)
    }

    /// `None` for a server without TLS or with no usable host or port.
    fn endpoint(&self, address: &EmailAddress) -> Option<Endpoint> {
        let security = match self.socket.to_ascii_uppercase().as_str() {
            "SSL" => Security::Tls,
            "STARTTLS" => Security::StartTls,
            _ => return None,
        };
        let host = fill(&self.host, address);
        let named = !host.is_empty()
            && host.len() <= MAX_VALUE
            && host
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '.');
        let port = self.port.parse().ok().filter(|port| *port != 0)?;
        named.then_some(Endpoint {
            host,
            port,
            security,
        })
    }

    /// The user name, unless it is the address or not usable.
    fn login(&self, address: &EmailAddress) -> Option<String> {
        let login = fill(&self.login, address);
        let usable = !login.is_empty() && !login.contains(char::is_control);
        (usable && !login.eq_ignore_ascii_case(address.as_str())).then_some(login)
    }
}

/// `value` with the format's placeholders filled in.
fn fill(value: &str, address: &EmailAddress) -> String {
    value
        .replace("%EMAILADDRESS%", address.as_str())
        .replace("%EMAILLOCALPART%", address.local_part())
        .replace("%EMAILDOMAIN%", address.domain())
}

fn read(file: &str) -> Vec<Server> {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(file));
    let tokenizer = Tokenizer::new(Reader::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.into_inner().servers
}

/// Collects the servers from the tokens.
#[derive(Default)]
struct Reader(RefCell<Reading>);

#[derive(Default)]
struct Reading {
    servers: Vec<Server>,
    current: Option<Server>,
    /// The text since the last tag.
    text: String,
}

impl TokenSink for Reader {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut reading = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) if tag.kind == TagKind::StartTag => reading.start(&tag),
            Token::TagToken(tag) => reading.end(&tag.name),
            Token::CharacterTokens(text) if reading.text.len() <= MAX_VALUE => {
                reading.text.push_str(&text);
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

impl Reading {
    fn start(&mut self, tag: &Tag) {
        self.text.clear();
        let is = |kind: &str| {
            tag.attrs
                .iter()
                .any(|a| &*a.name.local == "type" && a.value.eq_ignore_ascii_case(kind))
        };
        let kind = match &*tag.name {
            "incomingserver" if is("imap") => Kind::Imap,
            "outgoingserver" if is("smtp") => Kind::Smtp,
            // POP3, Exchange: not read.
            "incomingserver" | "outgoingserver" => {
                self.current = None;
                return;
            }
            _ => return,
        };
        self.current = Some(Server {
            kind,
            host: String::new(),
            port: String::new(),
            socket: String::new(),
            login: String::new(),
            methods: Vec::new(),
        });
    }

    fn end(&mut self, name: &str) {
        let text = std::mem::take(&mut self.text);
        let value = || text.trim().to_owned();
        if matches!(name, "incomingserver" | "outgoingserver") {
            self.servers.extend(self.current.take());
            return;
        }
        let Some(server) = &mut self.current else {
            return;
        };
        match name {
            "hostname" => server.host = value(),
            "port" => server.port = value(),
            "sockettype" => server.socket = value(),
            "username" => server.login = value(),
            "authentication" => server.methods.push(value()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_core::testing::fixtures::addr;

    /// A file as services publish it, with POP3 first.
    const FILE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<clientConfig version="1.1">
  <emailProvider id="pulse.example">
    <domain>pulse.example</domain>
    <incomingServer type="pop3">
      <hostname>pop.host.example</hostname><port>995</port>
      <socketType>SSL</socketType><username>pop</username>
    </incomingServer>
    <incomingServer type="imap">
      <hostname>plain.host.example</hostname><port>143</port>
      <socketType>plain</socketType><username>plain</username>
    </incomingServer>
    <incomingServer type="imap">
      <hostname>oauth.host.example</hostname><port>993</port>
      <socketType>SSL</socketType><authentication>OAuth2</authentication>
    </incomingServer>
    <incomingServer type="imap">
      <hostname> imap.%EMAILDOMAIN% </hostname><port>993</port>
      <socketType>SSL</socketType><username>%EMAILLOCALPART%</username>
      <authentication>OAuth2</authentication>
      <authentication>password-cleartext</authentication>
    </incomingServer>
    <outgoingServer type="smtp">
      <hostname>smtp.host.example</hostname><port>587</port>
      <socketType>STARTTLS</socketType><username>%EMAILADDRESS%</username>
    </outgoingServer>
  </emailProvider>
</clientConfig>"#;

    #[test]
    fn the_first_servers_with_tls_and_a_password_are_taken() {
        let servers = parse(FILE, &addr("anna@pulse.example")).unwrap();
        assert_eq!(servers.imap.host, "imap.pulse.example");
        assert_eq!(servers.imap.port, 993);
        assert_eq!(servers.imap.security, Security::Tls);
        assert_eq!(servers.smtp.host, "smtp.host.example");
        assert_eq!(servers.smtp.port, 587);
        assert_eq!(servers.smtp.security, Security::StartTls);
        assert_eq!(servers.login.as_deref(), Some("anna"));
    }

    #[test]
    fn the_address_as_login_is_no_login_of_its_own() {
        let file = FILE.replace("%EMAILLOCALPART%", "%EMAILADDRESS%");
        let servers = parse(&file, &addr("anna@pulse.example")).unwrap();
        assert_eq!(servers.login, None);
    }

    #[test]
    fn a_file_without_usable_servers_names_none() {
        let address = addr("anna@pulse.example");
        let cases = [
            FILE.replace("STARTTLS", "plain"),
            FILE.replace("smtp.host.example", "smtp.host.example/x"),
            FILE.replace("<port>587</port>", "<port>0</port>"),
            FILE.replace("<port>587</port>", "<port>70000</port>"),
            FILE.replace("<port>587</port>", ""),
            "<html><title>Not found</title></html>".into(),
            String::new(),
            "<incomingServer type=imap>".repeat(2_000),
            format!(
                "<x {}>",
                (0..9_000).map(|n| format!("a{n} ")).collect::<String>()
            ),
        ];
        for case in cases {
            assert!(parse(&case, &address).is_none(), "{case:.200}");
        }
    }
}
