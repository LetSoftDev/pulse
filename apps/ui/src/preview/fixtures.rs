//! Sample data for the preview and the tests, built through the real view
//! functions so the preview shows real formatting.

use jiff::tz::{Offset, TimeZone};
use pulse_core::model::{
    Account, AccountActivity, Attachment, AttachmentMeta, AuthMethod, Category, Contact, Direction,
    Endpoint, Message, MessageKind, MessageStatus, OutboxJob, OutboxState, PeopleBook,
    ProviderKind, SecretRef, Security, SendingState,
};
use pulse_core::views::{
    AccountView, ChatListItem, ContactKind, Correspondence, FileItem, MessageView, PersonView,
    ReactionView, SharedFile, preview_of,
};
use pulse_core::{
    AccountId, AttachmentId, BlobId, ContactId, ConversationId, EmailAddress, Mailbox, MessageId,
    Timestamp,
};

use crate::i18n::Strings;
use crate::view::chat_rows::{ChatRowView, row};
use crate::view::people::{PersonRowView, listed_person};
use crate::view::subjects;
use crate::view::timeline::{TimelineItem, build, first_unread};

/// The preview's "now": Wednesday 2026-12-16, 14:55 in [`zone`].
pub const NOW: Timestamp = at(0, 14, 55);

/// The preview's time zone: a fixed `+01:00`.
#[must_use]
pub fn zone() -> TimeZone {
    TimeZone::fixed(Offset::constant(1))
}

/// 2026-12-16 plus `day` days, at `hh:mm` in [`zone`].
#[must_use]
pub const fn at(day: i64, hh: i64, mm: i64) -> Timestamp {
    // 2026-12-16 00:00 UTC, minus the zone's hour.
    Timestamp::from_millis((1_797_379_200 + day * 86_400 + hh * 3_600 + mm * 60 - 3_600) * 1_000)
}

/// `text` as an address.
#[must_use]
pub fn address(text: &str) -> EmailAddress {
    // The fixtures' addresses are constants; a typo is a bug in this file.
    EmailAddress::parse(text).unwrap_or_else(|_| panic!("bad fixture address {text}"))
}

/// A message in a conversation with Anna: hers, or the user's when
/// `outgoing`.
#[must_use]
pub fn message(header: &str, text: &str, date: Timestamp, outgoing: bool) -> MessageView {
    let anna = Mailbox::new(address("anna@pulse.example"), Some("Anna".into()));
    let me = Mailbox::new(address("me@pulse.example"), None);
    let (from, to) = if outgoing { (me, anna) } else { (anna, me) };
    MessageView {
        message: Message {
            id: MessageId::new(),
            account_id: AccountId::new(),
            conversation_id: ConversationId::new(),
            message_id_header: header.to_owned(),
            in_reply_to: None,
            references: Vec::new(),
            direction: if outgoing {
                Direction::Outgoing
            } else {
                Direction::Incoming
            },
            kind: MessageKind::Direct,
            status: if outgoing {
                MessageStatus::Sent
            } else {
                MessageStatus::Received
            },
            from,
            to: vec![to],
            cc: Vec::new(),
            bcc: Vec::new(),
            date,
            subject: None,
            body_text: text.to_owned(),
            quoted_text: None,
            body_html: None,
            html_omitted: false,
            partial: false,
            seen: true,
            starred: false,
            attachments: Vec::new(),
            encryption: None,
            content_digest: None,
            quotable: false,
            reaction: None,
        },
        outbox: None,
        reactions: Vec::new(),
        unseen_reactions: Vec::new(),
        can_react: false,
    }
}

/// `emoji` from Anna, or from the user.
#[must_use]
pub fn put(emoji: &str, own: bool) -> ReactionView {
    let mail = message("put@pulse.example", emoji, NOW, own).message;
    ReactionView {
        emoji: emoji.to_owned(),
        from: mail.from,
        own,
        message: mail.id,
        outbox: None,
    }
}

/// `view` with an outbox job in `state`.
#[must_use]
pub fn with_job(mut view: MessageView, state: OutboxState) -> MessageView {
    let mut job = OutboxJob::new(
        view.message.account_id,
        view.message.conversation_id,
        view.message.id,
        view.message.message_id_header.clone(),
        BlobId::new(),
        view.message.date,
    );
    job.state = state;
    view.message.status = job.message_status();
    view.outbox = Some(job);
    view
}

/// `view` with a file attached.
#[must_use]
pub fn with_file(mut view: MessageView, name: &str, size: u64) -> MessageView {
    view.message.attachments.push(Attachment::from_meta(
        AttachmentMeta {
            part_path: "2".into(),
            file_name: name.to_owned(),
            mime_type: "application/octet-stream".into(),
            size,
        },
        view.message.id,
    ));
    view
}

/// The conversation with Anna of the reference (F-P09-P10-Desktop), with
/// a failed and an uncertain send from yesterday.
#[must_use]
pub fn anna_messages() -> Vec<MessageView> {
    let failed = with_job(
        message(
            "p1@pulse.example",
            "Can we move it to Thursday?",
            at(-1, 18, 10),
            true,
        ),
        OutboxState::Failed,
    );
    let uncertain = with_job(
        message(
            "p2@pulse.example",
            "Or Friday morning",
            at(-1, 18, 12),
            true,
        ),
        OutboxState::Uncertain,
    );
    let mut ask = message(
        "p3@pulse.example",
        "Did you see the flat?",
        at(0, 14, 20),
        true,
    );
    ask.message.subject = Some("The flat on Linden Street".into());
    let answer = message(
        "p4@pulse.example",
        "Just left. It’s bright and really quiet",
        at(0, 14, 28),
        false,
    );
    let mut reply = message(
        "p5@pulse.example",
        "Quiet is all I need",
        at(0, 14, 31),
        true,
    );
    reply.message.in_reply_to = Some("p4@pulse.example".into());
    let mut owner = with_file(
        message(
            "p6@pulse.example",
            "The owner is free on Friday. Shall I say 10?",
            at(0, 14, 52),
            false,
        ),
        "Contract.pdf",
        1_100_000,
    );
    owner.message.seen = false;
    vec![failed, uncertain, ask, answer, reply, owner]
}

/// The timeline of [`anna_messages`].
#[must_use]
pub fn anna_timeline(s: &Strings) -> Vec<TimelineItem> {
    let messages = anna_messages();
    let mut items = build(&messages, first_unread(&messages), NOW, &zone(), s);
    subjects::fill(&mut items, &messages, "Anna", false);
    items
}

/// Anna's conversation with two forwards (F-P12-Forwarded): Karol's
/// note forwarded by Anna as Pulse and Gmail write it, Julia's offer
/// forwarded by the user as Apple Mail writes it.
#[must_use]
pub fn forwarded_timeline(s: &Strings) -> Vec<TimelineItem> {
    let mut messages = [
        message(
            "f1@pulse.example",
            "Did the owner reply?",
            at(0, 13, 20),
            true,
        ),
        message(
            "f2@pulse.example",
            "Here’s what he wrote\n\n---------- Forwarded message ---------\n\
             From: Karol Example <karol@pulse.example>\n\
             Date: Wed, 16 Dec 2026 12:18:00 +0000\n\
             Subject: Keys\nTo: anna@pulse.example\n\n\
             Friday at 10 is fine. I’ll leave the keys at the front desk.",
            at(0, 13, 24),
            false,
        ),
        message(
            "f3@pulse.example",
            "Great, see you there",
            at(0, 13, 25),
            true,
        ),
        message(
            "f4@pulse.example",
            "And we have a van\n\nBegin forwarded message:\n\n\
             From: Julia <julia@pulse.example>\n\
             Date: 14 December 2026 at 19:02:11 GMT+1\n\
             Subject: Moving\nTo: me@pulse.example\n\n\
             You can borrow my van on Saturday.",
            at(0, 13, 26),
            true,
        ),
    ];
    // A reply to mail that is not in the chat: its quote is offered.
    messages[2].message.quoted_text =
        Some("On Tue, 15 Dec 2026, Karol wrote:\n> Shall we meet at the office?".into());
    messages[1].message.subject = Some("Fwd: Keys".into());
    messages[3].message.subject = Some("Fwd: Moving".into());
    let mut items = build(&messages, None, NOW, &zone(), s);
    subjects::fill(&mut items, &messages, "Anna", false);
    items
}

/// The id of the `n`th sample conversation: the same on every call, so
/// a row, its header and the selection agree across renders.
fn conversation_id(n: u8) -> ConversationId {
    format!("00000000-0000-4000-8000-{n:012}")
        .parse()
        .unwrap_or_else(|_| panic!("bad fixture id {n}"))
}

/// The `n`th sample chat-list item.
pub(crate) fn item(
    n: u8,
    title: &str,
    preview: &str,
    at: Timestamp,
    unread: u32,
    last: (Direction, MessageStatus),
) -> ChatListItem {
    ChatListItem {
        conversation_id: conversation_id(n),
        account_id: AccountId::new(),
        title: Some(title.to_owned()),
        peer: Some(address(&peer_address(title))),
        joined: Vec::new(),
        blocked: false,
        namesake: None,
        category: Category::Chat,
        last_message_at: Some(at),
        unread_count: unread,
        preview: Some(preview_of(preview)),
        last_direction: Some(last.0),
        last_status: Some(last.1),
        last_encryption: None,
        last_written_at: Some(at),
        last_reaction: None,
        archived: false,
        pinned: false,
        muted: false,
        remind_at: None,
        manual_category: false,
    }
}

/// A sample peer's address, from their first name.
fn peer_address(name: &str) -> String {
    let first = name.split_whitespace().next().unwrap_or("peer");
    let ascii: String = first.chars().filter(char::is_ascii_alphanumeric).collect();
    format!("{}@pulse.example", ascii.to_lowercase())
}

/// The chat list of the reference.
#[must_use]
pub fn chat_rows(s: &Strings) -> Vec<ChatRowView> {
    chat_rows_in(&PeopleBook::default(), s)
}

/// The same with the names and photos of `book`.
pub(super) fn chat_rows_in(book: &PeopleBook, s: &Strings) -> Vec<ChatRowView> {
    let received = (Direction::Incoming, MessageStatus::Received);
    let sent = (Direction::Outgoing, MessageStatus::Sent);
    let mut items = [
        item(1, "Anna", "Shall I say 10?", at(0, 14, 52), 2, received),
        item(
            2,
            "Marek",
            "Friday is fine for me",
            at(0, 13, 20),
            1,
            received,
        ),
        item(3, "Elena", "Got it, thanks", at(0, 9, 41), 0, sent),
        item(
            4,
            "Tom",
            "About the van",
            at(-2, 19, 0),
            0,
            (Direction::Outgoing, MessageStatus::Failed),
        ),
        item(
            5,
            "Julia",
            "You can borrow my van",
            at(-2, 11, 5),
            0,
            received,
        ),
        item(6, "Daniel", "See you there", at(-3, 17, 30), 0, sent),
        item(
            7,
            "Irena",
            "The second one is better",
            at(-4, 10, 0),
            0,
            received,
        ),
    ];
    // Anna is pinned, Marek muted; Elena did not answer in time;
    // Julia writes from a new address.
    items[0].pinned = true;
    items[1].muted = true;
    items[2].remind_at = Some(at(0, 13, 0));
    items[4].namesake = Some(address("julia@nowak.example"));
    items
        .iter()
        .map(|item| row(item, book, NOW, &zone(), s))
        .collect()
}

/// An account in `activity`.
#[must_use]
pub fn account(email: &str, activity: AccountActivity) -> AccountView {
    let id = AccountId::new();
    let endpoint = |host: &str, port| Endpoint {
        host: host.to_owned(),
        port,
        security: Security::Tls,
    };
    AccountView {
        account: Account {
            id,
            address: address(email),
            display_name: None,
            provider: ProviderKind::Generic,
            imap: endpoint("imap.pulse.example", 993),
            smtp: endpoint("smtp.pulse.example", 465),
            auth: AuthMethod::Password(SecretRef::for_account(id)),
            history_days: Some(Account::DEFAULT_HISTORY_DAYS),
            created_at: Timestamp::from_millis(0),
            login: None,
            aliases: Vec::new(),
            signature: None,
        },
        activity,
        sending: SendingState::Ready,
        unreadable: 0,
        encryption_key: None,
    }
}

/// The people of the People tab, by name, and two programs.
pub fn people_views() -> Vec<PersonView> {
    use ContactKind::{Person, Service};
    [
        ("anna@northfold.example", Some("Anna"), Person, 0),
        ("daniel@workshop.example", Some("Daniel"), Person, -3),
        ("julia@nowak.example", Some("Julia"), Person, -2),
        ("marek@zielinski.example", Some("Marek"), Person, 0),
        ("mira@studio.example", Some("Mira"), Person, -14),
        ("no-reply@calendar.example", None, Service, -1),
        ("orders@shop.example", Some("Shop"), Service, -5),
    ]
    .into_iter()
    .map(|(email, name, kind, day)| PersonView {
        contact: Contact {
            id: ContactId::new(),
            address: address(email),
            name: name.map(str::to_owned),
        },
        kind,
        last_message_at: Some(at(day, 10, 0)),
        joined: Vec::new(),
    })
    .collect()
}

/// The same people, as New chat suggests them.
pub fn people() -> Vec<PersonRowView> {
    let views = people_views();
    let book = PeopleBook::default();
    views
        .iter()
        .map(|view| listed_person(view, &book))
        .collect()
}

/// A file of 184 KB in a message of its own; `from` nobody named when it is
/// empty.
pub fn file_item(name: &str, from: &str, direction: Direction, date: Timestamp) -> FileItem {
    let mime_type = if name.ends_with("jpg") {
        "image/jpeg"
    } else {
        "application/pdf"
    };
    FileItem {
        file: SharedFile {
            id: AttachmentId::new(),
            meta: AttachmentMeta {
                part_path: "2".into(),
                file_name: name.to_owned(),
                mime_type: mime_type.into(),
                size: 184_320,
            },
            date,
        },
        message_id: MessageId::new(),
        conversation_id: ConversationId::new(),
        direction,
        from: Mailbox::new(
            address("sender@pulse.example"),
            (!from.is_empty()).then(|| from.to_owned()),
        ),
    }
}

/// What Anna and the user sent each other.
pub fn letters_with_anna() -> Correspondence {
    let file = |name: &str, size, date| SharedFile {
        id: AttachmentId::new(),
        meta: AttachmentMeta {
            part_path: "2".into(),
            file_name: name.to_owned(),
            mime_type: "application/octet-stream".into(),
            size,
        },
        date,
    };
    Correspondence {
        first_message_at: Some(at(-280, 9, 0)),
        files: vec![
            file("Contract.pdf", 1_100_000, at(0, 12, 0)),
            file("Site plan.png", 2_400_000, at(-14, 9, 30)),
        ],
    }
}
