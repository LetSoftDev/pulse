//! The choices Settings offers (plan U36, U37) and how a choice changes
//! the stored [`Settings`].

use pulse_core::model::{
    Accent, Category, DarkTheme, LanguageSetting, LightTheme, NotificationContent, OwnMessages,
    Rgb, Settings, SkinTone, Theme,
};

use crate::i18n::Strings;

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

/// Light or dark, in the order the switch shows them.
pub const THEMES: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];

/// The light themes, in the order of their tiles.
pub const LIGHT_THEMES: [LightTheme; 3] = [LightTheme::Classic, LightTheme::Mono, LightTheme::Sky];

/// The dark themes, in the order of their tiles.
pub const DARK_THEMES: [DarkTheme; 3] = [DarkTheme::Graphite, DarkTheme::Midnight, DarkTheme::Ink];

/// The accents that are ready, in the order of their swatches. The user's own
/// comes before them.
pub const ACCENTS: [Accent; 12] = [
    Accent::Blue,
    Accent::Violet,
    Accent::Rose,
    Accent::Coral,
    Accent::Amber,
    Accent::Teal,
    Accent::Plum,
    Accent::Azure,
    Accent::Green,
    Accent::Lime,
    Accent::Brown,
    Accent::Graphite,
];

/// The languages, in the order the switch shows them.
pub const LANGUAGES: [LanguageSetting; 3] = [
    LanguageSetting::System,
    LanguageSetting::English,
    LanguageSetting::Russian,
];

/// What a notification may show, most first (plan U36).
pub const CONTENTS: [NotificationContent; 3] = [
    NotificationContent::SenderAndText,
    NotificationContent::SenderOnly,
    NotificationContent::Nothing,
];

/// The attachment cache limits on offer (plan U37), smallest first; the
/// default (2 GiB) is one of them.
pub const CACHE_CHOICES: [u64; 5] = [500 * MIB, GIB, 2 * GIB, 5 * GIB, 10 * GIB];

/// One change the user made in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingChange {
    /// What notifications show.
    Content(NotificationContent),
    /// Whether new mail in a category notifies.
    Notify(Category, bool),
    /// The attachment cache limit, in bytes.
    CacheBytes(u64),
    /// Whether a sent message can be taken back for a moment.
    UndoSend(bool),
    /// Light or dark.
    Theme(Theme),
    /// The theme while the app is light.
    LightTheme(LightTheme),
    /// The theme while the app is dark.
    DarkTheme(DarkTheme),
    /// The accent colour.
    Accent(Accent),
    /// The user's own colours: of the accent and of their messages.
    OwnAccent(Rgb, OwnMessages),
    /// The language.
    Language(LanguageSetting),
    /// Whether Pulse starts when the user logs in.
    OpenAtLogin(bool),
    /// Whether people have their names and photos from the address book.
    ShowContacts(bool),
    /// The skin tone of the emoji to choose from.
    SkinTone(SkinTone),
}

impl SettingChange {
    /// Applies the change to `settings`.
    pub fn apply(self, settings: &mut Settings) {
        let notifications = &mut settings.notifications;
        match self {
            Self::Content(content) => notifications.content = content,
            Self::Notify(Category::Chat, on) => notifications.chats = on,
            Self::Notify(Category::OtherMail, on) => notifications.other_mail = on,
            Self::Notify(Category::Newsletter, on) => notifications.newsletters = on,
            Self::CacheBytes(bytes) => settings.attachment_cache_bytes = bytes,
            Self::UndoSend(on) => settings.undo_send = on,
            Self::Theme(theme) => settings.theme = theme,
            Self::LightTheme(theme) => settings.light_theme = theme,
            Self::DarkTheme(theme) => settings.dark_theme = theme,
            Self::Accent(accent) => settings.accent = accent,
            Self::OwnAccent(colour, messages) => {
                settings.accent = Accent::Own;
                settings.own_accent = colour;
                settings.own_messages = messages;
            }
            Self::Language(language) => settings.language = language,
            Self::OpenAtLogin(on) => settings.open_at_login = on,
            Self::ShowContacts(on) => settings.show_contacts = on,
            Self::SkinTone(tone) => settings.skin_tone = tone,
        }
    }
}

/// The index in [`CACHE_CHOICES`] to show for a stored limit: the
/// nearest choice at or below it, so a value set some other way still
/// shows (the smallest choice for anything below it).
#[must_use]
pub fn cache_choice(bytes: u64) -> usize {
    CACHE_CHOICES
        .iter()
        .rposition(|choice| *choice <= bytes)
        .unwrap_or(0)
}

/// A cache limit as the list names it: `500 MB`, `2 GB`.
#[must_use]
pub fn cache_label(bytes: u64, s: &Strings) -> String {
    if bytes >= GIB && bytes.is_multiple_of(GIB) {
        format!("{} {}", bytes / GIB, s.unit_gb)
    } else {
        format!("{} {}", bytes / MIB, s.unit_mb)
    }
}

/// The name of a light theme.
#[must_use]
pub const fn light_theme_name(theme: LightTheme, s: &Strings) -> &'static str {
    match theme {
        LightTheme::Classic => s.theme_classic,
        LightTheme::Mono => s.theme_mono,
        LightTheme::Sky => s.theme_sky,
    }
}

/// The name of a dark theme.
#[must_use]
pub const fn dark_theme_name(theme: DarkTheme, s: &Strings) -> &'static str {
    match theme {
        DarkTheme::Graphite => s.theme_graphite,
        DarkTheme::Midnight => s.theme_midnight,
        DarkTheme::Ink => s.theme_ink,
    }
}

/// The name of an accent.
#[must_use]
pub const fn accent_name(accent: Accent, s: &Strings) -> &'static str {
    match accent {
        Accent::Blue => s.accent_blue,
        Accent::Violet => s.accent_violet,
        Accent::Rose => s.accent_rose,
        Accent::Coral => s.accent_coral,
        Accent::Amber => s.accent_amber,
        Accent::Teal => s.accent_teal,
        Accent::Plum => s.accent_plum,
        Accent::Azure => s.accent_azure,
        Accent::Green => s.accent_green,
        Accent::Lime => s.accent_lime,
        Accent::Brown => s.accent_brown,
        Accent::Graphite => s.accent_graphite,
        Accent::Own => s.accent_own,
    }
}

/// The index of `item` in `choices`, the first when it is not there.
#[must_use]
pub fn index_of<T: PartialEq>(choices: &[T], item: &T) -> usize {
    choices.iter().position(|c| c == item).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, RU};

    #[test]
    fn cache_choices_round_to_the_nearest_lower_choice() {
        assert_eq!(cache_choice(Settings::DEFAULT_ATTACHMENT_CACHE_BYTES), 2);
        assert_eq!(
            cache_choice(3 * GIB),
            2,
            "a custom value shows the choice below"
        );
        assert_eq!(cache_choice(GIB), 1);
        assert_eq!(cache_choice(20 * GIB), 4);
        assert_eq!(cache_choice(Settings::MIN_ATTACHMENT_CACHE_BYTES), 0);
        for (index, choice) in CACHE_CHOICES.iter().enumerate() {
            assert_eq!(cache_choice(*choice), index);
            assert!(*choice >= Settings::MIN_ATTACHMENT_CACHE_BYTES);
        }
    }

    #[test]
    fn cache_labels_name_whole_units() {
        let labels: Vec<_> = CACHE_CHOICES.iter().map(|b| cache_label(*b, &EN)).collect();
        assert_eq!(labels, ["500 MB", "1 GB", "2 GB", "5 GB", "10 GB"]);
        assert_eq!(cache_label(GIB, &RU), "1 ГБ");
    }

    #[test]
    fn a_change_sets_one_setting() {
        let mut settings = Settings::default();
        SettingChange::Notify(Category::Newsletter, false).apply(&mut settings);
        SettingChange::Content(NotificationContent::Nothing).apply(&mut settings);
        SettingChange::CacheBytes(GIB).apply(&mut settings);
        SettingChange::UndoSend(false).apply(&mut settings);
        SettingChange::SkinTone(SkinTone::Dark).apply(&mut settings);
        SettingChange::LightTheme(LightTheme::Sky).apply(&mut settings);
        SettingChange::DarkTheme(DarkTheme::Ink).apply(&mut settings);
        SettingChange::Accent(Accent::Coral).apply(&mut settings);
        let notifications = settings.notifications;
        assert!(notifications.chats && notifications.other_mail && !notifications.newsletters);
        assert_eq!(notifications.content, NotificationContent::Nothing);
        assert_eq!(settings.attachment_cache_bytes, GIB);
        assert!(!settings.undo_send);
        assert_eq!(settings.skin_tone, SkinTone::Dark);
        assert_eq!(settings.light_theme, LightTheme::Sky);
        assert_eq!(settings.dark_theme, DarkTheme::Ink);
        assert_eq!(settings.accent, Accent::Coral);
        assert_eq!(settings.theme, Theme::System, "the rest is kept");
    }

    #[test]
    fn the_own_colour_is_kept_for_later() {
        let mut settings = Settings::default();
        let colour = Rgb::new(1, 2, 3);
        let messages = OwnMessages::Plain(Rgb::new(4, 5, 6));
        SettingChange::OwnAccent(colour, messages).apply(&mut settings);
        assert_eq!(
            (settings.accent, settings.own_accent),
            (Accent::Own, colour)
        );
        assert_eq!(settings.own_messages, messages);
        SettingChange::Accent(Accent::Teal).apply(&mut settings);
        assert_eq!(
            (settings.accent, settings.own_accent),
            (Accent::Teal, colour)
        );
        assert_eq!(settings.own_messages, messages);
    }
}
