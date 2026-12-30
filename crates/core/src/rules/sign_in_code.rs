//! The code a site mails to let someone sign in, for a button that copies
//! it. A wrong number on the clipboard is worse than no button, so a number
//! is a code only if the mail calls it one: *your code is*, *is your code*,
//! *enter … to sign in*, or alone on its line under such words.

mod text;
mod words;

use super::reply::{REPLY_PREFIXES, has_subject_prefix, is_forward_subject};
use text::{Statement, Word, statements};
use words::{
    AFTER_CODE, AS_WELL, BEFORE_CODE, CODE, CONFIRM, ELSEWHERE, FOR, HERE, LABEL_WORDS, LABELS,
    OTHER_CODES, PASSWORD, SEND, SIGN_IN, SOMETHING_ELSE, THIS_MAIL, TYPE_IN, UNITS, UNITS_BEGIN,
    YOUR,
};

/// How many statements away the mail may say what a code is for, or name the
/// one that stands alone.
const NEAR: usize = 3;

/// How many words may stand between the word for the code and the number.
const WORDS_BETWEEN: usize = 8;

/// The code in a mail with this subject and text (what its sender wrote, no
/// quote), as it is to be typed: `482 913` is `482913`. `None` if there is
/// none, or any doubt.
#[must_use]
pub fn sign_in_code(subject: Option<&str>, text: &str) -> Option<String> {
    let subject = subject.unwrap_or_default();
    // An answer to such a mail has its subject; one passed on is for
    // somebody else.
    let answer = has_subject_prefix(subject, REPLY_PREFIXES);
    let digits = |text: &str| text.contains(|c: char| c.is_ascii_digit());
    if is_forward_subject(subject) || !(digits(text) || (digits(subject) && !answer)) {
        return None;
    }
    let mut all = statements(if answer { "" } else { subject });
    let in_subject = all.len();
    all.extend(statements(text));
    let mail = Mail {
        something_else: all.iter().any(Statement::is_something_else),
        all,
        in_subject,
    };
    let mut codes = (0..mail.all.len()).filter_map(|at| mail.code_in(at));
    let code = codes.next()?;
    codes.all(|other| other == code).then_some(code)
}

struct Mail {
    /// Its statements, those of the subject first.
    all: Vec<Statement>,
    /// How many are the subject's.
    in_subject: usize,
    /// Whether any of them speaks of an order, a discount or the like.
    something_else: bool,
}

impl Mail {
    fn code_in(&self, at: usize) -> Option<String> {
        let statement = &self.all[at];
        if let Some(code) = alone(statement) {
            let mixed = code.contains(|c: char| c.is_ascii_uppercase());
            return self.is_announced(at, mixed).then_some(code);
        }
        let numbers = numbers(&statement.words);
        let mut called = numbers.into_iter().filter(|number| {
            let (before, after) = (
                &statement.words[..number.at],
                &statement.words[number.end..],
            );
            !statement.is_something_else()
                && !self.goes_on(at, before)
                && !before.last().is_some_and(is_label_of_the_number)
                && (leads_to_a_number(statement, before)
                    || calls_it_a_code(statement, after)
                    || is_to_be_typed(statement, before, after))
        });
        let code = called.next()?.code;
        let one = called.all(|other| other.code == code);
        (one && self.is_for_signing_in(at)).then_some(code)
    }

    /// Whether what stands around statement `at`, or the subject, speaks of
    /// signing in. Of confirming, only if the mail has nothing else in it
    /// that is confirmed.
    fn is_for_signing_in(&self, at: usize) -> bool {
        let near = self.all[at.saturating_sub(NEAR)..]
            .iter()
            .take(2 * NEAR + 1);
        let mut around = self.all[..self.in_subject].iter().chain(near);
        if around.clone().any(Statement::is_about_signing_in) {
            return true;
        }
        around.any(Statement::is_about_confirming) && !self.something_else
    }

    /// Whether the number alone in statement `at` is what the words before
    /// it, or right after it, call a code. One with letters (`mixed`) could
    /// be anything, so they have to say what it is for too.
    fn is_announced(&self, at: usize, mixed: bool) -> bool {
        let Some(above) = at.checked_sub(1) else {
            return self.is_called_so_by_the_next(at);
        };
        let before = &self.all[above];
        // *Your code to verify your account:* ends with a label too.
        let label = before.words.last().is_some_and(is_label) && !names_a_code(before);
        if label || before.is_something_else() || self.is_counted_by_the_next(at) {
            return false;
        }
        let mut announced = false;
        for near in (at.saturating_sub(NEAR)..at).rev() {
            let near = &self.all[near];
            announced = self.brings_a_code(near, mixed);
            // The nearest word on a code counts; and a line that is no
            // sentence begins something new.
            let goes_on = near.ends_with(&['.', '!', '?', ',']) || asks_to_type(near);
            if names_a_code(near) || !goes_on {
                break;
            }
        }
        let mut subject = self.all[..self.in_subject.min(at)].iter();
        let by_subject = before.ends_with(&[':'])
            && asks_to_type(before)
            && subject.any(|statement| self.brings_a_code(statement, mixed));
        (announced || by_subject || self.is_called_so_by_the_next(at)) && self.is_for_signing_in(at)
    }

    /// Whether `statement` says that a code follows, one with letters if
    /// `mixed`.
    fn brings_a_code(&self, statement: &Statement, mixed: bool) -> bool {
        // A colon says that it comes now, whatever else is said.
        let comes = statement.ends_with(&[':']) || !is_elsewhere(statement);
        // A flight is confirmed with letters and digits as well.
        let confirming = statement.is_about_confirming() && !self.something_else;
        let clear = !mixed || statement.is_about_signing_in() || confirming;
        // It has the code itself, in a form that is not understood.
        let has_it = statement.words.iter().any(Word::is_mixed);
        names_a_code(statement) && !statement.is_something_else() && !has_it && comes && clear
    }

    /// `15000` on a line, its currency on the next.
    fn is_counted_by_the_next(&self, at: usize) -> bool {
        let next = self.all.get(at + 1).map(|next| next.words.as_slice());
        matches!(next, Some([word]) if is_unit(word))
    }

    /// `482913` on a line, `is your code` on the next.
    fn is_called_so_by_the_next(&self, at: usize) -> bool {
        let next = self.all.get(at + 1);
        next.is_some_and(|next| {
            // *Your PIN comes by post* is another sentence.
            let goes_on = next.words.first().is_some_and(Word::leads_on);
            let russian = next.words.first().is_some_and(Word::is_cyrillic);
            (goes_on || russian) && !is_elsewhere(next) && calls_it_a_code(next, &next.words)
        })
    }

    /// Whether statement `at` with only `before` in front of its number adds
    /// to the one above, on something else: `Gift card: …`, `PIN: …`.
    fn goes_on(&self, at: usize, before: &[Word]) -> bool {
        let above = at.checked_sub(1).map(|above| &self.all[above]);
        before.len() <= 2 && above.is_some_and(Statement::is_something_else)
    }
}

/// Whether `statement` leads to what stands below it: *enter the following*.
fn asks_to_type(statement: &Statement) -> bool {
    let mut words = statement.words.iter();
    words.any(|word| word.is(TYPE_IN) || word.is(HERE))
}

/// Whether `before`, the words of `statement` up to a number, say that a code
/// comes now: *your code for Example is*.
fn leads_to_a_number(statement: &Statement, before: &[Word]) -> bool {
    let Some(named) = (0..before.len()).rev().find(|at| is_code(statement, *at)) else {
        return false;
    };
    if before[..named].iter().any(|word| word.is(SEND)) {
        return false;
    }
    let between = &before[named + 1..];
    if between.iter().all(|word| word.is(FOR) || is_purpose(word)) {
        return true;
    }
    let purpose = between.iter().any(is_purpose) && !is_elsewhere(statement);
    if between.last().is_some_and(is_label) && !purpose {
        // *Your code to verify your account: …* brings the code, *we sent your
        // code to the number: …* does not.
        return false;
    }
    let clean = between
        .iter()
        .all(|word| word.digits() < 4 && !word.is_mixed());
    // In *your code is safe - 48213 …* the first one leads to something else.
    let leads_on = between.iter().position(Word::leads_on) == Some(between.len() - 1);
    clean && leads_on && between.len() <= WORDS_BETWEEN
}

/// Whether `after`, the words of `statement` behind a number, call it a code:
/// *is your Example code*, *— код для входа*.
fn calls_it_a_code(statement: &Statement, after: &[Word]) -> bool {
    let whose = usize::from(after.first().is_some_and(Word::leads_on));
    let dash = after.first().is_some_and(|word| word.is(&["-"]));
    if !dash && !after.get(whose).is_some_and(|word| word.is(YOUR)) {
        return false;
    }
    let start = statement.words.len() - after.len();
    let words = (start + whose..statement.words.len()).take(WORDS_BETWEEN);
    let plain = words.take_while(|at| !statement.words[*at].is_one_of(LABELS));
    plain.into_iter().any(|at| is_code(statement, at))
}

/// *Enter 482913 to sign in*.
fn is_to_be_typed(statement: &Statement, before: &[Word], after: &[Word]) -> bool {
    let as_code = after.iter().take(WORDS_BETWEEN).any(|word| word.is(CODE));
    let name = match after.first() {
        Some(next) if next.is(&["as"]) => !as_code,
        Some(next) => next.is(AS_WELL),
        None => false,
    };
    !name
        && before.last().is_some_and(|word| word.is(TYPE_IN))
        && (statement.is_about_signing_in() || statement.is_about_confirming())
}

fn names_a_code(statement: &Statement) -> bool {
    (0..statement.words.len()).any(|at| is_code(statement, at))
}

/// Whether the word at `at` is one for a sign-in code, not for another kind.
fn is_code(statement: &Statement, at: usize) -> bool {
    let words = &statement.words;
    let word = &words[at];
    if !(word.is(CODE) || (word.is(PASSWORD) && statement.is_about_once())) {
        return false;
    }
    let before = at.checked_sub(1).map(|before| &words[before]);
    // *Support PIN code*
    if at > 0 && words[at - 1].is(CODE) && words[at - 1].runs_on() {
        return is_code(statement, at - 1);
    }
    let after = words.get(at + 1).filter(|_| word.runs_on());
    if word.is_cyrillic() {
        // The kind of code comes after the word.
        return after.is_none_or(|after| {
            !after.is_cyrillic()
                || after.is_capitalised()
                || after.is(AFTER_CODE)
                || after.begins(&["действ"])
                || is_purpose(after)
        });
    }
    before.is_none_or(|before| {
        // The name of a site; the first word is capitalised anyway.
        let site = before.is_capitalised() && at > 1 && !before.is(OTHER_CODES);
        let digits = before.digits() > 0 || before.begins(&["digit"]);
        let up = before.is(words::IN) && at > 1 && words[at - 2].is(words::SIGN);
        let once = before.is(&["time"]);
        !before.runs_on()
            || !before.is_one_of(SOMETHING_ELSE)
                && (site || digits || up || once || before.is(BEFORE_CODE) || is_purpose(before))
    })
}

fn is_purpose(word: &Word) -> bool {
    word.begins(SIGN_IN) || word.begins(CONFIRM) || word.begins(words::ONCE)
}

fn is_elsewhere(statement: &Statement) -> bool {
    let mut words = statement.words.iter().enumerate();
    words.any(|(at, word)| {
        let next = statement.words.get(at + 1);
        word.is(ELSEWHERE) && !next.is_some_and(|next| next.is(THIS_MAIL))
    })
}

/// In *Dear customer, 482913 is* and *to verify your account: 482913* the
/// word before the number is no label of it.
fn is_label_of_the_number(word: &Word) -> bool {
    is_label(word) && !word.ends_with(&[',', ':'])
}

fn is_label(word: &Word) -> bool {
    word.is_one_of(LABELS) || word.is(LABEL_WORDS)
}

/// The code that is all of `statement`: digits, or capital letters and
/// digits. It has a line of its own: after *ext.* a number is alone too.
fn alone(statement: &Statement) -> Option<String> {
    if !statement.begins_line {
        return None;
    }
    if let [word] = statement.words.as_slice()
        && is_mixed_code(&word.bare)
    {
        return Some(word.bare.clone());
    }
    let numbers = numbers(&statement.words);
    match numbers.as_slice() {
        [number] if number.at == 0 && number.end == statement.words.len() => {
            Some(number.code.clone())
        }
        _ => None,
    }
}

/// `X7K-29Q`.
fn is_mixed_code(word: &str) -> bool {
    let signs = word.chars().filter(|c| *c != '-').count();
    word.chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
        && (5..=10).contains(&signs)
        && word.contains(|c: char| c.is_ascii_digit())
        && word.contains(|c: char| c.is_ascii_uppercase())
}

/// A number that has the look of a code, and the words it takes.
struct Number {
    at: usize,
    end: usize,
    code: String,
}

fn numbers(words: &[Word]) -> Vec<Number> {
    let mut numbers = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let end = at + run(&words[at..]).max(1);
        let groups: Vec<&str> = words[at..end]
            .iter()
            .flat_map(|word| word.bare.split('-'))
            .collect();
        let counts = || words.get(end).is_some_and(is_unit);
        let phone = || at > 0 && words[at - 1].bare.starts_with('+');
        if let Some(code) = joined(&groups).filter(|_| !counts() && !phone()) {
            numbers.push(Number { at, end, code });
        }
        at = end;
    }
    numbers
}

fn is_unit(word: &Word) -> bool {
    let plural = !word.is_cyrillic() && word.is_one_of(UNITS);
    word.is(UNITS) || plural || word.begins(UNITS_BEGIN)
}

/// How many numbers follow one another at the start of `words`: `482 913` is
/// two.
fn run(words: &[Word]) -> usize {
    let numbers = words.iter().take_while(|word| word.is_number()).count();
    let unbroken = words[..numbers].iter().take_while(|word| word.runs_on());
    (unbroken.count() + 1).min(numbers)
}

/// The code that `groups` of digits make: four to eight digits in one, two
/// halves, or one by one. Not a year or years, nor a phone number.
fn joined(groups: &[&str]) -> Option<String> {
    let digits = |group: &&str| !group.is_empty() && group.chars().all(|c| c.is_ascii_digit());
    let is_year = |group: &&str| {
        let year = group.parse::<u16>().unwrap_or_default();
        group.len() == 4 && (1950..2050).contains(&year)
    };
    let whole = match groups {
        [one] => (4..=8).contains(&one.len()),
        [one, other] => one.len() == other.len() && matches!(one.len(), 3 | 4),
        many => (4..=8).contains(&many.len()) && many.iter().all(|group| group.len() == 1),
    };
    (whole && groups.iter().all(digits) && !groups.iter().all(is_year)).then(|| groups.concat())
}

#[cfg(test)]
#[path = "sign_in_code_tests.rs"]
mod tests;
