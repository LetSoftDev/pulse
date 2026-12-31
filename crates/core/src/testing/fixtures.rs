//! Builders for synthetic test data. Only `*.example` addresses — never real
//! people (`docs/ENGINEERING.md` §5).

// Fixture builders are test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use crate::model::{
    Account, AuthMethod, Endpoint, FiledMessage, FolderCursor, HeaderFacts, IncomingMessage,
    IngestBatch, ProviderKind, Reaction, SecretRef, Security,
};
use crate::{AccountId, EmailAddress, Mailbox, Timestamp};

/// The address of the [`account`] fixture.
pub const OWNER: &str = "me@pulse.example";

/// Parses a fixture address.
#[must_use]
pub fn addr(address: &str) -> EmailAddress {
    EmailAddress::parse(address).unwrap()
}

/// A mailbox with an optional name.
#[must_use]
pub fn mailbox(address: &str, name: Option<&str>) -> Mailbox {
    Mailbox::new(addr(address), name.map(str::to_owned))
}

/// A generic IMAP account for [`OWNER`] with a fresh id.
#[must_use]
pub fn account() -> Account {
    let id = AccountId::new();
    Account {
        id,
        address: addr(OWNER),
        display_name: Some("Me".into()),
        provider: ProviderKind::Generic,
        imap: Endpoint {
            host: "imap.pulse.example".into(),
            port: 993,
            security: Security::Tls,
        },
        smtp: Endpoint {
            host: "smtp.pulse.example".into(),
            port: 465,
            security: Security::Tls,
        },
        auth: AuthMethod::Password(SecretRef::for_account(id)),
        history_days: Some(Account::DEFAULT_HISTORY_DAYS),
        created_at: Timestamp::from_millis(1_000),
        login: None,
        aliases: Vec::new(),
        signature: None,
    }
}

/// A plain unread message with body `Body of <message_id>` and subject
/// `Hello`. Mutate fields for special cases.
#[must_use]
pub fn incoming(message_id: &str, from: &str, to: &[&str], date_millis: i64) -> IncomingMessage {
    IncomingMessage {
        message_id: Some(message_id.to_owned()),
        in_reply_to: None,
        references: Vec::new(),
        from: mailbox(from, None),
        to: to.iter().map(|address| mailbox(address, None)).collect(),
        cc: Vec::new(),
        bcc: Vec::new(),
        date: Timestamp::from_millis(date_millis),
        subject: Some("Hello".into()),
        body_text: format!("Body of {message_id}"),
        quoted_text: None,
        reaction: None,
        body_html: None,
        html_omitted: false,
        partial: false,
        encryption: None,
        content_digest: None,
        quotable: false,
        headers: HeaderFacts::default(),
        seen: false,
        starred: false,
        attachments: Vec::new(),
        location: None,
    }
}

/// The mail `message_id` with which `from` puts `emoji` on the message `on`,
/// sent to `to`.
#[must_use]
pub fn reaction(
    message_id: &str,
    from: &str,
    to: &[&str],
    on: &str,
    emoji: &str,
    date_millis: i64,
) -> IncomingMessage {
    let mut mail = incoming(message_id, from, to, date_millis);
    mail.in_reply_to = Some(on.to_owned());
    mail.body_text = emoji.to_owned();
    mail.reaction = Some(Reaction::parse(emoji).unwrap());
    mail
}

/// An ingest batch of `messages` filed for `account`.
#[must_use]
pub fn batch(
    account: &Account,
    messages: Vec<IncomingMessage>,
    cursor: Option<FolderCursor>,
) -> IngestBatch {
    IngestBatch {
        account_id: account.id,
        unreadable: Vec::new(),
        messages: messages
            .into_iter()
            .map(|message| FiledMessage::new(&account.own_addresses(), message))
            .collect(),
        cursor,
        received_at: Timestamp::from_millis(10_000),
    }
}

/// Like [`account`], but connected under `address`: for tests with two
/// accounts.
#[must_use]
pub fn account_at(address: &str) -> Account {
    Account {
        address: addr(address),
        ..account()
    }
}
