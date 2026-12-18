//! P10: the open conversation: header, timeline, composer.

use std::collections::HashMap;

use dioxus::prelude::*;
use pulse_core::{AttachmentId, MessageId, OutboxJobId};

use crate::components::{Avatar, AvatarSize, Bubble, DaySeparator, FileState, Logo, NewMarker};
use crate::context::use_strings;
use crate::view::chat_rows::ChatRowView;
use crate::view::timeline::{BubbleView, TimelineItem};

/// The conversation pane; `composer` is the composer element (its
/// container owns the draft).
#[component]
pub fn ConversationPane(
    header: ChatRowView,
    items: Vec<TimelineItem>,
    has_more: bool,
    #[props(default)] loading_more: bool,
    notice: Option<String>,
    #[props(default)] file_states: HashMap<AttachmentId, FileState>,
    composer: Element,
    onmore: EventHandler<()>,
    onreply: EventHandler<MessageId>,
    onsave_original: EventHandler<MessageId>,
    onfile: EventHandler<AttachmentId>,
    onretry: EventHandler<OutboxJobId>,
    onedit: EventHandler<OutboxJobId>,
) -> Element {
    rsx! {
        section { class: "conversation", "aria-label": "{header.title}",
            ConversationHeader { header: header.clone() }
            // Reversed, so the newest messages stay in view as the
            // timeline grows and when it first opens.
            div { class: "timeline-scroll",
                div { class: "timeline", role: "log", "aria-label": "{header.title}",
                    if has_more {
                        ShowEarlier { loading_more, onmore }
                    }
                    for item in items {
                        match item {
                            TimelineItem::Day(label) => rsx! { DaySeparator { label } },
                            TimelineItem::New => rsx! { NewMarker {} },
                            TimelineItem::Message(bubble) => {
                                let id = bubble.id;
                                let states = states_of(&bubble, &file_states);
                                rsx! {
                                    Bubble {
                                        key: "{id}",
                                        bubble,
                                        file_states: states,
                                        onreply: move |()| onreply.call(id),
                                        onsave_original: move |()| onsave_original.call(id),
                                        onfile,
                                        onretry,
                                        onedit,
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(notice) = notice {
                p { class: "notice", role: "status", {notice} }
            }
            div { class: "composer-slot", {composer} }
        }
    }
}

/// The conversation's avatar and title.
#[component]
fn ConversationHeader(header: ChatRowView) -> Element {
    rsx! {
        header { class: "conversation-header",
            Avatar { initial: header.initial, tone: header.tone, size: AvatarSize::Header }
            h2 { class: "conversation-title", {header.title.clone()} }
        }
    }
}

/// *Show earlier messages*, disabled while a page loads.
#[component]
fn ShowEarlier(loading_more: bool, onmore: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        button {
            r#type: "button",
            class: "btn-text show-earlier",
            disabled: loading_more,
            onclick: move |_| onmore.call(()),
            {s.show_earlier}
        }
    }
}

/// The states of this bubble's files.
fn states_of(
    bubble: &BubbleView,
    file_states: &HashMap<AttachmentId, FileState>,
) -> HashMap<AttachmentId, FileState> {
    bubble
        .files
        .iter()
        .filter_map(|file| {
            file_states
                .get(&file.id)
                .map(|state| (file.id, state.clone()))
        })
        .collect()
}

/// The right pane with no conversation open.
#[component]
pub fn EmptyPane() -> Element {
    let s = use_strings();
    rsx! {
        section { class: "conversation empty-pane",
            div { class: "faint-logo", Logo { size: 96 } }
            p { class: "muted", {s.choose_chat} }
        }
    }
}
