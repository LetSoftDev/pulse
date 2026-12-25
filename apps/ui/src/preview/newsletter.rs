//! The newsletter screens of the gallery: its chat, and the steps of
//! leaving it.

use dioxus::prelude::*;
use pulse_core::model::UnsubscribeLink;
use pulse_core::views::{UnsubscribeOffer, UnsubscribeWay};
use pulse_core::{Mailbox, MessageId};

use super::conversations::newsletter_screen;
use super::fixtures::{NOW, address, at, chat_rows, message, zone};
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::UnsubscribeDialog;
use crate::view::chat_rows::ChatRowView;
use crate::view::timeline::{TimelineItem, build};
use crate::view::unsubscribe::{UnsubscribeStep, unsubscribe_view};

const SHOP: &str = "Oak & Linen";

/// The newsletter's header.
#[must_use]
pub fn newsletter_header(s: &Strings) -> ChatRowView {
    ChatRowView {
        title: SHOP.into(),
        address: Some("news@shop.example".into()),
        initial: "O".into(),
        pinned: false,
        ..chat_rows(s)[0].clone()
    }
}

/// Its messages.
#[must_use]
pub fn newsletter_timeline(s: &Strings) -> Vec<TimelineItem> {
    let issue = |header: &str, text: &str, day: i64| {
        let mut view = message(header, text, at(day, 9, 0), false);
        view.message.from = Mailbox::new(address("news@shop.example"), Some(SHOP.into()));
        view
    };
    let messages = [
        issue(
            "n1@shop.example",
            "New in: linen sheets in four colours",
            -5,
        ),
        issue("n2@shop.example", "Weekend prices on oak shelves", -1),
    ];
    build(&messages, None, NOW, &zone(), s)
}

fn link() -> UnsubscribeLink {
    UnsubscribeLink {
        url: "https://news.shop.example/unsubscribe".into(),
        host: "news.shop.example".into(),
    }
}

fn offered(way: UnsubscribeWay) -> UnsubscribeStep {
    UnsubscribeStep::Offered(UnsubscribeOffer {
        message: MessageId::new(),
        subject: Some("Weekend prices".into()),
        date: at(-1, 9, 0),
        way,
    })
}

/// The dialog at `step` over the newsletter's chat.
fn dialog(step: &UnsubscribeStep) -> Element {
    let s = use_strings();
    rsx! {
        {newsletter_screen()}
        UnsubscribeDialog {
            view: unsubscribe_view(SHOP, step, NOW, &zone(), s),
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

pub(super) fn unsubscribe_asking() -> Element {
    dialog(&UnsubscribeStep::Asking)
}

pub(super) fn unsubscribe_question() -> Element {
    dialog(&offered(UnsubscribeWay::OneClick(link())))
}

pub(super) fn unsubscribe_page() -> Element {
    dialog(&offered(UnsubscribeWay::Page(link())))
}

pub(super) fn unsubscribe_not_offered() -> Element {
    dialog(&offered(UnsubscribeWay::NotOffered))
}

pub(super) fn unsubscribe_accepted() -> Element {
    dialog(&UnsubscribeStep::Accepted)
}

pub(super) fn unsubscribe_failed() -> Element {
    dialog(&UnsubscribeStep::Failed {
        link: link(),
        unanswered: true,
    })
}
