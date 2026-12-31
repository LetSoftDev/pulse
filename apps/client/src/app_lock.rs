//! The app lock while the window is closed (ADR 0041): the time without use,
//! *Lock Pulse* in the menu bar, and a page without mail when the window comes
//! back. None of it can be up to the UI, which waits for its page then
//! (ADR 0030).

use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt as _;
use pulse_core::CoreResult;
use pulse_core::events::CoreEvent;
use pulse_core::facade::Pulse;
use pulse_core::model::AutoLock;

/// Takes the mail off the page while `locked`. The UI does the same, but in a
/// closed window only after it is open again, and the mail would be seen until
/// then. An attribute of its own: one that the UI sets, too, it would not
/// take away again if it never heard of a lock that closed and opened.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn page_script(locked: bool) -> String {
    format!(r#"document.documentElement.toggleAttribute("data-locked", {locked})"#)
}

/// Locks Pulse at once if its time has run out, without waiting for anything:
/// the window is about to be seen. The timer of [`watch`] stands still while
/// the Mac sleeps.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn lock_if_due(pulse: &dyn Pulse) {
    if let Some(outcome) = pulse.lock_if_unused().now_or_never() {
        tell(outcome);
    }
}

/// How often Pulse looks whether the time has run out.
const CHECK_EVERY: Duration = Duration::from_secs(5);

/// Locks Pulse once it was not used for as long as the user chose, for as long
/// as Pulse runs.
pub async fn watch(pulse: Arc<dyn Pulse>) {
    loop {
        tokio::time::sleep(CHECK_EVERY).await;
        tell(pulse.lock_if_unused().await);
    }
}

/// Calls `changed` each time the lock closes or opens, for as long as Pulse
/// runs.
pub async fn each_time_it_changes(pulse: Arc<dyn Pulse>, changed: impl Fn()) {
    let mut events = pulse.subscribe();
    while let Some(event) = events.recv().await {
        if matches!(event, CoreEvent::AppLockChanged | CoreEvent::Resynced) {
            changed();
        }
    }
}

/// *Lock Pulse*. `false` if the user wants no lock: then there is none to
/// close.
pub fn lock_now(pulse: Arc<dyn Pulse>) -> bool {
    let wanted = pulse.app_lock().auto != AutoLock::Off;
    if wanted {
        tokio::spawn(async move { tell(pulse.lock_app().await) });
    }
    wanted
}

/// The lock is closed anyway; only the notices may have stayed.
pub fn tell(outcome: CoreResult<()>) {
    if let Err(error) = outcome {
        tracing::warn!(?error, "the notices shown before the lock may be left");
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::testing::FakeCore;

    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[tokio::test(start_paused = true)]
    async fn it_locks_by_itself_when_the_time_has_run_out() {
        let fake = FakeCore::new().await;
        fake.set_auto_lock(AutoLock::Minute).await;
        let watching = tokio::spawn(watch(fake.core.clone()));
        fake.world.clock.advance(MINUTE / 2);
        tokio::time::sleep(CHECK_EVERY * 2).await;
        assert!(!fake.core.app_lock().locked);
        fake.world.clock.advance(MINUTE / 2);
        tokio::time::sleep(CHECK_EVERY * 2).await;
        assert!(fake.core.app_lock().locked);
        watching.abort();
    }

    #[tokio::test]
    async fn the_menu_locks_only_with_a_lock() {
        let fake = FakeCore::new().await;
        assert!(!lock_now(fake.core.clone()));
        fake.set_auto_lock(AutoLock::Hour).await;
        assert!(lock_now(fake.core.clone()));
        while !fake.core.app_lock().locked {
            tokio::task::yield_now().await;
        }
    }
    #[tokio::test]
    async fn the_page_hears_of_every_change_of_the_lock() {
        let fake = FakeCore::new().await;
        fake.set_auto_lock(AutoLock::Hour).await;
        let (heard, mut changes) = tokio::sync::mpsc::unbounded_channel();
        let changed = move || heard.send(()).unwrap();
        tokio::spawn(each_time_it_changes(fake.core.clone(), changed));
        tokio::task::yield_now().await;
        fake.core.lock_app().await.unwrap();
        changes.recv().await.unwrap();
        fake.core.unlock_app("test".into()).await.unwrap();
        changes.recv().await.unwrap();
    }

    #[tokio::test]
    async fn a_window_about_to_show_is_locked_without_waiting() {
        let fake = FakeCore::new().await;
        fake.set_auto_lock(AutoLock::Minute).await;
        lock_if_due(&*fake.core);
        assert!(!fake.core.app_lock().locked);
        fake.world.clock.advance(MINUTE);
        lock_if_due(&*fake.core);
        assert!(fake.core.app_lock().locked);
    }

    #[test]
    fn the_page_has_a_style_for_what_the_script_sets() {
        assert!(page_script(true).ends_with(r#"("data-locked", true)"#));
        assert!(page_script(false).ends_with(r#"("data-locked", false)"#));
        assert!(pulse_ui::style::stylesheet().contains("[data-locked] .app-content"));
    }
}
