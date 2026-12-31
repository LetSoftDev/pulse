//! The emoji to choose from: their names, how they are found, and the skin
//! tones.

use std::sync::LazyLock;

use pulse_core::model::SkinTone;

use crate::i18n::{Language, Strings};

/// The most emoji a search shows.
const MAX_FOUND: usize = 96;

/// How many emoji *Frequently used* shows: two rows.
const USED: usize = 16;

/// The emoji people put on messages most, for *Frequently used* until the
/// user has their own. The first ones are offered over every message.
const COMMON: [&str; USED] = [
    "👍", "❤️", "😂", "😮", "🙏", "🎉", "🔥", "👏", "😊", "🤔", "👀", "✅", "😅", "🙌", "💪", "😢",
];

/// How many of them are offered over a message.
pub const QUICK: usize = 6;

/// `assets/emoji/emoji.tsv` says what is in a line.
static EMOJI: LazyLock<Vec<Emoji>> =
    LazyLock::new(|| parse(include_str!("../../assets/emoji/emoji.tsv")));

/// The groups, in the order of the picker's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmojiGroup {
    /// Faces.
    Smileys,
    /// Hands and people.
    People,
    /// Animals and plants.
    Nature,
    /// Food and drink.
    Food,
    /// Sports and festivities.
    Activity,
    /// Places and vehicles.
    Travel,
    /// Things.
    Objects,
    /// Signs.
    Symbols,
    /// Flags.
    Flags,
}

impl EmojiGroup {
    /// All of them.
    pub const ALL: [Self; 9] = [
        Self::Smileys,
        Self::People,
        Self::Nature,
        Self::Food,
        Self::Activity,
        Self::Travel,
        Self::Objects,
        Self::Symbols,
        Self::Flags,
    ];

    /// The picture of its tab.
    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Smileys => "😀",
            Self::People => "👋",
            Self::Nature => "🐶",
            Self::Food => "🍎",
            Self::Activity => "⚽",
            Self::Travel => "✈️",
            Self::Objects => "💡",
            Self::Symbols => "❤️",
            Self::Flags => "🏁",
        }
    }

    /// Its name.
    #[must_use]
    pub const fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::Smileys => s.emoji_smileys,
            Self::People => s.emoji_people,
            Self::Nature => s.emoji_nature,
            Self::Food => s.emoji_food,
            Self::Activity => s.emoji_activity,
            Self::Travel => s.emoji_travel,
            Self::Objects => s.emoji_objects,
            Self::Symbols => s.emoji_symbols,
            Self::Flags => s.emoji_flags,
        }
    }

    /// Its emoji.
    pub fn emoji(self) -> impl Iterator<Item = &'static Emoji> {
        EMOJI.iter().filter(move |emoji| emoji.group == self)
    }

    /// The group a line `== name` of the table begins.
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "smileys" => Self::Smileys,
            "people" => Self::People,
            "nature" => Self::Nature,
            "food" => Self::Food,
            "activity" => Self::Activity,
            "travel" => Self::Travel,
            "objects" => Self::Objects,
            "symbols" => Self::Symbols,
            "flags" => Self::Flags,
            _ => return None,
        })
    }
}

/// An emoji to choose.
#[derive(Debug, PartialEq, Eq)]
pub struct Emoji {
    /// The emoji, without a skin tone.
    pub text: &'static str,
    /// Its short code: `sweat_smile`.
    pub code: &'static str,
    group: EmojiGroup,
    takes_tone: bool,
    english: &'static str,
    russian: &'static str,
    /// Every word it is found by, each after a space, as [`plain`] writes it.
    words: String,
}

impl Emoji {
    /// Its name in `language`.
    #[must_use]
    pub const fn name(&self, language: Language) -> &'static str {
        match language {
            Language::English => self.english,
            Language::Russian => self.russian,
        }
    }

    /// The emoji with the skin tone, if it takes one.
    #[must_use]
    pub fn toned(&self, tone: SkinTone) -> String {
        match (self.takes_tone, modifier(tone)) {
            (true, Some(modifier)) => with_modifier(self.text, modifier),
            _ => self.text.to_owned(),
        }
    }
}

fn parse(table: &'static str) -> Vec<Emoji> {
    let mut group = EmojiGroup::Smileys;
    let mut found = Vec::new();
    for line in table.lines().filter(|line| !line.starts_with("//")) {
        if let Some(name) = line.strip_prefix("== ") {
            group = EmojiGroup::parse(name).unwrap_or(group);
            continue;
        }
        let columns: Vec<&'static str> = line.split('\t').collect();
        let [
            text,
            tone,
            code,
            english,
            more_english,
            russian,
            more_russian,
        ] = columns[..]
        else {
            continue;
        };
        let words = [code, english, more_english, russian, more_russian].join(" ");
        found.push(Emoji {
            text,
            code,
            group,
            takes_tone: tone == "+",
            english,
            russian,
            words: format!(" {}", plain(&words)),
        });
    }
    found
}

/// `text` without what does not matter for finding: lower case, no `ё`, no
/// signs between words.
fn plain(text: &str) -> String {
    let text = text.to_lowercase().replace('ё', "е");
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '+');
    words
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The emoji with words that begin with those of `query`, in any language;
/// those whose name or code begins with it come first.
#[must_use]
pub fn search(query: &str) -> Vec<&'static Emoji> {
    let query = plain(query);
    if query.is_empty() {
        return Vec::new();
    }
    let fits = |emoji: &&Emoji| {
        let mut words = query.split(' ');
        words.all(|word| emoji.words.contains(&format!(" {word}")))
    };
    let mut found: Vec<&Emoji> = EMOJI.iter().filter(fits).collect();
    // Stable: the rest stays in the order of the table.
    found.sort_by_key(|emoji| {
        let names = [emoji.code, emoji.english, emoji.russian];
        !names
            .into_iter()
            .any(|name| plain(name).starts_with(&query))
    });
    found.truncate(MAX_FOUND);
    found
}

/// The emoji of the table that `text` is, whatever its skin tone.
#[must_use]
pub fn find(text: &str) -> Option<&'static Emoji> {
    let bare = |text: &str| -> String {
        let is_mark = |c: &char| *c == '\u{FE0F}' || matches!(c, '\u{1F3FB}'..='\u{1F3FF}');
        text.chars().filter(|c| !is_mark(c)).collect()
    };
    let wanted = bare(text);
    let mut exact = EMOJI.iter().filter(|emoji| emoji.text == text);
    exact
        .next()
        .or_else(|| EMOJI.iter().find(|emoji| bare(emoji.text) == wanted))
}

/// What to call `text`: the emoji's name, or itself if the table has none.
#[must_use]
pub fn name_of(text: &str, language: Language) -> String {
    find(text).map_or_else(|| text.to_owned(), |emoji| emoji.name(language).to_owned())
}

/// The emoji offered over a message, in the skin tone.
#[must_use]
pub fn quick(tone: SkinTone) -> Vec<String> {
    let common = COMMON.iter().take(QUICK);
    common.map(|text| toned(text, tone)).collect()
}

/// *Frequently used*: those the user `used` last, then the common ones.
#[must_use]
pub fn frequent(used: &[String], tone: SkinTone) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let common = COMMON.iter().map(|text| toned(text, tone));
    for emoji in used.iter().cloned().chain(common) {
        if !found.contains(&emoji) {
            found.push(emoji);
        }
    }
    found.truncate(USED);
    found
}

/// The emoji `text` of the table with the skin tone.
#[must_use]
pub fn toned(text: &str, tone: SkinTone) -> String {
    find(text).map_or_else(|| text.to_owned(), |emoji| emoji.toned(tone))
}

/// The name of a skin tone.
#[must_use]
pub const fn tone_label(tone: SkinTone, s: &Strings) -> &'static str {
    match tone {
        SkinTone::Unset => s.tone_none,
        SkinTone::Light => s.tone_light,
        SkinTone::MediumLight => s.tone_medium_light,
        SkinTone::Medium => s.tone_medium,
        SkinTone::MediumDark => s.tone_medium_dark,
        SkinTone::Dark => s.tone_dark,
    }
}

/// The skin tones, in the order they are offered.
pub const TONES: [SkinTone; 6] = [
    SkinTone::Unset,
    SkinTone::Light,
    SkinTone::MediumLight,
    SkinTone::Medium,
    SkinTone::MediumDark,
    SkinTone::Dark,
];

const fn modifier(tone: SkinTone) -> Option<char> {
    Some(match tone {
        SkinTone::Unset => return None,
        SkinTone::Light => '\u{1F3FB}',
        SkinTone::MediumLight => '\u{1F3FC}',
        SkinTone::Medium => '\u{1F3FD}',
        SkinTone::MediumDark => '\u{1F3FE}',
        SkinTone::Dark => '\u{1F3FF}',
    })
}

/// The modifier stands after the first sign, in place of the emoji style, and
/// after every other person: two people are toned alike.
fn with_modifier(text: &str, modifier: char) -> String {
    let mut toned = String::new();
    let mut chars = text.chars().peekable();
    let mut first = true;
    while let Some(c) = chars.next() {
        toned.push(c);
        if first || matches!(c, '👨' | '👩' | '🧑') {
            let _ = chars.next_if_eq(&'\u{FE0F}');
            toned.push(modifier);
        }
        first = false;
    }
    toned
}

#[cfg(test)]
mod tests {
    use pulse_core::rules::is_emoji;

    use super::*;
    use crate::i18n::EN;

    /// The core sends nothing else.
    #[test]
    fn the_whole_table_is_emoji_in_every_tone() {
        let table = include_str!("../../assets/emoji/emoji.tsv");
        let lines = table.lines().filter(|line| line.contains('\t')).count();
        assert!(EMOJI.len() == lines && lines > 1_800, "{}", EMOJI.len());
        for emoji in EMOJI.iter() {
            for tone in TONES {
                assert!(is_emoji(&emoji.toned(tone)), "{emoji:?} {tone:?}");
            }
            assert!(!emoji.english.is_empty() && !emoji.russian.is_empty());
        }
        for group in EmojiGroup::ALL {
            assert!(group.emoji().count() > 50, "{group:?}");
            assert!(find(group.icon()).is_some() && !group.label(&EN).is_empty());
        }
        assert!(COMMON.iter().all(|text| find(text).is_some()));
    }

    #[test]
    fn they_are_found_in_both_languages() {
        let first = |query: &str| search(query).first().map(|emoji| emoji.text);
        for query in ["sweat smile", ":sweat_smile:", "нервно", "SWEAT_smile"] {
            assert_eq!(first(query), Some("😅"), "{query}");
        }
        assert_eq!(first("thumbs"), Some("👍"));
        assert_eq!(first("+1"), Some("👍"));
        // By the beginning of a word only.
        assert!(search("humbs").is_empty());
        assert!(search(" : ").is_empty() && search("qqqq").is_empty());
        assert_eq!(search("a").len(), MAX_FOUND);
        let same = |a: &str, b: &str| search(a) == search(b);
        assert!(same("звёзды", "звезды") && !search("звезды").is_empty());
    }

    #[test]
    fn a_tone_goes_on_every_person() {
        let dark = |text: &str| toned(text, SkinTone::Dark);
        assert_eq!(dark("👍"), "👍🏿");
        assert_eq!(dark("✌️"), "✌🏿");
        assert_eq!(dark("👩‍💻"), "👩🏿‍💻");
        assert_eq!(dark("🧑‍🤝‍🧑"), "🧑🏿‍🤝‍🧑🏿");
        assert_eq!(dark("🎉"), "🎉");
        assert_eq!(toned("👍", SkinTone::Unset), "👍");
        assert_eq!(find("👍🏿"), find("👍"));
        assert_eq!(name_of("👍🏿", Language::English), "Thumbs up");
        assert_eq!(name_of("🪿", Language::English), "🪿");
    }

    #[test]
    fn the_users_own_come_first() {
        let used = ["🎂".to_owned(), "❤️".to_owned()];
        let shown = frequent(&used, SkinTone::Unset);
        assert_eq!(shown[..4], ["🎂", "❤️", "👍", "😂"]);
        assert_eq!(shown.len(), USED);
        assert_eq!(quick(SkinTone::Light)[..2], ["👍🏻", "❤️"]);
        assert_eq!(quick(SkinTone::Unset).len(), QUICK);
    }
}
