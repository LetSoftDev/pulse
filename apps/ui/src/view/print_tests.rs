use pulse_core::model::{Attachment, AttachmentMeta, CleanHtml};
use pulse_core::{EmailAddress, Timestamp};

use super::super::original::{CSP_ALLOWED, CSP_BLOCKED};
use super::super::test_support;
use super::*;
use crate::i18n::{EN, RU};

/// 29 December 2026, 08:00 UTC.
const DATE: Timestamp = Timestamp::from_millis(1_798_531_200_000);

fn mailbox(name: Option<&str>, address: &str) -> Mailbox {
    let address = EmailAddress::parse(address).unwrap_or_else(|error| panic!("{error:?}"));
    Mailbox::new(address, name.map(str::to_owned))
}

fn budget() -> Message {
    let mut mail = test_support::message("b@pulse.example", DATE, false).message;
    mail.from = mailbox(Some("Anna <3"), "anna@pulse.example");
    mail.to = vec![
        mailbox(None, "ben@pulse.example"),
        mailbox(Some("Vera"), "vera@pulse.example"),
    ];
    mail.subject = Some("Budget <b>2027</b>".into());
    mail.body_text = "Hi,\nis 1 < 2 & </div> right?".into();
    mail
}

fn html(body: &str) -> OriginalView {
    OriginalView::Html(CleanHtml::new(body.to_owned(), 0))
}

#[test]
fn a_message_is_printed_with_who_when_and_its_files() {
    let mut mail = budget();
    let meta = AttachmentMeta {
        part_path: "2".into(),
        file_name: "plan & costs.pdf".into(),
        mime_type: "application/pdf".into(),
        size: 9,
    };
    mail.attachments = vec![Attachment::from_meta(meta, mail.id)];
    mail.quoted_text = Some("> earlier".into());
    let page = message(&mail, &TimeZone::UTC, &EN);
    for part in [
        "<title>Budget &lt;b&gt;2027&lt;/b&gt;</title>",
        "<b>From:</b> <bdi>Anna &lt;3 &lt;anna@pulse.example&gt;</bdi>",
        "<b>To:</b> <bdi>ben@pulse.example, Vera &lt;vera@pulse.example&gt;</bdi>",
        "<b>Date:</b> <bdi>29 Dec 2026, 08:00</bdi>",
        "<b>Files:</b> <bdi>plan &amp; costs.pdf</bdi>",
        "Hi,\nis 1 &lt; 2 &amp; &lt;/div&gt; right?</div>",
        "&gt; earlier</div>",
        CSP_BLOCKED,
    ] {
        assert!(page.contains(part), "{part} in {page}");
    }
    assert!(!page.contains("Cc:"), "nobody got a copy: {page}");
    let russian = message(&mail, &TimeZone::UTC, &RU);
    assert!(russian.contains("<b>Кому:</b>"), "{russian}");
}

/// Paper is given to others.
#[test]
fn blind_copies_are_not_printed() {
    let mut mail = budget();
    mail.cc = vec![mailbox(None, "open@pulse.example")];
    mail.bcc = vec![mailbox(None, "hidden@pulse.example")];
    for page in [
        message(&mail, &TimeZone::UTC, &EN),
        original(
            &mail,
            (&html("<p>Hi</p>"), RemoteImages::Blocked),
            &TimeZone::UTC,
            &EN,
        )
        .unwrap_or_default(),
    ] {
        assert!(
            page.contains("<b>Cc:</b> <bdi>open@pulse.example</bdi>"),
            "{page}"
        );
        assert!(!page.contains("hidden@pulse.example"), "{page}");
    }
}

#[test]
fn an_original_keeps_its_layout_and_the_choice_for_its_images() {
    let mail = budget();
    let layout = "<table bgcolor=\"navy\"><tr><td>Hi</td></tr></table>";
    let page =
        |images| original(&mail, (&html(layout), images), &TimeZone::UTC, &EN).unwrap_or_default();
    let blocked = page(RemoteImages::Blocked);
    assert!(
        blocked.ends_with(&format!("{layout}</body></html>")),
        "{blocked}"
    );
    assert!(blocked.contains(CSP_BLOCKED), "{blocked}");
    assert!(
        blocked.contains("print-color-adjust:exact"),
        "a dark table keeps its colour: {blocked}"
    );
    assert!(page(RemoteImages::Allowed).contains(CSP_ALLOWED));
}

#[test]
fn an_original_that_shows_nothing_is_not_printed() {
    let shown = (&OriginalView::Omitted, RemoteImages::Blocked);
    assert!(original(&budget(), shown, &TimeZone::UTC, &EN).is_none());
}

#[test]
fn a_message_without_a_subject_says_so() {
    let mut mail = budget();
    mail.subject = Some("  ".into());
    let page = message(&mail, &TimeZone::UTC, &EN);
    assert!(page.contains("<title>No subject</title>"), "{page}");
}
