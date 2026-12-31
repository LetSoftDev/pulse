//! Blocking senders over the facade (ADR 0034): the question, taking it
//! back, and the list the open chat and Settings read.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::{ConversationId, CoreError, EmailAddress};

use super::chat_actions::report;
use super::env::AppEnv;
use super::state::AppState;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::blocked::BlockOffer;

/// The open question. No `Debug`: it holds an address.
#[derive(Clone, PartialEq, Eq)]
pub struct Blocking {
    /// The chat it was asked in: an error is reported there.
    pub chat: ConversationId,
    /// Whom to block.
    pub sender: EmailAddress,
    /// The other addresses of that person, which it goes for as well.
    pub joined: Vec<EmailAddress>,
    /// Whether it was asked in a thread, where others may write too.
    pub in_thread: bool,
}

/// Every blocked sender, read again whenever the chat list changes: a block
/// moves chats. Empty until it is known.
pub(super) fn use_blocked(pulse: Arc<dyn Pulse>, state: AppState) -> Resource<Vec<EmailAddress>> {
    use_resource(move || {
        let _ = (state.chats)();
        let pulse = pulse.clone();
        // Best effort: without the list, nobody is shown as blocked.
        async move { pulse.blocked_senders().await.unwrap_or_default() }
    })
}

/// *Block…*: asks first.
pub fn ask(state: AppState, asked: Blocking) {
    let mut question = state.blocking;
    question.set(Some(asked));
}

/// What the menu of a message in `chat` offers about its sender.
pub(super) fn handler(
    env: &AppEnv,
    state: AppState,
    chat: ConversationId,
    s: &'static Strings,
) -> EventHandler<BlockOffer> {
    let pulse = env.pulse.clone();
    EventHandler::new(move |offer: BlockOffer| {
        if offer.blocked {
            unblock(pulse.clone(), state, chat, offer.sender, s);
        } else {
            let (pulse, sender) = (pulse.clone(), offer.sender);
            spawn_forever(async move {
                let joined = others_of(&*pulse, &sender).await;
                let asked = Blocking {
                    chat,
                    sender,
                    joined,
                    in_thread: true,
                };
                ask(state, asked);
            });
        }
    })
}

/// The other addresses of the person with `address`. Best effort: none if that
/// cannot be read.
async fn others_of(pulse: &dyn Pulse, address: &EmailAddress) -> Vec<EmailAddress> {
    let people = pulse.people(address.as_str().to_owned()).await;
    let addresses = people.unwrap_or_default().into_iter().map(|person| {
        let mut all = person.joined;
        all.insert(0, person.contact.address);
        all
    });
    let mut theirs = addresses.filter(|all| all.contains(address));
    let mut others = theirs.next().unwrap_or_default();
    others.retain(|other| other != address);
    others
}

/// What a question says about the `addresses` of one person, if there are
/// several.
pub(super) fn every_address(addresses: &[EmailAddress], s: &Strings) -> Option<String> {
    let shown: Vec<_> = addresses.iter().map(EmailAddress::as_str).collect();
    (shown.len() > 1).then(|| (s.every_address)(&shown.join(", ")))
}

/// *Block* in the question. Not tied to the pane, so leaving it cannot cut
/// it short.
pub fn confirm(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    let mut question = state.blocking;
    let Some(Blocking { chat, sender, .. }) = question.take() else {
        return;
    };
    spawn_forever(async move {
        if let Err(error) = pulse.block_sender(sender).await {
            let text = match &error {
                CoreError::Validation(_) => s.block_own_address,
                error => error_text(s, error).headline,
            };
            report(state, chat, text.to_owned());
        }
    });
}

/// *Unblock* in `chat`: at once, it can be taken back.
pub fn unblock(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    chat: ConversationId,
    sender: EmailAddress,
    s: &'static Strings,
) {
    spawn_forever(async move {
        if let Err(error) = pulse.unblock_sender(sender).await {
            report(state, chat, error_text(s, &error).headline.to_owned());
        }
    });
}

/// *Unblock* in Settings.
pub fn unblock_in_settings(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    sender: EmailAddress,
    s: &'static Strings,
) {
    let mut notice = state.notice;
    notice.set(None);
    spawn_forever(async move {
        if let Err(error) = pulse.unblock_sender(sender).await {
            notice.set(Some(error_text(s, &error).headline.to_owned()));
        }
    });
}

/// The question, while it is open.
#[component]
pub fn BlockingDialog() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut question = state.blocking;
    let Some(asked) = question() else {
        return rsx! {};
    };
    let addresses = [vec![asked.sender.clone()], asked.joined].concat();
    rsx! {
        ConfirmDialog {
            detail: every_address(&addresses, s),
            title: (s.block_question)(asked.sender.as_str()),
            text: if asked.in_thread { s.block_in_thread_text } else { s.block_question_text },
            confirm: s.block_confirm,
            onconfirm: move |()| confirm(env.pulse.clone(), state, s),
            oncancel: move |()| question.set(None),
        }
    }
}
