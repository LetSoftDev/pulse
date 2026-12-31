//! The screens of the gallery about one person with several addresses
//! (ADR 0036): their chat, the dialog that joins them, and their card.

use dioxus::prelude::*;
use pulse_core::Mailbox;
use pulse_core::model::PeopleBook;

use super::conversations::{conversation, joined_screen};
use super::fixtures::{NOW, address, at, message, people_views, zone};
use super::people::people_pane;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::JoinDialog;
use crate::view::address_choice::AddressChoice;
use crate::view::join::{candidates, join_question};
use crate::view::people::{PersonRowView, listed_person};
use crate::view::timeline::{TimelineItem, build};
use crate::view::{addresses, subjects};

const WORK: &str = "anna@northfold.example";
const HOME: &str = "anna.weber@home.example";

/// Mail from and to both addresses of Anna.
#[must_use]
pub fn joined_timeline(s: &Strings) -> Vec<TimelineItem> {
    let mail = |n: i64, text: &str, theirs: &str, outgoing: bool| {
        let id = format!("j{n}@pulse.example");
        let mut view = message(&id, text, at(0, 9, n), outgoing);
        let anna = Mailbox::new(address(theirs), Some("Anna".into()));
        if outgoing {
            view.message.to = vec![anna];
        } else {
            view.message.from = anna;
        }
        view
    };
    let messages = [
        mail(1, "The plan is in the shared folder", WORK, false),
        mail(2, "Thanks, I will read it tonight", WORK, true),
        mail(3, "I am home today, write to me here", HOME, false),
        mail(4, "Sure. Is Friday fine?", HOME, true),
        mail(5, "Friday is fine", WORK, false),
    ];
    let mut items = build(&messages, None, NOW, &zone(), s);
    addresses::fill(&mut items, &messages, &[address(WORK), address(HOME)]);
    subjects::fill(&mut items, &messages, "Anna", false);
    items
}

/// The addresses the composer offers in that chat.
pub(super) fn receivers() -> AddressChoice {
    AddressChoice {
        options: vec![WORK.into(), HOME.into()],
        selected: 0,
    }
}

pub(super) fn conversation_joined() -> Element {
    joined_screen()
}

/// *Merge with…*: whom.
pub(super) fn join_choice() -> Element {
    let people = people_views();
    let anna = listed_person(&people[0], &PeopleBook::default());
    rsx! {
        {conversation()}
        JoinDialog {
            name: anna.title.clone(),
            search: "",
            people: candidates(&people, &anna, &[], &PeopleBook::default()).0,
            more: false,
            onsearch: |_| {},
            onchoose: |_| {},
            oncancel: |()| {},
        }
    }
}

/// The question once somebody is picked, who is blocked.
pub(super) fn join_asked() -> Element {
    let s = use_strings();
    let anna = listed_person(&people_views()[0], &PeopleBook::default());
    let home = PersonRowView::new(HOME.into(), Some("Anna Weber".into()), Vec::new());
    let asked = join_question(&anna, &home, &[address(HOME)], s);
    rsx! {
        {conversation()}
        ConfirmDialog {
            title: asked.title,
            text: asked.text,
            detail: asked.addresses,
            warning: asked.unblocks.map(str::to_owned),
            confirm: s.join_confirm,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

/// The card of a person with two addresses.
pub(super) fn people_joined() -> Element {
    let mut people = people_views();
    people[0].joined = vec![address(HOME)];
    people_pane(&people, &PeopleBook::default(), true)
}
