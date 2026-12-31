//! The app root: the start error, onboarding, or the two-column layout.

use dioxus::prelude::*;
use pulse_core::CoreResult;
use pulse_core::model::{LanguageSetting, Settings};

use super::add_account::AddAccountContainer;
use super::address_book::use_address_book;
use super::app_lock::{
    LockedContainer, UnprotectedDialog, use_app_lock, use_focus_unless_locked, use_was_open,
};
use super::blocked::BlockingDialog;
use super::chat_actions::DeleteQuestionDialog;
use super::chats::ChatsContainer;
use super::conversation::ConversationContainer;
use super::edit_account::EditAccountContainer;
use super::env::{AppEnv, Launch};
use super::events::use_core_events;
use super::file_list::FilesContainer;
use super::forward::ForwardContainer;
use super::join::JoinContainer;
use super::key_check::KeyCheckContainer;
use super::lock::UnlockingDialog;
use super::mail_links::{use_mail_links, use_waiting_link};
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
    let env = use_context_provider(|| *env);
    let state = use_context::<AppState>();
    use_app_lock(&env, state);
    use_core_events(&env, state);
    use_notice_clicks(&env, state);
    use_mail_links(&env, state);
    use_unread(&env, state);
    use_address_book(&env, state);
    use_focus_unless_locked(state);
    let pulse = env.pulse.clone();
    let settings = use_resource(move || {
        let _ = (state.settings)();
        let pulse = pulse.clone();
        async move { pulse.settings().await }
    });
    let language = use_language(&env, settings);
    use_skin_tone(settings);
    let colours = settings
        .read()
        .as_ref()
        .and_then(|loaded| loaded.as_ref().ok())
        .copied()
        .unwrap_or_default();
    // While the wipe's dialog is open nothing else can be reached, by
    // pointer or keyboard, so no facade command starts during a wipe.
    let locked = (state.app_lock)().locked;
    let inert = locked || (state.wipe)().is_open();
    let was_open = use_was_open(state);
    rsx! {
        AppRoot { settings: colours, language: language(),
            div { class: "app-content", hidden: locked, "inert": if inert { "true" },
                if was_open {
                    Main {}
                    RowMenuContainer {}
                    DeleteQuestionDialog {}
                    UnlockingDialog {}
                    KeyCheckContainer {}
                    RemindContainer {}
                    SendLaterContainer {}
                    UnsubscribeContainer {}
                    BlockingDialog {}
                    JoinContainer {}
                    UnprotectedDialog {}
                }
            }
            LockedContainer {}
            WipeDialog {}
        }
    }
}

/// The app's language, provided to every component: the system's until
/// the stored setting is read, then the setting's (after every change in
/// Settings too, which bumps the settings generation).
fn use_language(env: &AppEnv, settings: Resource<CoreResult<Settings>>) -> Signal<Language> {
    let locale = env.system_locale.clone();
    let mut language = use_context_provider(|| {
        Signal::new(Language::resolve(
            LanguageSetting::System,
            locale.as_deref(),
        ))
    });
    let locale = env.system_locale.clone();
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
    });
    language
}

/// The skin tone of the emoji to choose from, provided like the language.
fn use_skin_tone(settings: Resource<CoreResult<Settings>>) {
    let mut tone = use_context_provider(|| Signal::new(Settings::default().skin_tone));
    use_effect(move || {
        if let Some(Ok(settings)) = &*settings.read()
            && *tone.peek() != settings.skin_tone
        {
            tone.set(settings.skin_tone);
        }
    });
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
    use_waiting_link(state, accounts);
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
                        Pane::Conversation(id) => rsx! { ConversationContainer { key: "{id}-{state.regrouped}", id, accounts } },
                        Pane::Settings => rsx! { SettingsContainer { accounts } },
                        Pane::AddAccount => rsx! { AddAccountContainer {} },
                        Pane::EditAccount(id) => match accounts.iter().find(|view| view.account.id == id) {
                            Some(view) => rsx! { EditAccountContainer { key: "{id}", view: view.clone() } },
                            // It was removed meanwhile.
                            None => rsx! { SettingsContainer { accounts } },
                        },
                        Pane::NewChat(start) => rsx! { NewChatContainer { key: "{start.link}-{start.address}", start, accounts } },
                        Pane::People => rsx! { PeopleContainer { accounts } },
                        Pane::Files => rsx! { FilesContainer {} },
                        Pane::Forward(forward) => rsx! { ForwardContainer { key: "{forward.opening}", forward: *forward, accounts } },
                    },
                }
            }
        }
    }
}
