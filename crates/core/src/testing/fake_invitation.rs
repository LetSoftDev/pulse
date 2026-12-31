//! The calendar files of [`FakeMimeCodec`](super::FakeMimeCodec): one line,
//! `meeting <uid> <sequence> <title>`, or `cancelled` in place of `meeting`.

use crate::model::{Invitation, MeetingTime};
use crate::{EmailAddress, Mailbox, Timestamp};

/// When every meeting of the fake begins, for an hour: 2027-01-07 14:00 UTC.
pub const MEETING_START: Timestamp = Timestamp::from_millis(1_799_330_400_000);

/// A calendar file the fake codec reads as an invitation from Anna.
#[must_use]
pub fn meeting(uid: &str, sequence: u32, title: &str) -> Vec<u8> {
    format!("meeting {uid} {sequence} {title}").into_bytes()
}

pub(super) fn read(content: &[u8]) -> Option<Invitation> {
    let text = std::str::from_utf8(content).ok()?;
    let mut words = text.splitn(4, ' ');
    let cancelled = match words.next()? {
        "meeting" => false,
        "cancelled" => true,
        _ => return None,
    };
    let organizer = EmailAddress::parse("anna@pulse.example").ok()?;
    Some(Invitation {
        uid: words.next()?.to_owned(),
        occurrence: None,
        sequence: words.next()?.parse().ok()?,
        cancelled,
        title: words.next().map(str::to_owned),
        place: None,
        organizer: Some(Mailbox::new(organizer, Some("Anna Novak".into()))),
        time: MeetingTime::Moments {
            start: MEETING_START,
            end: Timestamp::from_millis(MEETING_START.as_millis() + 3_600_000),
        },
        repeats: None,
        file: format!("copy of {text}").into_bytes().into(),
    })
}
