//! How many unread messages the chats have: the dot on the *Chats* tab and
//! the number on the app's icon.

use dioxus::prelude::*;

use super::env::AppEnv;
use super::state::AppState;

/// Counts again whenever the chats change. A failed count keeps the last
/// number.
pub fn use_unread(env: &AppEnv, state: AppState) {
    let env = env.clone();
    use_resource(move || {
        let _ = (state.chats)();
        let (pulse, show) = (env.pulse.clone(), env.platform.show_unread.clone());
        let mut unread = state.unread;
        async move {
            let Ok(count) = pulse.unread_in_chats().await else {
                return;
            };
            if *unread.peek() != count {
                unread.set(count);
                show(count);
            }
        }
    });
}
