//! Telling an emoji from text: a reaction may say nothing else.
//!
//! The grammar of UTS #51 (*Unicode Emoji*), checked against ranges instead
//! of the list of emoji: that list grows every year, and an emoji of next
//! year is no reason to lose somebody's reaction.
//!
//! Stored reactions are read by it again, so it may only ever allow more.

use std::iter::Peekable;
use std::str::Chars;

/// The most code points of one emoji. The longest ones there are have ten.
const MAX_CODE_POINTS: usize = 16;

const JOINER: char = '\u{200D}';
const EMOJI_STYLE: char = '\u{FE0F}';
const KEYCAP: char = '\u{20E3}';
const LAST_TAG: char = '\u{E007F}';

/// Whether `text` is exactly one emoji, as people see it: a family or a flag
/// counts as one.
#[must_use]
pub fn is_emoji(text: &str) -> bool {
    if text.chars().count() > MAX_CODE_POINTS {
        return false;
    }
    let mut chars = text.chars().peekable();
    loop {
        if !take_element(&mut chars) {
            return false;
        }
        match chars.next() {
            None => return true,
            Some(JOINER) => {}
            Some(_) => return false,
        }
    }
}

/// Takes one of the pictures that joiners put together; `false` if the next
/// characters are none.
fn take_element(chars: &mut Peekable<Chars<'_>>) -> bool {
    let Some(base) = chars.next() else {
        return false;
    };
    if is_flag_letter(base) {
        return chars.next().is_some_and(is_flag_letter);
    }
    let styled = chars.next_if_eq(&EMOJI_STYLE).is_some();
    if matches!(base, '0'..='9' | '#' | '*') {
        return chars.next() == Some(KEYCAP);
    }
    if !(is_picture(base) || styled && is_picture_when_styled(base)) {
        return false;
    }
    let toned = !styled && chars.next_if(|next| is_skin_tone(*next)).is_some();
    if toned {
        // Some programs write the style after the tone too.
        let _ = chars.next_if_eq(&EMOJI_STYLE);
    }
    take_tags(chars)
}

/// Takes the letters that make a flag that of a region (Scotland); `false` if
/// they do not end.
fn take_tags(chars: &mut Peekable<Chars<'_>>) -> bool {
    let mut tagged = false;
    while chars
        .next_if(|next| matches!(next, '\u{E0020}'..='\u{E007E}'))
        .is_some()
    {
        tagged = true;
    }
    !tagged || chars.next() == Some(LAST_TAG)
}

const fn is_flag_letter(c: char) -> bool {
    matches!(c, '\u{1F1E6}'..='\u{1F1FF}')
}

const fn is_skin_tone(c: char) -> bool {
    matches!(c, '\u{1F3FB}'..='\u{1F3FF}')
}

/// The blocks that hold pictures, with room for those to come.
const fn is_picture(c: char) -> bool {
    matches!(c,
        '\u{231A}'..='\u{231B}'
        | '\u{23E9}'..='\u{23FA}'
        | '\u{25AA}'..='\u{25AB}'
        | '\u{25FB}'..='\u{25FE}'
        | '\u{2600}'..='\u{2775}'
        | '\u{2795}'..='\u{2797}'
        | '\u{27B0}'
        | '\u{27BF}'
        | '\u{2B1B}'..='\u{2B1C}'
        | '\u{2B50}'
        | '\u{2B55}'
        | '\u{1F000}'..='\u{1FAFF}')
        && !is_flag_letter(c)
}

/// Signs that are text unless the emoji style is asked for.
const fn is_picture_when_styled(c: char) -> bool {
    matches!(c,
        '\u{A9}' | '\u{AE}' | '\u{203C}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
        | '\u{2194}'..='\u{2199}'
        | '\u{21A9}'..='\u{21AA}'
        | '\u{2328}' | '\u{23CF}' | '\u{24C2}' | '\u{25B6}' | '\u{25C0}' | '\u{27A1}'
        | '\u{2934}'..='\u{2935}'
        | '\u{2B05}'..='\u{2B07}'
        | '\u{3030}' | '\u{303D}' | '\u{3297}' | '\u{3299}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_emoji_is_one_however_it_is_made() {
        for emoji in [
            "👍",
            "👍🏽",
            "❤️",
            "❤",
            "☺️",
            "🎉",
            "1️⃣",
            "#⃣",
            "©️",
            "➡️",
            "🇵🇱",
            "🏴󠁧󠁢󠁳󠁣󠁴󠁿",
            "👨‍👩‍👧‍👦",
            "👩🏽‍❤️‍💋‍👨🏽",
            "🏳️‍🌈",
            "🤷🏻‍♀️",
            // Not assigned yet.
            "\u{1FAFD}",
        ] {
            assert!(is_emoji(emoji), "{emoji}");
        }
    }

    #[test]
    fn text_is_none() {
        for text in [
            "",
            " ",
            "a",
            "ok",
            "1",
            "#",
            "©",
            "➡",
            "👍👍",
            "👍 ",
            "👍a",
            "👍\u{200D}",
            "\u{200D}👍",
            "\u{FE0F}",
            "🇵",
            "🇵🇱🇵",
            "<b>",
            "\u{202E}👍",
            "🏴\u{E0067}",
        ] {
            assert!(!is_emoji(text), "{text:?}");
        }
    }

    #[test]
    fn a_chain_without_end_is_none() {
        let chain = vec!["👍"; MAX_CODE_POINTS].join("\u{200D}");
        assert!(!is_emoji(&chain));
    }
}
