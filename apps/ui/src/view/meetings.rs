//! Meeting invitations as cards on bubbles (ADR 0035).

use std::cmp::Reverse;
use std::collections::HashMap;

use jiff::civil::Time;
use jiff::tz::TimeZone;
use pulse_core::model::{Invitation, MeetingTime, Repeats};
use pulse_core::views::MessageView;
use pulse_core::{AttachmentId, EmailAddress, MessageId, Timestamp};

use crate::i18n::Strings;
use crate::view::format::{bubble_time, date, local, weekday};
use crate::view::timeline::TimelineItem;

/// The invitations found in the calendar files of a conversation. A file not
/// in it is a file like any other.
pub type Invitations = HashMap<AttachmentId, Invitation>;

/// A meeting on a bubble. No `Debug`: it is mail.
#[derive(Clone, PartialEq, Eq)]
pub struct MeetingView {
    /// The message, and the calendar file in it.
    pub file: (MessageId, AttachmentId),
    /// What it is called.
    pub title: String,
    /// When it is, in the user's time zone.
    pub when: String,
    /// How it is repeated.
    pub repeats: Option<&'static str>,
    /// That the time may be another one than the user's clock will show.
    pub time_note: Option<&'static str>,
    /// Where it is.
    pub place: Option<String>,
    /// Who invites, as the file says.
    pub organizer: Option<String>,
    /// That it is cancelled, or that a newer message says otherwise. There is
    /// nothing to put in a calendar then.
    pub over: Option<&'static str>,
}

/// An invitation, with what decides whether another one replaces it.
struct Sent<'a> {
    message: MessageId,
    file: AttachmentId,
    from: &'a EmailAddress,
    invitation: &'a Invitation,
}

/// Puts a card in place of each file of `messages` that is in `invitations`,
/// on their bubbles in `items`. Some senders add the same invitation twice:
/// that is one card.
pub fn fill(
    items: &mut [TimelineItem],
    messages: &[MessageView],
    invitations: &Invitations,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) {
    if invitations.is_empty() {
        return;
    }
    let sent = sent(messages, invitations);
    for item in items {
        let TimelineItem::Message(bubble) = item else {
            continue;
        };
        let own = |sent: &&Sent<'_>| sent.message == bubble.id;
        for (at, one) in sent.iter().enumerate().filter(|(_, sent)| own(sent)) {
            bubble.files.retain(|file| file.id != one.file);
            // Of those that read the same, the one with the highest number.
            let rank = |at: usize| (sent[at].invitation.sequence, Reverse(at));
            let better = sent.iter().enumerate().any(|(other_at, other)| {
                own(&other)
                    && other.invitation.says_the_same(one.invitation)
                    && rank(other_at) > rank(at)
            });
            if better {
                continue;
            }
            let replaced = is_replaced(&sent, at);
            bubble.meetings.push(card(one, replaced, now, tz, s));
        }
    }
}

/// The invitations in the order of `messages`; not those on their way out,
/// whose files show how much of them is sent.
fn sent<'a>(messages: &'a [MessageView], invitations: &'a Invitations) -> Vec<Sent<'a>> {
    let messages = messages.iter().filter(|view| view.outbox.is_none());
    messages
        .map(|view| &view.message)
        .flat_map(|message| {
            message.attachments.iter().filter_map(|file| {
                Some(Sent {
                    message: message.id,
                    file: file.id,
                    from: &message.from.address,
                    invitation: invitations.get(&file.id)?,
                })
            })
        })
        .collect()
}

/// Whether another of `sent` makes the one `at` out of date. Only its sender
/// can: in a thread, anybody else could call off a meeting that is not theirs.
fn is_replaced(sent: &[Sent<'_>], at: usize) -> bool {
    let one = &sent[at];
    sent.iter().enumerate().any(|(other_at, other)| {
        other.from == one.from && other.invitation.replaces(one.invitation, other_at > at)
    })
}

fn card(
    sent: &Sent<'_>,
    replaced: bool,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> MeetingView {
    let invitation = sent.invitation;
    let unknown_zone = matches!(invitation.time, MeetingTime::UnknownZone { .. });
    let organizer = invitation.organizer.as_ref();
    MeetingView {
        file: (sent.message, sent.file),
        title: invitation
            .title
            .clone()
            .unwrap_or_else(|| s.meeting.to_owned()),
        when: when(invitation.time, now, tz, s),
        repeats: invitation.repeats.map(|repeats| match repeats {
            Repeats::Daily => s.meeting_daily,
            Repeats::Weekly => s.meeting_weekly,
            Repeats::Monthly => s.meeting_monthly,
            Repeats::Yearly => s.meeting_yearly,
            Repeats::Otherwise => s.meeting_repeats,
        }),
        time_note: unknown_zone.then_some(s.meeting_unknown_zone),
        place: invitation.place.clone(),
        organizer: organizer.map(|by| match &by.name {
            // The address too: a name can be made up.
            Some(name) => (s.meeting_from)(&format!("{name} ({})", by.address)),
            None => (s.meeting_from)(by.address.as_str()),
        }),
        over: if invitation.cancelled {
            Some(s.meeting_cancelled)
        } else {
            replaced.then_some(s.meeting_changed)
        },
    }
}

/// `Thu, 7 Jan, 15:00–16:00`, `Fri, 8 Jan, all day`, and with both
/// dates if it ends on another day. From midnight to midnight is whole days.
fn when(time: MeetingTime, now: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    let (start, end, tz, clock) = match time {
        MeetingTime::Moments { start, end } => (start, end, tz, true),
        MeetingTime::UnknownZone { start, end } => (start, end, &TimeZone::UTC, true),
        MeetingTime::Days { first, last } => (first, last, &TimeZone::UTC, false),
    };
    let midnight = |at| local(at, tz).time() == Time::midnight();
    let whole_days = clock && start < end && midnight(start) && midnight(end);
    let (end, clock) = if whole_days {
        (Timestamp::from_millis(end.as_millis() - 1), false)
    } else {
        (end, clock)
    };
    let day = |at| format!("{}, {}", weekday(at, tz, s), date(at, now, tz, s));
    let one_day = local(start, tz).date() == local(end, tz).date();
    let (from, to) = (bubble_time(start, tz), bubble_time(end, tz));
    match (one_day, clock) {
        (true, true) if start == end => format!("{}, {from}", day(start)),
        (true, true) => format!("{}, {from}–{to}", day(start)),
        (true, false) => format!("{}, {}", day(start), s.meeting_all_day),
        (false, true) => format!("{}, {from} – {}, {to}", day(start), day(end)),
        (false, false) => format!("{} – {}", day(start), day(end)),
    }
}

#[cfg(test)]
#[path = "meetings_tests.rs"]
mod tests;
