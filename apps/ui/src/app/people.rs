//! The *People* tab over the facade (plan U38): contacts with a search
//! field; choosing one opens the chat at once with one account, or P11
//! with the address filled in when there are several.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::AccountView;

use super::env::AppEnv;
use super::new_chat::{self, use_people};
use super::state::AppState;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::PeoplePane;
use crate::view::people::PersonRowView;

/// The people pane.
#[component]
pub fn PeopleContainer(accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut search = use_signal(String::new);
    let busy = use_signal(|| false);
    let people = use_people(env.pulse.clone(), search);
    rsx! {
        PeoplePane {
            search: search(),
            people: people(),
            notice: (state.notice)(),
            busy: busy(),
            onsearch: move |text| search.set(text),
            onchoose: move |person| choose(env.pulse.clone(), state, busy, &accounts, person, s),
        }
    }
}

/// `person` was chosen: with one account their chat opens (started if
/// new); with several, *New chat* asks which, the address filled in.
pub fn choose(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    busy: Signal<bool>,
    accounts: &[AccountView],
    person: PersonRowView,
    s: &'static Strings,
) {
    match accounts {
        [only] => new_chat::start(
            pulse,
            state,
            busy,
            only.account.id,
            person.address,
            person.name,
            s,
        ),
        _ => new_chat::open(state, person.address),
    }
}
