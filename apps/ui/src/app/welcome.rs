//! The welcome screen over the facade: *Connect email*, *How your data
//! is stored* and *Import from a backup*.

use dioxus::prelude::*;

use super::data::{ImportState, on_import};
use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::screens::{ImportPanel, WelcomeScreen};

/// The welcome screen, shown while Pulse has no account.
#[component]
pub fn WelcomeContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut about_open = use_signal(|| false);
    let import = ImportState::use_new();
    let mut pane = state.pane;
    rsx! {
        WelcomeScreen {
            about_open: about_open(),
            notice: (state.notice)(),
            onconnect: move |()| pane.set(Pane::AddAccount),
            onabout: move |()| about_open.toggle(),
            import: rsx! {
                ImportPanel {
                    import: (import.form)(),
                    onimport: move |input| on_import(&env.pulse, state, import, input, s),
                }
            },
        }
    }
}
