//! Changing a connected account (its form: `EditAccountPane`).

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Account, AuthMethod};
use pulse_core::views::AccountView;
use pulse_core::{AccountId, CoreError};
use tokio::sync::oneshot;

use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::i18n::{ErrorText, Strings, error_text};
use crate::screens::{AddressChange, EditAccountPane};
use crate::view::account_form::{AccountForm, Field, FieldError, FieldErrors, Input};

/// The form of `view`'s account over the facade. Leaving it gives up a
/// change that is still being checked.
#[component]
pub fn EditAccountContainer(view: AccountView) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    // Once: news about the account must not undo what the user typed.
    let mut editing = use_hook(|| Editing::new(&view.account));
    let leaving = env.pulse.clone();
    use_drop(move || leaving.cancel_add_account());
    rsx! {
        EditAccountPane {
            form: (editing.form)(),
            in_browser: editing.in_browser,
            errors: (editing.errors)(),
            show_servers: (editing.show_servers)(),
            busy: (editing.busy)(),
            error: (editing.error)(),
            oninput: move |(input, value): (Input, String)| editing.typed(input, value),
            onaddress: move |change| editing.address(change),
            ontoggle_servers: move |()| editing.show_servers.toggle(),
            onsave: move |()| editing.save(&env.pulse, state, s),
            oncancel: move |()| {
                let mut pane = state.pane;
                pane.set(Pane::Settings);
            },
        }
    }
}

/// The form's state.
#[derive(Clone, Copy)]
struct Editing {
    account: AccountId,
    /// It signs in in the browser: no password, no servers to change.
    in_browser: bool,
    form: Signal<AccountForm>,
    errors: Signal<FieldErrors>,
    show_servers: Signal<bool>,
    busy: Signal<bool>,
    error: Signal<Option<ErrorText>>,
}

impl Editing {
    /// The stored settings of `account`. Call it in a hook.
    fn new(account: &Account) -> Self {
        Self {
            account: account.id,
            in_browser: matches!(account.auth, AuthMethod::OAuth2(_)),
            form: Signal::new(AccountForm::for_account(account)),
            errors: Signal::new(FieldErrors::new()),
            show_servers: Signal::new(false),
            busy: Signal::new(false),
            error: Signal::new(None),
        }
    }

    /// The user typed: the field's error is answered.
    fn typed(&mut self, input: Input, value: String) {
        self.form.write().set(input, value);
        if let Some(field) = input.field() {
            self.errors.write().remove(&field);
        }
    }

    /// The list of other addresses changes.
    fn address(&mut self, change: AddressChange) {
        let mut form = self.form.write();
        let changed = match change {
            AddressChange::Add => form.others.add(),
            AddressChange::Remove(index) => {
                form.others.remove(index);
                return;
            }
        };
        let mut errors = self.errors.write();
        match changed {
            Ok(()) => errors.remove(&Field::OtherAddress),
            Err(error) => errors.insert(Field::OtherAddress, error),
        };
    }

    /// *Save*: on success the settings show again, on failure the error.
    fn save(mut self, pulse: &Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
        self.error.set(None);
        let validated = self.form.peek().change(self.account);
        let change = match validated {
            Ok(change) => change,
            Err(found) => {
                if found.keys().any(|field| field.is_server()) {
                    self.show_servers.set(true);
                }
                self.errors.set(found);
                return;
            }
        };
        self.errors.set(FieldErrors::new());
        self.busy.set(true);
        let pulse = Arc::clone(pulse);
        let (tell, told) = oneshot::channel();
        // Not tied to the pane: cut short, it could leave the account
        // stopped. Leaving the pane cancels the check instead.
        spawn_forever(async move {
            // Left before it began: that cancel reached nobody.
            if self.busy.try_peek().is_ok() {
                let _ = tell.send(pulse.update_account(change).await);
            }
        });
        spawn(async move {
            match told.await {
                Ok(Ok(())) => {
                    let mut pane = state.pane;
                    pane.set(Pane::Settings);
                }
                Ok(Err(failure)) => self.fail(&failure, s),
                Err(_) => {}
            }
        });
    }

    /// Shows why nothing was saved, where the user can answer it: a refused
    /// sign-in at the password, an unreachable server with the servers.
    fn fail(&mut self, failure: &CoreError, s: &'static Strings) {
        self.busy.set(false);
        let outgoing = failure.is_from_outgoing_server();
        if matches!(failure, CoreError::Auth(_)) && !outgoing {
            self.errors
                .set(FieldErrors::from([(Field::Password, FieldError::Refused)]));
            return;
        }
        if outgoing || matches!(failure, CoreError::Network(_) | CoreError::Protocol(_)) {
            self.show_servers.set(true);
        }
        self.error.set(Some(error_text(s, failure)));
    }
}

#[cfg(test)]
#[path = "edit_account_tests.rs"]
mod tests;
