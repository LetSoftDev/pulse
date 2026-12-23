//! A round avatar with a letter. Decorative: the name is next to it.

use dioxus::prelude::*;

use crate::view::chat_rows::AvatarTone;

/// Where the avatar is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvatarSize {
    /// 50 px, in the chat list.
    Row,
    /// 44 px, in the conversation header and the people lists.
    Header,
    /// 40 px, in Settings.
    Small,
    /// 88 px, on a person's card.
    Large,
}

/// An avatar.
#[component]
pub fn Avatar(#[props(into)] initial: String, tone: AvatarTone, size: AvatarSize) -> Element {
    let size = match size {
        AvatarSize::Row => "row",
        AvatarSize::Header => "header",
        AvatarSize::Small => "small",
        AvatarSize::Large => "large",
    };
    rsx! {
        span {
            class: "avatar {size} tone-{tone.class()}",
            "aria-hidden": "true",
            {initial}
        }
    }
}
