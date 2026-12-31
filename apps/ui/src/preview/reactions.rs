//! The reactions screen of the gallery: emoji on both sides of a chat, two of
//! the user's own not out yet, and the menu row to put one.

use dioxus::prelude::*;
use pulse_core::Mailbox;
use pulse_core::model::{OutboxState, PeopleBook};
use pulse_core::views::{MessageView, ReactionView};

use super::fixtures::{NOW, address, at, message, put, with_job, zone};
use crate::components::EmojiPicker;
use crate::i18n::Strings;
use crate::view::reactions::{OfferedEmoji, fill, offered_for};
use crate::view::timeline::{TimelineItem, build};

/// The user's `emoji` with an outbox job in `state`.
fn on_its_way(emoji: &str, state: OutboxState) -> ReactionView {
    let mail = with_job(message("w@pulse.example", emoji, NOW, true), state);
    ReactionView {
        outbox: mail.outbox,
        ..put(emoji, true)
    }
}

fn messages() -> Vec<MessageView> {
    let mut marek = put("👍", false);
    marek.from = Mailbox::new(address("marek@pulse.example"), Some("Marek".into()));
    let with = |id: &str, text: &str, minute, outgoing, reactions| MessageView {
        reactions,
        can_react: true,
        ..message(id, text, at(0, 14, minute), outgoing)
    };
    vec![
        with(
            "x1@pulse.example",
            "Agreed on Friday, then",
            5,
            true,
            vec![put("👍", false), marek, put("🎉", false)],
        ),
        with(
            "x2@pulse.example",
            "I will bring the keys",
            12,
            false,
            vec![put("❤️", true)],
        ),
        with(
            "x3@pulse.example",
            "And a ladder",
            13,
            false,
            vec![on_its_way("😂", OutboxState::Queued)],
        ),
        with(
            "x4@pulse.example",
            "The van is booked",
            20,
            false,
            vec![on_its_way("🙏", OutboxState::Failed)],
        ),
    ]
}

/// Anna's conversation with reactions.
#[must_use]
pub fn reactions_timeline(s: &Strings) -> Vec<TimelineItem> {
    let messages = messages();
    let mut items = build(&messages, None, NOW, &zone(), s);
    fill(&mut items, &messages, &PeopleBook::default(), false, s);
    items
}

/// The row of emoji as the menu of a message shows it, one already put.
pub(super) fn emoji_picker() -> Element {
    let offered: Vec<OfferedEmoji> = offered_for(&[put("❤️", true)]);
    rsx! {
        crate::components::menu::ContextMenu {
            label: "",
            at: crate::components::menu::MenuPoint { x: 24.0, y: 24.0 },
            items: 1,
            onclose: |()| {},
            EmojiPicker { offered, onpick: |_| {} }
        }
    }
}
