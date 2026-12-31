//! *Forward…* over the facade (P12): the pane with the recipient and an
//! optional message, and sending it. A forward may take a while (its
//! files are downloaded first), so it outlives the pane: one that fails
//! after the user went elsewhere waits as a banner above the chat list.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Account, Message};
use pulse_core::rules::sender;
use pulse_core::services::SendRequest;
use pulse_core::views::{AccountView, MessageView};
use pulse_core::{AccountId, AttachmentId, ConversationId, CoreResult, EmailAddress, MessageId};

use super::chats;
use super::env::AppEnv;
use super::lock;
use super::new_chat::use_people;
use super::state::{AppState, Pane};
use crate::components::{Banner, BannerTone, TextButton};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::ForwardPane;
use crate::view::address_choice::address_choice;
use crate::view::lock::{ForwardLock, forward_lock};
use crate::view::people::new_chat_target;
use crate::view::timeline::quote;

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
    /// The one the forward goes out from.
    pub sender: EmailAddress,
    /// Its conversation, where *Cancel* goes back to.
    pub from: ConversationId,
    /// The message itself, to quote it.
    pub quoted: Arc<Message>,
    /// Its files; they are forwarded too.
    pub files: Vec<AttachmentId>,
    /// Whether it was encrypted.
    pub encrypted: bool,
    /// Whether the forward goes out encrypted, as the pane showed.
    pub sealed: bool,
    /// Whether the user agreed that an encrypted message goes on in the
    /// clear.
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

/// Opens the forward pane for `message` of `account`, if it is among
/// `messages`, with a fresh notice line.
pub fn open(state: AppState, messages: &[MessageView], message: MessageId, account: &Account) {
    let Some(found) = messages.iter().find(|view| view.message.id == message) else {
        return;
    };
    let forward = Forward {
        opening: 0,
        message,
        account: account.id,
        sender: sender(account, Some(&found.message), None),
        from: found.message.conversation_id,
        quoted: Arc::new(found.message.clone()),
        files: found
            .message
            .attachments
            .iter()
            .map(|file| file.id)
            .collect(),
        encrypted: found.message.encryption.is_some(),
        sealed: false,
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
    pane.set(Pane::Forward(Box::new(forward)));
}

impl Forward {
    /// This forward as it is sent to `address` with `text`, in the way
    /// (`how`) the pane shows. `None` if it must not be sent: a lock holds
    /// it back, or it was encrypted, would go out in the clear and the user
    /// did not agree.
    fn ready(&self, address: String, text: &str, how: &ForwardLock, agreed: bool) -> Option<Self> {
        let open = *how == ForwardLock::Open;
        let sealed = *how == ForwardLock::Sealed;
        let reveals = self.encrypted && open;
        (sealed || (open && (agreed || !reveals))).then(|| Self {
            to: address,
            text: text.trim().to_owned(),
            sealed,
            reveals,
            ..self.clone()
        })
    }
}

/// The forward pane, starting with `forward`; `accounts` as they are now.
#[component]
pub fn ForwardContainer(forward: Forward, accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut to = use_signal(|| forward.to.clone());
    let mut text = use_signal(|| forward.text.clone());
    // To whom the user agreed to forward it in the clear: to nobody else.
    let mut agreed_for = use_signal(|| forward.reveals.then(|| forward.to.clone()));
    let people = use_people(env.pulse.clone(), state, to);
    let target = new_chat_target(&to());
    let mut accounts = accounts.into_iter().map(|view| view.account);
    let account = accounts.find(|account| account.id == forward.account);
    let own = account.map_or_else(Vec::new, |account| account.own_addresses());
    let mut from = use_signal(|| still_own(&own, &forward.sender));
    let how = use_how(env.pulse.clone(), &forward, (from, to), s);
    let agreed = target.is_some() && agreed_for() == target;
    let ready = target
        .clone()
        .zip(how.clone())
        .and_then(|(address, how)| forward.ready(address, &text.read(), &how, agreed))
        .map(|ready| Forward {
            sender: from(),
            ..ready
        });
    let forwards = state.forwards.read();
    let is_mine = |sending: &Forward| sending.opening == forward.opening;
    let chat = forward.from;
    rsx! {
        ForwardPane {
            sender: address_choice(&own, &from.read()),
            to: to(),
            addressed: target.is_some(),
            people: people(),
            text: text(),
            quote: quote(&forward.quoted, &state.book.read(), s),
            has_files: !forward.files.is_empty(),
            sealed: how == Some(ForwardLock::Sealed),
            reveals: (forward.encrypted && how == Some(ForwardLock::Open)).then_some(agreed),
            can_send: ready
                .as_ref()
                .is_some_and(|ready| !forwards.is_sending(ready.message, &ready.to)),
            busy: forwards.sending.iter().any(is_mine),
            notice: match how {
                Some(ForwardLock::Held(reason)) => Some(reason),
                _ => (state.notice)(),
            },
            onfrom: move |index: usize| {
                if let Some(picked) = own.get(index) {
                    from.set(picked.clone());
                }
            },
            onto: move |typed| to.set(typed),
            ontext: move |typed| text.set(typed),
            onreveal: move |agreed: bool| agreed_for.set(target.clone().filter(|_| agreed)),
            onsend: move |()| {
                if let Some(ready) = ready.clone() {
                    send(env.pulse.clone(), state, ready, s);
                }
            },
            oncancel: move |()| chats::open(state, chat),
        }
    }
}

/// `sender`, or the main one of the user's addresses `own` if it is not among
/// them any more: the forward may have been tried a while ago.
fn still_own(own: &[EmailAddress], sender: &EmailAddress) -> EmailAddress {
    let main = own.first().filter(|_| !own.contains(sender));
    main.unwrap_or(sender).clone()
}

/// How `forward` would go out from the address `from` to the one in `to`.
/// `None` until the lock of these very addresses is known: nothing is sent before.
fn use_how(
    pulse: Arc<dyn Pulse>,
    forward: &Forward,
    (from, to): (Signal<EmailAddress>, Signal<String>),
    s: &'static Strings,
) -> Option<ForwardLock> {
    let account = forward.account;
    let state = use_context::<AppState>();
    let target = use_memo(move || new_chat_target(&to()));
    let lock = use_resource(move || {
        // The lock of that chat or a key may change meanwhile.
        let _ = (state.chats)();
        let (pulse, from, address) = (pulse.clone(), from(), target());
        async move {
            let address = address?;
            let lock = pulse.lock_to(account, from.clone(), address.clone()).await;
            Some((from, address, lock))
        }
    });
    let lock = lock.read();
    let (asked_from, address, lock) = lock.as_ref()?.as_ref()?;
    let is_current = *asked_from == *from.read() && Some(address) == target.read().as_ref();
    is_current.then(|| match lock {
        Ok(lock) => forward_lock(lock.as_ref(), address, forward.encrypted, s),
        Err(error) => ForwardLock::Held(error_text(s, error).headline.to_owned()),
    })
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
                lock::read_again_after(state, &error);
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
            encrypted: forward.sealed,
            // A draft in that chat is not part of this: it stays.
            draft_revision: None,
            send_at: None,
            from: Some(forward.sender.clone()),
            to: Some(EmailAddress::parse(&forward.to)?),
            unsigned: false,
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

#[cfg(test)]
mod tests {
    use pulse_core::testing::fixtures::{OWNER, addr};

    use super::*;
    use crate::preview::fixtures::{NOW, message};

    fn forward(encrypted: bool) -> Forward {
        Forward {
            opening: 1,
            message: MessageId::new(),
            account: AccountId::new(),
            sender: addr(OWNER),
            from: ConversationId::new(),
            quoted: Arc::new(message("m@pulse.example", "At noon", NOW, false).message),
            files: Vec::new(),
            encrypted,
            sealed: false,
            reveals: false,
            to: String::new(),
            text: String::new(),
        }
    }

    /// Whether it goes out, as (sealed, reveals).
    fn sent(encrypted: bool, how: &ForwardLock, agreed: bool) -> Option<(bool, bool)> {
        let to = "boris@pulse.example";
        let ready = forward(encrypted).ready(to.into(), " Look \n", how, agreed)?;
        assert_eq!((ready.to.as_str(), ready.text.as_str()), (to, "Look"));
        Some((ready.sealed, ready.reveals))
    }

    #[test]
    fn a_forward_tried_again_goes_from_an_address_the_user_still_has() {
        let (main, work) = (addr(OWNER), addr("me@work.example"));
        assert!(still_own(&[main.clone(), work.clone()], &work) == work);
        assert!(still_own(std::slice::from_ref(&main), &work) == main);
    }

    #[test]
    fn a_forward_goes_out_as_the_pane_shows() {
        let (open, sealed) = (ForwardLock::Open, ForwardLock::Sealed);
        for agreed in [true, false] {
            assert_eq!(sent(false, &open, agreed), Some((false, false)));
            assert_eq!(sent(false, &sealed, agreed), Some((true, false)));
            assert_eq!(sent(true, &sealed, agreed), Some((true, false)));
            let held = ForwardLock::Held("no key".into());
            assert_eq!(sent(false, &held, agreed), None);
            assert_eq!(sent(true, &held, agreed), None);
        }
        assert_eq!(sent(true, &open, true), Some((false, true)));
        assert_eq!(sent(true, &open, false), None, "not without a yes");
    }
}
