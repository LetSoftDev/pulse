use pulse_core::model::{Attachment, AttachmentMeta, OutboxState, ProviderKind, SendOutcome};

use super::*;
use crate::i18n::EN;
use crate::preview::fixtures::with_job;
use crate::view::test_support::message;

fn tz() -> TimeZone {
    TimeZone::UTC
}

/// 2026-12-16 at `hh:mm` UTC, plus `day_offset` days.
fn at(day_offset: i64, hh: i64, mm: i64) -> Timestamp {
    Timestamp::from_millis((1_797_379_200 + day_offset * 86_400 + hh * 3_600 + mm * 60) * 1_000)
}

fn bubbles(items: &[TimelineItem]) -> Vec<&BubbleView> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Message(bubble) => Some(&**bubble),
            _ => None,
        })
        .collect()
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
fn quoted_mail_is_offered_only_when_nothing_else_shows_it() {
    let quoting = |header: &str, parent: &str, text: &str, quoted: &str| {
        let mut reply = message(header, at(0, 9, 0), false);
        reply.message.in_reply_to = Some(parent.into());
        reply.message.body_text = text.into();
        reply.message.quoted_text = Some(quoted.into());
        reply
    };
    let page = [
        message("parent@x.example", at(0, 8, 0), true),
        quoting("a@x.example", "parent@x.example", "Fine", "> Friday?"),
        quoting("b@x.example", "older@x.example", "Fine", "> Monday?\n"),
        quoting("c@x.example", "parent@x.example", "", "> Friday?"),
        quoting("d@x.example", "older@x.example", "Fine", "\n"),
    ];
    let items = build(&page, None, at(0, 12, 0), &tz(), &EN);
    let quoted: Vec<_> = bubbles(&items)
        .iter()
        .map(|bubble| bubble.quoted_text.as_deref())
        .collect();
    let shown_by_the_quote = None;
    let blank = None;
    assert_eq!(
        quoted,
        [
            None,
            shown_by_the_quote,
            Some("> Monday?"),
            Some("> Friday?"),
            blank
        ]
    );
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
    assert!(!bubbles[0].can_reply && bubbles[0].star.is_none());
}

/// A failure without a reason leaves the user guessing, and "sending" for
/// hours is no answer (FR-04).
#[test]
fn a_message_that_did_not_go_out_says_why() {
    let mut failed = with_job(
        message("f@x.example", at(0, 8, 0), true),
        OutboxState::Failed,
    );
    let mut waiting = with_job(
        message("w@x.example", at(0, 9, 0), true),
        OutboxState::Queued,
    );
    let says = |view: &mut MessageView, text: &str| {
        view.outbox.as_mut().unwrap().last_error = Some(text.to_owned());
    };
    says(&mut failed, "552 message too big");
    says(&mut waiting, "network error: timeout");
    let items = build(&[failed, waiting], None, at(0, 12, 0), &tz(), &EN);
    let bubbles = bubbles(&items);
    assert_eq!(
        bubbles[0].problem_reason.as_deref(),
        Some("Reason: 552 message too big")
    );
    assert_eq!(
        bubbles[1].time_line,
        format!("09:00, {}", EN.status_waiting)
    );
    assert_eq!(bubbles[1].problem_reason, None);
}

/// The core's own words are for the log; the user learns what to do.
#[test]
fn a_message_stopped_for_a_key_says_so() {
    let mut view = with_job(
        message("k@x.example", at(0, 8, 0), true),
        OutboxState::Queued,
    );
    view.outbox.as_mut().unwrap().stop_for_key().unwrap();
    let items = build(&[view], None, at(0, 12, 0), &tz(), &EN);
    let bubble = &bubbles(&items)[0];
    assert_eq!(
        bubble.problem_reason.as_deref(),
        Some(EN.not_sent_key_changed)
    );
    assert!(matches!(bubble.problem, Some(SendProblem::Failed(_))));
}

/// *Send later*: when it goes out matters, not when it was written.
#[test]
fn a_message_for_later_says_when_and_then_why_not() {
    let scheduled = |state| {
        let mut view = with_job(message("l@x.example", at(0, 8, 0), true), state);
        view.outbox.as_mut().unwrap().send_at = Some(at(1, 9, 0));
        view
    };
    let now = at(0, 12, 0);
    let waiting = scheduled(OutboxState::Queued);
    let mut missed = scheduled(OutboxState::Queued);
    missed.outbox.as_mut().unwrap().miss().unwrap();
    let items = build(&[waiting.clone(), missed], None, now, &tz(), &EN);
    let bubbles = bubbles(&items);
    let when = moment(at(1, 9, 0), now, &tz(), &EN);
    assert_eq!(bubbles[0].time_line, format!("Goes out {when}"));
    assert!(bubbles[0].cancel.is_some() && !bubbles[0].can_reply);
    assert!(bubbles[0].star.is_none(), "no copy on a server yet");
    assert_eq!(
        bubbles[1].problem_reason.as_deref(),
        Some(EN.send_later_missed)
    );
    assert!(matches!(bubbles[1].problem, Some(SendProblem::Failed(_))));

    let items = build(&[waiting], None, at(1, 9, 0), &tz(), &EN);
    let due = &self::bubbles(&items)[0].time_line;
    assert_eq!(due, &format!("08:00, {}", EN.status_sending));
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
    let bubbles = bubbles(&items);
    let lines: Vec<_> = bubbles
        .iter()
        .map(|bubble| (bubble.time_line.as_str(), bubble.status))
        .collect();
    assert_eq!(
        lines,
        [
            ("08:00, sending", MessageStatus::Sending),
            ("09:05, sent", MessageStatus::Sent),
            ("10:00", MessageStatus::Received),
        ]
    );
}

#[test]
fn only_a_send_that_has_not_begun_can_be_cancelled() {
    let cancel = |state| {
        let view = with_job(message("c@x.example", at(0, 8, 0), true), state);
        let job = view.outbox.as_ref().map(|job| job.id);
        let items = build(&[view], None, at(0, 12, 0), &tz(), &EN);
        bubbles(&items)[0].cancel.map(|id| Some(id) == job)
    };
    assert_eq!(cancel(OutboxState::Queued), Some(true));
    for begun in [
        OutboxState::Sending,
        OutboxState::Accepted,
        OutboxState::Failed,
        OutboxState::Uncertain,
    ] {
        assert_eq!(cancel(begun), None, "{begun:?}");
    }
}

#[test]
fn a_message_that_may_have_arrived_cannot_be_taken_back_when_sent_again() {
    let mut view = with_job(
        message("c@x.example", at(0, 8, 0), true),
        OutboxState::Sending,
    );
    let job = view.outbox.as_mut().unwrap();
    let lost = SendOutcome::Unknown("eof".into());
    job.record_outcome(lost, at(0, 8, 1), ProviderKind::Generic)
        .unwrap();
    job.retry_by_user(at(0, 8, 2)).unwrap();
    let items = build(&[view], None, at(0, 12, 0), &tz(), &EN);
    assert_eq!(bubbles(&items)[0].cancel, None);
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

#[test]
fn a_forwarded_message_shows_its_typed_text_over_a_card() {
    let mut forward = message("f@x.example", at(0, 9, 0), false);
    forward.message.body_text = "FYI\n\n---------- Forwarded message ---------\n\
        From: Karol <karol@pulse.example>\nDate: Wed\n\nKeys at the desk\n"
        .into();
    let plain = message("p@x.example", at(0, 9, 5), false);
    let items = build(&[forward, plain], None, at(0, 12, 0), &tz(), &EN);
    let bubbles = bubbles(&items);
    assert_eq!(bubbles[0].text, "FYI");
    let card = bubbles[0].forwarded.as_ref();
    assert_eq!(card.map(|card| card.author.as_str()), Some("Karol"));
    assert_eq!(
        card.map(|card| card.text.as_str()),
        Some("Keys at the desk")
    );
    assert!(bubbles[1].forwarded.is_none());
}
