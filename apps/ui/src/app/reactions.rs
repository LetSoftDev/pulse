//! Putting an emoji on a message, choosing it among all, and taking it off
//! before it goes.
//!
//! A reaction never touches the composer, so unlike a message it is simply
//! cancelled ([`take_back`](super::take_back) is for those).

use std::sync::Arc;
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::MessageView;
use pulse_core::{CoreError, EncryptionError, MessageId, OutboxJobId};

use super::env::AppEnv;
use super::lock;
use super::settings;
use super::state::AppState;
use crate::components::{EmojiPicker, PickerPlace, UndoPill};
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::view::reactions::{HeldReaction, ReactionTap, Reactions};
use crate::view::settings::SettingChange;

/// How often the pill says anew how long there is.
const TICK: Duration = Duration::from_millis(500);

/// The message of the open chat that all emoji are open for. They close when
/// it is deleted elsewhere, and with the chat.
pub fn use_emoji_picking(
    state: AppState,
    messages: Signal<Vec<MessageView>>,
) -> Signal<Option<(MessageId, PickerPlace)>> {
    let mut picking = state.picking_emoji;
    use_effect(move || {
        let messages = messages.read();
        let is_there = |id| messages.iter().any(|view| view.message.id == id);
        if picking().is_some_and(|(id, _)| !is_there(id)) {
            picking.set(None);
        }
    });
    use_drop(move || picking.set(None));
    picking
}

/// Closes all emoji. The keyboard goes on in the message field: the menu they
/// may have been opened from is gone.
pub fn stop_picking(state: AppState) {
    let (mut picking, mut focus) = (state.picking_emoji, state.composer_focus);
    picking.set(None);
    focus += 1;
}

/// All emoji, for a message that has `reactions`.
#[component]
pub fn EmojiPickerContainer(
    place: PickerPlace,
    reactions: Reactions,
    ontap: EventHandler<ReactionTap>,
    onclose: EventHandler<()>,
) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let pulse = env.pulse.clone();
    let used = use_resource(move || {
        let pulse = pulse.clone();
        // Best effort: without them the common ones are shown.
        async move { pulse.used_emoji().await.unwrap_or_default() }
    });
    // Drawn at once with other emoji first, these would jump under the pointer.
    let Some(used) = used() else {
        return rsx! {};
    };
    rsx! {
        EmojiPicker {
            place,
            used,
            reactions,
            ontap,
            ontone: move |tone| {
                settings::save(env.pulse.clone(), state, SettingChange::SkinTone(tone));
            },
            onclose,
        }
    }
}

/// *You reacted …* with *Undo* for as long as the reaction waits.
#[component]
pub fn HeldReactionContainer(held: HeldReaction, onundo: EventHandler<OutboxJobId>) -> Element {
    let env = use_context::<AppEnv>();
    let s = use_strings();
    let clock = env.clock.clone();
    let mut now = use_signal(|| clock.now());
    use_future(move || {
        let clock = env.clock.clone();
        async move {
            loop {
                tokio::time::sleep(TICK).await;
                now.set(clock.now());
            }
        }
    });
    let Some(seconds) = held.seconds_left(now()) else {
        return rsx! {};
    };
    let job = held.job;
    rsx! {
        UndoPill {
            text: (s.you_reacted)(&held.emoji),
            left: (s.sends_in)(seconds),
            onundo: move |()| onundo.call(job),
        }
    }
}

/// Puts `emoji` on `message`; the core's events show it.
pub async fn react(
    pulse: Arc<dyn Pulse>,
    (message, emoji): (MessageId, String),
    state: AppState,
    s: &'static Strings,
) {
    if let Err(error) = pulse.react(message, emoji).await {
        lock::read_again_after(state, &error);
        say(state, error_text(s, &error).headline);
    }
}

/// *Undo* and *Remove*: the reaction of `job` does not go out.
pub async fn cancel(pulse: Arc<dyn Pulse>, job: OutboxJobId, state: AppState, s: &'static Strings) {
    if let Err(error) = pulse.cancel_outbox(job).await {
        say(
            state,
            match error {
                CoreError::Validation(_) if EncryptionError::of(&error).is_none() => {
                    s.too_late_to_cancel
                }
                error => error_text(s, &error).headline,
            },
        );
    }
}

fn say(state: AppState, text: &str) {
    let mut notice = state.notice;
    notice.set(Some(text.to_owned()));
}
