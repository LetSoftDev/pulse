//! Settings cases of the [`Store`] contract.

use crate::model::{NotificationContent, NotificationSettings, Settings};
use crate::ports::Store;

/// Defaults until saved; every field round-trips; a second save replaces
/// the first.
pub async fn settings_default_then_roundtrip(store: &dyn Store) {
    assert_eq!(store.settings().await.unwrap(), Settings::default());
    let changed = Settings {
        notifications: NotificationSettings {
            content: NotificationContent::SenderOnly,
            chats: false,
            other_mail: true,
            newsletters: false,
        },
        attachment_cache_bytes: 300 * 1024 * 1024,
    };
    store.save_settings(&changed).await.unwrap();
    assert_eq!(store.settings().await.unwrap(), changed);
    let again = Settings {
        notifications: NotificationSettings {
            content: NotificationContent::Nothing,
            chats: true,
            other_mail: false,
            newsletters: true,
        },
        attachment_cache_bytes: u64::MAX,
    };
    store.save_settings(&again).await.unwrap();
    assert_eq!(store.settings().await.unwrap(), again);
}
