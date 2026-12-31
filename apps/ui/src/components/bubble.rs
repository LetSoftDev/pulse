//! A message bubble (P10, P12 Quote, P13 Files) with its actions.

use std::collections::HashMap;
use std::rc::Rc;

use dioxus::html::{ScrollBehavior, ScrollLogicalPosition, ScrollToOptions};
use dioxus::prelude::*;
use pulse_core::model::MessageStatus;
use pulse_core::{AttachmentId, OutboxJobId};

use super::bubble_files::BubbleFiles;
use super::copy_code::CopyCode;
use super::emoji_picker::PickerPlace;
use super::file_card::{FileRequest, FileState};
use super::icon::{Icon, IconName};
use super::meeting_card::MeetingCard;
use super::message_actions::MessageActions;
use super::reactions::{QuickReactions, ReactionProblems, ReactionRow};
use super::star::Star;
use crate::context::use_strings;
use crate::view::blocked::BlockOffer;
use crate::view::encryption::{Decrypt, EncryptionView};
use crate::view::forward::ForwardView;
use crate::view::reactions::ReactionTap;
use crate::view::timeline::{BubbleView, QuoteView, SendProblem};

/// A bubble. Incoming bubbles are white on the left, the user's are
/// accent on the right. The actions button opens *Reply*, *Forward…*, *Star* (`onstar`),
/// *Show original*, *Save original*, *Block sender…* and *Delete from server…*; a failed send
/// offers *Try again* and *Edit*, one not begun *Undo* (`onedit`), one being sent *Cancel sending* on its
/// files (`onedit` too: the message goes back to the composer), an uncertain one *Send again* after a
/// warning, and *It arrived*. A `highlighted` bubble (a chosen search hit) is marked and scrolls
/// itself into view; a `replying` one (the composer answers it) is marked. An encrypted message says
/// so; one that could not be read offers *Decrypt* (`ondecrypt`). One with a sign-in code offers
/// *Copy code* (`oncopy_code`; `code_copied`: it just was). The emoji on it stand in it (`onreact`); over
/// it, while the pointer is there, are a few to put on it, and *All emoji* (`onpickemoji`), which its
/// menu has too. A `picking` one (all emoji are open for it) is marked. `hovered`: it starts
/// with the pointer on it, for the gallery.
#[component]
pub fn Bubble(
    bubble: BubbleView,
    #[props(default)] highlighted: Option<u64>,
    #[props(default)] replying: bool,
    #[props(default)] picking: bool,
    #[props(default)] hovered: bool,
    #[props(default)] file_states: HashMap<AttachmentId, FileState>,
    #[props(default)] code_copied: bool,
    #[props(default)] oncopy_code: EventHandler<String>,
    #[props(default)] onreact: EventHandler<ReactionTap>,
    #[props(default)] onpickemoji: EventHandler<PickerPlace>,
    #[props(default)] onstar: EventHandler<bool>,
    onprint: EventHandler<()>,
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
    let mut element = use_signal(|| None::<Rc<MountedData>>);
    let mut hovered = use_signal(|| hovered);
    let outgoing = bubble.outgoing;
    let pick = move |()| {
        hovered.set(false);
        spawn(async move { onpickemoji.call(PickerPlace::over(element, outgoing).await) });
    };
    rsx! {
        div {
            class: "message {side}",
            class: if has_cards { "with-files" },
            class: if has_forward { "with-forward" },
            "data-highlight": if highlighted.is_some() { "true" },
            "data-replying": if replying || picking { "true" },
            onmounted,
            onmouseenter: move |_| hovered.set(true),
            onmouseleave: move |_| hovered.set(false),
            if let Some(author) = bubble.author.clone() {
                p { class: "author-line",
                    if let Some(name) = author.name {
                        span { class: "name", {name} }
                    }
                    span { {author.address} }
                }
            }
            div {
                class: "bubble {side}",
                onmounted: move |event: MountedEvent| element.set(Some(event.data())),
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
                ReactionRow { reactions: bubble.reactions.clone(), ontap: onreact }
                if hovered() && bubble.reactions.open && !picking {
                    QuickReactions {
                        reactions: bubble.reactions.clone(),
                        bubble: element,
                        ontap: move |tap| {
                            hovered.set(false);
                            onreact.call(tap);
                        },
                        onall: pick,
                    }
                }
                MessageActions {
                    can_react: bubble.reactions.open,
                    onreact: pick,
                    can_reply: bubble.can_reply,
                    can_forward: bubble.can_forward,
                    star: bubble.star,
                    onstar,
                    is_readable: bubble.encryption.is_none_or(EncryptionView::is_read),
                    can_delete: bubble.can_delete,
                    block: bubble.block.clone(),
                    onreply,
                    onforward,
                    onshow_original,
                    onprint,
                    onsave_original,
                    onblock,
                    ondelete,
                }
            }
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
                    if bubble.star == Some(true) {
                        Star {}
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
            ReactionProblems { problems: bubble.reactions.problems.clone(), ontap: onreact, onretry, onconfirm }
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
