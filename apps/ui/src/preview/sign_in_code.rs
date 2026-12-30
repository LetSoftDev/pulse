//! The sign-in codes screen of the gallery: a site's chat, one code just
//! copied.

use pulse_core::{Mailbox, MessageId};

use super::fixtures::{NOW, address, at, chat_rows, message, zone};
use crate::i18n::Strings;
use crate::view::chat_rows::ChatRowView;
use crate::view::codes;
use crate::view::timeline::{TimelineItem, build};

const SITE: &str = "Northfold";
const ADDRESS: &str = "no-reply@northfold.example";

/// The site's header.
#[must_use]
pub fn codes_header(s: &Strings) -> ChatRowView {
    ChatRowView {
        title: SITE.into(),
        address: Some(ADDRESS.into()),
        initial: "N".into(),
        pinned: false,
        ..chat_rows(s)[0].clone()
    }
}

/// Its messages, and the one whose code was just copied.
#[must_use]
pub fn codes_timeline(s: &Strings) -> (Vec<TimelineItem>, Option<MessageId>) {
    let mail = |header: &str, text: &str, minute: i64| {
        let mut view = message(header, text, at(0, 9, minute), false);
        view.message.from = Mailbox::new(address(ADDRESS), Some(SITE.into()));
        view
    };
    let messages = [
        mail(
            "c1@northfold.example",
            "Your sign-in code is 551207. It expires in 10 minutes.",
            5,
        ),
        mail(
            "c2@northfold.example",
            "Enter this verification code to finish signing in:\n\n482 913\n\n\
             If this was not you, change your password.",
            20,
        ),
    ];
    let copied = messages.first().map(|view| view.message.id);
    let mut items = build(&messages, None, NOW, &zone(), s);
    codes::fill(&mut items, &codes::codes(&messages));
    (items, copied)
}
