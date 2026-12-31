//! The *Files* tab in the gallery: a list over two months, and no files.

use dioxus::prelude::*;
use pulse_core::model::Direction::{Incoming, Outgoing};
use pulse_core::model::PeopleBook;
use pulse_core::views::FileItem;

use super::fixtures::{NOW, at, file_item, zone};
use super::gallery::list;
use crate::context::use_strings;
use crate::screens::{DesktopLayout, FilesPane, Tab};
use crate::view::file_list::file_months;

/// Files of two months, with more to list.
pub(super) fn files_tab() -> Element {
    let files = [
        file_item("Contract.pdf", "Anna", Incoming, at(0, 12, 0)),
        file_item(
            "Living room, the corner by the window.jpg",
            "",
            Outgoing,
            at(-1, 9, 30),
        ),
        file_item("Site plan.zip", "Marek", Incoming, at(-9, 9, 30)),
        file_item("Invoice 114.pdf", "", Incoming, at(-24, 9, 30)),
        file_item("Budget.xlsx", "Julia", Incoming, at(-30, 9, 30)),
    ];
    screen(&files, true)
}

/// Before the first file.
pub(super) fn files_empty() -> Element {
    screen(&[], false)
}

fn screen(files: &[FileItem], more: bool) -> Element {
    let s = use_strings();
    rsx! {
        DesktopLayout {
            list: list(false, Tab::Files),
            pane: rsx! {
                FilesPane {
                    search: "",
                    kind: 0,
                    months: file_months(files, &PeopleBook::default(), NOW, &zone(), s),
                    notice: None,
                    onsearch: |_| {},
                    onkind: |_| {},
                    onfile: |_| {},
                    onshow: |_| {},
                    onmore: more.then(|| EventHandler::new(|()| {})),
                }
            },
        }
    }
}
