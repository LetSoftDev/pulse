//! A line above the chat list about an account (offline, sign in again).

use dioxus::prelude::*;

/// How a banner reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerTone {
    /// Information (offline, showing saved mail).
    Info,
    /// The user must act (sign in again, cannot sync).
    Danger,
}

/// A banner with `text`; `children` hold its actions.
#[component]
pub fn Banner(#[props(into)] text: String, tone: BannerTone, children: Element) -> Element {
    let class = match tone {
        BannerTone::Info => "banner",
        BannerTone::Danger => "banner danger",
    };
    rsx! {
        div { class, role: "status",
            span { class: "banner-text", {text} }
            {children}
        }
    }
}
