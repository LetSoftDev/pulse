//! Settings over the facade: the accounts, theme and language.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{LanguageSetting, Settings, Theme};
use pulse_core::views::AccountView;

use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::screens::SettingsPane;
use crate::view::accounts::account_row;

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
        .cloned()
        .unwrap_or_default();
    let (pulse_theme, pulse_language) = (env.pulse.clone(), env.pulse.clone());
    rsx! {
        SettingsPane {
            accounts: accounts.iter().map(|account| account_row(account, s)).collect::<Vec<_>>(),
            theme: current.theme,
            language: current.language,
            onadd: move |()| {
                let mut pane = state.pane;
                pane.set(Pane::AddAccount);
            },
            ontheme: move |theme: Theme| {
                spawn(change(pulse_theme.clone(), state, move |settings| settings.theme = theme));
            },
            onlanguage: move |language: LanguageSetting| {
                spawn(change(pulse_language.clone(), state, move |settings| settings.language = language));
            },
        }
    }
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
