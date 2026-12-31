//! Settings over the facade: the accounts and every stored choice.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{BookAccess, ImageSender, Settings};
use pulse_core::views::AccountView;

use super::address_book;
use super::app_lock;
use super::blocked::{unblock_in_settings, use_blocked};
use super::data;
use super::default_mail::{self, use_is_default_mail};
use super::encryption::{self, MakingKeyDialog};
use super::env::AppEnv;
use super::removal;
use super::state::{AppState, Pane};
use super::templates::{self, TemplateDialogContainer, use_templates};
use super::wipe;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::SettingsPane;
use crate::view::accounts::account_row;
use crate::view::encryption::{KeyRequest, encryption_row};
use crate::view::export::ExportForm;
use crate::view::image_senders::image_sender_rows;
use crate::view::removal::removal_warning;
use crate::view::settings::SettingChange;
use crate::view::templates::template_rows;

/// The settings pane.
#[component]
pub fn SettingsContainer(accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    use_hook(|| app_lock::forget_failure(state));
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
    let pulse = env.pulse.clone();
    let image_senders = use_resource(move || {
        let _ = (state.settings)();
        let pulse = pulse.clone();
        // Best effort: without the list, the group is not there.
        async move { pulse.image_senders().await.unwrap_or_default() }
    });
    let sender_rows = image_senders
        .read()
        .as_ref()
        .map(|senders| image_sender_rows(senders, &accounts))
        .unwrap_or_default();
    let templates = use_templates(env.pulse.clone(), state);
    let blocked = use_blocked(env.pulse.clone(), state);
    let unblock_pulse = env.pulse.clone();
    let (remove_pulse, change_env) = (env.pulse.clone(), env.clone());
    let (forget_pulse, lock_pulse) = (env.pulse.clone(), env.pulse.clone());
    let key_env = env.clone();
    let export = use_signal(ExportForm::default);
    let removable = accounts.clone();
    let asking = use_signal(|| false);
    let mut picking_accent = state.picking_accent;
    // A clicked notification leaves Settings under the dialog.
    use_drop(move || picking_accent.set(false));
    let is_default_mail = use_is_default_mail(&env, state);
    let default_mail = env.platform.default_mail.clone();
    rsx! {
        SettingsPane {
            accounts: accounts.iter().map(|account| account_row(account, s)).collect::<Vec<_>>(),
            removals: (state.removals)(),
            encryption: accounts.iter().map(encryption_row).collect::<Vec<_>>(),
            settings: current,
            picking_accent: (state.picking_accent)(),
            onpicking_accent: move |open| picking_accent.set(open),
            contacts_refused: (state.book_access)() == Some(BookAccess::Refused),
            lock: (state.app_lock)().auto,
            owner_question: (state.owner_question)(),
            onlock: move |auto| app_lock::choose(lock_pulse.clone(), state, auto, s),
            is_default_mail,
            ondefaultmail: move |()| {
                if let Some(default_mail) = default_mail.clone() {
                    default_mail::make(default_mail, state, asking, s);
                }
            },
            templates: template_rows(templates.read().iter().flatten().flatten()),
            onedit_template: move |id| {
                let all = templates.peek();
                let mut all = all.iter().flatten().flatten();
                templates::edit(state, all.find(|template| Some(template.id) == id));
            },
            blocked: blocked.read().clone().unwrap_or_default(),
            onunblock: move |sender| unblock_in_settings(unblock_pulse.clone(), state, sender, s),
            image_senders: sender_rows,
            notice: (state.notice)(),
            onadd: move |()| {
                let mut pane = state.pane;
                pane.set(Pane::AddAccount);
            },
            onedit: move |id| {
                let mut pane = state.pane;
                pane.set(Pane::EditAccount(id));
            },
            onremove: move |id| {
                if let Some(view) = removable.iter().find(|view| view.account.id == id) {
                    let address = view.account.address.as_str().to_owned();
                    let lost = (address, view.encryption_key.is_some());
                    removal::ask(remove_pulse.clone(), state, id, lost, s);
                }
            },
            onkey: move |request: KeyRequest| {
                let id = request.account();
                let view = accounts.iter().find(|view| view.account.id == id);
                let Some(address) = view.map(|view| view.account.address.as_str()) else {
                    return;
                };
                match request {
                    KeyRequest::TurnOn(_) => encryption::ask(state, id, address.to_owned(), false),
                    KeyRequest::Replace(_) => encryption::ask(state, id, address.to_owned(), true),
                    KeyRequest::SavePublic(_) => {
                        encryption::save_public_key(&key_env, state, (id, address), s);
                    }
                }
            },
            onchange: move |change: SettingChange| match change {
                SettingChange::ShowContacts(on) => address_book::switch(change_env.clone(), state, on),
                change => save(change_env.pulse.clone(), state, change),
            },
            onforget: move |sender| forget_sender(forget_pulse.clone(), state, sender, s),
            export: export(),
            onexport: move |input| data::on_export(&env, export, input, s),
            onwipe: move |()| wipe::ask(state),
        }
        RemovalDialog {}
        MakingKeyDialog {}
        TemplateDialogContainer {}
    }
}

/// *Remove* on a sender whose remote images load: Pulse asks again. The
/// pane then reads its list again.
pub fn forget_sender(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    sender: ImageSender,
    s: &'static Strings,
) {
    let (mut notice, mut generation) = (state.notice, state.settings);
    notice.set(None);
    // Not tied to the pane: leaving it must not drop the choice.
    spawn_forever(async move {
        match pulse.forget_image_sender(sender).await {
            Ok(()) => generation += 1,
            Err(_) => notice.set(Some(s.image_choice_not_saved.to_owned())),
        }
    });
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
            warning: removal_warning(&asked, s),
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
