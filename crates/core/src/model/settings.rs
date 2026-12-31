//! The user's settings (spec §2.3 `settings` / `update_settings`).

use crate::model::{Category, OwnMessages, Rgb};
use crate::{CoreError, CoreResult};

string_enum! {
    /// Whether the app is light or dark. `System` follows the macOS
    /// appearance, also when it changes while Pulse runs.
    pub enum Theme {
        /// Light or dark, as the system is.
        System => "system",
        /// Always light.
        Light => "light",
        /// Always dark.
        Dark => "dark",
    }
}

string_enum! {
    /// The colours of a conversation while the app is light.
    pub enum LightTheme {
        /// White messages on light grey.
        Classic => "classic",
        /// Black and white, whatever the accent.
        Mono => "mono",
        /// White messages on light blue.
        Sky => "sky",
    }
}

string_enum! {
    /// The colours of a conversation while the app is dark.
    pub enum DarkTheme {
        /// Grey messages on black.
        Graphite => "graphite",
        /// Dark blue.
        Midnight => "midnight",
        /// White on black, whatever the accent.
        Ink => "ink",
    }
}

string_enum! {
    /// The colour of the user's own messages, buttons and highlights.
    pub enum Accent {
        /// Blue.
        Blue => "blue",
        /// Violet.
        Violet => "violet",
        /// Rose.
        Rose => "rose",
        /// Coral.
        Coral => "coral",
        /// Amber.
        Amber => "amber",
        /// Teal.
        Teal => "teal",
        /// Plum.
        Plum => "plum",
        /// Azure.
        Azure => "azure",
        /// Green.
        Green => "green",
        /// Lime.
        Lime => "lime",
        /// Brown.
        Brown => "brown",
        /// Graphite.
        Graphite => "graphite",
        /// The user's own colour, [`Settings::own_accent`].
        Own => "own",
    }
}

string_enum! {
    /// The language of the app. `System` takes the system language when
    /// Pulse has it (English and Russian), English otherwise.
    pub enum LanguageSetting {
        /// The system language.
        System => "system",
        /// English.
        English => "en",
        /// Russian.
        Russian => "ru",
    }
}

string_enum! {
    /// How much a desktop notification may show. macOS keeps notification
    /// text in its own database, outside Pulse's encryption (threat
    /// model), so the user can narrow it.
    pub enum NotificationContent {
        /// The sender's name and the start of the text (the default).
        SenderAndText => "sender_and_text",
        /// The sender's name only.
        SenderOnly => "sender_only",
        /// Neither: "New message".
        Nothing => "nothing",
    }
}

string_enum! {
    /// The skin tone of the hands and people among the emoji to choose from.
    pub enum SkinTone {
        /// Yellow, as emoji are.
        Unset => "none",
        /// The lightest.
        Light => "light",
        /// Between light and medium.
        MediumLight => "medium_light",
        /// In the middle.
        Medium => "medium",
        /// Between medium and dark.
        MediumDark => "medium_dark",
        /// The darkest.
        Dark => "dark",
    }
}

/// Desktop notification settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotificationSettings {
    /// What a notification may show.
    pub content: NotificationContent,
    /// Notify for new mail in Chats.
    pub chats: bool,
    /// Notify for new mail in Other mail.
    pub other_mail: bool,
    /// Notify for new mail in Newsletters.
    pub newsletters: bool,
}

impl NotificationSettings {
    /// Whether new mail in `category` notifies.
    #[must_use]
    pub const fn notifies(&self, category: Category) -> bool {
        match category {
            Category::Chat => self.chats,
            Category::OtherMail => self.other_mail,
            Category::Newsletter => self.newsletters,
        }
    }
}

impl Default for NotificationSettings {
    /// Every category notifies, with the sender and the start of the text
    /// (the user's choice for M2.4).
    fn default() -> Self {
        Self {
            content: NotificationContent::SenderAndText,
            chats: true,
            other_mail: true,
            newsletters: true,
        }
    }
}

/// Every setting. [`Default`] is what a new install uses.
///
/// Holds no mail data, so the derived `Debug` is safe to log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Desktop notifications.
    pub notifications: NotificationSettings,
    /// The most bytes downloaded attachments may take on disk; the least
    /// recently used are evicted beyond it (spec §6). Outbox and draft
    /// files never count and are never evicted.
    pub attachment_cache_bytes: u64,
    /// Whether a sent message waits a moment before it goes out, so it can
    /// be taken back
    /// ([`SendService::UNDO_WINDOW`](crate::services::SendService::UNDO_WINDOW)).
    pub undo_send: bool,
    /// Whether the app is light or dark.
    pub theme: Theme,
    /// The conversation's colours while the app is light.
    pub light_theme: LightTheme,
    /// The conversation's colours while the app is dark.
    pub dark_theme: DarkTheme,
    /// The accent colour.
    pub accent: Accent,
    /// The colour of [`Accent::Own`]. Kept while another accent is chosen,
    /// so the user can come back to it.
    pub own_accent: Rgb,
    /// The user's own messages with [`Accent::Own`]. Kept like its colour.
    pub own_messages: OwnMessages,
    /// The language of the app.
    pub language: LanguageSetting,
    /// Whether Pulse starts, without its window, when the user logs in.
    pub open_at_login: bool,
    /// Whether people have the names and photos of the user's address book
    /// (ADR 0037). The system asks the user too.
    pub show_contacts: bool,
    /// The skin tone of the emoji to choose from.
    pub skin_tone: SkinTone,
}

impl Settings {
    /// The default attachment cache: 2 GiB.
    pub const DEFAULT_ATTACHMENT_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

    /// The own colour before the user picks one: the blue of Pulse.
    pub const DEFAULT_OWN_ACCENT: Rgb = Rgb::new(0x1F, 0x45, 0xF5);

    /// The smallest attachment cache allowed: 100 MiB. Smaller would
    /// evict an attachment the user just opened.
    pub const MIN_ATTACHMENT_CACHE_BYTES: u64 = 100 * 1024 * 1024;

    /// `Validation` if a value is out of range.
    pub fn validate(&self) -> CoreResult<()> {
        if self.attachment_cache_bytes < Self::MIN_ATTACHMENT_CACHE_BYTES {
            return Err(CoreError::Validation(
                "the attachment cache must be at least 100 MB".into(),
            ));
        }
        Ok(())
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            notifications: NotificationSettings::default(),
            attachment_cache_bytes: Self::DEFAULT_ATTACHMENT_CACHE_BYTES,
            undo_send: true,
            theme: Theme::System,
            light_theme: LightTheme::Classic,
            dark_theme: DarkTheme::Graphite,
            accent: Accent::Blue,
            own_accent: Self::DEFAULT_OWN_ACCENT,
            own_messages: OwnMessages::Accent,
            language: LanguageSetting::System,
            open_at_login: true,
            show_contacts: false,
            skin_tone: SkinTone::Unset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_and_language_default_to_the_system() {
        let settings = Settings::default();
        assert_eq!(settings.theme, Theme::System);
        assert_eq!(settings.language, LanguageSetting::System);
    }

    #[test]
    fn a_new_install_has_the_colours_pulse_always_had() {
        let settings = Settings::default();
        assert_eq!(settings.light_theme, LightTheme::Classic);
        assert_eq!(settings.dark_theme, DarkTheme::Graphite);
        assert_eq!(settings.accent, Accent::Blue);
    }

    #[test]
    fn string_forms_roundtrip() {
        for theme in [Theme::System, Theme::Light, Theme::Dark] {
            assert_eq!(Theme::parse(theme.as_str()), Some(theme));
        }
        for language in [
            LanguageSetting::System,
            LanguageSetting::English,
            LanguageSetting::Russian,
        ] {
            assert_eq!(LanguageSetting::parse(language.as_str()), Some(language));
        }
        for theme in [LightTheme::Classic, LightTheme::Mono, LightTheme::Sky] {
            assert_eq!(LightTheme::parse(theme.as_str()), Some(theme));
        }
        for theme in [DarkTheme::Graphite, DarkTheme::Midnight, DarkTheme::Ink] {
            assert_eq!(DarkTheme::parse(theme.as_str()), Some(theme));
        }
        for accent in [Accent::Plum, Accent::Own] {
            assert_eq!(Accent::parse(accent.as_str()), Some(accent));
        }
        assert_eq!(Theme::parse("sepia"), None);
    }

    #[test]
    fn a_new_install_notifies_every_category_with_sender_and_text() {
        let settings = Settings::default();
        assert_eq!(
            settings.notifications.content,
            NotificationContent::SenderAndText
        );
        for category in [Category::Chat, Category::OtherMail, Category::Newsletter] {
            assert!(settings.notifications.notifies(category), "{category:?}");
        }
        assert_eq!(settings.attachment_cache_bytes, 2 * 1024 * 1024 * 1024);
    }

    #[test]
    fn each_category_has_its_own_switch() {
        let notifications = NotificationSettings {
            newsletters: false,
            ..NotificationSettings::default()
        };
        assert!(notifications.notifies(Category::Chat));
        assert!(notifications.notifies(Category::OtherMail));
        assert!(!notifications.notifies(Category::Newsletter));
    }

    #[test]
    fn a_cache_below_100_mb_is_refused() {
        let mut settings = Settings {
            attachment_cache_bytes: Settings::MIN_ATTACHMENT_CACHE_BYTES - 1,
            ..Settings::default()
        };
        assert!(matches!(settings.validate(), Err(CoreError::Validation(_))));
        settings.attachment_cache_bytes = Settings::MIN_ATTACHMENT_CACHE_BYTES;
        settings.validate().unwrap();
    }
}
