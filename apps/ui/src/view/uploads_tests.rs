//! How much of each file of a message is sent.

use jiff::tz::TimeZone;
use pulse_core::Timestamp;
use pulse_core::model::{Attachment, AttachmentMeta};

use super::*;
use crate::i18n::{EN, RU};
use crate::preview::fixtures::with_job;
use crate::view::test_support::message;
use crate::view::timeline::{FileView, build};

const DATE: Timestamp = Timestamp::from_millis(0);

/// A message of the user's with files of `sizes`, its job in `state`.
fn outgoing(sizes: &[u64], state: OutboxState) -> MessageView {
    let mut view = message("out@pulse.example", DATE, true);
    let id = view.message.id;
    view.message.attachments = sizes
        .iter()
        .map(|size| {
            let meta = AttachmentMeta {
                part_path: "2".into(),
                file_name: "Signed.pdf".into(),
                mime_type: "application/pdf".into(),
                size: *size,
            };
            Attachment::from_meta(meta, id)
        })
        .collect();
    with_job(view, state)
}

/// The files of `view` with `sent` of its message reported.
fn files(view: &MessageView, sent: Option<Sent>, s: &'static Strings) -> Vec<FileView> {
    let messages = std::slice::from_ref(view);
    let mut items = build(messages, None, DATE, &TimeZone::UTC, s);
    let job = view.outbox.as_ref().unwrap().id;
    let uploads = sent.map(|sent| (job, sent)).into_iter().collect();
    fill(&mut items, messages, &uploads, s);
    items
        .into_iter()
        .find_map(|item| match item {
            TimelineItem::Message(bubble) => Some(bubble.files),
            _ => None,
        })
        .unwrap()
}

fn percents(files: &[FileView]) -> Vec<Option<u8>> {
    files
        .iter()
        .map(|file| file.upload.and_then(|upload| upload.percent))
        .collect()
}

#[test]
fn a_file_shows_how_much_of_it_is_sent() {
    let view = outgoing(&[3_400_000], OutboxState::Sending);
    let half = Some(Sent {
        sent: 2_700_000,
        total: 4_600_000,
    });
    let shown = files(&view, half, &EN);
    assert_eq!(shown[0].size, "2 of 3.4 MB");
    assert_eq!(percents(&shown), [Some(58)]);
    assert!(shown[0].upload.unwrap().stoppable);
    assert_eq!(files(&view, half, &RU)[0].size, "2 из 3,4 МБ");
}

/// The message is one stream: the first file is through before the second
/// starts.
#[test]
fn files_fill_one_after_another() {
    let view = outgoing(&[1_000_000, 3_000_000], OutboxState::Sending);
    let sent = Some(Sent { sent: 2, total: 4 });
    let shown = files(&view, sent, &EN);
    assert_eq!(percents(&shown), [Some(100), Some(33)]);
    assert!(shown.iter().all(|file| file.upload.unwrap().stoppable));
}

#[test]
fn a_complete_message_can_no_longer_be_stopped() {
    let view = outgoing(&[1_000_000], OutboxState::Sending);
    let shown = files(&view, Some(Sent { sent: 4, total: 4 }), &EN);
    assert!(!shown[0].upload.unwrap().stoppable);
    assert_eq!(percents(&shown), [Some(100)]);
}

/// Waiting for the network: no bar, but it can be taken back.
#[test]
fn a_waiting_message_has_no_bar_and_can_be_stopped() {
    let view = outgoing(&[1_000_000], OutboxState::Queued);
    let shown = files(&view, None, &EN);
    assert_eq!(shown[0].size, "1.0 MB");
    assert_eq!(percents(&shown), [None]);
    assert!(shown[0].upload.unwrap().stoppable);
}

#[test]
fn a_send_that_ended_shows_plain_files() {
    for state in [OutboxState::Failed, OutboxState::Uncertain] {
        let view = outgoing(&[1_000_000], state);
        assert!(files(&view, None, &EN)[0].upload.is_none(), "{state:?}");
    }
}
