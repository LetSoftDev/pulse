//! Hostile structure must never crash the process or stall it (threat
//! model: "hostile MIME"). A stack overflow aborts the whole app, and the
//! sync engine would hit the same message again at every start.
//!
//! Each case runs on a thread with a 2 MiB stack, the size of a tokio
//! `spawn_blocking` thread, which is where callers run the codec. The
//! cases are every construction that overflowed the stack with
//! `mail-parser` 0.11, at a size far beyond what that needed (a few
//! hundred kilobytes).

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

mod hostile;

use std::time::{Duration, Instant};

use pulse_core::Timestamp;
use pulse_mime::{
    MAX_BODY_TEXT_BYTES, MAX_MESSAGE_BYTES, MimeError, attachment_content, html_to_text,
    parse_message,
};

/// Unencoded constructions: 4 MiB of nesting or repetition.
const PLAIN_BYTES: usize = 4 * 1024 * 1024;

/// Encoded constructions: 0.11 decoded and parsed them again at every
/// level, in memory that grew with the square of the size; 128 KiB of
/// quoted-printable took it 600 MB.
const ENCODED_BYTES: usize = 128 * 1024;

/// Generous for a debug build on a slow CI machine; a release build takes
/// a fraction of a second.
const TIME_LIMIT: Duration = Duration::from_secs(20);

/// Parses `raw` and reads its first part on a thread with the stack of a
/// `spawn_blocking` thread, within [`TIME_LIMIT`]. The message must read:
/// the parser keeps what lies beyond its limits as an unparsed part.
fn reads_on_a_small_stack(name: &'static str, raw: Vec<u8>) {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || {
            let started = Instant::now();
            let message = parse_message(&raw, Timestamp::from_millis(0));
            assert!(message.is_ok(), "{name}: {message:?}");
            let content = attachment_content(&raw, "1");
            assert!(
                !matches!(content, Err(MimeError::TooLarge | MimeError::NotAMessage)),
                "{name}: {content:?}"
            );
            let elapsed = started.elapsed();
            assert!(elapsed < TIME_LIMIT, "{name}: {elapsed:?}");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn deep_unencoded_nesting_reads() {
    for name in hostile::PLAIN {
        reads_on_a_small_stack(name, hostile::construction(name, PLAIN_BYTES));
    }
}

#[test]
fn wide_structures_read() {
    for name in hostile::WIDE {
        reads_on_a_small_stack(name, hostile::construction(name, PLAIN_BYTES));
    }
}

#[test]
fn deep_encoded_nesting_reads() {
    for name in hostile::ENCODED {
        reads_on_a_small_stack(name, hostile::construction(name, ENCODED_BYTES));
    }
}

#[test]
fn messages_over_the_size_limit_are_refused() {
    let mut raw = b"From: anna@pulse.example\r\n\r\n".to_vec();
    raw.resize(MAX_MESSAGE_BYTES + 1, b'x');
    assert!(matches!(
        parse_message(&raw, Timestamp::from_millis(0)),
        Err(MimeError::TooLarge)
    ));
    assert!(matches!(
        attachment_content(&raw, "1"),
        Err(MimeError::TooLarge)
    ));
}

/// Nesting deeper than the parser opens still lists what it can: an
/// attached message at the top stays one attachment however deep it goes.
#[test]
fn moderate_nesting_still_parses() {
    let message = parse_message(
        &hostile::construction("rfc822", 4 * 1024),
        Timestamp::from_millis(0),
    )
    .unwrap();
    assert_eq!(message.attachments.len(), 1);
    assert_eq!(message.attachments[0].mime_type, "message/rfc822");
}

/// HTML constructions: 256 KiB, a size at which the converter used
/// before (`html2text`, below 512 KiB) wrote hundreds of megabytes, and
/// sixteen times that.
const HTML_SMALL: usize = 256 * 1024;
const HTML_LARGE: usize = 16 * HTML_SMALL;

/// Every message is read, and its HTML becomes text, in time linear in its
/// size: an HTML parser took 82 s over 2 MiB of these and `html2text` wrote
/// 205 MB of text from 200 KiB, so ingest uses neither. Sixteen times the
/// HTML may take at most three times sixteen times as long (at least
/// 50 ms, below which timing is noise), and never [`TIME_LIMIT`]: a ratio,
/// so a slow machine does not fail it, of the fastest of [`RUNS`] runs, so
/// a run slowed by the tests running beside it does not either. The text
/// is never longer than the HTML, and the stored body is capped.
#[test]
fn html_mail_reads_in_linear_time() {
    for name in hostile::html::HTML {
        let small = reads_html_mail(name, HTML_SMALL);
        let large = reads_html_mail(name, HTML_LARGE);
        let linear = (small * 16).max(Duration::from_millis(50));
        assert!(
            large <= linear * 3 && large < TIME_LIMIT,
            "{name}: {small:?} at {HTML_SMALL} bytes, {large:?} at {HTML_LARGE}"
        );
    }
}

/// How many times each size is read; the fastest run counts.
const RUNS: usize = 3;

/// The fastest of [`RUNS`] readings of the `name` HTML mail of `bytes`, on
/// a thread with the stack of a `spawn_blocking` thread; checks what each
/// reading gives.
fn reads_html_mail(name: &'static str, bytes: usize) -> Duration {
    let (raw, html) = hostile::html::html_mail(name, bytes);
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || {
            (0..RUNS)
                .map(|_| {
                    let started = Instant::now();
                    let message = parse_message(&raw, Timestamp::from_millis(0)).unwrap();
                    let text = html_to_text(&html);
                    let elapsed = started.elapsed();
                    assert!(text.len() <= html.len(), "{name}: {} bytes", text.len());
                    let stored = message.body_text.len()
                        + message.quoted_text.as_ref().map_or(0, String::len);
                    assert!(stored <= MAX_BODY_TEXT_BYTES + 8, "{name}: {stored} bytes");
                    elapsed
                })
                .min()
                .unwrap_or(Duration::MAX)
        })
        .unwrap()
        .join()
        .unwrap_or_else(|_| panic!("{name} at {bytes} bytes"))
}

/// The margin: every construction also reads on an eighth of that stack,
/// so the stack a message needs does not grow with its nesting.
#[test]
fn an_eighth_of_the_stack_is_enough() {
    let cases = hostile::PLAIN
        .iter()
        .chain(&hostile::WIDE)
        .map(|name| (*name, PLAIN_BYTES))
        .chain(hostile::ENCODED.iter().map(|name| (*name, ENCODED_BYTES)));
    for (name, bytes) in cases {
        let raw = hostile::construction(name, bytes);
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                parse_message(&raw, Timestamp::from_millis(0)).unwrap();
                let _ = attachment_content(&raw, "1");
            })
            .unwrap()
            .join()
            .unwrap_or_else(|_| panic!("{name}"));
    }
}
