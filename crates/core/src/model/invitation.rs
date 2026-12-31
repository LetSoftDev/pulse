//! Meeting invitations in mail (iCalendar, RFC 5545 and 6047; ADR 0035).

use std::fmt;
use std::sync::Arc;

use super::AttachmentMeta;
use crate::{Mailbox, Timestamp};

/// The largest file read as an invitation (1 MiB). Invitations are
/// downloaded without asking; anything larger waits for the user, as a file.
pub const MAX_INVITATION_BYTES: u64 = 1024 * 1024;

/// A meeting somebody invites to, changes or cancels.
///
/// `Debug` shows only the shape: the rest is mail.
#[derive(Clone, PartialEq, Eq)]
pub struct Invitation {
    /// The meeting's own identifier, the same in every message about it.
    pub uid: String,
    /// Which date of a repeated meeting it is about, as the sender wrote it;
    /// `None` for the whole meeting.
    pub occurrence: Option<String>,
    /// Grows with every change the organizer makes.
    pub sequence: u32,
    /// The meeting does not take place.
    pub cancelled: bool,
    /// What it is called, on one line.
    pub title: Option<String>,
    /// Where it is, on one line.
    pub place: Option<String>,
    /// Who invites, as the file says: nobody checked it.
    pub organizer: Option<Mailbox>,
    /// When it is; of a repeated meeting, the first time.
    pub time: MeetingTime,
    /// How it is repeated.
    pub repeats: Option<Repeats>,
    /// The meeting for a calendar app: a file written anew, with nothing in
    /// it that alarms, runs, loads or answers.
    pub file: Arc<[u8]>,
}

/// When a meeting is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeetingTime {
    /// From one moment to another (which may be the same).
    Moments {
        /// When it begins.
        start: Timestamp,
        /// When it ends.
        end: Timestamp,
    },
    /// Whole days, wherever the reader is; each as its midnight in UTC.
    Days {
        /// The first day.
        first: Timestamp,
        /// The last day.
        last: Timestamp,
    },
    /// The time on a clock in a zone the file does not name or explain; read
    /// as if that clock showed UTC.
    UnknownZone {
        /// When it begins.
        start: Timestamp,
        /// When it ends.
        end: Timestamp,
    },
}

/// How a meeting is repeated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeats {
    /// Every day.
    Daily,
    /// Once a week.
    Weekly,
    /// Once a month.
    Monthly,
    /// Once a year.
    Yearly,
    /// By a rule the words above do not fit.
    Otherwise,
}

impl Invitation {
    /// Whether this one, from the same sender, makes `earlier` out of date:
    /// it has a higher number, even if the card reads the same (the change may
    /// be when a series ends); or the same number, but it stands `after`
    /// `earlier` in the chat and says something else.
    #[must_use]
    pub fn replaces(&self, earlier: &Self, after: bool) -> bool {
        let whole_is_off = self.cancelled && self.occurrence.is_none();
        self.uid == earlier.uid
            && (self.occurrence == earlier.occurrence || whole_is_off)
            && (self.sequence > earlier.sequence
                || self.sequence == earlier.sequence && after && !self.says_the_same(earlier))
    }

    /// Whether the reader learns the same from both.
    #[must_use]
    pub fn says_the_same(&self, other: &Self) -> bool {
        self.uid == other.uid
            && self.occurrence == other.occurrence
            && self.cancelled == other.cancelled
            && self.title == other.title
            && self.place == other.place
            && self.organizer == other.organizer
            && self.time == other.time
            && self.repeats == other.repeats
    }
}

impl fmt::Debug for Invitation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Invitation")
            .field("sequence", &self.sequence)
            .field("cancelled", &self.cancelled)
            .field("repeats", &self.repeats)
            .field("file", &self.file.len())
            .finish_non_exhaustive()
    }
}

impl AttachmentMeta {
    /// Whether the chat looks for an invitation in it: a calendar file of at
    /// most [`MAX_INVITATION_BYTES`]. It may still turn out to be something
    /// else.
    #[must_use]
    pub fn is_invitation(&self) -> bool {
        let calendar = match self.mime_type.to_ascii_lowercase().as_str() {
            "text/calendar" | "application/ics" => true,
            "application/octet-stream" => self
                .file_name
                .rsplit_once('.')
                .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("ics")),
            _ => false,
        };
        calendar && self.size <= MAX_INVITATION_BYTES
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EmailAddress;

    fn invitation(sequence: u32) -> Invitation {
        let organizer = EmailAddress::parse("anna@pulse.example").unwrap();
        Invitation {
            uid: "secret-uid".into(),
            occurrence: None,
            sequence,
            cancelled: false,
            title: Some("Secret plan".into()),
            place: Some("Secret room".into()),
            organizer: Some(Mailbox::new(organizer, Some("Anna".into()))),
            time: MeetingTime::Moments {
                start: Timestamp::from_millis(1_000),
                end: Timestamp::from_millis(2_000),
            },
            repeats: None,
            file: b"secret file".as_slice().into(),
        }
    }

    fn moved(sequence: u32) -> Invitation {
        Invitation {
            place: Some("Another room".into()),
            ..invitation(sequence)
        }
    }

    #[test]
    fn a_later_change_replaces_an_invitation() {
        assert!(moved(1).replaces(&invitation(0), true));
        assert!(
            moved(1).replaces(&invitation(0), false),
            "the number decides, not the place in the chat"
        );
        assert!(!moved(0).replaces(&invitation(1), true));
        assert!(moved(0).replaces(&invitation(0), true));
        assert!(!moved(0).replaces(&invitation(0), false));
    }

    #[test]
    fn the_same_again_replaces_nothing() {
        assert!(!invitation(1).replaces(&invitation(1), true));
    }

    /// A series that now ends, or skips a date, has the same words.
    #[test]
    fn a_higher_number_is_a_change_though_the_card_reads_the_same() {
        assert!(invitation(1).replaces(&invitation(0), true));
        assert!(!invitation(0).replaces(&invitation(1), true));
    }

    #[test]
    fn another_meeting_or_date_is_left_alone() {
        let mut other = moved(1);
        other.uid = "another".into();
        assert!(!other.replaces(&invitation(0), true));

        let mut one_date = moved(1);
        one_date.occurrence = Some("20270107T140000Z".into());
        assert!(!one_date.replaces(&invitation(0), true));
        assert!(!moved(2).replaces(&one_date, true));
    }

    #[test]
    fn cancelling_a_repeated_meeting_cancels_each_date() {
        let mut one_date = moved(0);
        one_date.occurrence = Some("20270107T140000Z".into());
        let mut cancelled = invitation(1);
        cancelled.cancelled = true;
        assert!(cancelled.replaces(&one_date, true));
    }

    #[test]
    fn calendar_files_of_a_sane_size_are_looked_into() {
        let is = |mime_type: &str, file_name: &str, size| {
            let meta = AttachmentMeta {
                part_path: "2".into(),
                file_name: file_name.into(),
                mime_type: mime_type.into(),
                size,
            };
            meta.is_invitation()
        };
        assert!(is("text/calendar", "attachment", 900));
        assert!(is("Application/ICS", "invite.ics", MAX_INVITATION_BYTES));
        assert!(is("application/octet-stream", "Invite.ICS", 900));
        assert!(!is("application/octet-stream", "ics", 900));
        assert!(!is("application/pdf", "invite.ics", 900));
        assert!(!is("text/calendar", "a.ics", MAX_INVITATION_BYTES + 1));
    }

    #[test]
    fn debug_hides_the_meeting() {
        let debug = format!("{:?}", invitation(3)).to_lowercase();
        assert!(debug.contains("sequence: 3"), "{debug}");
        assert!(
            !debug.contains("secret") && !debug.contains("anna"),
            "{debug}"
        );
    }
}
