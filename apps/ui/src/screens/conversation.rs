//! P10: the open conversation: header, timeline, composer.

use std::collections::HashMap;

use dioxus::html::{FileData, HasFileData as _};
use dioxus::prelude::*;
use pulse_core::{AttachmentId, MessageId, OutboxJobId};

use crate::components::{
    AddressLine, Avatar, AvatarSize, Bubble, ChatMenu, ChatSearchPanel, DaySeparator, FileRequest,
    FileState, Icon, IconButton, IconName, Logo, NewMarker, PickerPlace, SoftButton, SubjectLine,
};
use crate::context::use_strings;
use crate::view::blocked::BlockOffer;
use crate::view::chat_menu::ChatAction;
use crate::view::chat_rows::ChatRowView;
use crate::view::chat_search::{ChatSearchEvent, ChatSearchView, Highlight};
use crate::view::reactions::ReactionTap;
use crate::view::timeline::{BubbleView, TimelineItem};

/// The conversation pane; `composer` is the composer element (its
/// container owns the draft). `chat_actions` fill the header's chat
/// menu (`menu_open`: it starts open, for the preview gallery). `search`
/// is the search inside the chat while it is open; `highlighted`, the
/// message a chosen hit points to; `replying_to`, the one the composer
/// answers; `picking_for`, the one all emoji are open for; `code_copied`, the one whose sign-in code just was. `toast` lies
/// over the end of the messages for a moment. Files dropped anywhere on it go to `ondropfiles`; a hint shows
/// while they are held over it (`dropping`: it starts shown, for the
/// gallery), but not in a chat with a blocked person: it has no composer. `hidden` keeps it mounted (the
/// composer keeps what was typed) under an original (plan U30).
#[component]
pub fn ConversationPane(
    #[props(default)] hidden: bool,
    #[props(default)] dropping: bool,
    header: ChatRowView,
    chat_actions: Vec<ChatAction>,
    #[props(default)] menu_open: bool,
    #[props(default)] search: Option<ChatSearchView>,
    #[props(default)] highlighted: Option<Highlight>,
    #[props(default)] replying_to: Option<MessageId>,
    #[props(default)] picking_for: Option<MessageId>,
    items: Vec<TimelineItem>,
    has_more: bool,
    #[props(default)] loading_more: bool,
    notice: Option<String>,
    #[props(default)] file_states: HashMap<AttachmentId, FileState>,
    #[props(default)] code_copied: Option<MessageId>,
    #[props(default = VNode::empty())] toast: Element,
    composer: Element,
    onchat: EventHandler<ChatAction>,
    onsearch: EventHandler<ChatSearchEvent>,
    onmore: EventHandler<()>,
    oncopy_code: EventHandler<(MessageId, String)>,
    onreact: EventHandler<(MessageId, ReactionTap)>,
    onpickemoji: EventHandler<(MessageId, PickerPlace)>,
    onreply: EventHandler<MessageId>,
    onforward: EventHandler<MessageId>,
    onshow_original: EventHandler<MessageId>,
    onstar: EventHandler<(MessageId, bool)>,
    onprint: EventHandler<MessageId>,
    onsave_original: EventHandler<MessageId>,
    onblock: EventHandler<BlockOffer>,
    ondelete: EventHandler<MessageId>,
    ondecrypt: EventHandler<MessageId>,
    onfile: EventHandler<FileRequest>,
    onretry: EventHandler<OutboxJobId>,
    onedit: EventHandler<OutboxJobId>,
    onconfirm: EventHandler<OutboxJobId>,
    ondropfiles: EventHandler<Vec<FileData>>,
) -> Element {
    let title = header.title.clone();
    let conversation = header.id;
    // Without a composer there is nothing to add a file to.
    let takes_files = !header.blocked;
    let mut dropping = use_signal(|| dropping);
    rsx! {
        section {
            class: "conversation",
            hidden,
            "aria-label": "{title}",
            ondragover: move |event| {
                // Selected text dragged into the message is not for us.
                if !event.files().is_empty() {
                    event.prevent_default();
                    if takes_files && !dropping() {
                        dropping.set(true);
                    }
                }
            },
            ondrop: move |event| {
                let files = event.files();
                dropping.set(false);
                if !files.is_empty() {
                    event.prevent_default();
                    if takes_files {
                        ondropfiles.call(files);
                    }
                }
            },
            ConversationHeader { header, chat_actions, menu_open, onchat, onsearch }
            if let Some(search) = search {
                ChatSearchPanel { search, onsearch }
            }
            // Reversed, so the newest messages stay in view as the
            // timeline grows and when it first opens.
            div { class: "timeline-scroll",
                div { class: "timeline", role: "log", "aria-label": "{title}",
                    if has_more {
                        ShowEarlier { loading_more, onmore }
                    }
                    Timeline { items, highlighted, replying_to, picking_for, file_states, code_copied, oncopy_code, onreact, onpickemoji, onreply, onforward, onshow_original, onstar, onprint, onsave_original, onblock, ondelete, ondecrypt, onfile, onretry, onedit, onconfirm }
                }
            }
            div { class: "pane-toast", {toast} }
            if let Some(notice) = notice {
                p { class: "notice", role: "status", {notice} }
            }
            // `paste.js` reads which conversation it is in.
            div { class: "composer-slot", "data-conversation": "{conversation}", {composer} }
            if dropping() {
                DropHint { onleave: move |()| dropping.set(false) }
            }
        }
    }
}

/// Covers the conversation while files are held over it, so leaving it is
/// one event and not one for every bubble passed.
#[component]
fn DropHint(onleave: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        div {
            class: "drop-hint",
            ondragleave: move |_| onleave.call(()),
            // The mouse moves again: the drag ended without telling us.
            onmousemove: move |_| onleave.call(()),
            p {
                Icon { name: IconName::Plus }
                {s.drop_files}
            }
        }
    }
}

/// The day separators, the *New* marker, the subjects and the bubbles.
#[component]
fn Timeline(
    items: Vec<TimelineItem>,
    highlighted: Option<Highlight>,
    replying_to: Option<MessageId>,
    picking_for: Option<MessageId>,
    file_states: HashMap<AttachmentId, FileState>,
    code_copied: Option<MessageId>,
    oncopy_code: EventHandler<(MessageId, String)>,
    onreact: EventHandler<(MessageId, ReactionTap)>,
    onpickemoji: EventHandler<(MessageId, PickerPlace)>,
    onreply: EventHandler<MessageId>,
    onforward: EventHandler<MessageId>,
    onshow_original: EventHandler<MessageId>,
    onstar: EventHandler<(MessageId, bool)>,
    onprint: EventHandler<MessageId>,
    onsave_original: EventHandler<MessageId>,
    onblock: EventHandler<BlockOffer>,
    ondelete: EventHandler<MessageId>,
    ondecrypt: EventHandler<MessageId>,
    onfile: EventHandler<FileRequest>,
    onretry: EventHandler<OutboxJobId>,
    onedit: EventHandler<OutboxJobId>,
    onconfirm: EventHandler<OutboxJobId>,
) -> Element {
    rsx! {
        for item in items {
            match item {
                TimelineItem::Day(label) => rsx! { DaySeparator { label } },
                TimelineItem::New => rsx! { NewMarker {} },
                TimelineItem::Subject(subject) => rsx! { SubjectLine { subject } },
                TimelineItem::Address(address) => rsx! { AddressLine { address } },
                TimelineItem::Message(bubble) => {
                    let id = bubble.id;
                    let states = states_of(&bubble, &file_states);
                    rsx! {
                        Bubble {
                            key: "{id}",
                            bubble: *bubble,
                            highlighted: highlighted.filter(|chosen| chosen.message == id).map(|chosen| chosen.turn),
                            replying: replying_to == Some(id),
                            picking: picking_for == Some(id),
                            file_states: states,
                            code_copied: code_copied == Some(id),
                            oncopy_code: move |code| oncopy_code.call((id, code)),
                            onreact: move |tap| onreact.call((id, tap)),
                            onpickemoji: move |place| onpickemoji.call((id, place)),
                            onreply: move |()| onreply.call(id),
                            onforward: move |()| onforward.call(id),
                            onshow_original: move |()| onshow_original.call(id),
                            onstar: move |starred| onstar.call((id, starred)),
                            onprint: move |()| onprint.call(id),
                            onsave_original: move |()| onsave_original.call(id),
                            onblock,
                            ondelete: move |()| ondelete.call(id),
                            ondecrypt: move |()| ondecrypt.call(id),
                            onfile,
                            onretry,
                            onedit,
                            onconfirm,
                        }
                    }
                }
            }
        }
    }
}

/// The conversation's avatar, title, the peer's address, *Unsubscribe* for
/// a newsletter, search button and chat menu.
#[component]
fn ConversationHeader(
    header: ChatRowView,
    chat_actions: Vec<ChatAction>,
    menu_open: bool,
    onchat: EventHandler<ChatAction>,
    onsearch: EventHandler<ChatSearchEvent>,
) -> Element {
    let s = use_strings();
    rsx! {
        header { class: "conversation-header",
            Avatar { initial: header.initial, tone: header.tone, photo: header.photo, size: AvatarSize::Header }
            div { class: "conversation-who",
                h2 { class: "conversation-title", {header.title.clone()} }
                if let Some(address) = header.address.clone() {
                    p { class: "conversation-address", {address} }
                }
            }
            if chat_actions.contains(&ChatAction::Unsubscribe) {
                SoftButton {
                    label: s.unsubscribe,
                    onclick: move |()| onchat.call(ChatAction::Unsubscribe),
                }
            }
            IconButton {
                icon: IconName::Search,
                label: s.search_in_chat,
                onclick: move |()| onsearch.call(ChatSearchEvent::Open),
            }
            ChatMenu { actions: chat_actions, open: menu_open, onaction: onchat }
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
    let files = bubble.files.iter().map(|file| file.id);
    let meetings = bubble.meetings.iter().map(|meeting| meeting.file.1);
    files
        .chain(meetings)
        .filter_map(|id| Some((id, file_states.get(&id)?.clone())))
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

#[cfg(test)]
#[path = "conversation_tests.rs"]
mod tests;
