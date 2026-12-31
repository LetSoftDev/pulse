//! Emoji on a message: those put on it, those that did not go out, and the
//! row over the message to put one.

use std::rc::Rc;

use dioxus::prelude::*;
use pulse_core::OutboxJobId;

use super::bubble::Problem;
use super::icon::{Icon, IconName};
use crate::context::{use_language, use_skin_tone, use_strings};
use crate::view::emoji::{name_of, quick};
use crate::view::emoji_grid::bar_top;
use crate::view::reactions::{OwnReaction, ReactionChip, ReactionTap, Reactions};
use crate::view::timeline::SendProblem;

/// The emoji inside a bubble. A click puts the same one or takes the user's
/// own off, while nobody has it.
#[component]
pub fn ReactionRow(reactions: Reactions, ontap: EventHandler<ReactionTap>) -> Element {
    let s = use_strings();
    if reactions.chips.is_empty() {
        return rsx! {};
    }
    rsx! {
        ul { class: "reactions", "aria-label": s.reactions,
            for chip in reactions.chips.clone() {
                li { key: "{chip.emoji}",
                    Chip { tap: reactions.tap(&chip.emoji), chip, ontap }
                }
            }
        }
    }
}

/// One that nothing can be done with stays in the tab order: its name says
/// whose it is.
#[component]
fn Chip(chip: ReactionChip, tap: Option<ReactionTap>, ontap: EventHandler<ReactionTap>) -> Element {
    let state = match chip.own {
        Some(OwnReaction::Sending(_)) => "waiting",
        Some(OwnReaction::Failed(_)) => "failed",
        _ => "",
    };
    rsx! {
        button {
            r#type: "button",
            class: "reaction {state}",
            class: if chip.count.is_some() { "counted" },
            title: "{chip.label}",
            "aria-label": "{chip.label}",
            "aria-pressed": if chip.own.is_some() { "true" } else { "false" },
            "aria-disabled": if tap.is_none() { "true" },
            onclick: move |_| {
                if let Some(tap) = tap.clone() {
                    ontap.call(tap);
                }
            },
            span { class: "emoji", {chip.emoji} }
            if let Some(count) = chip.count {
                span { class: "count", "{count}" }
            }
        }
    }
}

/// A line for each reaction of the user that did not go out: *Try again*
/// (`onretry`) and *Remove*, or *It arrived* (`onconfirm`).
#[component]
pub fn ReactionProblems(
    problems: Vec<(SendProblem, Option<String>)>,
    ontap: EventHandler<ReactionTap>,
    onretry: EventHandler<OutboxJobId>,
    onconfirm: EventHandler<OutboxJobId>,
) -> Element {
    let s = use_strings();
    rsx! {
        for (problem, reason) in problems {
            div { key: "{job_of(problem)}", class: "reaction-problems",
                Problem {
                    problem,
                    text: match problem {
                        SendProblem::Failed(_) => s.reaction_failed,
                        SendProblem::Uncertain(_) => s.reaction_uncertain,
                    },
                    drop_label: s.remove,
                    reason,
                    onretry,
                    ondrop: move |job| ontap.call(ReactionTap::TakeOff(job)),
                    onconfirm,
                }
            }
        }
    }
}

fn job_of(problem: SendProblem) -> OutboxJobId {
    match problem {
        SendProblem::Failed(job) | SendProblem::Uncertain(job) => job,
    }
}

/// The row over a message the pointer is on: a few emoji to put on it, and
/// all of them (`onall`). `bubble` is the element it stands over.
#[component]
pub fn QuickReactions(
    reactions: Reactions,
    bubble: Signal<Option<Rc<MountedData>>>,
    ontap: EventHandler<ReactionTap>,
    onall: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let language = use_language();
    let mut top = use_signal(|| bar_top(f64::INFINITY, 0.0));
    let bar = move |_| async move {
        let Some(bubble) = bubble.peek().clone() else {
            return;
        };
        // Best effort: where nothing can be measured it stands above.
        if let Ok(rect) = bubble.get_client_rect().await {
            top.set(bar_top(rect.min_y(), rect.height()));
        }
    };
    rsx! {
        div {
            class: "quick-reactions",
            role: "toolbar",
            "aria-label": s.react,
            style: "--bar-top: {top}px",
            onmounted: bar,
            for emoji in quick(use_skin_tone()) {
                button {
                    key: "{emoji}",
                    r#type: "button",
                    class: "emoji",
                    title: name_of(&emoji, language),
                    "aria-label": name_of(&emoji, language),
                    "aria-pressed": if reactions.is_own(&emoji) { "true" } else { "false" },
                    disabled: reactions.tap(&emoji).is_none(),
                    onclick: {
                        let tap = reactions.tap(&emoji);
                        move |_| {
                            if let Some(tap) = tap.clone() {
                                ontap.call(tap);
                            }
                        }
                    },
                    {emoji.clone()}
                }
            }
            span { class: "divider", "aria-hidden": "true" }
            button {
                r#type: "button",
                class: "all",
                title: s.all_emoji,
                "aria-label": s.all_emoji,
                "aria-haspopup": "dialog",
                onclick: move |_| onall.call(()),
                Icon { name: IconName::Plus, size: 20 }
            }
        }
    }
}
