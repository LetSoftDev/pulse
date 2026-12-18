//! The *Accounts* group: each account with its state, and *Add account*.

use dioxus::prelude::*;

use crate::components::TextButton;
use crate::context::use_strings;
use crate::view::accounts::AccountRowView;

/// The accounts and the button that adds one.
#[component]
pub(super) fn AccountsGroup(accounts: Vec<AccountRowView>, onadd: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "settings-group", "aria-labelledby": "settings-accounts",
            h3 { id: "settings-accounts", {s.accounts} }
            ul { class: "account-list",
                for account in accounts {
                    li { key: "{account.id}", class: "account-row",
                        span { class: "account-address", {account.address} }
                        span {
                            class: if account.needs_attention { "account-state danger" } else { "account-state" },
                            {account.state}
                        }
                    }
                }
            }
            TextButton { label: s.add_account, onclick: move |()| onadd.call(()) }
        }
    }
}
