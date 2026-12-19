//! Settings over the facade: the accounts and every stored choice.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::Settings;
use pulse_core::views::AccountView;

use super::data;
use super::env::AppEnv;
use super::removal;
use super::state::{AppState, Pane};
use super::wipe;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::screens::SettingsPane;
use crate::view::accounts::account_row;
use crate::view::export::ExportForm;
use crate::view::settings::SettingChange;

/// The settings pane.
#[component]
pub fn SettingsContainer(accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let pulse = env.pulse.clone();
    let settings = use_resource(move || {
        let _ = (state.settings)();
        let pulse = pulse.clone();
        async move { pulse.settings().await }
    });
    let current = settings
        .read()
        .as_ref()
        .and_then(|loaded| loaded.as_ref().ok())
        .copied()
        .unwrap_or_default();
    let (remove_pulse, change_pulse) = (env.pulse.clone(), env.pulse.clone());
    let export = use_signal(ExportForm::default);
    rsx! {
        SettingsPane {
            accounts: accounts.iter().map(|account| account_row(account, s)).collect::<Vec<_>>(),
            removals: (state.removals)(),
            settings: current,
            notice: (state.notice)(),
            onadd: move |()| {
                let mut pane = state.pane;
                pane.set(Pane::AddAccount);
            },
            onremove: move |id| {
                let address = accounts.iter().find(|view| view.account.id == id);
                if let Some(address) = address.map(|view| view.account.address.as_str().to_owned()) {
                    removal::ask(remove_pulse.clone(), state, id, address, s);
                }
            },
            onchange: move |change: SettingChange| save(change_pulse.clone(), state, change),
            export: export(),
            onexport: move |input| data::on_export(&env, export, input, s),
            onwipe: move |()| wipe::ask(state),
        }
        RemovalDialog {}
    }
}

/// The question before removing an account, while one is open.
#[component]
fn RemovalDialog() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut question = state.removal_question;
    let Some(asked) = question() else {
        return rsx! {};
    };
    rsx! {
        ConfirmDialog {
            title: (s.remove_account_title)(&asked.address),
            text: s.remove_account_text,
            warning: (asked.uncertain > 0).then(|| (s.uncertain_sends_warning)(asked.uncertain)),
            confirm: s.remove,
            danger: true,
            onconfirm: move |()| removal::confirm(env.pulse.clone(), state, s),
            oncancel: move |()| question.set(None),
        }
    }
}

/// Saves one choice the user made, in a task of its own.
pub fn save(pulse: Arc<dyn Pulse>, state: AppState, change: SettingChange) {
    spawn(self::change(pulse, state, move |settings| {
        change.apply(settings);
    }));
}

/// Reads the settings, applies `edit` and stores them; the root reads
/// them again (theme and language apply at once). Changes run one at a
/// time, so a quick second change starts from the first one's result.
pub async fn change(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    edit: impl FnOnce(&mut Settings) + Send + 'static,
) {
    let lock = Arc::clone(&state.settings_lock.peek());
    let guard = lock.lock_owned().await;
    // A task of its own holds the lock until the write is done, even if
    // the pane that started it unmounts meanwhile.
    let saved = tokio::spawn(async move {
        let mut settings = pulse.settings().await?;
        edit(&mut settings);
        let saved = pulse.update_settings(settings).await;
        drop(guard);
        saved
    })
    .await;
    if matches!(saved, Ok(Ok(()))) {
        let mut generation = state.settings;
        generation += 1;
    }
}
