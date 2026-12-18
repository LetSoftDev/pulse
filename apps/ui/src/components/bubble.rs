//! A message bubble (P10, P12 Quote, P13 Files) with its actions.

use std::collections::HashMap;

use dioxus::prelude::*;
use pulse_core::{AttachmentId, OutboxJobId};

use super::file_card::{FileAction, FileCard, FileState};
use super::icon::{Icon, IconName};
use crate::context::use_strings;
use crate::view::timeline::{BubbleView, QuoteView, SendProblem};

/// A bubble. Incoming bubbles are white on the left, the user's are
/// accent on the right. The actions button opens *Reply* and *Save
/// original*; a failed send offers *Try again* and *Edit*, an uncertain
/// one *Send again* after a warning.
#[component]
pub fn Bubble(
    bubble: BubbleView,
    #[props(default)] file_states: HashMap<AttachmentId, FileState>,
    onreply: EventHandler<()>,
    onsave_original: EventHandler<()>,
    onfile: EventHandler<AttachmentId>,
    onretry: EventHandler<OutboxJobId>,
    onedit: EventHandler<OutboxJobId>,
) -> Element {
    let s = use_strings();
    let mut menu_open = use_signal(|| false);
    let side = if bubble.outgoing { "out" } else { "in" };
    let has_files = !bubble.files.is_empty();
    rsx! {
        div { class: "message {side}", class: if has_files { "with-files" },
            div { class: "bubble {side}",
                if let Some(quote) = bubble.quote.clone() {
                    Quote { quote, on_accent: bubble.outgoing }
                }
                for file in bubble.files.clone() {
                    FileCard {
                        key: "{file.id}",
                        name: file.name,
                        size: file.size,
                        badge: file.badge,
                        on_accent: bubble.outgoing,
                        state: file_states.get(&file.id).cloned().unwrap_or_default(),
                        action: FileAction::Download,
                        onaction: move |()| onfile.call(file.id),
                    }
                }
                if !bubble.text.is_empty() {
                    div { class: "bubble-text",
                        p { {bubble.text.clone()} }
                    }
                }
                // A disclosure, not an ARIA menu: plain buttons in tab
                // order. Open, it stays visible; Escape or the pointer
                // leaving the message closes it, so no hidden button can
                // take a click.
                div {
                    class: "message-actions",
                    class: if menu_open() { "open" },
                    onkeydown: move |event| {
                        if event.key().to_string() == "Escape" {
                            menu_open.set(false);
                        }
                    },
                    onmouseleave: move |_| menu_open.set(false),
                    button {
                        r#type: "button",
                        class: "more",
                        "aria-label": s.message_actions,
                        title: s.message_actions,
                        "aria-expanded": if menu_open() { "true" } else { "false" },
                        onclick: move |_| menu_open.toggle(),
                        Icon { name: IconName::More, size: 20 }
                    }
                    if menu_open() {
                        div { class: "menu",
                            if bubble.can_reply {
                                button {
                                    r#type: "button",
                                    onclick: move |_| {
                                        menu_open.set(false);
                                        onreply.call(());
                                    },
                                    {s.reply}
                                }
                            }
                            button {
                                r#type: "button",
                                onclick: move |_| {
                                    menu_open.set(false);
                                    onsave_original.call(());
                                },
                                {s.save_original}
                            }
                        }
                    }
                }
            }
            if let Some(problem) = bubble.problem {
                Problem { problem, onretry, onedit }
            } else {
                span { class: "time-line", {bubble.time_line.clone()} }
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

#[component]
fn Problem(
    problem: SendProblem,
    onretry: EventHandler<OutboxJobId>,
    onedit: EventHandler<OutboxJobId>,
) -> Element {
    let s = use_strings();
    let mut confirming = use_signal(|| false);
    match problem {
        SendProblem::Failed(job) => rsx! {
            div { class: "problem",
                span { class: "problem-text", {s.not_sent} }
                button { r#type: "button", class: "btn-link", onclick: move |_| onretry.call(job), {s.try_again} }
                button { r#type: "button", class: "btn-link", onclick: move |_| onedit.call(job), {s.edit} }
            }
        },
        SendProblem::Uncertain(job) => rsx! {
            div { class: "problem",
                span { class: "problem-text", {s.status_unknown} }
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
                }
            }
        },
    }
}
