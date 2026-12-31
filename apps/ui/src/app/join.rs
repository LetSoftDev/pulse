//! Joining the chats of one person who writes from several addresses, and
//! separating them again, over the facade (ADR 0036).

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::ChatListItem;
use pulse_core::{AccountId, ConversationId, CoreError, CoreResult, EmailAddress};

use super::blocked::use_blocked;
use super::chat_actions::report;
use super::chats;
use super::env::AppEnv;
use super::lock;
use super::state::{AppState, Pane};
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::JoinDialog;
use crate::view::join::{candidates, join_question};
use crate::view::people::{PersonRowView, chat_person, listed_person};

/// The open dialog. No `Debug`: it holds names and addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct Joining {
    /// The chat it was asked in, where an error is reported; `None` for the
    /// person's card.
    pub chat: Option<ConversationId>,
    /// Whose chat goes on.
    pub person: PersonRowView,
    /// The user's own addresses, which nobody is joined with.
    pub own: Vec<EmailAddress>,
    /// The search text.
    pub search: String,
    /// Whose chat joins it: the question is asked once they are picked.
    pub other: Option<PersonRowView>,
}

/// *Merge with…* in a menu of `chat`.
///
/// # Errors
///
/// As the facade's `chat`.
pub async fn ask_in_chat(
    pulse: Arc<dyn Pulse>,
    chat: ConversationId,
    state: AppState,
    s: &'static Strings,
) -> CoreResult<()> {
    let item = pulse.chat(chat).await?;
    // A thread's menu does not offer it.
    if let Some(person) = chat_person(&item, &state.book.peek()) {
        ask(pulse, state, Some(chat), person, s).await;
    }
    Ok(())
}

/// Asks at once whether to merge `chat` into the one of the person with the
/// address `known`.
///
/// # Errors
///
/// As the facade's `chat` and `people`.
pub async fn ask_into(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    chat: ConversationId,
    known: EmailAddress,
) -> CoreResult<()> {
    let item = pulse.chat(chat).await?;
    let found = pulse.people(known.as_str().to_owned()).await?;
    let book = state.book.peek().clone();
    let Some(other) = chat_person(&item, &book) else {
        return Ok(());
    };
    let mut found = found.iter();
    let person = found.find(|who| who.contact.address == known || who.joined.contains(&known));
    // Somebody in the address book may never have written.
    let person = person.map_or_else(
        || PersonRowView::new(known.to_string(), item.title.clone(), Vec::new()),
        |who| listed_person(who, &book),
    );
    let mut joining = state.joining;
    joining.set(Some(Joining {
        chat: Some(chat),
        person,
        own: Vec::new(),
        search: String::new(),
        other: Some(other),
    }));
    Ok(())
}

/// Opens the dialog for `person`, unless that is the user.
pub async fn ask(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    chat: Option<ConversationId>,
    person: PersonRowView,
    s: &'static Strings,
) {
    let accounts = pulse.accounts().await.unwrap_or_default();
    let own = accounts.iter().map(|view| view.account.own_addresses());
    let own: Vec<_> = own.flatten().collect();
    if own.iter().any(|own| own.as_str() == person.address) {
        return tell(state, chat, s.join_own_address);
    }
    let mut joining = state.joining;
    joining.set(Some(Joining {
        chat,
        person,
        own,
        search: String::new(),
        other: None,
    }));
}

/// Closes the dialog.
pub fn cancel(state: AppState) {
    let mut joining = state.joining;
    joining.set(None);
}

/// Changes what the open dialog holds.
pub fn change(state: AppState, change: impl FnOnce(&mut Joining)) {
    let mut joining = state.joining;
    if let Some(joining) = joining.write().as_mut() {
        change(joining);
    }
}

/// *Merge* in the question. Not tied to a pane, so leaving it cannot cut it
/// short.
pub fn confirm(env: &AppEnv, state: AppState, s: &'static Strings) {
    let mut joining = state.joining;
    let Some(Joining {
        chat,
        person,
        other: Some(other),
        ..
    }) = joining.take()
    else {
        return;
    };
    let env = env.clone();
    spawn_forever(async move {
        if let Err(error) = join(&env, state, &person.address, &other.address).await {
            tell(state, chat, reason(&error, s));
        }
    });
}

/// *Separate* beside `address`: at once, it can be joined again.
pub fn separate(env: &AppEnv, state: AppState, address: String, s: &'static Strings) {
    let mut notice = state.notice;
    notice.set(None);
    let env = env.clone();
    spawn_forever(async move {
        let separated = async {
            let address = EmailAddress::parse(&address)?;
            let pulse = env.pulse.clone();
            let work = async move { pulse.separate_address(address).await };
            with_stored_draft(&env, state, work).await
        };
        if let Err(error) = separated.await {
            tell(state, None, reason(&error, s));
        }
    });
}

async fn join(env: &AppEnv, state: AppState, address: &str, other: &str) -> CoreResult<()> {
    let (address, other) = (EmailAddress::parse(address)?, EmailAddress::parse(other)?);
    let shown = shown_chat_with(env, state).await;
    let pulse = env.pulse.clone();
    let work = async move { pulse.join_addresses(address, other).await };
    with_stored_draft(env, state, work).await?;
    // Its messages may be in the other one now.
    if let Some((chat, account, peer)) = shown
        && matches!(env.pulse.chat(chat).await, Err(CoreError::NotFound(_)))
    {
        let address = peer.to_string();
        let goes_on = env.pulse.start_chat(account, address, None).await?;
        go_on_in(state, chat, goes_on);
    }
    Ok(())
}

/// The chat the pane shows, or goes back to from a forward.
fn shown_chat(state: AppState) -> Option<ConversationId> {
    match &*state.pane.peek() {
        Pane::Conversation(chat) => Some(*chat),
        Pane::Forward(forward) => Some(forward.from),
        _ => None,
    }
}

/// Puts `goes_on` in the place of `chat`, which is gone, in the pane.
fn go_on_in(state: AppState, chat: ConversationId, goes_on: ConversationId) {
    if state.open_conversation() == Some(chat) {
        return chats::open(state, goes_on);
    }
    let mut pane = state.pane;
    if shown_chat(state) == Some(chat)
        && let Pane::Forward(forward) = &mut *pane.write()
    {
        forward.from = goes_on;
    }
}

/// The [`shown_chat`], if it is with one person.
async fn shown_chat_with(
    env: &AppEnv,
    state: AppState,
) -> Option<(ConversationId, AccountId, EmailAddress)> {
    let chat = shown_chat(state)?;
    let ChatListItem {
        account_id, peer, ..
    } = env.pulse.chat(chat).await.ok()?;
    Some((chat, account_id, peer?))
}

/// Does `work`, which moves messages and drafts to other chats, with what is
/// typed stored: nothing is typed, saved or sent meanwhile, and the open chat
/// is loaded anew. The page of a closed window may stand still, so the work
/// itself does not wait for it.
async fn with_stored_draft(
    env: &AppEnv,
    state: AppState,
    work: impl Future<Output = CoreResult<()>> + Send + 'static,
) -> CoreResult<()> {
    let (mut composer, mut reload, mut regrouped) = (state.composer, state.draft, state.regrouped);
    // Once it is there, no message is on its way.
    let saving = env.drafts.lock().lock_owned().await;
    composer.write().sending = true;
    let (pulse, drafts) = (env.pulse.clone(), env.drafts.clone());
    let done = tokio::spawn(async move {
        let _saving = saving;
        drafts.save_pending(&*pulse).await?;
        work.await
    });
    let done = done.await;
    let done = done.unwrap_or_else(|_| Err(CoreError::Storage("interrupted".into())));
    if done.is_ok() {
        // As when a chat opens: at its newest messages, and nothing goes out
        // before the core has said to whom.
        let mut highlight = state.highlight;
        highlight.set(None);
        lock::forget(state);
        regrouped += 1;
    }
    // Loading the draft anew makes the composer editable again.
    reload += 1;
    done
}

fn reason(error: &CoreError, s: &'static Strings) -> &'static str {
    match error {
        CoreError::Validation(_) => s.join_own_address,
        error => error_text(s, error).headline,
    }
}

/// Says `text` where the user asked: in `chat`, or on the person's card.
fn tell(state: AppState, chat: Option<ConversationId>, text: &str) {
    let mut notice = state.notice;
    match chat {
        Some(chat) => report(state, chat, text.to_owned()),
        None => notice.set(Some(text.to_owned())),
    }
}

/// The dialog, while it is open: first whom to join, then the question.
#[component]
pub fn JoinContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let blocked = use_blocked(env.pulse.clone(), state);
    let query = use_memo(move || {
        let joining = state.joining.read();
        joining.as_ref().map(|open| open.search.trim().to_owned())
    });
    let pulse = env.pulse.clone();
    let people = use_resource(move || {
        let _ = (state.book)();
        let (pulse, query) = (pulse.clone(), query());
        async move { pulse.people(query?).await.ok() }
    });
    let Some(open) = (state.joining)() else {
        return rsx! {};
    };
    let Some(other) = open.other else {
        let people = people.read();
        let people = people.as_ref().and_then(Option::as_deref);
        let (people, more) = candidates(
            people.unwrap_or_default(),
            &open.person,
            &open.own,
            &state.book.read(),
        );
        return rsx! {
            JoinDialog {
                name: open.person.title.clone(),
                search: open.search,
                people,
                more,
                onsearch: move |text| change(state, |open| open.search = text),
                onchoose: move |other| change(state, |open| open.other = Some(other)),
                oncancel: move |()| cancel(state),
            }
        };
    };
    let blocked = blocked.read();
    let blocked = blocked.as_deref().unwrap_or_default();
    let asked = join_question(&open.person, &other, blocked, s);
    rsx! {
        ConfirmDialog {
            title: asked.title,
            text: asked.text,
            detail: asked.addresses,
            warning: asked.unblocks.map(str::to_owned),
            confirm: s.join_confirm,
            onconfirm: move |()| confirm(&env, state, s),
            oncancel: move |()| cancel(state),
        }
    }
}
