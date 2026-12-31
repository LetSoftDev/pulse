//! The two sections of the *People* tab: people by letter, and the
//! programs that send mail.

use dioxus::prelude::*;

use crate::components::{Icon, IconName, PersonRow};
use crate::context::use_strings;
use crate::view::people::{LetterGroup, PersonRowView, SHOWN};

/// The people, under their letters; `current` is the address of the one
/// whose card shows.
#[component]
pub(super) fn PeopleSection(
    groups: Vec<LetterGroup>,
    count: usize,
    current: Option<String>,
    onchoose: EventHandler<PersonRowView>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "people-section", "aria-labelledby": "people-people",
            SectionHeading { id: "people-people", title: s.people, count }
            div { class: "people-list",
                for (index, group) in groups.into_iter().enumerate() {
                    div { key: "{index}",
                        h4 { class: "people-letter", {group.letter} }
                        ul {
                            for listed in group.people {
                                li { key: "{listed.person.address}",
                                    PersonRow {
                                        person: listed.person.clone(),
                                        last: listed.last,
                                        current: current.as_ref() == Some(&listed.person.address),
                                        onchoose: move |()| onchoose.call(listed.person.clone()),
                                    }
                                }
                            }
                        }
                    }
                }
            }
            MoreNote { count }
        }
    }
}

/// The programs that send mail: nothing to press, nobody reads a reply.
#[component]
pub(super) fn ServicesSection(services: Vec<PersonRowView>, count: usize) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "people-section", "aria-labelledby": "people-services",
            SectionHeading { id: "people-services", title: s.services, count }
            ul { class: "people-list",
                for service in services {
                    li { key: "{service.address}", class: "service-row",
                        span { class: "service-tile", Icon { name: IconName::Service, size: 22 } }
                        span { class: "person-text",
                            span { class: "service-name", {service.title.clone()} }
                            if service.title != service.address {
                                span { class: "person-address", {service.address} }
                            }
                        }
                    }
                }
            }
            MoreNote { count }
            p { class: "people-note", {s.services_note} }
        }
    }
}

/// A section's title and how many there are.
#[component]
fn SectionHeading(id: &'static str, title: &'static str, count: usize) -> Element {
    rsx! {
        h3 { id, class: "people-count", {title} " " span { "{count}" } }
    }
}

/// That the list is cut, when it is.
#[component]
fn MoreNote(count: usize) -> Element {
    let s = use_strings();
    rsx! {
        if count > SHOWN {
            p { class: "people-note", {(s.first_shown)(SHOWN)} }
        }
    }
}
