//! The reminder screens of the gallery (ADR 0021).

use dioxus::prelude::*;
use pulse_core::model::{Direction, MessageStatus, PeopleBook};

use super::fixtures::{NOW, at, item, zone};
use super::gallery::chats;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::WhenDialog;
use crate::view::chat_rows::{ChatRowView, row};
use crate::view::remind::remind_view;

/// The archive: a chat put away until a day, and one just archived.
#[must_use]
pub fn archived_rows(s: &Strings) -> Vec<ChatRowView> {
    let sent = (Direction::Outgoing, MessageStatus::Sent);
    let mut items = [
        item(
            8,
            "Karol",
            "Could you send the plan?",
            at(-1, 16, 5),
            0,
            sent,
        ),
        item(9, "Nina", "Thanks again", at(-9, 12, 0), 0, sent),
    ];
    items[0].remind_at = Some(at(3, 9, 0));
    items
        .iter_mut()
        .map(|item| {
            item.archived = true;
            row(item, &PeopleBook::default(), NOW, &zone(), s)
        })
        .collect()
}

/// *Remind me…* over the chat list, with a day picked.
pub(super) fn remind() -> Element {
    let s = use_strings();
    rsx! {
        {chats()}
        WhenDialog {
            view: remind_view("Anna", "2026-12-24", NOW, &zone(), s),
            onchoose: |_| {},
            onday: |_| {},
            oncancel: |()| {},
        }
    }
}
