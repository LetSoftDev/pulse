//! The people screens of the gallery: P11 *New chat* with one account and
//! with the account choice, and the *People* tab.

use dioxus::prelude::*;
use pulse_core::model::AccountActivity;

use super::fixtures::{account, people};
use super::gallery::list;
use crate::screens::{DesktopLayout, NewChatPane, PeoplePane, Tab};
use crate::view::people::new_chat_target;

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
