//! Adding an account (provider, password form or browser sign-in) and
//! signing in again from the chat-list banners (plan U14, U18).

use dioxus::prelude::*;
use pulse_core::facade::NewAccount;
use pulse_core::model::ProviderKind;
use pulse_core::views::AccountView;
use pulse_core::{AccountId, Secret};

use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::components::{Banner, BannerTone, TextButton};
use crate::context::use_strings;
use crate::i18n::{ErrorText, error_text};
use crate::screens::{AddAccountScreen, AddStep};
use crate::view::account_form::{AccountForm, FieldErrors, Input, oauth_account};
use crate::view::accounts::{SignInAgain, account_banner};

/// The add-account screen over the facade.
#[component]
pub fn AddAccountContainer(can_cancel: bool) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut step = use_signal(|| AddStep::Provider);
    let mut form = use_signal(|| AccountForm::for_provider(ProviderKind::Generic));
    let mut errors = use_signal(FieldErrors::new);
    let mut show_servers = use_signal(|| false);
    let busy = use_signal(|| false);
    let mut error = use_signal(|| None::<ErrorText>);
    let add = move |account: NewAccount| {
        let pulse = env.pulse.clone();
        spawn(add_account(pulse, account, state, busy, error, s));
    };
    let add_with_password = add.clone();
    rsx! {
        AddAccountScreen {
            step: step(),
            form: form(),
            errors: errors(),
            show_servers: show_servers(),
            busy: busy(),
            error: error(),
            can_cancel,
            onprovider: move |provider| {
                form.set(AccountForm::for_provider(provider));
                errors.set(FieldErrors::new());
                error.set(None);
                step.set(if provider == ProviderKind::Generic { AddStep::Form } else { AddStep::OAuth });
            },
            oninput: move |(input, value): (Input, String)| form.write().set(input, value),
            ontoggle_servers: move |()| {
                form.write().suggest_servers();
                show_servers.toggle();
            },
            onsubmit: move |()| {
                form.write().suggest_servers();
                match form.peek().validate() {
                    Ok(account) => {
                        errors.set(FieldErrors::new());
                        add_with_password(account);
                    }
                    Err(found) => errors.set(found),
                }
            },
            onoauth: move |()| {
                let current = form.peek().clone();
                match oauth_account(current.provider, &current.address) {
                    Ok(account) => {
                        errors.set(FieldErrors::new());
                        add(account);
                    }
                    Err(found) => errors.set(found),
                }
            },
            onpassword_instead: move |()| {
                error.set(None);
                step.set(AddStep::Form);
            },
            onback: move |()| {
                errors.set(FieldErrors::new());
                error.set(None);
                step.set(AddStep::Provider);
            },
            oncancel: move |()| {
                let mut pane = state.pane;
                pane.set(Pane::Empty);
            },
        }
    }
}

/// Adds `account`; on success the chats show, on failure the error does.
pub async fn add_account(
    pulse: std::sync::Arc<dyn pulse_core::facade::Pulse>,
    account: NewAccount,
    mut state: AppState,
    mut busy: Signal<bool>,
    mut error: Signal<Option<ErrorText>>,
    s: &'static crate::i18n::Strings,
) {
    busy.set(true);
    error.set(None);
    let result = pulse.add_account(account).await;
    busy.set(false);
    match result {
        Ok(_) => {
            state.pane.set(Pane::Empty);
            state.accounts += 1;
            state.chats += 1;
        }
        Err(failure) => error.set(Some(error_text(s, &failure))),
    }
}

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
            input {
                id: "{input_id}",
                class: "field-input",
                r#type: "password",
                autocomplete: "current-password",
                placeholder: s.new_password,
                value: "{password}",
                oninput: move |event| password.set(event.value()),
            }
            button { r#type: "submit", class: "btn-text", {s.save} }
        }
        if let Some(text) = failed() {
            span { class: "field-error", {text} }
        }
    }
}
