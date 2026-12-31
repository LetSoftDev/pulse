//! Hostile HTML, and the tests that bound what showing it costs: the
//! constructions that made `html5ever`'s tree builder, or `ammonia`'s
//! parse of our written-out HTML, slow or huge for their size.
//!
//! Tests that must refuse run without the time limit, so that what
//! refuses is the budget itself, on any machine; the 20 s bounds are
//! generous because this crate builds at opt-level 0 in tests.

use std::time::{Duration, Instant};

use pulse_core::model::{EmbeddedImages, RemoteImages};

use crate::html_budget::{HtmlRefused, Limits, bounded_html, bounded_html_within, charged_within};
use crate::image_urls::ImageUrls;
use crate::sanitize::{clean_with, clean_written};
use crate::{MAX_HTML_BYTES, MAX_HTML_MARKUP_BYTES, html_to_text};

/// The HTML constructions of the ingest limit tests (`tests/limits.rs`).
#[path = "../tests/hostile/html.rs"]
#[allow(dead_code, reason = "`html_mail` is for the ingest tests")]
mod ingest;

/// A user-visible bound, far above what the budget allows in a release
/// build.
const SLOW: Duration = Duration::from_secs(20);

/// The image policy for a message without pictures of its own.
fn images(remote: RemoteImages) -> ImageUrls {
    ImageUrls::new(remote, EmbeddedImages::default())
}

/// `unit` repeated after `head` up to `bytes`.
fn fill(head: &str, unit: &str, bytes: usize) -> String {
    let mut html = head.to_owned();
    html.push_str(&unit.repeat(bytes.saturating_sub(head.len()) / unit.len()));
    html
}

/// `k` formatting elements with `attrs` extra attributes each, left
/// open, then `c` blocks: the parser copies all `k` into every block.
fn reopened(k: usize, attrs: usize, c: usize) -> String {
    let extra: String = (0..attrs).map(|i| format!(" a{i}")).collect();
    let open: String = (0..k).map(|i| format!("<b id={i}{extra}>")).collect();
    format!("<div>{open}</div>{}", "<div>x</div>".repeat(c))
}

/// A 100 KB `title` on an open `<b>`, copied into every block.
fn copied_title() -> String {
    let title = format!("<div><b title=\"{}\"></div>", "A".repeat(100_000));
    format!("{title}{}", "<div>x</div>".repeat(4_700))
}

/// Attributes added to the root again and again.
fn root_attributes() -> String {
    (0..50_000).map(|i| format!("<html a{i}>")).collect()
}

/// HTML that grows when parsed: each must be refused.
fn amplifying() -> Vec<(&'static str, String)> {
    vec![
        // 43 KiB made 4 million elements and 900 MB.
        ("reopened", reopened(2_000, 0, 2_000)),
        // 156 KiB made 470 MB of output and 950 MB of memory.
        ("copied title", copied_title()),
        // Quadratic in `ammonia`'s tree: 623 KiB took 53 s.
        ("root attributes", root_attributes()),
        // Cheap to build, 1.8 s for `ammonia` to parse again.
        ("reopened with attributes", reopened(50, 300, 60)),
    ]
}

/// Nesting that a count of open and end tags misses, and other
/// constructions with superlinear parse costs, filled to `bytes`.
fn nesting(bytes: usize) -> Vec<(&'static str, String)> {
    let b_ids: String = (0..)
        .map(|i| format!("<b id={i}>x"))
        .scan(0, |len, tag| {
            *len += tag.len();
            (*len <= bytes).then_some(tag)
        })
        .collect();
    let mut all: Vec<(&'static str, String)> = ingest::HTML
        .iter()
        .map(|&name| (name, ingest::html(name, bytes)))
        .collect();
    all.extend([
        ("distinct formatting", b_ids),
        ("adoption", fill("", "<b><div>x</b>", bytes)),
        (
            "nested links",
            fill("", "<a href=x><div><a href=y>z", bytes),
        ),
        (
            "forms in tables",
            fill("", "<table><form><tr><td><input>", bytes),
        ),
    ]);
    all
}

/// Ordinary and borderline HTML, filled to `bytes`.
fn ordinary(bytes: usize) -> Vec<(&'static str, String)> {
    let story = "<table><tr><td><a href=\"https://news.example/a\">News</a> text</td></tr></table>";
    vec![
        ("newsletter", fill("", story, bytes)),
        ("closed formatting", fill("", "<b>x</b>", bytes)),
        ("unclosed formatting", fill("", "<font size=2>x", bytes)),
        ("blocks in formatting", fill("", "<b><p>x</b>y", bytes)),
        ("tables", fill("", "<table><tr><td>x", bytes)),
        ("wide table", fill("<table><tr>", "<td>x</td>", bytes)),
        ("foster parenting", fill("<table>", "<i>x</i>", bytes)),
        ("entities", fill("", "&amp;&lt;\u{a0}\"", bytes)),
        ("svg", fill("<svg>", "<g><title>x</title></g>", bytes)),
        ("select", fill("<select>", "<option>x<optgroup>", bytes)),
        ("reopened a little", reopened(25, 0, 1_100)),
        ("reopened with some attributes", reopened(10, 50, 200)),
        ("reopened with many attributes", reopened(3, 1_000, 150)),
    ]
}

/// Refused by the budget alone, well within [`SLOW`].
fn assert_refused(name: &str, html: &str) {
    assert!(html.len() <= MAX_HTML_BYTES, "{name}");
    let started = Instant::now();
    let result = bounded_html_within(html, Limits::UNTIMED);
    assert_eq!(result, Err(HtmlRefused::TooComplex), "{name}");
    assert!(started.elapsed() < SLOW, "{name}: {:?}", started.elapsed());
}

#[test]
fn an_open_formatting_element_copied_into_every_block_is_refused() {
    assert_refused("copied title", &copied_title());
}

#[test]
fn repeated_html_attributes_are_refused() {
    assert_refused("root attributes", &root_attributes());
}

#[test]
fn reopened_distinct_formatting_elements_are_refused() {
    assert_refused("reopened", &reopened(2_000, 0, 2_000));
}

/// Cheap to build; refused for what `ammonia`'s parse would compare.
#[test]
fn copies_with_many_attributes_are_refused() {
    assert_refused("reopened with attributes", &reopened(50, 300, 60));
}

/// At the size limit, each is written out or refused within a bound a
/// user waits for, and what is written out is bounded.
#[test]
fn hostile_nesting_is_written_or_refused_in_bounded_time() {
    for (name, html) in nesting(MAX_HTML_BYTES) {
        let started = Instant::now();
        match bounded_html(&html) {
            Ok(written) => assert!(written.html.len() <= MAX_HTML_MARKUP_BYTES, "{name}"),
            Err(refused) => assert_eq!(refused, HtmlRefused::TooComplex, "{name}"),
        }
        let elapsed = started.elapsed();
        assert!(elapsed < SLOW, "{name}: {elapsed:?}");
    }
}

/// Parsing, writing and dropping a deep tree use no recursion: this runs
/// on an eighth of the stack of a `spawn_blocking` thread (2 MiB), as
/// `tests/limits.rs` does. `<span>` nests without the quadratic stack
/// walks `<div>` costs the tree builder (a `<p>` to close is looked for
/// in the whole stack), which would make this test slow, not deeper.
#[test]
fn deep_nesting_is_written_without_recursion() {
    let depth = 100_000;
    let html = format!("{}x", "<span>".repeat(depth));
    let written = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024 / 8)
        .spawn(move || bounded_html_within(&html, Limits::UNTIMED))
        .unwrap()
        .join()
        .unwrap()
        .unwrap();
    let expected = format!("{}x{}", "<span>".repeat(depth), "</span>".repeat(depth));
    assert_eq!(written.html, expected);
}

/// The whole clean, `ammonia` included, uses no recursion either.
#[test]
fn deep_nesting_is_cleaned_without_recursion() {
    let depth = 100_000;
    let html = format!("{}x", "<span>".repeat(depth));
    let clean = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024 / 8)
        .spawn(move || {
            clean_with(&html, images(RemoteImages::Blocked), |html| {
                bounded_html_within(html, Limits::UNTIMED)
            })
        })
        .unwrap()
        .join()
        .unwrap()
        .unwrap();
    let expected = format!("{}x{}", "<span>".repeat(depth), "</span>".repeat(depth));
    assert!(clean.html() == expected);
}

#[test]
fn comments_and_templates_are_dropped() {
    let html = "<p>a<!-- note --><template><b>hidden</b></template><?pi x?>b</p>\
                <template shadowrootmode=open><i>shadow</i></template>";
    assert_eq!(
        bounded_html(html).unwrap().html,
        "<p>a<template></template>b</p><template shadowrootmode=\"open\"></template>"
    );
}

/// A newsletter-like message keeps its text, and writing it out again
/// changes nothing.
#[test]
fn ordinary_mail_passes_unchanged_in_meaning() {
    let html = include_str!("../tests/fixtures/newsletter.html");
    let written = bounded_html_within(html, Limits::UNTIMED).unwrap().html;
    assert_eq!(html_to_text(&written), html_to_text(html));
    assert!(written.contains("<td style=\"padding:8px\">"));
    assert_eq!(
        bounded_html_within(&written, Limits::UNTIMED).unwrap().html,
        written
    );
}

#[test]
fn ordinary_html_is_written() {
    for (name, html) in ordinary(MAX_HTML_BYTES / 4) {
        assert!(
            bounded_html_within(&html, Limits::UNTIMED).is_ok(),
            "{name}"
        );
    }
}

/// [`ordinary_html_is_written`] within the time limit too, which only
/// a release build can be held to: run with
/// `cargo test --release -p pulse-mime -- --ignored`.
#[test]
#[ignore = "timing: meaningful in a release build only"]
fn ordinary_html_is_written_within_the_time_limit() {
    for (name, html) in ordinary(MAX_HTML_BYTES / 4) {
        assert!(bounded_html(&html).is_ok(), "{name}");
    }
}

/// Parsing the written-out HTML again, as `ammonia` will, costs no more
/// than a small multiple of what building it was charged, in the
/// budget's own units (elements, markup bytes and tree work, the reparse
/// charge included), for every corpus input that passes. Deterministic:
/// no time limit, no clock. (Measured: never more, and the parse gives
/// back the same HTML, so `ammonia` builds the tree that was budgeted.)
#[test]
fn cleaning_costs_a_small_multiple_of_building() {
    let bytes = 32 * 1024;
    let corpus = amplifying()
        .into_iter()
        .chain(nesting(bytes))
        .chain(ordinary(bytes))
        .chain([("reopened 100 × 1,000", reopened(100, 0, 1_000))]);
    let mut passed = 0;
    for (name, html) in corpus {
        let Ok((written, building)) = charged_within(&html, Limits::UNTIMED) else {
            continue;
        };
        let (again, reparsing) = charged_within(&written.html, Limits::UNLIMITED).unwrap();
        assert!(again == written, "{name}: parsed again, the HTML changed");
        assert!(
            reparsing <= 2 * building,
            "{name}: building was charged {building}, parsing again {reparsing}"
        );
        passed += 1;
    }
    assert!(passed > 20, "only {passed} inputs passed");
}

/// What [`cleaning_costs_a_small_multiple_of_building`] asserts in the
/// budget's units, in time: for every corpus input that passes,
/// `ammonia`'s clean of the written-out HTML takes at most 8 times as long
/// as building it did, or 50 ms. Meaningful in a release build only:
/// `cargo test --release -p pulse-mime -- --ignored`.
#[test]
#[ignore = "timing: meaningful in a release build only"]
fn cleaning_takes_a_small_multiple_of_building() {
    let bytes = 32 * 1024;
    let corpus = amplifying()
        .into_iter()
        .chain(nesting(bytes))
        .chain(ordinary(bytes))
        .chain([("reopened 100 × 1,000", reopened(100, 0, 1_000))]);
    for (name, html) in corpus {
        let started = Instant::now();
        let Ok(written) = bounded_html_within(&html, Limits::UNTIMED) else {
            continue;
        };
        let building = started.elapsed();
        let started = Instant::now();
        clean_written(&written, images(RemoteImages::Allowed));
        let cleaning = started.elapsed();
        let bound = (building * 8).max(Duration::from_millis(50));
        assert!(
            cleaning <= bound,
            "{name}: building took {building:?}, cleaning {cleaning:?}"
        );
    }
}
