//! A round avatar: a photo, else a letter. Decorative: the name is next to it.

use dioxus::prelude::*;
use pulse_core::model::BookPhoto;

use crate::view::chat_rows::AvatarTone;
use crate::view::photos::data_url;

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

/// An avatar: `photo`, or `initial` without one.
#[component]
pub fn Avatar(
    #[props(into)] initial: String,
    tone: AvatarTone,
    #[props(!optional)] photo: Option<BookPhoto>,
    size: AvatarSize,
) -> Element {
    let photo = use_memo(use_reactive!(|photo| {
        photo.map(|photo: BookPhoto| data_url(photo.format, &photo.bytes))
    }));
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
            if let Some(photo) = photo() {
                img { src: photo, alt: "" }
            } else {
                {initial}
            }
        }
    }
}
