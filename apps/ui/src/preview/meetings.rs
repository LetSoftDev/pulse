//! The invitations screen of the gallery: a meeting and its change, one that
//! is cancelled, one with little known, and one the user sent.

use std::collections::HashMap;

use pulse_core::Mailbox;
use pulse_core::model::{Attachment, AttachmentMeta, Invitation, MeetingTime, Repeats};

use super::fixtures::{NOW, address, at, message, zone};
use crate::i18n::Strings;
use crate::view::meetings::fill;
use crate::view::timeline::{TimelineItem, build};

/// A weekly meeting on Thursday afternoon.
fn viewing() -> Invitation {
    Invitation {
        uid: "viewing".into(),
        occurrence: None,
        sequence: 0,
        cancelled: false,
        title: Some("Planning the move".into()),
        place: Some("Long Lane 4, second floor".into()),
        organizer: Some(Mailbox::new(
            address("anna@pulse.example"),
            Some("Anna Novak".into()),
        )),
        time: MeetingTime::Moments {
            start: at(1, 15, 0),
            end: at(1, 16, 0),
        },
        repeats: Some(Repeats::Weekly),
        file: Vec::new().into(),
    }
}

pub(super) fn meetings_timeline(s: &Strings) -> Vec<TimelineItem> {
    let rows = [
        ("Shall we meet every week?", false, viewing()),
        (
            "Later is better for me",
            false,
            Invitation {
                sequence: 1,
                time: MeetingTime::Moments {
                    start: at(1, 17, 30),
                    end: at(1, 18, 0),
                },
                ..viewing()
            },
        ),
        (
            "",
            false,
            Invitation {
                uid: "weekend".into(),
                cancelled: true,
                title: Some("Weekend at the lake".into()),
                place: None,
                time: MeetingTime::Days {
                    first: at(3, 1, 0),
                    last: at(4, 1, 0),
                },
                repeats: None,
                ..viewing()
            },
        ),
        (
            "",
            false,
            Invitation {
                uid: "unknown".into(),
                title: None,
                place: None,
                organizer: None,
                time: MeetingTime::UnknownZone {
                    start: at(5, 10, 0),
                    end: at(5, 10, 0),
                },
                repeats: None,
                ..viewing()
            },
        ),
        (
            "The keys, at last",
            true,
            Invitation {
                uid: "keys".into(),
                title: Some("Handing over the keys".into()),
                organizer: Some(Mailbox::new(address("me@pulse.example"), None)),
                repeats: None,
                ..viewing()
            },
        ),
    ];
    let mut invitations = HashMap::new();
    let mut messages = Vec::new();
    for (minute, (text, outgoing, invitation)) in (2..).zip(rows) {
        let id = format!("m{minute}@pulse.example");
        let mut view = message(&id, text, at(0, 14, minute), outgoing);
        let meta = AttachmentMeta {
            part_path: "2".into(),
            file_name: "invite.ics".into(),
            mime_type: "text/calendar".into(),
            size: 900,
        };
        let file = Attachment::from_meta(meta, view.message.id);
        invitations.insert(file.id, invitation);
        view.message.attachments.push(file);
        messages.push(view);
    }
    let mut items = build(&messages, None, NOW, &zone(), s);
    fill(&mut items, &messages, &invitations, NOW, &zone(), s);
    items
}
