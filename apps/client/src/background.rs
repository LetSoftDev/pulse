//! What macOS shows of Pulse outside its window: how many messages are new,
//! and in which language. Read from the core here, not by the UI: WebKit
//! slows a page nobody sees, and the UI waits for its page (ADR 0030).

use std::sync::Arc;

use pulse_core::CoreResult;
use pulse_core::events::CoreEvent;
use pulse_core::facade::Pulse;
use pulse_ui::i18n::Language;

/// What macOS has to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// The unread messages of the chats.
    pub unread: u32,
    /// The app's language.
    pub language: Language,
    /// Whether Pulse starts when the user logs in.
    pub open_at_login: bool,
}

/// Calls `changed` with the status and the one before it, now and after
/// every change, until the core is gone. While it cannot be read, the last
/// one stands.
pub async fn watch(
    pulse: Arc<dyn Pulse>,
    system_locale: Option<String>,
    changed: impl Fn(Status, Option<Status>),
) {
    // Before the first read, so that no change falls between.
    let mut events = pulse.subscribe();
    let mut last = None;
    loop {
        if let Ok(status) = read(&*pulse, system_locale.as_deref()).await
            && last != Some(status)
        {
            changed(status, last);
            last = Some(status);
        }
        loop {
            match events.recv().await {
                Some(event) if matters(event) => break,
                Some(_) => {}
                None => return,
            }
        }
        // The next read covers what has queued up behind it.
        while events.try_recv().is_some() {}
    }
}

async fn read(pulse: &dyn Pulse, system_locale: Option<&str>) -> CoreResult<Status> {
    let settings = pulse.settings().await?;
    Ok(Status {
        unread: pulse.unread_in_chats().await?,
        language: Language::resolve(settings.language, system_locale),
        open_at_login: settings.open_at_login,
    })
}

/// Whether the status may be another one after `event`.
const fn matters(event: CoreEvent) -> bool {
    match event {
        CoreEvent::ConversationsChanged { .. }
        | CoreEvent::SettingsChanged
        | CoreEvent::Resynced => true,
        // Names are in the notices, which the core words.
        CoreEvent::AddressBookChanged
        // The count stays, as macOS shows it to anybody.
        | CoreEvent::AppLockChanged
        | CoreEvent::MessagesChanged { .. }
        | CoreEvent::OutboxStatusChanged { .. }
        | CoreEvent::OutboxProgress { .. }
        | CoreEvent::SyncProgress { .. }
        | CoreEvent::AccountStateChanged { .. }
        | CoreEvent::AccountDeletion { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use pulse_core::model::{LanguageSetting, Settings};
    use pulse_core::testing::FakeCore;
    use tokio::sync::mpsc;

    use super::*;

    type Seen = mpsc::UnboundedReceiver<(Status, Option<Status>)>;

    fn watched(fake: &FakeCore) -> Seen {
        let (sender, seen) = mpsc::unbounded_channel();
        let changed = move |now, before| {
            let _ = sender.send((now, before));
        };
        tokio::spawn(watch(fake.core.clone(), Some("en-US".into()), changed));
        seen
    }

    async fn next(seen: &mut Seen) -> (Status, Option<Status>) {
        tokio::time::timeout(Duration::from_secs(5), seen.recv())
            .await
            .expect("a change in time")
            .expect("still watching")
    }

    #[tokio::test]
    async fn new_and_read_messages_are_told() {
        let fake = FakeCore::new().await;
        let mut seen = watched(&fake);
        let (first, before) = next(&mut seen).await;
        assert_eq!((first.unread, before), (0, None));
        assert!(first.open_at_login);
        let anna = fake
            .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
            .await;
        let (one, before) = next(&mut seen).await;
        assert_eq!((one.unread, before), (1, Some(first)));
        fake.core.mark_read(anna).await.unwrap();
        assert_eq!(next(&mut seen).await.0.unread, 0);
    }

    #[tokio::test]
    async fn changed_settings_are_told_once() {
        let fake = FakeCore::new().await;
        let mut seen = watched(&fake);
        assert_eq!(next(&mut seen).await.0.language, Language::English);
        let mut settings = Settings {
            language: LanguageSetting::Russian,
            ..Settings::default()
        };
        fake.core.update_settings(settings).await.unwrap();
        assert_eq!(next(&mut seen).await.0.language, Language::Russian);
        // The same again is no change.
        fake.core.update_settings(settings).await.unwrap();
        settings.open_at_login = false;
        fake.core.update_settings(settings).await.unwrap();
        let (now, before) = next(&mut seen).await;
        assert!(!now.open_at_login);
        assert!(before.is_some_and(|before| before.open_at_login));
    }
}
