//! The people screens of the gallery: P11 *New chat* with one account and
//! with the account choice, *Forward message* and the *People* tab.

use dioxus::prelude::*;
use pulse_core::model::AccountActivity;

use super::fixtures::{account, people};
use super::gallery::list;
use crate::screens::{DesktopLayout, ForwardPane, NewChatPane, PeoplePane, Tab};
use crate::view::people::new_chat_target;
use crate::view::timeline::QuoteView;

pub(super) fn new_chat() -> Element {
    new_chat_screen(vec!["me@pulse.example".to_owned()])
}

/// With two accounts: the choice of the one to write from.
pub(super) fn new_chat_accounts() -> Element {
    let accounts = [
        account("me@pulse.example", AccountActivity::Idle),
        account("work@company.example", AccountActivity::Idle),
    ];
    new_chat_screen(
        accounts
            .iter()
            .map(|view| view.account.address.as_str().to_owned())
            .collect(),
    )
}

/// P11 as the reference shows it: an address typed, the people listed.
fn new_chat_screen(accounts: Vec<String>) -> Element {
    let text = "lena@studio.example";
    rsx! {
        DesktopLayout {
            pane_open: true,
            list: list(false, Tab::Chats),
            pane: rsx! {
                NewChatPane {
                    text,
                    people: people(),
                    accounts,
                    account: 0,
                    can_start: new_chat_target(text).is_some(),
                    notice: None,
                    oninput: |_| {},
                    onaccount: |_| {},
                    onchoose: |_| {},
                    onstart: |()| {},
                    oncancel: |()| {},
                }
            },
        }
    }
}

/// *Forward message* before a recipient is chosen.
pub(super) fn forward() -> Element {
    forward_screen("", "")
}

/// *Forward message*, ready to send.
pub(super) fn forward_ready() -> Element {
    forward_screen("lena@studio.example", "The figures we talked about.")
}

fn forward_screen(to: &'static str, text: &'static str) -> Element {
    rsx! {
        DesktopLayout {
            pane_open: true,
            list: list(true, Tab::Chats),
            pane: rsx! {
                ForwardPane {
                    to,
                    // Lena is new: nobody matches her address.
                    people: if to.is_empty() { people() } else { Vec::new() },
                    text,
                    quote: QuoteView {
                        author: "Anna".into(),
                        text: "Here is the plan for the third quarter, with the figures by region.".into(),
                    },
                    has_files: true,
                    can_send: new_chat_target(to).is_some(),
                    notice: None,
                    onto: |_| {},
                    ontext: |_| {},
                    onsend: |()| {},
                    oncancel: |()| {},
                }
            },
        }
    }
}

pub(super) fn people_tab() -> Element {
    rsx! {
        DesktopLayout {
            pane_open: true,
            list: list(false, Tab::People),
            pane: rsx! {
                PeoplePane {
                    search: "",
                    people: people(),
                    notice: None,
                    onsearch: |_| {},
                    onchoose: |_| {},
                }
            },
        }
    }
}
