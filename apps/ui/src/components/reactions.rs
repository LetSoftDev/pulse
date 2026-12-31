//! Emoji on a message: those put on it, and the row in its menu to put one.

use dioxus::prelude::*;
use pulse_core::OutboxJobId;

use super::bubble::Problem;
use super::menu::use_close_menu;
use crate::context::use_strings;
use crate::view::reactions::{
    OfferedEmoji, ReactionChip, ReactionSend, ReactionSendState, Reactions,
};
use crate::view::timeline::SendProblem;

/// The emoji under a bubble with the names of who put them, and a line for
/// each of the user's own that did not go out yet: *Undo* or *Remove*
/// (`oncancel`), *Try again* (`onretry`), *It arrived* (`onconfirm`).
#[component]
pub fn ReactionRow(
    reactions: Reactions,
    oncancel: EventHandler<OutboxJobId>,
    onretry: EventHandler<OutboxJobId>,
    onconfirm: EventHandler<OutboxJobId>,
) -> Element {
    let s = use_strings();
    if reactions.chips.is_empty() {
        return rsx! {};
    }
    rsx! {
        ul { class: "reactions", "aria-label": s.reactions,
            for chip in reactions.chips {
                Chip { key: "{chip.emoji}", chip }
            }
        }
        for send in reactions.sends {
            OnItsWay { key: "{send.emoji}", send, oncancel, onretry, onconfirm }
        }
    }
}

#[component]
fn Chip(chip: ReactionChip) -> Element {
    rsx! {
        li { class: "reaction", class: if chip.own { "own" }, title: "{chip.who}",
            span { "aria-hidden": "true",
                span { class: "emoji", {chip.emoji.clone()} }
                if let Some(count) = chip.count {
                    " {count}"
                }
            }
            span { class: "visually-hidden", "{chip.emoji}: {chip.who}" }
        }
    }
}

#[component]
fn OnItsWay(
    send: ReactionSend,
    oncancel: EventHandler<OutboxJobId>,
    onretry: EventHandler<OutboxJobId>,
    onconfirm: EventHandler<OutboxJobId>,
) -> Element {
    let s = use_strings();
    let (problem, reason) = match send.state {
        ReactionSendState::Undo(job) => {
            return rsx! {
                div { class: "time-line",
                    button {
                        r#type: "button",
                        class: "btn-link",
                        onclick: move |_| oncancel.call(job),
                        {(s.undo_reaction)(&send.emoji)}
                    }
                }
            };
        }
        ReactionSendState::Problem(problem, reason) => (problem, reason),
    };
    let text = match problem {
        SendProblem::Failed(_) => (s.reaction_not_sent)(&send.emoji),
        SendProblem::Uncertain(_) => (s.reaction_unknown)(&send.emoji),
    };
    rsx! {
        Problem { problem, text, drop_label: s.remove, reason, onretry, ondrop: oncancel, onconfirm }
    }
}

/// A row of a message's menu with the emoji to put on it; those the user put
/// already are marked.
#[component]
pub fn EmojiPicker(offered: Vec<OfferedEmoji>, onpick: EventHandler<String>) -> Element {
    let s = use_strings();
    let close = use_close_menu();
    rsx! {
        div { class: "emoji-picker", role: "group", "aria-label": s.react,
            for OfferedEmoji { emoji, put } in offered {
                button {
                    key: "{emoji}",
                    r#type: "button",
                    class: "emoji",
                    "aria-label": (s.react_with)(emoji),
                    "aria-pressed": if put { "true" } else { "false" },
                    disabled: put,
                    onclick: move |_| {
                        close.call(());
                        onpick.call(emoji.to_owned());
                    },
                    {emoji}
                }
            }
        }
    }
}
