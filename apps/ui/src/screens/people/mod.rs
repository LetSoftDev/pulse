//! The *People* tab (plan U38): everyone the user exchanges mail with,
//! with a search field; next to the list, the card of the chosen person.

mod card;
mod list;

use std::collections::HashMap;

use dioxus::prelude::*;
use pulse_core::{AccountId, AttachmentId};

use crate::components::{FileRequest, FileState, NoPeople, SearchField};
use crate::context::use_strings;
use crate::view::key_check::PersonKeyRow;
use crate::view::people::{PeopleSections, PersonCardView, PersonRowView};

use card::PersonCard;
use list::{PeopleSection, ServicesSection};

/// The people pane. `sections` match `search` (the core filters them);
/// `card` is the person shown on the right. A narrow window has room for
/// one of the two: the card once the user has `chosen` someone, until
/// `onback`. `keys` are the card's encryption keys, which `onkey` shows.
/// `notice` is the pane's notice line; `copied` is the
/// address on the clipboard. `onjoin` asks whom to join the person with, and
/// `onseparate` takes an address off them.
#[component]
pub fn PeoplePane(
    search: String,
    sections: PeopleSections,
    card: Option<PersonCardView>,
    #[props(default)] chosen: bool,
    #[props(default)] copied: Option<String>,
    #[props(default)] keys: Vec<PersonKeyRow>,
    #[props(default)] file_states: HashMap<AttachmentId, FileState>,
    notice: Option<String>,
    #[props(default)] busy: bool,
    onsearch: EventHandler<String>,
    onchoose: EventHandler<PersonRowView>,
    onback: EventHandler<()>,
    onmessage: EventHandler<PersonRowView>,
    oncopy: EventHandler<String>,
    onkey: EventHandler<(AccountId, String)>,
    onjoin: EventHandler<PersonRowView>,
    onseparate: EventHandler<String>,
    onfile: EventHandler<FileRequest>,
) -> Element {
    let s = use_strings();
    let searching = !search.trim().is_empty();
    let nobody = sections.people_count + sections.service_count == 0;
    let chosen = chosen && card.is_some();
    let current = card.as_ref().map(|card| card.person.address.clone());
    rsx! {
        section {
            class: "conversation people",
            "aria-label": s.people,
            "data-chosen": if chosen { "true" },
            div { class: "people-main",
                h2 { class: "people-title", {s.people} }
                SearchField { value: search, label: s.search_people, oninput: move |text| onsearch.call(text) }
                if let Some(notice) = notice.clone() {
                    p { class: "notice", role: "status", {notice} }
                }
                if nobody {
                    NoPeople { searching }
                }
                if sections.people_count > 0 {
                    PeopleSection { groups: sections.people, count: sections.people_count, current, onchoose }
                }
                if sections.service_count > 0 {
                    ServicesSection { services: sections.services, count: sections.service_count }
                }
            }
            if let Some(card) = card {
                PersonCard {
                    card,
                    notice,
                    busy,
                    copied,
                    keys,
                    file_states,
                    onback,
                    onmessage,
                    oncopy,
                    onkey,
                    onjoin,
                    onseparate,
                    onfile,
                }
            }
        }
    }
}
