//! The *Send later* screens of the gallery (ADR 0022).

use dioxus::prelude::*;
use pulse_core::model::OutboxState;

use super::conversations::conversation;
use super::fixtures::{NOW, at, message, with_file, with_job, zone};
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::WhenDialog;
use crate::view::send_later::send_later_view;
use crate::view::timeline::{TimelineItem, build};
use crate::view::uploads::{Uploads, fill};

/// A message whose time was missed, and two that wait for theirs, one
/// with a file.
pub(super) fn later_timeline(s: &Strings) -> Vec<TimelineItem> {
    let scheduled = |id, text, day| {
        let view = message(id, text, at(0, 9, 12), true);
        let mut view = with_job(view, OutboxState::Queued);
        if let Some(job) = view.outbox.as_mut() {
            job.send_at = Some(at(day, 9, 0));
        }
        view
    };
    let mut missed = scheduled("l1@pulse.example", "Good morning, see you at ten", -1);
    missed.message.date = at(-1, 9, 0);
    if let Some(job) = missed.outbox.as_mut() {
        let _ = job.miss();
    }
    let messages = [
        missed,
        message(
            "l2@pulse.example",
            "I am away until Monday",
            at(0, 9, 5),
            false,
        ),
        scheduled(
            "l3@pulse.example",
            "Welcome back! Shall we sign on Tuesday?",
            5,
        ),
        with_file(
            scheduled("l4@pulse.example", "The contract", 5),
            "Contract.pdf",
            184_320,
        ),
    ];
    let mut items = build(&messages, None, NOW, &zone(), s);
    fill(&mut items, &messages, &Uploads::new(), s);
    items
}

/// *Send later* over a conversation, with a day and a time picked.
pub(super) fn send_later() -> Element {
    let s = use_strings();
    rsx! {
        {conversation()}
        WhenDialog {
            view: send_later_view("2026-12-24", "14:30", NOW, &zone(), s),
            onchoose: |_| {},
            onday: |_| {},
            oncancel: |()| {},
        }
    }
}
