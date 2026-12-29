//! P11 *New chat* over the facade (plan U38): the people matching the
//! field, the account choice, and starting the chat.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::AccountView;
use pulse_core::{AccountId, EmailAddress};

use super::chats;
use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::NewChatPane;
use crate::view::people::{PersonRowView, new_chat_target, person_row};

/// The new-chat pane; the field starts with `address`.
#[component]
pub fn NewChatContainer(address: String, accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut text = use_signal(|| address.clone());
    // `None` until the user picks: then the chat goes on with its own.
    let mut picked = use_signal(|| None::<usize>);
    let busy = use_signal(|| false);
    let people = use_people(env.pulse.clone(), text);
    let senders = senders(&accounts);
    let selected = picked().filter(|index| *index < senders.len());
    let chosen = senders.get(selected.unwrap_or(0)).cloned();
    let chosen = chosen.map(|(account, from)| (account, selected.map(|_| from)));
    let (choose, begin) = (chosen.clone(), chosen.clone());
    let (choose_pulse, start_pulse) = (env.pulse.clone(), env.pulse.clone());
    let target = new_chat_target(&text());
    rsx! {
        NewChatPane {
            text: text(),
            people: people(),
            senders: senders.iter().map(|(_, from)| from.to_string()).collect::<Vec<_>>(),
            sender: selected.unwrap_or(0),
            can_start: target.is_some() && chosen.is_some(),
            busy: busy(),
            notice: (state.notice)(),
            oninput: move |typed| text.set(typed),
            onsender: move |index| picked.set(Some(index)),
            onchoose: move |person: PersonRowView| {
                if let Some(chosen) = choose.clone() {
                    start(choose_pulse.clone(), state, busy, chosen, person.address, person.name, s);
                }
            },
            onstart: move |()| {
                if let (Some(chosen), Some(address)) = (begin.clone(), target.clone()) {
                    start(start_pulse.clone(), state, busy, chosen, address, None, s);
                }
            },
            oncancel: move |()| {
                let mut pane = state.pane;
                pane.set(Pane::Empty);
            },
        }
    }
}

/// Every address the user can write from, with its account.
fn senders(accounts: &[AccountView]) -> Vec<(AccountId, EmailAddress)> {
    let accounts = accounts.iter().map(|view| &view.account);
    accounts
        .flat_map(|account| {
            let own = account.own_addresses().into_iter();
            own.map(|address| (account.id, address))
        })
        .collect()
}

/// The people whose name or address contains `query` (the core returns
/// at most 50), read again as it changes.
pub(super) fn use_people(pulse: Arc<dyn Pulse>, query: Signal<String>) -> Memo<Vec<PersonRowView>> {
    let contacts = use_resource(move || {
        let query = query().trim().to_owned();
        let pulse = pulse.clone();
        async move { pulse.contacts(query).await }
    });
    use_memo(move || match &*contacts.read() {
        Some(Ok(contacts)) => contacts.iter().map(person_row).collect(),
        _ => Vec::new(),
    })
}

/// Opens *New chat* with the field holding `address`, and a fresh notice
/// line.
pub fn open(state: AppState, address: String) {
    let (mut pane, mut notice) = (state.pane, state.notice);
    notice.set(None);
    pane.set(Pane::NewChat { address });
}

/// Starts (or finds) the chat with `address` on `account`, in a task of
/// its own, and opens it, with `from` as the address to write from if the
/// user picked one; a failure shows on the pane's notice line.
pub fn start(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    mut busy: Signal<bool>,
    (account, from): (AccountId, Option<EmailAddress>),
    address: String,
    name: Option<String>,
    s: &'static Strings,
) {
    if *busy.peek() {
        return;
    }
    busy.set(true);
    spawn(async move {
        let started = pulse.start_chat(account, address, name).await;
        busy.set(false);
        match started {
            Ok(id) => {
                let mut picked = state.picked_sender;
                picked.set(from.map(|from| (id, from)));
                chats::open(state, id);
            }
            Err(error) => {
                let mut notice = state.notice;
                notice.set(Some(error_text(s, &error).headline.to_owned()));
            }
        }
    });
}
