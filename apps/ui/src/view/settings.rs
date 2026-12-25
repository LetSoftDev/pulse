//! The choices Settings offers (plan U36, U37) and how a choice changes
//! the stored [`Settings`].

use pulse_core::model::{Category, LanguageSetting, NotificationContent, Settings, Theme};

use crate::i18n::Strings;

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

/// The themes, in the order the switch shows them.
pub const THEMES: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];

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
    /// The theme.
    Theme(Theme),
    /// The language.
    Language(LanguageSetting),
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
            Self::Language(language) => settings.language = language,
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
        let notifications = settings.notifications;
        assert!(notifications.chats && notifications.other_mail && !notifications.newsletters);
        assert_eq!(notifications.content, NotificationContent::Nothing);
        assert_eq!(settings.attachment_cache_bytes, GIB);
        assert!(!settings.undo_send);
        assert_eq!(settings.theme, Theme::System, "the rest is kept");
    }
}
