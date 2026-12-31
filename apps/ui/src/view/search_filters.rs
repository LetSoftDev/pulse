//! The filters of the search over every chat: what is chosen, what the core
//! is asked, and how the bar shows it.

use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Span, ToSpan};
use pulse_core::model::PeopleBook;
use pulse_core::ports::{SearchFrom, SearchQuery};
use pulse_core::{Mailbox, Timestamp};

use super::format::local;
use super::when::{at_time, typed_day};
use crate::i18n::Strings;

/// Whose messages.
///
/// `Debug` is safe to log: [`Mailbox`]'s redacts name and address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FromFilter {
    /// Everyone's.
    #[default]
    Anyone,
    /// The user's.
    Me,
    /// One sender's.
    Sender(Mailbox),
}

/// From when.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Period {
    /// No limit.
    #[default]
    Any,
    /// Since the same day last week.
    Week,
    /// Since the same day last month.
    Month,
    /// Since the same day last year.
    Year,
    /// From one day to another, both included. As the date fields hold them:
    /// an empty or unfinished one is no limit.
    Days {
        /// The first day.
        first: String,
        /// The last day.
        last: String,
    },
}

/// The filters chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchFilters {
    /// Whose messages.
    pub from: FromFilter,
    /// From when.
    pub period: Period,
    /// Only messages with files.
    pub with_files: bool,
    /// Only starred messages; this one needs no text.
    pub starred: bool,
}

impl SearchFilters {
    /// Whether one of them is set.
    #[must_use]
    pub fn is_set(&self) -> bool {
        *self != Self::default()
    }

    /// The search for `text` with these filters, one hit a chat.
    #[must_use]
    pub fn query(&self, text: &str, now: Timestamp, tz: &TimeZone) -> SearchQuery {
        let (after, before) = self.period.bounds(now, tz);
        SearchQuery {
            from: match &self.from {
                FromFilter::Anyone => None,
                FromFilter::Me => Some(SearchFrom::Me),
                FromFilter::Sender(sender) => Some(SearchFrom::Sender(sender.address.clone())),
            },
            after,
            before,
            with_files: self.with_files,
            starred: self.starred,
            ..SearchQuery::new(text).newest_per_chat()
        }
    }
}

impl Period {
    /// The first moment that counts and the first that no longer does.
    fn bounds(&self, now: Timestamp, tz: &TimeZone) -> (Option<Timestamp>, Option<Timestamp>) {
        let start = |day| at_time(day, Time::midnight(), tz);
        let since = |span: Span| start(local(now, tz).date().saturating_sub(span));
        match self {
            Self::Any => (None, None),
            Self::Week => (since(7.days()), None),
            Self::Month => (since(1.month()), None),
            Self::Year => (since(1.year()), None),
            Self::Days { first, last } => {
                let (first, last) = match (typed_day(first), typed_day(last)) {
                    // Picked the wrong way round: the days between are meant.
                    (Some(first), Some(last)) if last < first => (Some(last), Some(first)),
                    days => days,
                };
                let after_last = last.map(|day| day.saturating_add(1.day()));
                (first.and_then(start), after_last.and_then(start))
            }
        }
    }

    /// Its place among the options.
    const fn index(&self) -> usize {
        match self {
            Self::Any => 0,
            Self::Week => 1,
            Self::Month => 2,
            Self::Year => 3,
            Self::Days { .. } => 4,
        }
    }

    /// The period at that place; the first one for any other.
    #[must_use]
    pub const fn at(index: usize) -> Self {
        match index {
            1 => Self::Week,
            2 => Self::Month,
            3 => Self::Year,
            4 => Self::Days {
                first: String::new(),
                last: String::new(),
            },
            _ => Self::Any,
        }
    }
}

/// The filter bar. No `Debug`: it holds names and addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct SearchFiltersView {
    /// Whose messages can be asked for.
    pub from: Vec<String>,
    /// Which one is.
    pub from_selected: usize,
    /// What each of `from` means.
    pub from_values: Vec<FromFilter>,
    /// The periods.
    pub periods: Vec<String>,
    /// Which one is chosen.
    pub period_selected: usize,
    /// What the date fields hold, while days are picked.
    pub days: Option<(String, String)>,
    /// Only messages with files.
    pub with_files: bool,
}

/// The bar for `filters`, offering `senders`. A sender chosen before stays
/// in the list when the search no longer finds them.
#[must_use]
pub fn search_filters_view(
    filters: &SearchFilters,
    senders: &[Mailbox],
    book: &PeopleBook,
    s: &Strings,
) -> SearchFiltersView {
    let mut people = senders.to_vec();
    if let FromFilter::Sender(chosen) = &filters.from
        && !people.iter().any(|one| one.address == chosen.address)
    {
        people.push(chosen.clone());
    }
    let mut from = vec![s.from_anyone.to_owned(), s.from_me.to_owned()];
    from.extend(people.iter().map(|person| label(person, &people, book)));
    let mut from_values = vec![FromFilter::Anyone, FromFilter::Me];
    from_values.extend(people.into_iter().map(FromFilter::Sender));
    let is_chosen = |value: &FromFilter| match (value, &filters.from) {
        // Their name may have changed since.
        (FromFilter::Sender(one), FromFilter::Sender(chosen)) => one.address == chosen.address,
        (value, chosen) => value == chosen,
    };
    SearchFiltersView {
        from_selected: from_values.iter().position(is_chosen).unwrap_or(0),
        from,
        from_values,
        periods: [
            s.period_any,
            s.period_week,
            s.period_month,
            s.period_year,
            s.period_days,
        ]
        .map(str::to_owned)
        .to_vec(),
        period_selected: filters.period.index(),
        days: match &filters.period {
            Period::Days { first, last } => Some((first.clone(), last.clone())),
            _ => None,
        },
        with_files: filters.with_files,
    }
}

/// The name of `person`, with the address if another of `people` goes by
/// the same one.
fn label(person: &Mailbox, people: &[Mailbox], book: &PeopleBook) -> String {
    let name_of = |who: &Mailbox| {
        let name = book.name(&who.address).or(who.name.as_deref());
        name.map(|name| name.trim().to_owned()).unwrap_or_default()
    };
    let name = name_of(person);
    let address = person.address.as_str();
    let namesakes = people.iter().filter(|one| name_of(one) == name).count();
    match (name.is_empty(), namesakes > 1) {
        (true, _) => address.to_owned(),
        (false, true) => format!("{name}, {address}"),
        (false, false) => name,
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::testing::fixtures::mailbox;

    use super::*;
    use crate::i18n::EN;
    use crate::preview::fixtures::{at, zone};

    fn days(first: &str, last: &str) -> Period {
        Period::Days {
            first: first.to_owned(),
            last: last.to_owned(),
        }
    }

    /// `at(0, …)` is Wednesday, 16 December 2026.
    #[test]
    fn periods_start_with_a_day() {
        let bounds = |period: Period| period.bounds(at(0, 14, 55), &zone());
        assert_eq!(bounds(Period::Any), (None, None));
        assert_eq!(bounds(Period::Week), (Some(at(-7, 0, 0)), None));
        assert_eq!(bounds(Period::Month), (Some(at(-30, 0, 0)), None));
        assert_eq!(bounds(Period::Year), (Some(at(-365, 0, 0)), None));
    }

    #[test]
    fn picked_days_are_both_included() {
        let bounds = |first, last| days(first, last).bounds(at(0, 14, 55), &zone());
        let both = (Some(at(-2, 0, 0)), Some(at(0, 0, 0)));
        assert_eq!(bounds("2026-12-14", "2026-12-15"), both);
        assert_eq!(bounds("2026-12-15", "2026-12-14"), both, "either way round");
        assert_eq!(bounds("2026-12-14", ""), (Some(at(-2, 0, 0)), None));
        assert_eq!(bounds("", "2026-12-15"), (None, Some(at(0, 0, 0))));
        assert_eq!(bounds("0002-12-14", ""), (None, None), "still typing");
    }

    #[test]
    fn a_query_carries_the_filters() {
        let anna = mailbox("anna@pulse.example", Some("Anna"));
        let filters = SearchFilters {
            from: FromFilter::Sender(anna.clone()),
            period: Period::Week,
            with_files: true,
            starred: true,
        };
        let query = filters.query("budget", at(0, 14, 55), &zone());
        assert_eq!(query.from, Some(SearchFrom::Sender(anna.address)));
        assert_eq!(query.after, Some(at(-7, 0, 0)));
        assert!(query.with_files && query.starred && query.newest_per_chat);
        assert!(filters.is_set() && !SearchFilters::default().is_set());
    }

    #[test]
    fn a_chosen_sender_stays_and_namesakes_differ() {
        let anna = mailbox("anna@pulse.example", Some("Anna"));
        let other = mailbox("anna@work.example", Some("Anna"));
        let boris = mailbox("boris@pulse.example", None);
        let filters = SearchFilters {
            from: FromFilter::Sender(boris),
            ..SearchFilters::default()
        };
        let view = search_filters_view(&filters, &[anna, other], &PeopleBook::default(), &EN);
        assert_eq!(
            view.from[2..],
            [
                "Anna, anna@pulse.example",
                "Anna, anna@work.example",
                "boris@pulse.example"
            ]
        );
        assert_eq!(view.from_selected, 4);
        assert_eq!(view.from_values.len(), view.from.len());
    }

    #[test]
    fn every_period_is_found_by_its_place() {
        for index in 0..5 {
            assert_eq!(Period::at(index).index(), index);
        }
    }
}
