//! The *Accounts* group: each account with its state and a menu of
//! *Edit* and *Remove*, the accounts being removed with their progress,
//! and *Add account*.

use dioxus::prelude::*;
use pulse_core::AccountId;

use crate::components::{Avatar, AvatarSize, Icon, IconName, Menu, MenuItem, SettingsGroup};
use crate::context::use_strings;
use crate::view::accounts::{AccountRowView, StateTone};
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
        SettingsGroup { id: "settings-accounts", title: s.accounts,
            ul { class: "settings-card",
                for account in accounts {
                    AccountRow {
                        key: "{account.id}",
                        onedit: move |()| onedit.call(account.id),
                        onremove: move |()| onremove.call(account.id),
                        account,
                    }
                }
                for removal in removals {
                    li { key: "{removal.account}", class: "setting-row removing",
                        div { class: "setting-text",
                            span { class: "setting-title address", {removal.address.clone()} }
                            span { class: "setting-about", {removal_progress(&removal, s)} }
                        }
                    }
                }
                li { class: "setting-row add-account",
                    button { r#type: "button", onclick: move |_| onadd.call(()),
                        span { class: "add-account-icon", Icon { name: IconName::Plus, size: 20 } }
                        {s.add_account}
                    }
                }
            }
        }
    }
}

/// An account: its address, what it is doing, and its menu.
#[component]
fn AccountRow(
    account: AccountRowView,
    onedit: EventHandler<()>,
    onremove: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let danger = account.tone == StateTone::Attention;
    rsx! {
        li { class: "setting-row",
            Avatar { initial: account.initial, tone: account.avatar, photo: None, size: AvatarSize::Small }
            div { class: "setting-text",
                span { class: "setting-title address", {account.address.clone()} }
                span { class: "setting-about account-state", class: if danger { "danger" },
                    if account.tone == StateTone::Good {
                        span { class: "dot" }
                    }
                    {account.state}
                }
                if let Some(unreadable) = account.unreadable {
                    span { class: "setting-about", {unreadable} }
                }
            }
            Menu { label: (s.account_options_named)(&account.address), class: "account-menu",
                MenuItem { onclick: onedit, {s.edit} }
                MenuItem { danger: true, onclick: onremove, {s.remove} }
            }
        }
    }
}
