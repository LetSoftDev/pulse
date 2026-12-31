//! What Pulse shows while it is locked (ADR 0041): nothing of the mail.

use dioxus::prelude::*;

use crate::components::{Logo, PrimaryButton};
use crate::context::use_strings;

/// The lock screen. `asking` while the system asks for Touch ID or the
/// password; `failed` says why it could not.
#[component]
pub fn LockedScreen(
    asking: bool,
    failed: Option<&'static str>,
    onunlock: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        main { class: "centered locked",
            div { class: "centered-card",
                Logo { size: 120 }
                h1 { class: "screen-title", {s.app_locked} }
                PrimaryButton {
                    label: s.app_unlock,
                    busy: asking,
                    focused: true,
                    onclick: move |()| onunlock.call(()),
                }
                if let Some(why) = failed {
                    p { class: "form-error", role: "alert", {why} }
                }
            }
        }
    }
}
