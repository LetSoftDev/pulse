//! The app root: the start error, onboarding, or the two-column layout.

use std::cell::Cell;
use std::rc::Rc;

use dioxus::prelude::*;
use pulse_core::CoreResult;
use pulse_core::model::{LanguageSetting, Settings};

use super::add_account::AddAccountContainer;
use super::chat_actions::DeleteQuestionDialog;
use super::chats::ChatsContainer;
use super::conversation::ConversationContainer;
use super::edit_account::EditAccountContainer;
use super::env::{AppEnv, Launch};
use super::events::use_core_events;
use super::file_list::FilesContainer;
use super::forward::ForwardContainer;
use super::key_check::KeyCheckContainer;
use super::lock::UnlockingDialog;
use super::new_chat::NewChatContainer;
use super::notice_clicks::use_notice_clicks;
use super::people::PeopleContainer;
use super::remind::RemindContainer;
use super::row_menu::RowMenuContainer;
use super::send_later::SendLaterContainer;
use super::settings::SettingsContainer;
use super::state::{AppState, Pane};
use super::unread::use_unread;
use super::unsubscribe::UnsubscribeContainer;
use super::welcome::WelcomeContainer;
use super::wipe::WipeDialog;
use crate::components::AppRoot;
use crate::context::use_strings;
use crate::i18n::{Language, error_text};
use crate::screens::{DesktopLayout, EmptyPane, StartErrorScreen};

/// The whole app. It reads the [`Launch`] from the root context (the
/// client puts it there with `VirtualDom::with_root_context`).
#[component]
pub fn App() -> Element {
    // Provided here, above both branches, so tests reach it from the
    // app's scope.
    use_context_provider(AppState::new);
    match use_context::<Launch>() {
        Launch::Failed { .. } => rsx! { Failed {} },
        Launch::Running(_) => rsx! { Running {} },
    }
}

#[component]
fn Failed() -> Element {
    let Launch::Failed {
        problem,
        system_locale,
        quit,
    } = use_context::<Launch>()
    else {
        return rsx! {};
    };
    let language = Language::resolve(LanguageSetting::System, system_locale.as_deref());
    use_context_provider(|| Signal::new(language));
    rsx! {
        AppRoot { settings: Settings::default(), language,
            StartErrorScreen { problem, onquit: move |()| quit() }
        }
    }
}

#[component]
fn Running() -> Element {
    let Launch::Running(env) = use_context::<Launch>() else {
        return rsx! {};
    };
    let env = use_context_provider(|| env);
    let state = use_context::<AppState>();
    use_core_events(&env, state);
    use_notice_clicks(&env, state);
    use_unread(&env, state);
    let pulse = env.pulse.clone();
    let settings = use_resource(move || {
        let _ = (state.settings)();
        let pulse = pulse.clone();
        async move { pulse.settings().await }
    });
    let language = use_language(&env, settings);
    let colours = settings
        .read()
        .as_ref()
        .and_then(|loaded| loaded.as_ref().ok())
        .copied()
        .unwrap_or_default();
    // While the wipe's dialog is open nothing else can be reached, by
    // pointer or keyboard, so no facade command starts during a wipe.
    let inert = (state.wipe)().is_open();
    rsx! {
        AppRoot { settings: colours, language: language(),
            div { class: "app-content", "inert": if inert { "true" },
                Main {}
                RowMenuContainer {}
                DeleteQuestionDialog {}
                UnlockingDialog {}
                KeyCheckContainer {}
                RemindContainer {}
                SendLaterContainer {}
                UnsubscribeContainer {}
            }
            WipeDialog {}
        }
    }
}

/// The app's language, provided to every component: the system's until
/// the stored setting is read, then the setting's (after every change in
/// Settings too, which bumps the settings generation). The system gets the
/// words of each new language (plan U44).
fn use_language(env: &AppEnv, settings: Resource<CoreResult<Settings>>) -> Signal<Language> {
    let locale = env.system_locale.clone();
    let mut language = use_context_provider(|| {
        Signal::new(Language::resolve(
            LanguageSetting::System,
            locale.as_deref(),
        ))
    });
    let locale = env.system_locale.clone();
    let system_texts = env.platform.system_texts.clone();
    // What the system was last given; not a signal: the effect must not
    // rerun when it changes.
    let given = use_hook(|| Rc::new(Cell::new(None::<Language>)));
    use_effect(move || {
        let setting = settings
            .read()
            .as_ref()
            .and_then(|loaded| loaded.as_ref().ok())
            .map_or(LanguageSetting::System, |settings| settings.language);
        let resolved = Language::resolve(setting, locale.as_deref());
        if *language.peek() != resolved {
            language.set(resolved);
        }
        if given.get() != Some(resolved) {
            given.set(Some(resolved));
            system_texts(resolved.strings());
        }
    });
    language
}

#[component]
fn Main() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let pulse = env.pulse.clone();
    let accounts = use_resource(move || {
        let _ = (state.accounts)();
        let pulse = pulse.clone();
        async move { pulse.accounts().await }
    });
    let pane = state.pane;
    let accounts = accounts.read().clone();
    match accounts {
        None => rsx! {},
        Some(Err(error)) => {
            let text = error_text(s, &error);
            rsx! {
                main { class: "centered", role: "alert",
                    p { class: "lead", {text.headline} }
                }
            }
        }
        Some(Ok(accounts)) if accounts.is_empty() => {
            if pane() == Pane::AddAccount {
                rsx! { AddAccountContainer {} }
            } else {
                rsx! { WelcomeContainer {} }
            }
        }
        Some(Ok(accounts)) => {
            let current = pane();
            rsx! {
                DesktopLayout {
                    list: rsx! { ChatsContainer { accounts: accounts.clone() } },
                    pane: match current {
                        Pane::Empty => rsx! { EmptyPane {} },
                        Pane::Conversation(id) => rsx! { ConversationContainer { key: "{id}", id } },
                        Pane::Settings => rsx! { SettingsContainer { accounts } },
                        Pane::AddAccount => rsx! { AddAccountContainer {} },
                        Pane::EditAccount(id) => match accounts.iter().find(|view| view.account.id == id) {
                            Some(view) => rsx! { EditAccountContainer { key: "{id}", view: view.clone() } },
                            // It was removed meanwhile.
                            None => rsx! { SettingsContainer { accounts } },
                        },
                        Pane::NewChat { address } => rsx! { NewChatContainer { key: "{address}", address, accounts } },
                        Pane::People => rsx! { PeopleContainer { accounts } },
                        Pane::Files => rsx! { FilesContainer {} },
                        Pane::Forward(forward) => rsx! { ForwardContainer { key: "{forward.opening}", forward } },
                    },
                }
            }
        }
    }
}
