//! The *People* tab over the facade (plan U38): contacts with a search
//! field, and the card of the chosen person, or of the first one.
//! *Message* opens the chat at once with one account, or P11 with the
//! address filled in when there are several.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::{AccountView, Correspondence};
use pulse_core::{AccountId, EmailAddress};

use super::env::{AppEnv, CopyText};
use super::files;
use super::join;
use super::key_check::{self, use_person_keys};
use super::new_chat::{self, Whom};
use super::state::AppState;
use crate::context::{use_language, use_strings};
use crate::i18n::Strings;
use crate::screens::PeoplePane;
use crate::view::key_check::person_key_rows;
use crate::view::people::{PeopleSections, PersonRowView, people_sections, person_card};

/// The people pane.
#[component]
pub fn PeopleContainer(accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut search = use_signal(String::new);
    let mut chosen = use_signal(|| None::<String>);
    let mut copied = use_signal(|| None::<String>);
    let busy = use_signal(|| false);
    let sections = use_sections(&env, state, search);
    // Someone the search leaves out has no card.
    let person = use_memo(move || {
        let sections = sections.read();
        let picked = chosen.read().as_deref().and_then(|a| sections.person(a));
        picked.or_else(|| sections.first()).cloned()
    });
    let letters = use_letters(env.pulse.clone(), state, person);
    let addresses = use_memo(move || {
        let person = person();
        person.map_or_else(Vec::new, |person| person.addresses())
    });
    let keys = use_person_keys(env.pulse.clone(), state, addresses);
    let keys = addresses().into_iter().map(|address| {
        let keys = keys(&address);
        (address, keys)
    });
    let keys: Vec<_> = keys.collect();
    let card = person().map(|person| {
        let letters = letters(&person.address);
        person_card(person, &letters, env.clock.now(), &env.time_zone, s)
    });
    let is_shown = card.as_ref().is_some_and(|card| {
        let chosen = chosen.read();
        chosen.as_ref() == Some(&card.person.address)
    });
    let names: Vec<_> = card
        .iter()
        .flat_map(|card| &card.files)
        .map(|file| (file.id, file.name.clone()))
        .collect();
    let name_of = move |id| {
        names
            .iter()
            .find(|(file, _)| *file == id)
            .map(|(_, n)| n.clone())
    };
    let copy = env.platform.copy_text.clone();
    let (pulse, env_separate) = (env.pulse.clone(), env.clone());
    rsx! {
        PeoplePane {
            search: search(),
            sections: sections(),
            chosen: is_shown,
            copied: copied(),
            card,
            keys: person_key_rows(&keys, s),
            file_states: (state.files)(),
            notice: (state.notice)(),
            busy: busy(),
            onsearch: move |text| search.set(text),
            onchoose: move |person: PersonRowView| {
                let mut notice = state.notice;
                notice.set(None);
                copied.set(None);
                chosen.set(Some(person.address));
            },
            onback: move |()| chosen.set(None),
            onkey: move |(account, address): (AccountId, String)| {
                if let Ok(address) = EmailAddress::parse(&address) {
                    key_check::ask(state, account, address);
                }
            },
            onjoin: move |person| {
                let mut notice = state.notice;
                notice.set(None);
                spawn(join::ask(pulse.clone(), state, None, person, s));
            },
            onseparate: move |address| join::separate(&env_separate, state, address, s),
            onfile: files::handler(&env, state, name_of, s),
            onmessage: move |person| choose(&env, state, busy, &accounts, person, s),
            oncopy: move |address| copy_address(&copy, state, address, copied, s),
        }
    }
}

/// The people whose name or address contains `search`, read again as it
/// or the chats change.
fn use_sections(env: &AppEnv, state: AppState, search: Signal<String>) -> Memo<PeopleSections> {
    let language = use_language();
    let env = env.clone();
    let pulse = env.pulse.clone();
    let people = use_resource(move || {
        // The core sorts and finds people by those names too.
        let _ = ((state.chats)(), (state.book)());
        let query = search().trim().to_owned();
        let pulse = pulse.clone();
        async move { pulse.people(query).await }
    });
    use_memo(use_reactive!(|language| match &*people.read() {
        Some(Ok(people)) => {
            people_sections(
                people,
                &state.book.read(),
                env.clock.now(),
                &env.time_zone,
                language.strings(),
            )
        }
        _ => PeopleSections::default(),
    }))
}

/// What the user and `person` sent each other, read again as the person
/// or the chats change; empty until it is there.
fn use_letters(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    person: Memo<Option<PersonRowView>>,
) -> impl Fn(&str) -> Correspondence {
    let letters = use_resource(move || {
        let _ = (state.chats)();
        let address = person().map(|person| person.address);
        let pulse = pulse.clone();
        async move {
            let parsed = EmailAddress::parse(address.as_deref()?).ok()?;
            // Best effort: without it the card has just the name.
            let letters = pulse.correspondence(parsed).await.ok()?;
            Some((address?, letters))
        }
    });
    move |address| match &*letters.read() {
        // Not those of the person shown before.
        Some(Some((of, letters))) if of == address => letters.clone(),
        _ => Correspondence::default(),
    }
}

/// Puts `address` on the clipboard; then `copied` holds it.
pub fn copy_address(
    copy: &CopyText,
    state: AppState,
    address: String,
    mut copied: Signal<Option<String>>,
    s: &'static Strings,
) {
    let copying = copy(address.clone());
    let mut notice = state.notice;
    spawn(async move {
        if copying.await.is_ok() {
            copied.set(Some(address));
        } else {
            notice.set(Some(s.copy_failed.to_owned()));
        }
    });
}

/// *Message* to `person`: with one account their chat opens (started if
/// new); with several, *New chat* asks which, the address filled in.
pub fn choose(
    env: &AppEnv,
    state: AppState,
    busy: Signal<bool>,
    accounts: &[AccountView],
    person: PersonRowView,
    s: &'static Strings,
) {
    match accounts {
        [only] => new_chat::start(
            env,
            state,
            busy,
            (only.account.id, None),
            Whom::of(person, false),
            s,
        ),
        _ => new_chat::open(state, person.address),
    }
}
