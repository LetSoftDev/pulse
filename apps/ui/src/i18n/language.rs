//! The languages the UI is translated into, and which one to show.

use pulse_core::model::LanguageSetting;

use super::{EN, RU, Strings};

/// A language the UI is translated into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// English, also for every untranslated system language.
    English,
    /// Russian.
    Russian,
}

impl Language {
    /// The strings of this language.
    #[must_use]
    pub const fn strings(self) -> &'static Strings {
        match self {
            Self::English => &EN,
            Self::Russian => &RU,
        }
    }

    /// The language to show for `setting`; for `System`, the language of
    /// `system_locale` (a BCP 47 tag such as `ru-RU`, as macOS reports
    /// it), English when it is untranslated or unknown.
    #[must_use]
    pub fn resolve(setting: LanguageSetting, system_locale: Option<&str>) -> Self {
        match setting {
            LanguageSetting::English => Self::English,
            LanguageSetting::Russian => Self::Russian,
            LanguageSetting::System => {
                let primary = system_locale
                    .and_then(|tag| tag.split(['-', '_']).next())
                    .unwrap_or_default();
                if primary.eq_ignore_ascii_case("ru") {
                    Self::Russian
                } else {
                    Self::English
                }
            }
        }
    }

    /// The `lang` attribute of the app's root element.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_language_follows_the_locale() {
        let system = LanguageSetting::System;
        assert_eq!(Language::resolve(system, Some("ru-RU")), Language::Russian);
        assert_eq!(Language::resolve(system, Some("ru")), Language::Russian);
        assert_eq!(Language::resolve(system, Some("RU_by")), Language::Russian);
        assert_eq!(Language::resolve(system, Some("en-PL")), Language::English);
        assert_eq!(Language::resolve(system, Some("de-DE")), Language::English);
        assert_eq!(Language::resolve(system, Some("rus")), Language::English);
        assert_eq!(Language::resolve(system, None), Language::English);
    }

    #[test]
    fn a_chosen_language_wins_over_the_locale() {
        assert_eq!(
            Language::resolve(LanguageSetting::English, Some("ru-RU")),
            Language::English
        );
        assert_eq!(
            Language::resolve(LanguageSetting::Russian, Some("en-US")),
            Language::Russian
        );
    }

    #[test]
    fn every_text_is_present_and_trimmed() {
        for strings in [&EN, &RU] {
            for (key, text) in strings.texts() {
                assert!(!text.is_empty(), "{key}");
                // The "You: " prefix ends in the space before the preview.
                let text = if key == "you_prefix" {
                    text.strip_suffix(' ').unwrap_or("missing space")
                } else {
                    text
                };
                assert_eq!(text, text.trim(), "{key}");
            }
        }
        assert_eq!(EN.texts().len(), RU.texts().len());
    }

    #[test]
    fn russian_is_translated() {
        // Names and protocol terms stay as they are; everything else
        // differs from English.
        let same: Vec<_> = EN
            .texts()
            .into_iter()
            .zip(RU.texts())
            .filter(|((_, en), (_, ru))| en == ru)
            .map(|((key, _), _)| key)
            .collect();
        assert_eq!(
            same,
            [
                "app_name",
                "provider_gmail",
                "provider_outlook",
                "security_tls",
                "security_starttls",
                "language_english",
                "language_russian",
            ]
        );
    }

    #[test]
    fn formatted_messages() {
        assert_eq!((EN.unread)(2), "2 new");
        assert_eq!((RU.unread)(1), "1 новое");
        assert_eq!((RU.unread)(3), "3 новых");
        assert_eq!((RU.unread)(11), "11 новых");
        assert_eq!((EN.show_more_files)(1), "Show 1 more file");
        assert_eq!((RU.show_more_files)(2), "Показать ещё 2 файла");
        assert_eq!((RU.show_more_files)(5), "Показать ещё 5 файлов");
        assert_eq!((EN.reply_to)("Anna"), "Reply to Anna");
        assert_eq!(EN.weekdays[0], "Mon");
        assert_eq!(RU.months[4], "мая");
        assert_eq!(
            (EN.remote_images_blocked)(1, 0),
            "1 remote image isn’t shown."
        );
        assert_eq!(
            (EN.remote_images_blocked)(3, 0),
            "3 remote images aren’t shown."
        );
        assert_eq!(
            (RU.remote_images_blocked)(21, 0),
            "21 внешнее изображение не показано."
        );
        assert_eq!(
            (RU.remote_images_blocked)(2, 0),
            "2 внешних изображения не показаны."
        );
        assert_eq!(
            (RU.remote_images_blocked)(5, 0),
            "5 внешних изображений не показано."
        );
        assert_eq!(
            (EN.remote_images_blocked)(12, 3),
            "12 remote images aren’t shown, 3 of them trackers."
        );
        assert_eq!(
            (RU.remote_images_blocked)(12, 3),
            "12 внешних изображений не показано, из них 3 следящих."
        );
        assert_eq!(
            (RU.remote_images_blocked)(22, 21),
            "22 внешних изображения не показаны, из них 21 следящее."
        );
        assert_eq!(
            (RU.trackers_removed)(2),
            "2 следящих изображения не показаны."
        );
        assert!((RU.pictures_missing)(1).starts_with("1 картинку из письма"));
        assert!((RU.pictures_missing)(5).starts_with("5 картинок из письма"));
        assert!((EN.pictures_missing)(2).starts_with("2 pictures"));
        assert!((EN.wipe_keychain_left)(1).starts_with("1 sign-in could not"));
        assert!((EN.wipe_keychain_left)(2).starts_with("2 sign-ins could not"));
        assert!((RU.wipe_keychain_left)(3).starts_with("3 входа не удалось"));
    }

    #[test]
    fn notice_counts_are_worded() {
        assert_eq!((EN.notice_new_messages)(1), "1 new message");
        assert_eq!((EN.notice_new_messages)(3), "3 new messages");
        assert_eq!((RU.notice_new_messages)(1), "1 новое сообщение");
        assert_eq!((RU.notice_new_messages)(3), "3 новых сообщения");
        assert_eq!((RU.notice_new_messages)(5), "5 новых сообщений");
        assert_eq!((RU.notice_new_messages)(21), "21 новое сообщение");
    }
}
