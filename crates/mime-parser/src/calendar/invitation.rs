//! What the chat shows of a calendar file: one meeting (RFC 5546).

use std::collections::HashMap;

use pulse_core::address::without_hidden;
use pulse_core::model::{Invitation, MAX_INVITATION_BYTES, Repeats};
use pulse_core::{EmailAddress, Mailbox};

use super::copy::copy;
use super::lines::{Component, calendar};
use super::time::{is_date, meeting_time};
use super::zone;

/// The longest title or place shown, in characters.
const MAX_LINE: usize = 300;

/// The longest identifier of a meeting or of one of its dates, in bytes.
const MAX_IDENTIFIER: usize = 1024;

/// The most dates of one meeting, and the most text about time zones, in
/// bytes: far more than real mail has, and read in no time.
const MAX_EVENTS: usize = 500;
const MAX_ZONES: usize = 64 * 1024;

/// What says something else to each reader if an event has it twice.
const ONCE: &[&str] = &[
    "UID",
    "RECURRENCE-ID",
    "SEQUENCE",
    "STATUS",
    "DTSTART",
    "DTEND",
    "DURATION",
    "RRULE",
    "SUMMARY",
    "LOCATION",
];

/// The meeting `content`, a calendar file, invites to, changes or cancels.
/// `None` if it is no calendar file, holds no meeting or several, is
/// somebody's answer, or says something Pulse cannot read: then it is a file
/// like any other.
#[must_use]
pub fn read_invitation(content: &[u8]) -> Option<Invitation> {
    if content.len() as u64 > MAX_INVITATION_BYTES {
        return None;
    }
    let calendar = calendar(content)?;
    let method = calendar.value("METHOD").map(str::to_ascii_uppercase);
    let cancels = match method.as_deref() {
        None | Some("PUBLISH" | "REQUEST") => false,
        Some("CANCEL") => true,
        // Answers and proposals of those invited.
        Some(_) => return None,
    };
    let events: Vec<&Component> = calendar.children_named("VEVENT").collect();
    if events.len() > MAX_EVENTS || zone::size(&calendar) > MAX_ZONES {
        return None;
    }
    let event = the_meeting(&events)?;
    let uid = event.value("UID").filter(|uid| !uid.is_empty())?;
    let occurrence = event.value("RECURRENCE-ID");
    if uid.len().max(occurrence.map_or(0, str::len)) > MAX_IDENTIFIER {
        return None;
    }
    // All of them go to the calendar app, so all have to be clear.
    let clear = |event: &&Component| {
        event.value("UID") == Some(uid)
            && has_each_once(event)
            && repeats(event).is_ok()
            && meeting_time(&calendar, event).is_some()
    };
    if !events.iter().all(clear) {
        return None;
    }
    let status = event.value("STATUS").unwrap_or_default();
    Some(Invitation {
        uid: uid.to_owned(),
        occurrence: occurrence.map(str::to_owned),
        sequence: event
            .value("SEQUENCE")
            .and_then(|text| text.parse().ok())
            .unwrap_or(0),
        cancelled: cancels || status.eq_ignore_ascii_case("CANCELLED"),
        title: event.value("SUMMARY").and_then(one_line),
        place: event.value("LOCATION").and_then(one_line),
        organizer: organizer(event),
        time: meeting_time(&calendar, event)?,
        repeats: repeats(event).ok()?,
        file: copy(&calendar, &events).into(),
    })
}

/// The one of `events` the card is about: the only one, or the whole of a
/// repeated meeting, which brings the dates that differ along.
fn the_meeting<'a>(events: &[&'a Component]) -> Option<&'a Component> {
    if let [event] = events {
        return Some(event);
    }
    let mut whole = events
        .iter()
        .filter(|event| event.property("RECURRENCE-ID").is_none());
    whole.next().filter(|_| whole.next().is_none()).copied()
}

fn has_each_once(event: &Component) -> bool {
    ONCE.iter().all(|name| {
        let found = event.properties.iter().filter(|known| known.name == *name);
        found.count() <= 1
    })
}

fn organizer(event: &Component) -> Option<Mailbox> {
    let organizer = event.property("ORGANIZER")?;
    let (scheme, address) = organizer.value.trim().split_once(':')?;
    if !scheme.eq_ignore_ascii_case("mailto") {
        return None;
    }
    let address = EmailAddress::parse(address).ok()?;
    let name = organizer.parameter("CN").and_then(one_line);
    Some(Mailbox::new(address, name))
}

/// `text` as it reads, on one line and not too long; `None` if nothing is
/// left of it.
fn one_line(text: &str) -> Option<String> {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        plain.push(match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => ' ',
                Some(escaped) => escaped,
                None => break,
            },
            c if c.is_whitespace() => ' ',
            c => c,
        });
    }
    let words: Vec<_> = plain.split_whitespace().collect();
    let line = without_hidden(&words.join(" "));
    let line = match line.char_indices().nth(MAX_LINE) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    };
    line.chars().any(is_seen).then_some(line)
}

/// Not a space, nor one of the characters that are as empty as one.
fn is_seen(c: char) -> bool {
    let empty = matches!(
        c,
        '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{3164}' | '\u{FEFF}'
    );
    !c.is_whitespace() && !empty
}

/// A rule no meeting has, or one Pulse does not know: a calendar app could
/// draw it without end.
#[derive(Debug, PartialEq, Eq)]
struct NoMeeting;

/// How `event` is repeated. The words for a rule are chosen only when they
/// are the whole truth of it, but for when it ends.
fn repeats(event: &Component) -> Result<Option<Repeats>, NoMeeting> {
    if event.property("EXRULE").is_some() {
        return Err(NoMeeting);
    }
    let rule = match event.value("RRULE") {
        Some(text) => rule(text)?,
        None => None,
    };
    let more = event.property("RDATE").is_some();
    Ok(if more { Some(Repeats::Otherwise) } else { rule })
}

/// `None` for a rule that gives one date.
fn rule(text: &str) -> Result<Option<Repeats>, NoMeeting> {
    let text = text.trim().to_ascii_uppercase();
    let mut parts = HashMap::new();
    for part in text.split(';').filter(|part| !part.is_empty()) {
        let (name, value) = part.split_once('=').ok_or(NoMeeting)?;
        // Not by the hour, minute or second.
        let known = matches!(
            name,
            "FREQ"
                | "WKST"
                | "BYDAY"
                | "BYMONTHDAY"
                | "BYMONTH"
                | "BYYEARDAY"
                | "BYWEEKNO"
                | "BYSETPOS"
        );
        let clear = match name {
            "INTERVAL" | "COUNT" => value.parse().is_ok_and(|number: u32| number > 0),
            "UNTIL" => is_date(value),
            _ => known,
        };
        if !clear || parts.insert(name, value).is_some() {
            return Err(NoMeeting);
        }
    }
    let repeats = match parts.get("FREQ") {
        Some(&"DAILY") => Repeats::Daily,
        Some(&"WEEKLY") => Repeats::Weekly,
        Some(&"MONTHLY") => Repeats::Monthly,
        Some(&"YEARLY") => Repeats::Yearly,
        _ => return Err(NoMeeting),
    };
    if parts.get("COUNT") == Some(&"1") {
        return Ok(None);
    }
    let simple = parts.iter().all(|(name, value)| match *name {
        "FREQ" | "WKST" | "UNTIL" | "COUNT" => true,
        "INTERVAL" => *value == "1",
        // One day of the week, of the month, one month: once each time. A
        // weekday without a number is every one of the month.
        "BYDAY" => match repeats {
            Repeats::Weekly => !value.contains(','),
            _ => !value.contains(',') && value.len() > 2,
        },
        // Without a month, every month's.
        "BYMONTHDAY" => match repeats {
            Repeats::Monthly => !value.contains(','),
            Repeats::Yearly => !value.contains(',') && parts.contains_key("BYMONTH"),
            _ => false,
        },
        "BYMONTH" => repeats == Repeats::Yearly && !value.contains(','),
        _ => false,
    });
    Ok(Some(if simple { repeats } else { Repeats::Otherwise }))
}

#[cfg(test)]
#[path = "invitation_tests.rs"]
mod tests;
