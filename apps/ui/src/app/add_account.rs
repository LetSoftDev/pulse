//! Adding an account: the provider, then the browser sign-in or the
//! password form (plan U14).

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::CoreError;
use pulse_core::facade::{NewAccount, Pulse};
use pulse_core::model::{FoundServers, ProviderKind};
use tokio::sync::oneshot;

use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::i18n::{ErrorText, Strings, error_text};
use crate::screens::{AddAccountScreen, AddStep, BrowserSignIn};
use crate::view::account_form::{
    AccountForm, Field, FieldError, FieldErrors, Input, oauth_account,
};

/// The add-account screen over the facade. Leaving it gives up the
/// account being added.
#[component]
pub fn AddAccountContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let pulse = env.pulse.clone();
    let mut adding = use_hook(Adding::new);
    let browser_sign_in = use_hook(|| BrowserSignIn {
        gmail: pulse.signs_in_in_browser(ProviderKind::Gmail),
        outlook: pulse.signs_in_in_browser(ProviderKind::Outlook),
    });
    let leaving = pulse.clone();
    use_drop(move || leaving.cancel_add_account());
    let (with_password, in_browser, looked_up) = (pulse.clone(), pulse.clone(), pulse.clone());
    let (cancelled, instead, back) = (pulse.clone(), pulse.clone(), pulse);
    let mut about_open = use_signal(|| false);
    rsx! {
        AddAccountScreen {
            step: (adding.step)(),
            form: (adding.form)(),
            errors: (adding.errors)(),
            show_servers: (adding.show_servers)(),
            check_servers: (adding.check_servers)(),
            busy: (adding.busy)(),
            error: (adding.error)(),
            browser_sign_in,
            about_open: about_open(),
            onprovider: move |provider| adding.choose(provider, browser_sign_in),
            onabout: move |()| about_open.toggle(),
            oninput: move |(input, value): (Input, String)| adding.typed(input, value),
            ontoggle_servers: move |()| adding.toggle_servers(&looked_up),
            onsubmit: move |()| adding.submit(&with_password, state, s),
            onoauth: move |()| {
                if let Some(account) = adding.oauth_account() {
                    adding.start(&in_browser, account, state, s);
                }
            },
            oncancel_oauth: move |()| adding.give_up(&*cancelled),
            onpassword_instead: move |()| {
                adding.give_up(&*instead);
                adding.show_step(AddStep::Form);
            },
            onback: move |()| {
                adding.give_up(&*back);
                if *adding.step.peek() == AddStep::Provider {
                    let mut pane = state.pane;
                    pane.set(Pane::Empty);
                } else {
                    adding.show_step(AddStep::Provider);
                }
            },
        }
    }
}

/// The add-account screen's state.
#[derive(Clone, Copy)]
struct Adding {
    step: Signal<AddStep>,
    form: Signal<AccountForm>,
    errors: Signal<FieldErrors>,
    show_servers: Signal<bool>,
    /// The servers shown are another company's: the user should look at
    /// them before the password goes there.
    check_servers: Signal<bool>,
    busy: Signal<bool>,
    error: Signal<Option<ErrorText>>,
    /// Counts the attempts, so that the failure of one given up is not
    /// shown over the next.
    attempt: Signal<u32>,
}

impl Adding {
    /// The state at the providers. Call it in a hook.
    fn new() -> Self {
        Self {
            step: Signal::new(AddStep::Provider),
            form: Signal::new(AccountForm::for_provider(ProviderKind::Generic)),
            errors: Signal::new(FieldErrors::new()),
            show_servers: Signal::new(false),
            check_servers: Signal::new(false),
            busy: Signal::new(false),
            error: Signal::new(None),
            attempt: Signal::new(0),
        }
    }

    /// A provider is chosen: the browser sign-in if this build has it,
    /// else the password form.
    fn choose(&mut self, provider: ProviderKind, browser: BrowserSignIn) {
        self.form.set(AccountForm::for_provider(provider));
        self.show_servers.set(false);
        self.show_step(if browser.covers(provider) {
            AddStep::OAuth
        } else {
            AddStep::Form
        });
    }

    /// Shows `step`, with no errors.
    fn show_step(&mut self, step: AddStep) {
        self.errors.set(FieldErrors::new());
        self.error.set(None);
        self.check_servers.set(false);
        self.step.set(step);
    }

    /// The user typed: the field's error is answered.
    fn typed(&mut self, input: Input, value: String) {
        {
            let mut form = self.form.write();
            form.set(input, value);
            // A new address empties the hosts suggested for the old one.
            if *self.show_servers.peek() && matches!(input, Input::Address) {
                form.suggest_servers();
            }
        }
        if !self.form.peek().has_found_servers() {
            self.check_servers.set(false);
        }
        if let Some(field) = input.field() {
            self.errors.write().remove(&field);
        }
    }

    /// *Server settings*: shows or hides the servers. The first look at
    /// them finds the address's own.
    fn toggle_servers(mut self, pulse: &Arc<dyn Pulse>) {
        self.form.write().suggest_servers();
        self.show_servers.toggle();
        if !*self.show_servers.peek() || !self.form.peek().wants_search() {
            return;
        }
        let pulse = Arc::clone(pulse);
        spawn(async move {
            let address = self.form.peek().address.clone();
            let found = pulse.find_servers(&address).await.ok().flatten();
            // *Connect* meanwhile looks for them itself.
            if self.form.peek().address == address && !*self.busy.peek() {
                self.take_servers(found);
            }
        });
    }

    /// *Connect*: finds the servers unless the user typed some, then adds
    /// the account. Servers of another company are shown first.
    fn submit(mut self, pulse: &Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
        self.check_servers.set(false);
        let Some(account) = self.password_account() else {
            return;
        };
        if !self.form.peek().wants_search() {
            self.start(pulse, account, state, s);
            return;
        }
        self.give_up(&**pulse);
        self.busy.set(true);
        self.error.set(None);
        let attempt = *self.attempt.peek();
        let pulse = Arc::clone(pulse);
        spawn(async move {
            let found = pulse.find_servers(&account.address).await.ok().flatten();
            if !self.is_current(attempt) {
                return;
            }
            self.busy.set(false);
            if !self.take_servers(found)
                && let Some(account) = self.password_account()
            {
                self.start(&pulse, account, state, s);
            }
        });
    }

    /// Fills in the servers `found`. `true` if they are to be checked by
    /// the user first; then they show.
    fn take_servers(&mut self, found: Option<FoundServers>) -> bool {
        let confirm = self.form.write().apply_search(found);
        if confirm {
            self.show_servers.set(true);
            self.check_servers.set(true);
        }
        confirm
    }

    /// The password form's account, or `None` with its errors shown.
    fn password_account(&mut self) -> Option<NewAccount> {
        self.form.write().suggest_servers();
        let validated = self.form.peek().validate();
        self.checked(validated)
    }

    /// The browser sign-in's account, or `None` with its errors shown.
    fn oauth_account(&mut self) -> Option<NewAccount> {
        let current = self.form.peek().clone();
        self.checked(oauth_account(current.provider, &current.address))
    }

    fn checked(&mut self, validated: Result<NewAccount, FieldErrors>) -> Option<NewAccount> {
        match validated {
            Ok(account) => {
                self.errors.set(FieldErrors::new());
                Some(account)
            }
            Err(found) => {
                if found.keys().any(|field| field.is_server()) {
                    self.show_servers.set(true);
                }
                self.errors.set(found);
                self.error.set(None);
                None
            }
        }
    }

    /// Stops the attempt under way, if any; its failure is not shown.
    fn give_up(&mut self, pulse: &dyn Pulse) {
        pulse.cancel_add_account();
        self.attempt += 1;
        self.busy.set(false);
    }

    /// Adds `account` in place of the attempt under way, if any. On
    /// success the chats show, on failure the error does.
    fn start(
        mut self,
        pulse: &Arc<dyn Pulse>,
        account: NewAccount,
        state: AppState,
        s: &'static Strings,
    ) {
        self.give_up(&**pulse);
        self.busy.set(true);
        self.error.set(None);
        let attempt = *self.attempt.peek();
        let pulse = Arc::clone(pulse);
        let (tell, told) = oneshot::channel();
        // Not tied to the screen: cut short, it could leave a secret in
        // the keychain. Leaving the screen cancels it instead.
        spawn_forever(async move {
            // Given up before it began: that cancel reached nobody.
            if !self.is_current(attempt) {
                return;
            }
            let result = pulse.add_account(account).await;
            if result.is_ok() {
                show_account(state, self.is_current(attempt));
            }
            // Nobody listens once the screen is gone.
            let _ = tell.send(result);
        });
        spawn(async move {
            if let Ok(Err(failure)) = told.await
                && self.is_current(attempt)
            {
                self.fail(&failure, s);
            }
        });
    }

    /// Whether `attempt` is the one the user still waits for: not given
    /// up, and the screen is there.
    fn is_current(self, attempt: u32) -> bool {
        self.attempt.try_peek().is_ok_and(|now| *now == attempt)
    }

    /// Shows why the account was not added, where the user can answer it:
    /// a refused password at the password, an unreachable server next to
    /// the server settings.
    fn fail(&mut self, failure: &CoreError, s: &'static Strings) {
        self.busy.set(false);
        let with_password = *self.step.peek() == AddStep::Form;
        let outgoing = failure.is_from_outgoing_server();
        if matches!(failure, CoreError::Auth(_)) && !outgoing {
            if with_password {
                self.errors
                    .set(FieldErrors::from([(Field::Password, FieldError::Refused)]));
            } else {
                self.error.set(Some(ErrorText {
                    headline: s.error_browser_sign_in,
                    detail: None,
                }));
            }
            return;
        }
        let servers = matches!(failure, CoreError::Network(_) | CoreError::Protocol(_));
        if with_password && (servers || outgoing) {
            self.show_servers.set(true);
        }
        self.error.set(Some(error_text(s, failure)));
    }
}

/// After an account was added: it shows, and the chats open in place of
/// the screen if the user still `waited` there.
fn show_account(mut state: AppState, waited: bool) {
    if waited {
        state.pane.set(Pane::Empty);
    }
    state.accounts += 1;
    state.chats += 1;
}

#[cfg(test)]
#[path = "add_account_tests.rs"]
mod tests;
