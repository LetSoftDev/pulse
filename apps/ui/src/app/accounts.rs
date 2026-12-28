//! Signing in again from the chat-list banners (plan U18).

use dioxus::prelude::*;
use pulse_core::views::AccountView;
use pulse_core::{AccountId, Secret};

use super::env::AppEnv;
use super::state::AppState;
use crate::components::typed::TypedInput;
use crate::components::{Banner, BannerTone, TextButton};
use crate::context::use_strings;
use crate::i18n::error_text;
use crate::view::accounts::{SignInAgain, account_banner};

/// The banners above the chat list: offline, cannot sync, sign in again.
#[component]
pub fn AccountBanners(accounts: Vec<AccountView>) -> Element {
    let s = use_strings();
    rsx! {
        for banner in accounts.iter().filter_map(|account| account_banner(account, s)) {
            Banner {
                key: "{banner.account}",
                text: banner.text,
                tone: if banner.danger { BannerTone::Danger } else { BannerTone::Info },
                match banner.sign_in {
                    Some(SignInAgain::OAuth) => rsx! { OAuthAgain { account: banner.account } },
                    Some(SignInAgain::Password) => rsx! { PasswordAgain { account: banner.account } },
                    None => rsx! {},
                }
            }
        }
    }
}

#[component]
fn OAuthAgain(account: AccountId) -> Element {
    let env = use_context::<AppEnv>();
    let s = use_strings();
    let mut failed = use_signal(|| None::<&'static str>);
    rsx! {
        TextButton {
            label: s.sign_in,
            onclick: move |()| {
                let pulse = env.pulse.clone();
                spawn(async move {
                    if let Err(error) = pulse.start_oauth(account).await {
                        failed.set(Some(error_text(s, &error).headline));
                    }
                });
            },
        }
        if let Some(text) = failed() {
            span { class: "field-error", {text} }
        }
    }
}

#[component]
fn PasswordAgain(account: AccountId) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut password = use_signal(String::new);
    let mut failed = use_signal(|| None::<&'static str>);
    let input_id = format!("password-{account}");
    rsx! {
        form {
            onsubmit: move |event| {
                event.prevent_default();
                let typed = std::mem::take(&mut *password.write());
                if typed.is_empty() {
                    return;
                }
                let pulse = env.pulse.clone();
                let mut accounts = state.accounts;
                spawn(async move {
                    match pulse.set_password(account, Secret::from(typed)).await {
                        Ok(()) => accounts += 1,
                        Err(error) => failed.set(Some(error_text(s, &error).headline)),
                    }
                });
            },
            label { class: "visually-hidden", r#for: "{input_id}", {s.new_password} }
            TypedInput {
                id: "{input_id}",
                class: "field-input",
                r#type: "password",
                autocomplete: "current-password",
                placeholder: s.new_password,
                value: password(),
                oninput: move |text| password.set(text),
            }
            button { r#type: "submit", class: "btn-text", {s.save} }
        }
        if let Some(text) = failed() {
            span { class: "field-error", {text} }
        }
    }
}
