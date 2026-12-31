//! What the user answers when somebody writes from a new address under the name
//! of a person they know (ADR 0039).

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::views::ChatListItem;
use pulse_core::{ConversationId, EmailAddress};

use super::chat_actions::report;
use super::env::AppEnv;
use super::join;
use super::state::AppState;
use crate::components::NewAddressLine;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};

/// The warning in the chat of `item`, if there is something to warn of.
#[component]
pub fn NewAddressContainer(item: ChatListItem, onblock: EventHandler<()>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let id = item.conversation_id;
    let Some((known, address)) = item.namesake.zip(item.peer) else {
        return rsx! {};
    };
    let (shown_known, shown_address) = (known.to_string(), address.to_string());
    let join_env = env.clone();
    rsx! {
        NewAddressLine {
            known: shown_known,
            address: shown_address,
            onsame: move |()| same_person(&join_env, state, id, known.clone(), s),
            onfine: move |()| confirm(&env, state, id, address.clone(), s),
            onblock,
        }
    }
}

/// *It's the same person*: asks whether to merge `chat` into the chat of the
/// one with the address `known`.
pub fn same_person(
    env: &AppEnv,
    state: AppState,
    chat: ConversationId,
    known: EmailAddress,
    s: &'static Strings,
) {
    let pulse = env.pulse.clone();
    spawn_forever(async move {
        if let Err(error) = join::ask_into(pulse, state, chat, known).await {
            report(state, chat, error_text(s, &error).headline.to_owned());
        }
    });
}

/// *It's fine*: no warning of `address` any more. Not tied to the pane, so
/// leaving it cannot cut it short.
pub fn confirm(
    env: &AppEnv,
    state: AppState,
    chat: ConversationId,
    address: EmailAddress,
    s: &'static Strings,
) {
    let (pulse, mut focus) = (env.pulse.clone(), state.composer_focus);
    spawn_forever(async move {
        match pulse.confirm_sender(address).await {
            // The button that had the focus goes away.
            Ok(()) => focus += 1,
            Err(error) => report(state, chat, error_text(s, &error).headline.to_owned()),
        }
    });
}
