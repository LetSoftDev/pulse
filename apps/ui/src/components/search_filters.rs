//! The filters under the search field of the chat list.

use dioxus::prelude::*;

use super::fields::{FieldKind, TextField};
use super::icon::{Icon, IconName};
use super::select::PillSelect;
use crate::context::use_strings;
use crate::view::search_filters::{FromFilter, Period, SearchFiltersView};

/// Whose messages, from when, only with files; the two date fields while
/// days are picked.
#[component]
pub fn SearchFilterBar(
    view: SearchFiltersView,
    onfrom: EventHandler<FromFilter>,
    onperiod: EventHandler<Period>,
    onfiles: EventHandler<bool>,
) -> Element {
    let s = use_strings();
    let values = view.from_values;
    let with_files = view.with_files;
    rsx! {
        div { class: "search-filters", role: "group", "aria-label": s.search_filters,
            PillSelect {
                label: s.filter_from,
                options: view.from,
                selected: view.from_selected,
                onselect: move |index: usize| {
                    if let Some(value) = values.get(index) {
                        onfrom.call(value.clone());
                    }
                },
            }
            PillSelect {
                label: s.filter_period,
                options: view.periods,
                selected: view.period_selected,
                onselect: move |index| onperiod.call(Period::at(index)),
            }
            button {
                r#type: "button",
                class: "filter-toggle",
                "aria-pressed": if with_files { "true" } else { "false" },
                onclick: move |_| onfiles.call(!with_files),
                Icon { name: IconName::File, size: 18 }
                {s.filter_files}
            }
        }
        if let Some((first, last)) = view.days {
            div { class: "search-days",
                TextField {
                    id: "search-first-day",
                    label: s.first_day,
                    value: first.clone(),
                    kind: FieldKind::Date,
                    oninput: {
                        let last = last.clone();
                        move |first| onperiod.call(Period::Days { first, last: last.clone() })
                    },
                }
                TextField {
                    id: "search-last-day",
                    label: s.last_day,
                    value: last,
                    kind: FieldKind::Date,
                    oninput: move |last| onperiod.call(Period::Days { first: first.clone(), last }),
                }
            }
        }
    }
}
