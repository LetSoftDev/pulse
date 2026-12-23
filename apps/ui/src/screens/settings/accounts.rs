//! The *Accounts* group: each account with its state, *Edit* and *Remove*, the
//! accounts being removed with their progress, and *Add account*.

use dioxus::prelude::*;
use pulse_core::AccountId;

use crate::components::TextButton;
use crate::context::use_strings;
use crate::view::accounts::AccountRowView;
use crate::view::removal::{Removal, removal_progress};

/// The accounts and the button that adds one.
#[component]
pub(super) fn AccountsGroup(
    accounts: Vec<AccountRowView>,
    removals: Vec<Removal>,
    onadd: EventHandler<()>,
    onedit: EventHandler<AccountId>,
    onremove: EventHandler<AccountId>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "settings-group", "aria-labelledby": "settings-accounts",
            h3 { id: "settings-accounts", {s.accounts} }
            ul { class: "account-list",
                for account in accounts {
                    li { key: "{account.id}", class: "account-row",
                        span { class: "account-address", {account.address.clone()} }
                        if let Some(unreadable) = account.unreadable {
                            p { class: "account-note", {unreadable} }
                        }
                        span {
                            class: if account.needs_attention { "account-state danger" } else { "account-state" },
                            {account.state}
                        }
                        TextButton {
                            label: s.edit,
                            aria_label: (s.edit_account_named)(&account.address),
                            onclick: move |()| onedit.call(account.id),
                        }
                        TextButton {
                            label: s.remove,
                            aria_label: (s.remove_account_named)(&account.address),
                            onclick: move |()| onremove.call(account.id),
                        }
                    }
                }
                for removal in removals {
                    li { key: "{removal.account}", class: "account-row removing",
                        span { class: "account-address", {removal.address.clone()} }
                        span { class: "account-state", {removal_progress(&removal, s)} }
                    }
                }
            }
            TextButton { label: s.add_account, onclick: move |()| onadd.call(()) }
        }
    }
}
