//! How the composer's message would go out, asked of the core: whom to, from
//! which address, with which lock and signature.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::services::SendRequest;
use pulse_core::views::Addressing;

use super::lock::ShownLock;
use super::state::AppState;
use crate::i18n::{Strings, error_text};
use crate::view::composer::Addressed;
use crate::view::lock::lock_view;

/// How the composer's message would go out; its lock and sender go to
/// [`AppState::lock`]. Read again when the draft answers another message or
/// goes out from another address, when the conversation changes, and when
/// anything about the account does (its key, somebody else's). If that
/// fails, what was known stays: the core looks again before it sends.
pub fn use_addressing(
    pulse: Arc<dyn Pulse>,
    conversation: ConversationId,
    state: AppState,
    s: &'static Strings,
) -> Signal<Option<Addressing>> {
    let mut addressing = use_signal(|| None);
    let addressed = use_memo(move || state.composer.read().addressed(conversation));
    let _addressing = use_resource(move || {
        let _ = ((state.conversation)(), (state.chats)());
        let (pulse, asked) = (pulse.clone(), addressed());
        async move {
            let Addressed {
                reply_to,
                bcc,
                from,
            } = asked.clone();
            let request = SendRequest {
                conversation,
                body_text: String::new(),
                bcc,
                attachments: Vec::new(),
                reply_to,
                forward_of: None,
                reveals_encrypted: false,
                encrypted: false,
                draft_revision: None,
                send_at: None,
                from,
                unsigned: false,
            };
            let (mut lock, mut notice) = (state.lock, state.notice);
            let found = pulse.recipients(request).await;
            if *addressed.peek() != asked {
                // It is addressed otherwise by now; that is being asked.
                return;
            }
            match found {
                Ok(found) => {
                    lock.set(Some(ShownLock {
                        chat: conversation,
                        lock: lock_view(&found, s),
                        from: found.from.clone(),
                        asked,
                    }));
                    addressing.set(Some(found));
                }
                Err(error)
                    if lock
                        .peek()
                        .as_ref()
                        .is_none_or(|shown| shown.asked != asked) =>
                {
                    notice.set(Some(error_text(s, &error).headline.to_owned()));
                }
                Err(_) => {}
            }
        }
    });
    addressing
}
