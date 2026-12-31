//! Settings cases of the [`Store`] contract.

use crate::model::{
    Accent, DarkTheme, LanguageSetting, LightTheme, NotificationContent, NotificationSettings,
    OwnMessages, Rgb, Settings, SkinTone, Theme,
};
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
        undo_send: false,
        theme: Theme::Dark,
        light_theme: LightTheme::Mono,
        dark_theme: DarkTheme::Midnight,
        accent: Accent::Own,
        own_accent: Rgb::new(0x24, 0x81, 0xCC),
        own_messages: OwnMessages::Gradient(Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)),
        language: LanguageSetting::Russian,
        open_at_login: false,
        show_contacts: true,
        skin_tone: SkinTone::MediumDark,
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
        undo_send: true,
        theme: Theme::Light,
        light_theme: LightTheme::Sky,
        dark_theme: DarkTheme::Ink,
        accent: Accent::Amber,
        own_accent: Rgb::new(0, 0, 0x0A),
        own_messages: OwnMessages::Plain(Rgb::new(7, 8, 9)),
        language: LanguageSetting::English,
        open_at_login: true,
        show_contacts: false,
        skin_tone: SkinTone::Light,
    };
    store.save_settings(&again).await.unwrap();
    assert_eq!(store.settings().await.unwrap(), again);
}
