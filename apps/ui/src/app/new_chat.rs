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
    /// The address stands for the person chosen in *People*: which of theirs
    /// the message goes to is up to their conversation (ADR 0036).
    pub whole_person: bool,
    /// The text of the link, for the chat's draft.
    pub text: String,
    /// The link named more people than one.
    pub others_left_out: bool,
    /// Which of the links followed so far it is; 0 for none. A new one opens
    /// the pane anew.
    pub link: u64,
}

impl NewChat {
    /// Whether starting with `address` picks this very one: not if it only
    /// stands for the person the pane opened with.
    fn is_picked(&self, address: &str) -> bool {
        !(self.whole_person && self.address == address)
    }
}

/// The addresses the user picked for the message to come in `chat`. No
/// `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct PickedAddresses {
    /// The chat.
    pub chat: ConversationId,
    /// The one to write from; `None` if they did not pick any.
    pub from: Option<EmailAddress>,
    /// The one to write to, of a person with several.
    pub to: Option<EmailAddress>,
}

/// Whom to start a chat with. No `Debug`: a name and an address.
#[derive(Clone, PartialEq, Eq)]
pub struct Whom {
    /// The address.
    pub address: String,
    /// Their name, if known.
    pub name: Option<String>,
    /// Whether the user picked this very address, and not just the person.
    pub this_address: bool,
}

impl Whom {
    /// The `person` of a list. Their name is the one from mail: it goes out
    /// with the first message, so the one in the address book must not be here
    /// (ADR 0037).
    pub fn of(person: PersonRowView, this_address: bool) -> Self {
        Self {
            address: person.address,
            name: person.name,
            this_address,
        }
    }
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
    let (chooses, begins) = (start.clone(), start.clone());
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
                       let this_address = chooses.is_picked(&person.address);
    let whom = Whom::of(person, this_address);
                       self::start(&choose_env, state, busy, chosen, whom, s);
                   }
               },
               onstart: move |()| {
                   if let (Some(chosen), Some(address)) = (begin.clone(), target.clone()) {
                       let this_address = begins.is_picked(&address);
                       let whom = Whom { address, name: None, this_address };
                       self::start(&start_env, state, busy, chosen, whom, s);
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
/// at most 50), read again as it changes and as new mail brings more people. Those in
/// the user's address book are among them.
pub(super) fn use_people(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    query: Signal<String>,
) -> Memo<Vec<PersonRowView>> {
    let contacts = use_resource(move || {
        let _ = ((state.chats)(), (state.book)());
        let query = query().trim().to_owned();
        let pulse = pulse.clone();
        async move { pulse.contacts(query).await }
    });
    use_memo(move || match &*contacts.read() {
        Some(Ok(contacts)) => {
            let book = state.book.read();
            contacts.iter().map(|who| person_row(who, &book)).collect()
        }
        _ => Vec::new(),
    })
}

/// Opens *New chat* for the person with `address`, empty for nobody yet, and
/// a fresh notice line.
pub fn open(state: AppState, address: String) {
    let (mut pane, mut notice) = (state.pane, state.notice);
    notice.set(None);
    pane.set(Pane::NewChat(NewChat {
        address,
        whole_person: true,
        ..NewChat::default()
    }));
}

/// Starts (or finds) the chat with `whom` on `account` and opens it, with
/// `from` as the address to write from if the user picked one. The text of the
/// link *New chat* was opened by goes into its draft. Not tied to the pane: the
/// text would be lost. Whoever has left the pane meanwhile stays where they
/// are; a failure is then said above the chat list.
pub fn start(
    env: &AppEnv,
    state: AppState,
    mut busy: Signal<bool>,
    (account, from): (AccountId, Option<EmailAddress>),
    whom: Whom,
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
        let started = started(&env, account, whom, text).await;
        let stayed = *state.pane.peek() == pane;
        // Gone with the pane.
        if let Ok(mut busy) = busy.try_write() {
            *busy = false;
        }
        match started {
            Ok((chat, to)) => {
                // Its composer takes them, whenever the chat is opened.
                let mut picked = state.picked;
                let any = from.is_some() || to.is_some();
                picked.set(any.then_some(PickedAddresses { chat, from, to }));
                if stayed {
                    chats::open(state, chat);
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

/// The chat, and the address to write to if the user picked one of several.
async fn started(
    env: &AppEnv,
    account: AccountId,
    whom: Whom,
    text: String,
) -> CoreResult<(ConversationId, Option<EmailAddress>)> {
    let picked = EmailAddress::parse(&whom.address).ok();
    let id = env
        .pulse
        .start_chat(account, whom.address, whom.name)
        .await?;
    let several = whom.this_address && !env.pulse.chat(id).await?.joined.is_empty();
    if !text.is_empty() {
        let now = env.clock.now();
        env.drafts.append(&*env.pulse, id, text, now).await?;
    }
    Ok((id, picked.filter(|_| several)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each address has a row of its own: a click is about that one.
    #[test]
    fn only_the_person_from_people_stands_for_all_their_addresses() {
        let mut start = NewChat {
            address: "anna@work.example".into(),
            whole_person: true,
            ..NewChat::default()
        };
        assert!(!start.is_picked("anna@work.example"));
        assert!(start.is_picked("anna@home.example"));
        start.whole_person = false;
        assert!(start.is_picked("anna@work.example"));
    }
}
