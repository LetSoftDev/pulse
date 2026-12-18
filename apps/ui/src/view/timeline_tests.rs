use pulse_core::model::{Attachment, AttachmentMeta, OutboxJob, OutboxState};
use pulse_core::{AccountId, BlobId, ConversationId, EmailAddress, Mailbox};

use super::*;
use crate::i18n::EN;

fn tz() -> TimeZone {
    TimeZone::UTC
}

/// 2026-12-16 at `hh:mm` UTC, plus `day_offset` days.
fn at(day_offset: i64, hh: i64, mm: i64) -> Timestamp {
    Timestamp::from_millis((1_797_379_200 + day_offset * 86_400 + hh * 3_600 + mm * 60) * 1_000)
}

fn message(header: &str, date: Timestamp, outgoing: bool) -> MessageView {
    let conversation = ConversationId::new();
    let mut message = pulse_core::model::Message {
        id: MessageId::new(),
        account_id: AccountId::new(),
        conversation_id: conversation,
        message_id_header: header.to_owned(),
        in_reply_to: None,
        references: Vec::new(),
        direction: if outgoing {
            Direction::Outgoing
        } else {
            Direction::Incoming
        },
        kind: pulse_core::model::MessageKind::Direct,
        status: if outgoing {
            MessageStatus::Sent
        } else {
            MessageStatus::Received
        },
        from: Mailbox::new(
            EmailAddress::parse("anna@pulse.example").unwrap_or_else(|_| panic!()),
            Some("Anna".into()),
        ),
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        date,
        subject: None,
        body_text: format!("Text of {header}\nsecond line"),
        quoted_text: None,
        body_html: None,
        html_omitted: false,
        partial: false,
        seen: true,
        attachments: Vec::new(),
    };
    message.seen = true;
    MessageView {
        message,
        outbox: None,
    }
}

fn bubbles(items: &[TimelineItem]) -> Vec<&BubbleView> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Message(bubble) => Some(bubble),
            _ => None,
        })
        .collect()
}

fn with_job(mut view: MessageView, state: OutboxState) -> MessageView {
    let mut job = OutboxJob::new(
        view.message.account_id,
        view.message.conversation_id,
        view.message.id,
        view.message.message_id_header.clone(),
        BlobId::new(),
        view.message.date,
    );
    job.state = state;
    view.message.status = job.message_status();
    view.outbox = Some(job);
    view
}

#[test]
fn day_separators_split_local_days() {
    let page = [
        message("a@x.example", at(-1, 23, 50), false),
        message("b@x.example", at(0, 0, 10), false),
        message("c@x.example", at(0, 9, 0), true),
    ];
    let items = build(&page, None, at(0, 12, 0), &tz(), &EN);
    let days: Vec<_> = items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Day(day) => Some(day.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(days, ["Yesterday", "Today"]);
    assert_eq!(items.len(), 5);
    assert!(matches!(items[0], TimelineItem::Day(_)));
    assert!(matches!(items[2], TimelineItem::Day(_)));
}

#[test]
fn the_new_marker_precedes_the_first_unread() {
    let mut page = [
        message("a@x.example", at(0, 8, 0), false),
        message("b@x.example", at(0, 9, 0), false),
        message("c@x.example", at(0, 10, 0), false),
    ];
    page[1].message.seen = false;
    page[2].message.seen = false;
    let new_from = first_unread(&page);
    assert_eq!(new_from, Some(page[1].message.id));
    let items = build(&page, new_from, at(0, 12, 0), &tz(), &EN);
    let new_at = items.iter().position(|item| *item == TimelineItem::New);
    assert_eq!(new_at, Some(2), "day, a, New, b, c");
}

#[test]
fn a_reply_quotes_the_message_on_the_page() {
    let parent = message("parent@x.example", at(0, 8, 0), false);
    let mut reply = message("reply@x.example", at(0, 9, 0), true);
    reply.message.in_reply_to = Some("parent@x.example".into());
    let mut answer = message("answer@x.example", at(0, 10, 0), false);
    answer.message.in_reply_to = Some("reply@x.example".into());
    let page = [parent, reply, answer];
    let items = build(&page, None, at(0, 12, 0), &tz(), &EN);
    let bubbles = bubbles(&items);
    let quote = bubbles[1]
        .quote
        .clone()
        .unwrap_or_else(|| panic!("a quote"));
    assert_eq!(quote.author, "Anna");
    assert_eq!(quote.text, "Text of parent@x.example");
    let own = bubbles[2]
        .quote
        .clone()
        .unwrap_or_else(|| panic!("a quote"));
    assert_eq!(own.author, "You");
}

#[test]
fn a_reply_to_a_message_not_on_the_page_has_no_quote() {
    let mut reply = message("reply@x.example", at(0, 9, 0), false);
    reply.message.in_reply_to = Some("older@x.example".into());
    let items = build(&[reply], None, at(0, 12, 0), &tz(), &EN);
    assert!(bubbles(&items)[0].quote.is_none());
}

#[test]
fn failed_and_uncertain_outgoing_messages_carry_their_job() {
    let failed = with_job(
        message("f@x.example", at(0, 8, 0), true),
        OutboxState::Failed,
    );
    let uncertain = with_job(
        message("u@x.example", at(0, 9, 0), true),
        OutboxState::Uncertain,
    );
    let (failed_job, uncertain_job) = (
        failed.outbox.as_ref().map(|job| job.id),
        uncertain.outbox.as_ref().map(|job| job.id),
    );
    let items = build(&[failed, uncertain], None, at(0, 12, 0), &tz(), &EN);
    let bubbles = bubbles(&items);
    assert_eq!(
        bubbles[0].problem.map(Some),
        Some(failed_job.map(SendProblem::Failed))
    );
    assert_eq!(
        bubbles[1].problem.map(Some),
        Some(uncertain_job.map(SendProblem::Uncertain))
    );
    assert_eq!(bubbles[0].time_line, "08:00", "the problem row says it");
    assert!(!bubbles[0].can_reply);
}

#[test]
fn sent_and_sending_time_lines() {
    let sending = with_job(
        message("s@x.example", at(0, 8, 0), true),
        OutboxState::Queued,
    );
    let sent = message("t@x.example", at(0, 9, 5), true);
    let received = message("r@x.example", at(0, 10, 0), false);
    let items = build(&[sending, sent, received], None, at(0, 12, 0), &tz(), &EN);
    let lines: Vec<_> = bubbles(&items)
        .iter()
        .map(|bubble| bubble.time_line.clone())
        .collect();
    assert_eq!(lines, ["08:00, sending", "09:05, sent", "10:00"]);
}

#[test]
fn incoming_files_are_listed_with_size_and_badge() {
    let mut view = message("f@x.example", at(0, 8, 0), false);
    view.message.attachments.push(Attachment::from_meta(
        AttachmentMeta {
            part_path: "2".into(),
            file_name: "Contract.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 655_360,
        },
        view.message.id,
    ));
    let items = build(&[view], None, at(0, 12, 0), &tz(), &EN);
    let files = &bubbles(&items)[0].files;
    assert_eq!(files.len(), 1);
    assert_eq!(
        (
            files[0].name.as_str(),
            files[0].size.as_str(),
            files[0].badge.as_str()
        ),
        ("Contract.pdf", "655 KB", "PDF")
    );
}
