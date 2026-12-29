//! P11 *New chat* (plan U38): a name or an address, the people matching
//! it, the address to write from when there are several, *Start chat*.

use dioxus::prelude::*;

use crate::components::{FieldKind, PeopleList, Select, TextButton, TextField};
use crate::context::use_strings;
use crate::view::people::PersonRowView;

/// The new-chat pane. `text` is the field; `people` match it; `senders`
/// are the addresses to write from (the choice shows only with two or
/// more), `sender` the chosen one; `can_start` when `text` is an
/// address; `notice` is the pane's notice line (a chat that could not
/// start); `link_text` is the text of the `mailto:` link the pane was opened
/// by, for the draft, and `others_left_out` whether that link named more
/// people. Choosing a person starts the chat with them at once.
#[component]
pub fn NewChatPane(
    text: String,
    people: Vec<PersonRowView>,
    senders: Vec<String>,
    sender: usize,
    can_start: bool,
    #[props(default)] busy: bool,
    notice: Option<String>,
    #[props(default)] link_text: String,
    #[props(default)] others_left_out: bool,
    oninput: EventHandler<String>,
    onsender: EventHandler<usize>,
    onchoose: EventHandler<PersonRowView>,
    /// *Start chat*, or Enter in the field, with an address typed.
    onstart: EventHandler<()>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let searching = !text.trim().is_empty();
    rsx! {
        section { class: "conversation new-chat", "aria-label": s.new_chat,
            header { class: "conversation-header",
                h2 { class: "pane-title", {s.new_chat} }
                TextButton { label: s.cancel, disabled: busy, onclick: oncancel }
            }
            form {
                class: "new-chat-body",
                "novalidate": true,
                onsubmit: move |event| {
                    event.prevent_default();
                    if can_start && !busy {
                        onstart.call(());
                    }
                },
                div { class: "address-field",
                    TextField {
                        id: "new-chat-to",
                        label: s.new_chat_field,
                        value: text,
                        kind: FieldKind::Text,
                        hint: s.new_chat_hint,
                        disabled: busy,
                        oninput: move |text| oninput.call(text),
                    }
                }
                if senders.len() > 1 {
                    Select {
                        label: s.from_address,
                        options: senders,
                        selected: sender,
                        disabled: busy,
                        onselect: move |index| onsender.call(index),
                    }
                }
                if others_left_out {
                    p { class: "notice", role: "status", {s.link_others_left_out} }
                }
                if !link_text.is_empty() {
                    section { class: "link-text", "aria-label": s.link_text,
                        h3 { class: "people-heading", {s.link_text} }
                        p { {link_text} }
                    }
                }
                if let Some(notice) = notice {
                    p { class: "notice", role: "status", {notice} }
                }
                h3 { class: "people-heading", {s.people} }
                PeopleList { people, searching, busy, onchoose }
                button {
                    r#type: "submit",
                    class: "btn-primary",
                    disabled: !can_start || busy,
                    "aria-busy": if busy { "true" },
                    {s.start_chat}
                }
            }
        }
    }
}
