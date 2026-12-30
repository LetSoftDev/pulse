//! P11 *New chat* over the facade (plan U38): the people matching the
//! field, the account choice, and starting the chat.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::AccountView;
use pulse_core::{AccountId, ConversationId, CoreResult, EmailAddress};

use super::chats;
use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::NewChatPane;
use crate::view::people::{PersonRowView, new_chat_target, person_row};

/// What the pane opens with. No `Debug`: an address and text.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NewChat {
    /// What the field starts with: empty, the person chosen in *People* when
    /// there are several accounts, or the address of a `mailto:` link.
    pub address: String,
    /// The text of the link, for the chat's draft.
    pub text: String,
    /// The link named more people than one.
    pub others_left_out: bool,
    /// Which of the links followed so far it is; 0 for none. A new one opens
    /// the pane anew.
    pub link: u64,
}

/// The new-chat pane, opened with `start`.
#[component]
pub fn NewChatContainer(start: NewChat, accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut text = use_signal(|| start.address.clone());
    // `None` until the user picks: then the chat goes on with its own.
    let mut picked = use_signal(|| None::<usize>);
    let busy = use_signal(|| false);
    let people = use_people(env.pulse.clone(), state, text);
    let senders = senders(&accounts);
    let selected = picked().filter(|index| *index < senders.len());
    let chosen = senders.get(selected.unwrap_or(0)).cloned();
    let chosen = chosen.map(|(account, from)| (account, selected.map(|_| from)));
    let (choose, begin) = (chosen.clone(), chosen.clone());
    let (choose_env, start_env) = (env.clone(), env.clone());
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
            link_text: start.text,
            others_left_out: start.others_left_out,
            oninput: move |typed| text.set(typed),
            onsender: move |index| picked.set(Some(index)),
            onchoose: move |person: PersonRowView| {
                if let Some(chosen) = choose.clone() {
                    let person = (person.address, person.name);
                    self::start(&choose_env, state, busy, chosen, person, s);
                }
            },
            onstart: move |()| {
                if let (Some(chosen), Some(address)) = (begin.clone(), target.clone()) {
                    self::start(&start_env, state, busy, chosen, (address, None), s);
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
/// at most 50), read again as it changes and as new mail brings more people.
pub(super) fn use_people(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    query: Signal<String>,
) -> Memo<Vec<PersonRowView>> {
    let contacts = use_resource(move || {
        let _ = (state.chats)();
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
    pane.set(Pane::NewChat(NewChat {
        address,
        ..NewChat::default()
    }));
}

/// Starts (or finds) the chat with `address` on `account` and opens it, with
/// `from` as the address to write from if the user picked one. The text of the
/// link *New chat* was opened by goes into its draft. Not tied to the pane: the
/// text would be lost. Whoever has left the pane meanwhile stays where they
/// are; a failure is then said above the chat list.
pub fn start(
    env: &AppEnv,
    state: AppState,
    mut busy: Signal<bool>,
    (account, from): (AccountId, Option<EmailAddress>),
    person: (String, Option<String>),
    s: &'static Strings,
) {
    if *busy.peek() {
        return;
    }
    busy.set(true);
    let env = env.clone();
    let pane = state.pane.peek().clone();
    let text = match &pane {
        Pane::NewChat(opened) => opened.text.clone(),
        _ => String::new(),
    };
    spawn_forever(async move {
        let started = started(&env, account, person, text).await;
        let stayed = *state.pane.peek() == pane;
        // Gone with the pane.
        if let Ok(mut busy) = busy.try_write() {
            *busy = false;
        }
        match started {
            Ok(id) => {
                // Its composer takes it, whenever the chat is opened.
                let mut picked = state.picked_sender;
                picked.set(from.map(|from| (id, from)));
                if stayed {
                    chats::open(state, id);
                }
            }
            Err(error) => {
                let mut notice = if stayed {
                    state.notice
                } else {
                    state.list_notice
                };
                notice.set(Some(error_text(s, &error).headline.to_owned()));
            }
        }
    });
}

async fn started(
    env: &AppEnv,
    account: AccountId,
    (address, name): (String, Option<String>),
    text: String,
) -> CoreResult<ConversationId> {
    let id = env.pulse.start_chat(account, address, name).await?;
    if !text.is_empty() {
        let now = env.clock.now();
        env.drafts.append(&*env.pulse, id, text, now).await?;
    }
    Ok(id)
}
