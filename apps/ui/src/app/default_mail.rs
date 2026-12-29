//! Being the Mac's default mail app: what *Settings* shows, and asking macOS
//! for it (ADR 0033).

use dioxus::prelude::*;

use super::env::{AppEnv, DefaultMail};
use super::state::AppState;
use crate::context::WindowFocus;
use crate::i18n::Strings;

/// Whether Pulse is the default mail app; `None` while that is not known, or
/// if this Pulse cannot be. Read again whenever the window gets the focus:
/// the user may have changed it elsewhere.
pub(super) fn use_is_default_mail(env: &AppEnv, state: AppState) -> Option<bool> {
    let default_mail = env.platform.default_mail.clone();
    let WindowFocus(focused) = use_context::<WindowFocus>();
    let known = use_resource(move || {
        let _ = (focused(), (state.settings)());
        let default_mail = default_mail.clone();
        async move { Some((default_mail?.is_pulse)().await) }
    });
    known().flatten()
}

/// *Use Pulse*: macOS may ask the user, who may also refuse.
/// `asking` while it is under way.
pub(super) fn make(
    default_mail: DefaultMail,
    state: AppState,
    mut asking: Signal<bool>,
    s: &'static Strings,
) {
    if asking.replace(true) {
        return;
    }
    let (mut notice, mut generation) = (state.notice, state.settings);
    notice.set(None);
    spawn(async move {
        let asked = (default_mail.make_pulse)().await;
        if asked.is_err() || !(default_mail.is_pulse)().await {
            notice.set(Some(s.default_mail_unchanged.to_owned()));
        }
        asking.set(false);
        generation += 1;
    });
}
