//! *Copy code* under a message with a sign-in code.

use dioxus::prelude::*;

use super::icon::{Icon, IconName};
use crate::context::use_strings;

/// Copies `code`, which it shows: the user sees what is copied. `copied`
/// says that it just was.
#[component]
pub fn CopyCode(code: String, copied: bool, oncopy: EventHandler<String>) -> Element {
    let s = use_strings();
    let name = (s.copy_code)(&code);
    let label = if copied { s.copied } else { &name };
    rsx! {
        button {
            r#type: "button",
            class: "btn-soft small copy-code",
            // Its name stays while it says *Copied*, which is announced below.
            "aria-label": "{name}",
            onclick: move |_| oncopy.call(code.clone()),
            Icon { name: if copied { IconName::Check } else { IconName::Copy }, size: 18 }
            "{label}"
        }
        span { class: "visually-hidden", role: "status", if copied { {s.copied} } }
    }
}
