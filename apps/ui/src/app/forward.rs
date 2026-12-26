//! *Forward…* over the facade (P12): the pane with the recipient and an
//! optional message, and sending it. A forward may take a while (its
//! files are downloaded first), so it outlives the pane: one that fails
//! after the user went elsewhere waits as a banner above the chat list.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::services::SendRequest;
use pulse_core::views::{AccountView, MessageView};
use pulse_core::{AccountId, AttachmentId, ConversationId, CoreResult, MessageId};

use super::chats;
use super::env::AppEnv;
use super::new_chat::use_people;
use super::state::{AppState, Pane};
use crate::components::{Banner, BannerTone, TextButton};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::ForwardPane;
use crate::view::people::new_chat_target;
use crate::view::timeline::{QuoteView, quote};

/// A forward: what the pane opens with, and what is sent. No `Debug`: it
/// holds an address and text.
#[derive(Clone, PartialEq, Eq)]
pub struct Forward {
    /// Which opening of the pane it belongs to: the same message can be
    /// forwarded again while an earlier forward of it is being sent.
    pub opening: u64,
    /// The message.
    pub message: MessageId,
    /// Its account, which sends the forward.
    pub account: AccountId,
    /// Its conversation, where *Cancel* goes back to.
    pub from: ConversationId,
    /// Its author and first line.
    pub quote: QuoteView,
    /// Its files; they are forwarded too.
    pub files: Vec<AttachmentId>,
    /// Whether it was encrypted: it goes on in the clear.
    pub encrypted: bool,
    /// Whether the user agreed to that.
    pub reveals: bool,
    /// Who to.
    pub to: String,
    /// What the user adds.
    pub text: String,
}

/// The forwards the user is not looking at. No `Debug`, like [`Forward`].
#[derive(Clone, Default)]
pub struct Forwards {
    /// How many times the pane was opened.
    opened: u64,
    /// Being sent.
    sending: Vec<Forward>,
    /// Failed after their pane was left, each with its error.
    failed: Vec<(Forward, String)>,
}

impl Forwards {
    /// Whether `message` is on its way to `address` already.
    pub fn is_sending(&self, message: MessageId, address: &str) -> bool {
        self.sending
            .iter()
            .any(|forward| forward.message == message && forward.to == address)
    }
}

/// Opens the forward pane for `message`, if it is among `messages`, with
/// a fresh notice line.
pub fn open(state: AppState, messages: &[MessageView], message: MessageId, s: &Strings) {
    let Some(found) = messages.iter().find(|view| view.message.id == message) else {
        return;
    };
    let forward = Forward {
        opening: 0,
        message,
        account: found.message.account_id,
        from: found.message.conversation_id,
        quote: quote(&found.message, s),
        files: found
            .message
            .attachments
            .iter()
            .map(|file| file.id)
            .collect(),
        encrypted: found.message.encryption.is_some(),
        reveals: false,
        to: String::new(),
        text: String::new(),
    };
    show(state, forward, None);
}

/// Shows the pane with `forward` filled in and `notice` on its line.
fn show(state: AppState, mut forward: Forward, notice: Option<String>) {
    let (mut pane, mut line, mut forwards) = (state.pane, state.notice, state.forwards);
    let opening = {
        let mut forwards = forwards.write();
        forwards.opened += 1;
        forwards.opened
    };
    forward.opening = opening;
    line.set(notice);
    pane.set(Pane::Forward(forward));
}

/// The forward pane, starting with `forward`.
#[component]
pub fn ForwardContainer(forward: Forward) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut to = use_signal(|| forward.to.clone());
    let mut text = use_signal(|| forward.text.clone());
    let mut reveals = use_signal(|| forward.reveals);
    let people = use_people(env.pulse.clone(), to);
    let target = new_chat_target(&to());
    let forwards = state.forwards.read();
    let is_mine = |sending: &Forward| sending.opening == forward.opening;
    let busy = forwards.sending.iter().any(is_mine);
    let can_send = target
        .as_ref()
        .is_some_and(|address| !forwards.is_sending(forward.message, address));
    let from = forward.from;
    rsx! {
        ForwardPane {
            to: to(),
            people: people(),
            text: text(),
            quote: forward.quote.clone(),
            has_files: !forward.files.is_empty(),
            reveals: forward.encrypted.then_some(reveals()),
            can_send,
            busy,
            notice: (state.notice)(),
            onto: move |typed| to.set(typed),
            ontext: move |typed| text.set(typed),
            onreveal: move |agreed| reveals.set(agreed),
            onsend: move |()| {
                if let Some(address) = target.clone() {
                    let filled = Forward {
                        to: address,
                        text: text.peek().trim().to_owned(),
                        reveals: *reveals.peek(),
                        ..forward.clone()
                    };
                    send(env.pulse.clone(), state, filled, s);
                }
            },
            oncancel: move |()| chats::open(state, from),
        }
    }
}

/// Sends `forward` and opens the chat with its recipient. A failure shows
/// on the pane's notice line. Not tied to the pane: when it was left, the
/// user stays where they are, and a failure becomes a banner
/// ([`ForwardBanners`]). A forward of the same message to the same address
/// that is still being sent is not sent twice.
pub fn send(pulse: Arc<dyn Pulse>, state: AppState, forward: Forward, s: &'static Strings) {
    let (mut forwards, mut notice) = (state.forwards, state.notice);
    if forwards.peek().is_sending(forward.message, &forward.to) {
        return;
    }
    notice.set(None);
    forwards.write().sending.push(forward.clone());
    spawn_forever(async move {
        let sent = deliver(&*pulse, &forward).await;
        let opening = forward.opening;
        forwards
            .write()
            .sending
            .retain(|sending| sending.opening != opening);
        let shown = matches!(&*state.pane.peek(), Pane::Forward(shown) if shown.opening == opening);
        match sent {
            Ok(chat) if shown => chats::open(state, chat),
            Ok(_) => {}
            Err(error) => {
                let error = error_text(s, &error).headline.to_owned();
                if shown {
                    notice.set(Some(error));
                } else {
                    forwards.write().failed.push((forward, error));
                }
            }
        }
    });
}

/// Downloads the files, then starts (or finds) the chat with the
/// recipient and sends the forward in it: a download that fails leaves no
/// empty chat behind.
async fn deliver(pulse: &dyn Pulse, forward: &Forward) -> CoreResult<ConversationId> {
    for file in &forward.files {
        pulse.download_attachment(*file).await?;
    }
    let chat = pulse
        .start_chat(forward.account, forward.to.clone(), None)
        .await?;
    pulse
        .send_message(SendRequest {
            conversation: chat,
            body_text: forward.text.clone(),
            bcc: Vec::new(),
            attachments: Vec::new(),
            reply_to: None,
            forward_of: Some(forward.message),
            reveals_encrypted: forward.reveals,
            // A draft in that chat is not part of this: it stays.
            draft_revision: None,
            send_at: None,
        })
        .await?;
    Ok(chat)
}

/// Above the chat list: the forwards that failed after their pane was
/// left. *Try again* opens the pane as it was, with the error. Those of
/// an account that is not among `accounts` (removed) are not shown.
#[component]
pub fn ForwardBanners(accounts: Vec<AccountView>) -> Element {
    let state = use_context::<AppState>();
    let s = use_strings();
    let has = |id: AccountId| accounts.iter().any(|view| view.account.id == id);
    let forwards = state.forwards.read();
    let failed = forwards
        .failed
        .iter()
        .filter(|(forward, _)| has(forward.account))
        .map(|(forward, _)| (forward.opening, (s.forward_failed)(&forward.to)));
    rsx! {
        for (opening , text) in failed {
            Banner { key: "{opening}", text, tone: BannerTone::Danger,
                TextButton { label: s.try_again, onclick: move |()| reopen(state, opening) }
                TextButton { label: s.dismiss, onclick: move |()| dismiss(state, opening) }
            }
        }
    }
}

/// *Try again*: the failed forward leaves the banners for the pane.
pub fn reopen(state: AppState, opening: u64) {
    if let Some((forward, error)) = take_failed(state, opening) {
        show(state, forward, Some(error));
    }
}

/// *Dismiss*: the failed forward is given up.
pub fn dismiss(state: AppState, opening: u64) {
    take_failed(state, opening);
}

/// Takes a failed forward, with its error, off the banners.
fn take_failed(state: AppState, opening: u64) -> Option<(Forward, String)> {
    let mut forwards = state.forwards;
    let mut forwards = forwards.write();
    let mut failed = forwards.failed.iter();
    let at = failed.position(|(forward, _)| forward.opening == opening)?;
    Some(forwards.failed.remove(at))
}
