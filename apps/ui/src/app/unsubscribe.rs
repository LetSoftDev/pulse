//! *Unsubscribe* over the facade (ADR 0020): asks the mail server how, asks
//! the user, sends the request, says what came of it.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::{UnsubscribeOffer, UnsubscribeWay};
use pulse_core::{ConversationId, CoreError, CoreResult};

use super::env::AppEnv;
use super::state::AppState;
use super::{chat_actions, chats, original};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::UnsubscribeDialog;
use crate::view::chat_rows::title_of;
use crate::view::unsubscribe::{UnsubscribeStep, unsubscribe_view};

/// The open dialog. No `Debug`: it holds a chat's title.
#[derive(Clone, PartialEq, Eq)]
pub struct Unsubscribing {
    /// The newsletter's chat.
    pub chat: ConversationId,
    /// Its title, once read.
    pub title: String,
    /// Where it is.
    pub step: UnsubscribeStep,
}

/// *Unsubscribe* in the menu or the header of `chat`: finds out how. The
/// sender learns nothing. If that fails, the dialog closes and a line says
/// why where the user looks.
pub async fn ask(
    pulse: Arc<dyn Pulse>,
    chat: ConversationId,
    state: AppState,
    s: &'static Strings,
) {
    let mut open = state.unsubscribing;
    open.set(Some(Unsubscribing {
        chat,
        title: String::new(),
        step: UnsubscribeStep::Asking,
    }));
    let found = find_offer(&*pulse, chat, state).await;
    if !is_at(state, chat, |step| *step == UnsubscribeStep::Asking) {
        // Cancelled meanwhile.
        return;
    }
    match found {
        Ok((title, offer)) => open.set(Some(Unsubscribing {
            chat,
            title: title.unwrap_or_else(|| s.no_subject.to_owned()),
            step: UnsubscribeStep::Offered(offer),
        })),
        Err(error) => {
            open.set(None);
            let text = match &error {
                CoreError::NotFound(_) => s.unsubscribe_gone,
                error => error_text(s, error).headline,
            };
            chat_actions::report(state, chat, text.to_owned());
        }
    }
}

/// The chat's title and what its newsletter offers.
async fn find_offer(
    pulse: &dyn Pulse,
    chat: ConversationId,
    state: AppState,
) -> CoreResult<(Option<String>, UnsubscribeOffer)> {
    let title = title_of(&pulse.chat(chat).await?, &state.book.peek());
    Ok((title, pulse.unsubscribe_offer(chat).await?))
}

/// Whether the dialog is still that of `chat`, at a step like `wanted`.
fn is_at(
    state: AppState,
    chat: ConversationId,
    wanted: impl FnOnce(&UnsubscribeStep) -> bool,
) -> bool {
    let open = state.unsubscribing.peek();
    open.as_ref()
        .is_some_and(|open| open.chat == chat && wanted(&open.step))
}

/// Closes the dialog, unless the request is on its way.
pub fn cancel(state: AppState) {
    let mut open = state.unsubscribing;
    let sending = open
        .peek()
        .as_ref()
        .is_some_and(|open| matches!(open.step, UnsubscribeStep::Sending(_)));
    if !sending {
        open.set(None);
    }
}

/// The dialog's main button. Where it opens a page, the browser does that
/// (the button is a link) and the dialog closes.
pub fn confirm(env: &AppEnv, state: AppState) {
    let mut open = state.unsubscribing;
    let Some(asked) = open.peek().clone() else {
        return;
    };
    match asked.step {
        UnsubscribeStep::Asking | UnsubscribeStep::Sending(_) => {}
        UnsubscribeStep::Offered(offer) => match &offer.way {
            UnsubscribeWay::OneClick(_) => send(env, state, asked.chat, offer),
            UnsubscribeWay::Page(_) => open.set(None),
            UnsubscribeWay::NotOffered => {
                open.set(None);
                chats::open(state, asked.chat);
                original::show(state, offer.message);
            }
        },
        UnsubscribeStep::Failed { .. } => open.set(None),
        UnsubscribeStep::Accepted => {
            open.set(None);
            let pulse = env.pulse.clone();
            spawn_forever(async move {
                // Gone already if it cannot be read.
                if let Ok(chat) = pulse.chat(asked.chat).await {
                    chat_actions::ask_delete_chat(state, &chat, Some(asked.title));
                }
            });
        }
    }
}

/// Sends the request the user agreed to. Not tied to a pane, so leaving it
/// cannot cut the request short.
fn send(env: &AppEnv, state: AppState, chat: ConversationId, offer: UnsubscribeOffer) {
    set_step(state, UnsubscribeStep::Sending(offer.clone()));
    let pulse = env.pulse.clone();
    spawn_forever(async move {
        let outcome = pulse.unsubscribe(offer.clone()).await;
        if !is_at(state, chat, |step| {
            matches!(step, UnsubscribeStep::Sending(_))
        }) {
            return;
        }
        let step = match (outcome, offer.way) {
            (Err(error), UnsubscribeWay::OneClick(link)) => UnsubscribeStep::Failed {
                link,
                unanswered: matches!(error, CoreError::Network(_)),
            },
            _ => UnsubscribeStep::Accepted,
        };
        set_step(state, step);
    });
}

fn set_step(state: AppState, step: UnsubscribeStep) {
    let mut open = state.unsubscribing;
    if let Some(open) = open.write().as_mut() {
        open.step = step;
    }
}

/// The dialog, while one is open.
#[component]
pub fn UnsubscribeContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let Some(open) = (state.unsubscribing)() else {
        return rsx! {};
    };
    let view = unsubscribe_view(&open.title, &open.step, env.clock.now(), &env.time_zone, s);
    rsx! {
        UnsubscribeDialog {
            view,
            onconfirm: move |()| confirm(&env, state),
            oncancel: move |()| cancel(state),
        }
    }
}
