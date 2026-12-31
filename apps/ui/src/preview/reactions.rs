//! Reactions in the gallery: emoji on both sides of a chat, two of the user's
//! own not out yet, the row over a message and the dialog with all emoji.

use dioxus::prelude::*;
use pulse_core::Mailbox;
use pulse_core::model::{OutboxState, PeopleBook};
use pulse_core::views::{MessageView, ReactionView};

use super::fixtures::{NOW, address, at, message, put, with_job, zone};
use crate::components::{Bubble, EmojiPicker, PickerPlace, UndoPill};
use crate::context::use_language;
use crate::i18n::{Language, Strings};
use crate::view::reactions::{Wording, fill};
use crate::view::timeline::{BubbleView, TimelineItem, build};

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
pub fn reactions_timeline(language: Language) -> Vec<TimelineItem> {
    let messages = messages();
    let mut items = build(&messages, None, NOW, &zone(), language.strings());
    let wording = Wording {
        book: &PeopleBook::default(),
        thread: false,
        language,
    };
    fill(&mut items, &messages, wording);
    items
}

/// *Undo* over the end of the conversation.
pub(super) fn undo_pill(s: &Strings) -> Element {
    rsx! {
        UndoPill { text: (s.you_reacted)("😂"), left: (s.sends_in)(4), onundo: |()| {} }
    }
}

/// All emoji, over the last message of `items`.
pub(super) fn emoji_picker(items: &[TimelineItem]) -> Element {
    let reactions = last(items)
        .map(|bubble| bubble.reactions)
        .unwrap_or_default();
    rsx! {
        EmojiPicker {
            place: PickerPlace { x: 556.0, y: 560.0, from_right: false },
            used: vec!["🙏".to_owned(), "🔥".to_owned()],
            reactions,
            ontap: |_| {},
            ontone: |_| {},
            onclose: |()| {},
        }
    }
}

fn last(items: &[TimelineItem]) -> Option<BubbleView> {
    items.iter().rev().find_map(|item| match item {
        TimelineItem::Message(bubble) => Some((**bubble).clone()),
        _ => None,
    })
}

/// The row of emoji over a message of each side.
pub(super) fn quick_reactions() -> Element {
    let items = reactions_timeline(use_language());
    let bubbles = items.into_iter().filter_map(|item| match item {
        TimelineItem::Message(bubble) => Some(*bubble),
        _ => None,
    });
    rsx! {
        div { class: "timeline", style: "padding-top: 80px; gap: 80px",
            for bubble in bubbles {
                Bubble {
                    key: "{bubble.id}",
                    bubble,
                    hovered: true,
                    onreply: |()| {},
                    onforward: |()| {},
                    onshow_original: |()| {},
                    onprint: |()| {},
                    onsave_original: |()| {},
                    onblock: |_| {},
                    ondelete: |()| {},
                    ondecrypt: |()| {},
                    onfile: |_| {},
                    onretry: |_| {},
                    onedit: |_| {},
                    onconfirm: |_| {},
                }
            }
        }
    }
}
