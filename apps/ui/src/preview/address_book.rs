//! Screens with the names and photos of the user's address book (ADR 0037).

use base64::Engine as _;
use dioxus::prelude::*;
use pulse_core::model::{BookPerson, BookPhoto, PeopleBook};

use super::fixtures::{address, chat_rows_in, people_views};
use super::gallery::list_of;
use super::people::people_pane;

use crate::context::use_strings;
use crate::screens::{DesktopLayout, EmptyPane, Tab};

/// A drawn face (PNG, base64), no photo of anyone.
const FACE: &str = "\
    iVBORw0KGgoAAAANSUhEUgAAAGAAAABgAgMAAACf9p+rAAAADFBMVEXE1uxcQDPsxKg/YozhMRQ1\
    AAABJElEQVR42u3UsRHCMAwF0IQcDQ1VGIIlyAgu7BSMwBQMQXoa7sBTMA9VBuAuRLYVHEm5M0cR\
    ClTqnfSdBJNl/5q7Krm9NEZL/dz0pQQoAYwArm8qKQFKT2wSdoU+25UjKCmiEUIArG049Nl7a288\
    3Q24kYpCDXChkLtNbpeicACwArh+H6LoaRE0gdrDJR32Hm5fQxkeAx6ETAygZ4DQt40mb3eYUF9C\
    9oYqEcoB6C8R365OhRyB3UL85uyubQLwO+jhxG+thyOHrQPhnq+gfxVgAXCW/kwmInxI9muwfvTw\
    FKAD6O58wAMf6TywkQKhZZtC0V07hI5FYN1pBFYrR9CQdwQJifrjkCkoYmhTYB3DMwXi047OOwmj\
    fnzej6EYQzs7vAD4mjGwyF3fiwAAAABJRU5ErkJggg==";

/// The user's address book: Anna is "Mum", with a photo.
#[must_use]
pub fn book() -> PeopleBook {
    let face = base64::engine::general_purpose::STANDARD.decode(FACE);
    PeopleBook::new(vec![BookPerson {
        name: Some("Mum".into()),
        addresses: vec![
            address("anna@pulse.example"),
            address("anna@northfold.example"),
        ],
        photo: face.ok().and_then(BookPhoto::new),
    }])
}

/// The chat list with Anna's photo and the user's name for her.
pub(super) fn chats_contacts() -> Element {
    let rows = chat_rows_in(&book(), use_strings());
    rsx! {
        DesktopLayout {
            list: list_of(rows, false, Tab::Chats, false),
            pane: rsx! {
                EmptyPane {}
            },
        }
    }
}

/// The *People* tab with them.
pub(super) fn people_contacts() -> Element {
    // The core sorts by the names of the book. Here that is Anna alone, and the
    // services.
    let mut people = people_views();
    people.drain(1..5);
    people_pane(&people, &book(), false)
}
