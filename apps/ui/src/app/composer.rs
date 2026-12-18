//! The composer over the facade: the draft (loaded, autosaved after a
//! pause, saved when the conversation closes), files and sending.

use std::sync::Arc;
use std::time::Duration;

use dioxus::html::FileData;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::ports::Clock;
use pulse_core::{AccountId, ConversationId};

use super::env::AppEnv;
use super::state::AppState;
use crate::components::{Composer, ComposerFile};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::composer::Composer as Draft;
use crate::view::files::{check_attach_size, mime_for, type_badge};
use crate::view::format::file_size;
use crate::view::timeline::QuoteView;

/// The pause after the last edit before the draft is saved (plan U22).
const AUTOSAVE_PAUSE: Duration = Duration::from_millis(800);

/// The composer of the open conversation; `reply` is the quote of the
/// message replied to, when it is on the page.
#[component]
pub fn ComposerContainer(
    conversation: ConversationId,
    account: AccountId,
    reply: Option<QuoteView>,
) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut composer = state.composer;
    let busy = use_signal(|| false);
    let pulse = env.pulse.clone();
    // The draft is loaded when the conversation opens and after *Edit*.
    let _draft = use_resource(move || {
        let _ = (state.draft)();
        let pulse = pulse.clone();
        async move {
            let draft = pulse.draft(conversation).await.ok().flatten();
            composer.set(Draft::from_draft(draft));
        }
    });
    let (pulse, clock) = (env.pulse.clone(), env.clock.clone());
    use_drop(move || {
        let draft = composer.peek();
        if draft.generation > 0 {
            let draft = draft.to_draft(conversation, account, clock.now());
            let pulse = pulse.clone();
            dioxus::core::spawn_forever(async move {
                let _ = pulse.save_draft(draft).await;
            });
        }
    });
    let current = composer.read().clone();
    let files: Vec<_> = current
        .files
        .iter()
        .map(|file| ComposerFile {
            name: file.file_name.clone(),
            size: file_size(file.size, s),
            badge: type_badge(&file.file_name, s),
        })
        .collect();
    let owner = (conversation, account);
    let (pulse_send, pulse_files) = (env.pulse.clone(), env.pulse.clone());
    let (pulse_edit, clock_edit) = (env.pulse.clone(), env.clock.clone());
    let (clock_files, clock_remove, pulse_remove) =
        (env.clock.clone(), env.clock.clone(), env.pulse.clone());
    rsx! {
        Composer {
            text: current.text.clone(),
            files,
            reply: reply.filter(|_| current.reply_to.is_some()),
            can_send: current.can_send(),
            busy: busy(),
            oninput: move |text| {
                {
                    let mut draft = composer.write();
                    draft.text = text;
                    draft.edited();
                }
                spawn(autosave(pulse_edit.clone(), clock_edit.clone(), owner, state));
            },
            onsend: move |()| {
                spawn(send(pulse_send.clone(), conversation, state, busy, s));
            },
            onattach: move |picked| {
                spawn(attach(pulse_files.clone(), clock_files.clone(), owner, picked, state, s));
            },
            onremove_file: move |index| {
                {
                    let mut draft = composer.write();
                    if index < draft.files.len() {
                        draft.files.remove(index);
                        draft.edited();
                    }
                }
                spawn(autosave(pulse_remove.clone(), clock_remove.clone(), owner, state));
            },
            onclear_reply: move |()| {
                let mut draft = composer.write();
                draft.reply_to = None;
                draft.edited();
            },
        }
    }
}

/// Saves the draft after [`AUTOSAVE_PAUSE`], unless it changed meanwhile
/// (a later autosave then saves it).
pub async fn autosave(
    pulse: Arc<dyn Pulse>,
    clock: Arc<dyn Clock>,
    owner: (ConversationId, AccountId),
    state: AppState,
) {
    let generation = state.composer.peek().generation;
    tokio::time::sleep(AUTOSAVE_PAUSE).await;
    if state.composer.peek().generation == generation {
        save_now(&pulse, &clock, owner, state).await;
    }
}

/// Saves the draft at once.
async fn save_now(
    pulse: &Arc<dyn Pulse>,
    clock: &Arc<dyn Clock>,
    (conversation, account): (ConversationId, AccountId),
    state: AppState,
) {
    let at = clock.now();
    let draft = state.composer.peek().to_draft(conversation, account, at);
    if pulse.save_draft(draft).await.is_ok() {
        let mut composer = state.composer;
        composer.write().saved(at);
    }
}

/// Sends the composer's message; on success the composer is emptied, on
/// failure the text stays and the error shows.
pub async fn send(
    pulse: Arc<dyn Pulse>,
    conversation: ConversationId,
    state: AppState,
    mut busy: Signal<bool>,
    s: &'static Strings,
) {
    let (mut composer, mut notice) = (state.composer, state.notice);
    let Some(request) = composer.peek().send_request(conversation) else {
        return;
    };
    busy.set(true);
    let result = pulse.send_message(request).await;
    busy.set(false);
    match result {
        Ok(_) => {
            composer.write().sent();
            notice.set(None);
        }
        Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
    }
}

/// Adds picked files to the draft (each at most 25 MiB, refused before it
/// is read), then saves the draft so it refers to them.
pub async fn attach(
    pulse: Arc<dyn Pulse>,
    clock: Arc<dyn Clock>,
    owner: (ConversationId, AccountId),
    picked: Vec<FileData>,
    state: AppState,
    s: &'static Strings,
) {
    let (mut composer, mut notice) = (state.composer, state.notice);
    for file in picked {
        let name = file.name();
        if check_attach_size(file.size()).is_err() {
            notice.set(Some((s.file_too_large)(&name)));
            continue;
        }
        let Ok(bytes) = file.read_bytes().await else {
            notice.set(Some(s.error_storage.to_owned()));
            continue;
        };
        let mime = mime_for(&name).to_owned();
        match pulse.attach_file(name, mime, bytes.to_vec()).await {
            Ok(attachment) => {
                let mut draft = composer.write();
                draft.files.push(attachment);
                draft.edited();
            }
            Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
        }
    }
    save_now(&pulse, &clock, owner, state).await;
}
