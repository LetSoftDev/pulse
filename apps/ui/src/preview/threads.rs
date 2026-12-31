//! The sample thread of the gallery: three people and a stranger who calls
//! themselves Anna.

use pulse_core::Mailbox;
use pulse_core::model::OutboxState;
use pulse_core::rules::Recipients;

use super::fixtures::{NOW, address, at, chat_rows, message, with_job, zone};
use crate::i18n::Strings;
use crate::view::authors;
use crate::view::chat_rows::ChatRowView;
use crate::view::timeline::{TimelineItem, build};

fn person(address_of: &str, name: Option<&str>) -> Mailbox {
    Mailbox::new(address(address_of), name.map(str::to_owned))
}

/// The thread's header: a subject, no address.
#[must_use]
pub fn thread_header(s: &Strings) -> ChatRowView {
    ChatRowView {
        title: "Moving on Saturday".into(),
        address: None,
        pinned: false,
        ..chat_rows(s)[0].clone()
    }
}

/// Everyone an answer in the thread goes to.
#[must_use]
pub fn thread_recipients() -> Recipients {
    Recipients {
        to: vec![person("anna@pulse.example", Some("Anna"))],
        cc: vec![
            person("karol@pulse.example", Some("Karol Example")),
            person("julia@pulse.example", None),
            person("anna@other.example", Some("Anna")),
        ],
        bcc: Vec::new(),
    }
}

/// The thread's messages.
#[must_use]
pub fn thread_timeline(s: &Strings) -> Vec<TimelineItem> {
    let from = |header: &str, text: &str, minute: i64, author: Mailbox| {
        let mut view = message(header, text, at(0, 11, minute), false);
        view.message.from = author;
        view
    };
    let anna = person("anna@pulse.example", Some("Anna"));
    let messages = [
        from("t1@pulse.example", "Who has a van?", 2, anna.clone()),
        from("t2@pulse.example", "And some boxes", 3, anna),
        from(
            "t3@pulse.example",
            "I can bring ten boxes",
            20,
            person("julia@pulse.example", None),
        ),
        with_job(
            message("t4@pulse.example", "I’ll drive", at(0, 11, 31), true),
            OutboxState::Queued,
        ),
        from(
            "t5@pulse.example",
            "Please pay the deposit today",
            40,
            person("anna@other.example", Some("Anna")),
        ),
    ];
    let mut items = build(&messages, None, NOW, &zone(), s);
    authors::fill(&mut items, &messages, &[]);
    items
}
