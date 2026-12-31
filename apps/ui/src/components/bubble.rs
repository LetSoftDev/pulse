//! A message bubble (P10, P12 Quote, P13 Files) with its actions.

use std::collections::HashMap;
use std::rc::Rc;

use dioxus::html::{ScrollBehavior, ScrollLogicalPosition, ScrollToOptions};
use dioxus::prelude::*;
use pulse_core::model::MessageStatus;
use pulse_core::{AttachmentId, OutboxJobId};

use super::bubble_files::BubbleFiles;
use super::copy_code::CopyCode;
use super::file_card::{FileRequest, FileState};
use super::icon::{Icon, IconName};
use super::meeting_card::MeetingCard;
use super::menu::{Menu, MenuItem};
use super::reactions::{EmojiPicker, ReactionRow};
use crate::context::use_strings;
use crate::view::blocked::BlockOffer;
use crate::view::encryption::{Decrypt, EncryptionView};
use crate::view::forward::ForwardView;
use crate::view::reactions::OfferedEmoji;
use crate::view::timeline::{BubbleView, QuoteView, SendProblem};

/// A bubble. Incoming bubbles are white on the left, the user's are
/// accent on the right. The actions button opens *Reply*, *Forward…*,
/// *Show original*, *Save original*, *Block sender…* and *Delete from server…*; a failed send
/// offers *Try again* and *Edit*, one not begun *Undo* (`onedit`), one being sent *Cancel sending* on its
/// files (`onedit` too: the message goes back to the composer), an uncertain one *Send again* after a
/// warning, and *It arrived*. A `highlighted` bubble (a chosen search hit) is marked and scrolls
/// itself into view; a `replying` one (the composer answers it) is marked. An encrypted message says
/// so; one that could not be read offers *Decrypt* (`ondecrypt`). One with a sign-in code offers
/// *Copy code* (`oncopy_code`; `code_copied`: it just was). The emoji on it stand under it; its menu
/// offers a few to put on it (`onreact`), and one that did not go out can be taken off (`onunreact`).
#[component]
pub fn Bubble(
    bubble: BubbleView,
    #[props(default)] highlighted: Option<u64>,
    #[props(default)] replying: bool,
    #[props(default)] file_states: HashMap<AttachmentId, FileState>,
    #[props(default)] code_copied: bool,
    #[props(default)] oncopy_code: EventHandler<String>,
    #[props(default)] onreact: EventHandler<String>,
    #[props(default)] onunreact: EventHandler<OutboxJobId>,
    onreply: EventHandler<()>,
    onforward: EventHandler<()>,
    onshow_original: EventHandler<()>,
    onsave_original: EventHandler<()>,
    ondelete: EventHandler<()>,
    ondecrypt: EventHandler<()>,
    onblock: EventHandler<BlockOffer>,
    onfile: EventHandler<FileRequest>,
    onretry: EventHandler<OutboxJobId>,
    onedit: EventHandler<OutboxJobId>,
    onconfirm: EventHandler<OutboxJobId>,
) -> Element {
    let s = use_strings();
    let side = if bubble.outgoing { "out" } else { "in" };
    let has_files = !bubble.files.is_empty();
    let has_cards = has_files || !bubble.meetings.is_empty();
    let has_forward = bubble.forwarded.is_some();
    let onmounted = use_scroll_into_view(highlighted);
    rsx! {
        div {
            class: "message {side}",
            class: if has_cards { "with-files" },
            class: if has_forward { "with-forward" },
            "data-highlight": if highlighted.is_some() { "true" },
            "data-replying": if replying { "true" },
            onmounted,
            if let Some(author) = bubble.author.clone() {
                p { class: "author-line",
                    if let Some(name) = author.name {
                        span { class: "name", {name} }
                    }
                    span { {author.address} }
                }
            }
            div { class: "bubble {side}",
                if let Some(quote) = bubble.quote.clone() {
                    Quote { quote, on_accent: bubble.outgoing }
                }
                if let Some(forward) = bubble.forwarded.clone() {
                    Forwarded { forward: *forward, on_accent: bubble.outgoing }
                }
                for meeting in bubble.meetings.clone() {
                    MeetingCard {
                        key: "{meeting.file.1}",
                        state: file_states.get(&meeting.file.1).cloned().unwrap_or_default(),
                        meeting,
                        on_accent: bubble.outgoing,
                        onfile,
                    }
                }
                if has_files {
                    BubbleFiles { files: bubble.files.clone(), on_accent: bubble.outgoing, file_states, onfile, onstop: onedit }
                }
                if !bubble.text.is_empty() {
                    div { class: "bubble-text",
                        p { {bubble.text.clone()} }
                    }
                }
                if let Some(text) = bubble.quoted_text.clone() {
                    QuotedText { text }
                }
                if let Some(EncryptionView::Locked { reason, decrypt }) = bubble.encryption {
                    LockedMessage { reason, decrypt, ondecrypt }
                }
                MessageActions {
                    offered: bubble.reactions.offered.clone(),
                    onreact,
                    can_reply: bubble.can_reply,
                    can_forward: bubble.can_forward,
                    can_show_original: bubble.encryption.is_none_or(EncryptionView::is_read),
                    can_delete: bubble.can_delete,
                    block: bubble.block.clone(),
                    onreply,
                    onforward,
                    onshow_original,
                    onsave_original,
                    onblock,
                    ondelete,
                }
            }
            ReactionRow { reactions: bubble.reactions.clone(), oncancel: onunreact, onretry, onconfirm }
            if let Some(code) = bubble.code.clone() {
                CopyCode { code, copied: code_copied, oncopy: oncopy_code }
            }
            if let Some(EncryptionView::Clear { mark }) = bubble.encryption {
                p { class: "encryption-line",
                    Icon { name: IconName::Unlocked, size: 14 }
                    {mark}
                }
            }
            if let Some(EncryptionView::Read { mark, danger }) = bubble.encryption {
                p { class: "encryption-line", class: if danger { "danger" },
                    Icon { name: IconName::Lock, size: 14 }
                    {mark}
                }
            }
            if let Some(problem) = bubble.problem {
                Problem {
                    problem,
                    text: match problem {
                        SendProblem::Failed(_) => s.not_sent,
                        SendProblem::Uncertain(_) => s.status_unknown,
                    },
                    // An emoji whose message is gone: there is nothing to edit.
                    drop_label: if bubble.is_reaction { s.remove } else { s.edit },
                    reason: bubble.problem_reason.clone(),
                    onretry,
                    ondrop: onedit,
                    onconfirm,
                }
            } else {
                div { class: "time-line",
                    span { class: "send-status",
                        {bubble.time_line.clone()}
                        if let Some(name) = status_icon(&bubble) {
                            Icon { name, size: 14 }
                        }
                    }
                    if let Some(job) = bubble.cancel {
                        button {
                            r#type: "button",
                            class: "btn-link",
                            onclick: move |_| onedit.call(job),
                            {s.undo}
                        }
                    }
                }
            }
        }
    }
}

/// The icon next to the status of the user's own message: a clock until it
/// is sent, then a check mark.
fn status_icon(bubble: &BubbleView) -> Option<IconName> {
    match bubble.status {
        MessageStatus::Sending if bubble.outgoing => Some(IconName::Clock),
        MessageStatus::Sent if bubble.outgoing => Some(IconName::Check),
        _ => None,
    }
}

/// Scrolls the bubble to the middle of the timeline each time it is
/// `highlighted` anew (the number differs); the returned handler goes on its `onmounted`.
fn use_scroll_into_view(highlighted: Option<u64>) -> impl FnMut(MountedEvent) {
    let mut element = use_signal(|| None::<Rc<MountedData>>);
    use_effect(use_reactive!(|highlighted| {
        let Some(element) = element() else {
            return;
        };
        if highlighted.is_some() {
            spawn(async move {
                let options = ScrollToOptions {
                    behavior: ScrollBehavior::Smooth,
                    vertical: ScrollLogicalPosition::Center,
                    horizontal: ScrollLogicalPosition::Nearest,
                };
                // Best effort: a renderer that cannot scroll leaves it.
                let _ = element.scroll_to_with_options(options).await;
            });
        }
    }));
    move |event: MountedEvent| element.set(Some(event.data()))
}

/// The actions button and its menu: the `offered` emoji, *Reply*, *Forward…* and *Delete from
/// server…* (once the message is sent or received), *Show original*, *Save
/// original*, and in a thread *Block sender…* or *Unblock sender*. One that could not be decrypted can be neither forwarded nor
/// shown; its original is saved as it came.
#[component]
fn MessageActions(
    offered: Vec<OfferedEmoji>,
    onreact: EventHandler<String>,
    can_reply: bool,
    can_forward: bool,
    can_show_original: bool,
    can_delete: bool,
    block: Option<BlockOffer>,
    onreply: EventHandler<()>,
    onforward: EventHandler<()>,
    onshow_original: EventHandler<()>,
    onsave_original: EventHandler<()>,
    onblock: EventHandler<BlockOffer>,
    ondelete: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let shown = [
        !offered.is_empty(),
        can_reply,
        can_forward,
        can_show_original,
        true,
        block.is_some(),
        can_delete,
    ];
    let items = shown.into_iter().filter(|shown| *shown).count();
    rsx! {
        Menu { label: s.message_actions, class: "message-actions", items,
            if !offered.is_empty() {
                EmojiPicker { offered, onpick: onreact }
            }
            if can_reply {
                MenuItem { onclick: onreply, {s.reply} }
            }
            if can_forward {
                MenuItem { onclick: onforward, {s.forward} }
            }
            if can_show_original {
                MenuItem { onclick: onshow_original, {s.show_original} }
            }
            MenuItem { onclick: onsave_original, {s.save_original} }
            if let Some(offer) = block {
                MenuItem {
                    onclick: {
                        let offer = offer.clone();
                        move |()| onblock.call(offer.clone())
                    },
                    if offer.blocked { {s.unblock_sender} } else { {s.block_sender} }
                }
            }
            if can_delete {
                MenuItem { danger: true, onclick: ondelete, {s.delete_from_server} }
            }
        }
    }
}

/// An encrypted message that could not be read: why, and *Decrypt*.
#[component]
fn LockedMessage(reason: &'static str, decrypt: Decrypt, ondecrypt: EventHandler<()>) -> Element {
    let s = use_strings();
    let running = decrypt == Decrypt::Running;
    rsx! {
        div { class: "locked-message",
            p { class: "locked-title",
                Icon { name: IconName::Lock, size: 18 }
                {s.encrypted_message}
            }
            p { {reason} }
            if decrypt != Decrypt::No {
                button {
                    r#type: "button",
                    class: "btn-soft",
                    disabled: running,
                    "aria-busy": if running { "true" },
                    onclick: move |_| ondecrypt.call(()),
                    if running { {s.decrypting} } else { {s.decrypt} }
                }
            }
        }
    }
}

/// The quote above a reply, inside the bubble.
#[component]
pub fn Quote(quote: QuoteView, on_accent: bool) -> Element {
    rsx! {
        div { class: if on_accent { "quote on-accent" } else { "quote" },
            span { class: "quote-author", {quote.author} }
            span { class: "quote-text", {quote.text} }
        }
    }
}

/// The mail quoted under a message, folded until the user opens it. It is
/// the mail's own: shown as text, never markup.
#[component]
fn QuotedText(text: String) -> Element {
    let s = use_strings();
    rsx! {
        details { class: "quoted-text",
            summary { {s.quoted_text} }
            p { {text} }
        }
    }
}

/// A forwarded message as a card (P12 Forwarded), above what the sender
/// typed. Its text is the mail's own: shown as text, never markup.
#[component]
pub fn Forwarded(forward: ForwardView, on_accent: bool) -> Element {
    let s = use_strings();
    let label = (s.forwarded_from)(&forward.author);
    rsx! {
        div {
            class: if on_accent { "forward on-accent" } else { "forward" },
            role: "group",
            "aria-label": "{label}",
            div { class: "forward-head",
                span { class: "forward-avatar", "aria-hidden": "true", {forward.initial} }
                span { class: "forward-author", {forward.author} }
                if !forward.date.is_empty() {
                    span { class: "forward-date", {forward.date} }
                }
            }
            p { class: "forward-text", {forward.text} }
        }
    }
}

/// What to do about something that was not sent, or perhaps was: `text` says
/// so, and `drop_label` names the way out of a failure, `ondrop`.
#[component]
pub(super) fn Problem(
    problem: SendProblem,
    text: String,
    drop_label: &'static str,
    reason: Option<String>,
    onretry: EventHandler<OutboxJobId>,
    ondrop: EventHandler<OutboxJobId>,
    onconfirm: EventHandler<OutboxJobId>,
) -> Element {
    let s = use_strings();
    let mut confirming = use_signal(|| false);
    match problem {
        SendProblem::Failed(job) => rsx! {
            div { class: "problem",
                span { class: "problem-text", {text} }
                button { r#type: "button", class: "btn-link", onclick: move |_| onretry.call(job), {s.try_again} }
                button { r#type: "button", class: "btn-link", onclick: move |_| ondrop.call(job), {drop_label} }
                if let Some(reason) = reason {
                    p { class: "problem-reason", {reason} }
                }
            }
        },
        SendProblem::Uncertain(job) => rsx! {
            div { class: "problem",
                span { class: "problem-text", {text} }
                if confirming() {
                    span { class: "problem-warning", role: "alert", {s.may_arrive_twice} }
                    button {
                        r#type: "button",
                        class: "btn-link",
                        onclick: move |_| {
                            confirming.set(false);
                            onretry.call(job);
                        },
                        {s.send_again}
                    }
                    button { r#type: "button", class: "btn-link", onclick: move |_| confirming.set(false), {s.cancel} }
                } else {
                    button { r#type: "button", class: "btn-link", onclick: move |_| confirming.set(true), {s.send_again} }
                    button { r#type: "button", class: "btn-link", onclick: move |_| onconfirm.call(job), {s.it_arrived} }
                }
            }
        },
    }
}
