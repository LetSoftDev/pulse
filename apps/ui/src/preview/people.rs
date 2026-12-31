//! The people screens of the gallery: P11 *New chat* with one account and
//! with the account choice, *Forward message* and the *People* tab.

use dioxus::prelude::*;
use pulse_core::model::{AccountActivity, PeopleBook};
use pulse_core::views::PersonView;

use super::encryption::annas_key;
use super::fixtures::{NOW, account, chat_rows_in, letters_with_anna, people, people_views, zone};
use super::gallery::{list, list_of};
use crate::context::use_strings;
use crate::screens::{DesktopLayout, ForwardPane, NewChatPane, PeoplePane, Tab};
use crate::view::key_check::person_key_rows;
use crate::view::lock::ForwardLock;
use crate::view::people::{PersonRowView, new_chat_target, people_sections, person_card};
use crate::view::timeline::QuoteView;

pub(super) fn new_chat() -> Element {
    new_chat_screen(vec!["me@pulse.example".to_owned()], "")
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
        "",
    )
}

/// *New chat*, opened by a link on a website.
pub(super) fn new_chat_link() -> Element {
    let text = "Order 12\n\nHello, where is my order?";
    new_chat_screen(vec!["me@pulse.example".to_owned()], text)
}

/// P11 as the reference shows it: an address typed, the people listed.
fn new_chat_screen(accounts: Vec<String>, link_text: &str) -> Element {
    let text = "lena@studio.example";
    rsx! {
        DesktopLayout {
            list: list(false, Tab::Chats),
            pane: rsx! {
                NewChatPane {
                    text,
                    people: people(),
                    senders: accounts,
                    sender: 0,
                    can_start: new_chat_target(text).is_some(),
                    notice: None,
                    link_text,
                    others_left_out: !link_text.is_empty(),
                    oninput: |_| {},
                    onsender: |_| {},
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
    forward_screen("", "", None)
}

/// *Forward message*, ready to send.
pub(super) fn forward_ready() -> Element {
    forward_screen("lena@studio.example", "The figures we talked about.", None)
}

/// *Forward message* for one that was encrypted, to somebody without a key.
pub(super) fn forward_encrypted() -> Element {
    forward_screen("lena@studio.example", "", Some(ForwardLock::Open))
}

/// The same to somebody who can get it encrypted.
pub(super) fn forward_sealed() -> Element {
    forward_screen("lena@studio.example", "", Some(ForwardLock::Sealed))
}

/// `lock` is there for a message that was encrypted.
fn forward_screen(to: &'static str, text: &'static str, lock: Option<ForwardLock>) -> Element {
    rsx! {
        DesktopLayout {
            list: list(true, Tab::Chats),
            pane: rsx! {
                ForwardPane {
                    to,
                    addressed: new_chat_target(to).is_some(),
                    // Lena is new: nobody matches her address.
                    people: if to.is_empty() { people() } else { Vec::new() },
                    text,
                    quote: QuoteView {
                        author: "Anna".into(),
                        text: "Here is the plan for the third quarter, with the figures by region.".into(),
                    },
                    has_files: true,
                    sealed: lock == Some(ForwardLock::Sealed),
                    reveals: (lock == Some(ForwardLock::Open)).then_some(false),
                    can_send: new_chat_target(to).is_some() && lock != Some(ForwardLock::Open),
                    notice: None,
                    onto: |_| {},
                    ontext: |_| {},
                    onreveal: |_| {},
                    onsend: |()| {},
                    oncancel: |()| {},
                }
            },
        }
    }
}

/// The *People* tab: the list, with Anna's card.
pub(super) fn people_tab() -> Element {
    people_screen(false)
}

/// The same after a click on Anna: a narrow window shows just the card.
pub(super) fn people_card() -> Element {
    people_screen(true)
}

fn people_screen(chosen: bool) -> Element {
    people_pane(&people_views(), &PeopleBook::default(), chosen)
}

/// The tab with `people` as `book` names them, the first one's card shown.
pub(super) fn people_pane(people: &[PersonView], book: &PeopleBook, chosen: bool) -> Element {
    let s = use_strings();
    let sections = people_sections(people, book, NOW, &zone(), s);
    let first = sections.first().map(PersonRowView::addresses);
    let keys = first.unwrap_or_default().into_iter();
    let keys: Vec<_> = keys
        .map(|address| (address, vec![annas_key(Some((chosen, false)))]))
        .collect();
    let card = sections
        .first()
        .cloned()
        .map(|anna| person_card(anna, &letters_with_anna(), NOW, &zone(), s));
    rsx! {
        DesktopLayout {
            list: list_of(chat_rows_in(book, s), false, Tab::People, false),
            pane: rsx! {
                PeoplePane {
                    search: "",
                    sections,
                    card,
                    chosen,
                    keys: person_key_rows(&keys, s),
                    notice: None,
                    onsearch: |_| {},
                    onchoose: |_| {},
                    onback: |()| {},
                    onmessage: |_| {},
                    oncopy: |_| {},
                    onkey: |_| {},
                    onjoin: |_| {},
                    onseparate: |_| {},
                    onfile: |_| {},
                }
            },
        }
    }
}
