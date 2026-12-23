//! P11 *New chat* (plan U38): a name or an address, the people matching
//! it, the account to write from when there are several, *Start chat*.

use dioxus::prelude::*;

use super::people::PeopleList;
use crate::components::{FieldKind, Select, TextButton, TextField};
use crate::context::use_strings;
use crate::view::people::PersonRowView;

/// The new-chat pane. `text` is the field; `people` match it; `accounts`
/// are the addresses to write from (the choice shows only with two or
/// more), `account` the chosen one; `can_start` when `text` is an
/// address; `notice` is the pane's notice line (a chat that could not
/// start). Choosing a person starts the chat with them at once.
#[component]
pub fn NewChatPane(
    text: String,
    people: Vec<PersonRowView>,
    accounts: Vec<String>,
    account: usize,
    can_start: bool,
    #[props(default)] busy: bool,
    notice: Option<String>,
    oninput: EventHandler<String>,
    onaccount: EventHandler<usize>,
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
                if accounts.len() > 1 {
                    Select {
                        label: s.from_account,
                        options: accounts,
                        selected: account,
                        disabled: busy,
                        onselect: move |index| onaccount.call(index),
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
