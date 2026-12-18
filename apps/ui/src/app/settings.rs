//! Settings over the facade: the accounts and every stored choice.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::Settings;
use pulse_core::views::AccountView;

use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::screens::SettingsPane;
use crate::view::accounts::account_row;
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
    rsx! {
        SettingsPane {
            accounts: accounts.iter().map(|account| account_row(account, s)).collect::<Vec<_>>(),
            settings: current,
            onadd: move |()| {
                let mut pane = state.pane;
                pane.set(Pane::AddAccount);
            },
            onchange: move |change: SettingChange| save(env.pulse.clone(), state, change),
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
