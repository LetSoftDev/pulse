//! The budget for building the HTML tree, and the parse that keeps to it.
//!
//! `ammonia` builds a whole tree with `html5ever` before it cleans it, and
//! some HTML makes that tree builder slow or huge for its size: its stack
//! walks are quadratic in the nesting; stray end tags, comments,
//! attribute values and `<script>` text let a document nest without
//! looking nested; formatting elements (`<b>`, `<font>`, …) left open are
//! copied, attributes and all, after every closed block (43 KiB made 4
//! million elements and 900 MB; one 100 KB `title` copied 4,000 times made
//! 500 MB); and every `<html a=…>` adds attributes to the root, which
//! `ammonia`'s tree does in quadratic time. No cheap check of the text
//! predicts this, so the HTML is parsed once into our own tree
//! (`html_tree.rs`) through a sink that charges this budget as it builds
//! (`html_sink.rs`), fed in small pieces so the time can be checked
//! between them. Within budget, what `ammonia`'s own parse of the result
//! will compare is charged too (`html_reparse.rs`), and the tree is
//! written back out as well-formed HTML of bounded size
//! (`html_write.rs`); only that goes to `ammonia`.
//!
//! The budget also bounds memory: the tree we build holds at most
//! [`MAX_HTML_ELEMENTS`] elements and [`MAX_HTML_MARKUP_BYTES`] of names
//! and attributes, and `ammonia`'s tree of the written-out HTML is no
//! larger. So no watchdog is needed; [`MAX_HTML_PARSE_TIME`] bounds the
//! CPU.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{ParseOpts, QualName, local_name, ns, parse_fragment};

use crate::html_reparse::reparse_work;
use crate::html_sink::BudgetedSink;
use crate::html_tree::Tree;
use crate::html_write::{Written, to_html};

/// The most elements the tree may get, copies included. A 300 KiB
/// newsletter has about 6,000; at this limit cleaning takes about 50 MB.
pub const MAX_HTML_ELEMENTS: usize = 200_000;

/// The most bytes of element names and attributes the tree may get,
/// copies included, and the longest the HTML written from the tree may
/// be. A 2 MiB message needs at most about twice its size of either.
pub const MAX_HTML_MARKUP_BYTES: usize = 16 * 1024 * 1024;

/// The most tree work besides making elements: one unit per attribute
/// already on an element that more attributes are added to (repeated
/// `<html>` and `<body>` tags), per attribute added, per node moved by
/// the tree builder's adoption agency, and per comparison `ammonia`'s
/// parse of the written-out HTML will make. Ordinary mail needs a few
/// hundred.
pub const MAX_HTML_TREE_WORK: usize = 1_000_000;

/// The longest building the tree may take. Cleaning then parses the
/// written-out HTML again, so the user waits about twice this at most.
/// Measured, not predicted: the same HTML may be refused on a slower
/// machine.
pub const MAX_HTML_PARSE_TIME: Duration = Duration::from_secs(1);

/// Bytes fed to the parser between checks; small enough that one piece
/// cannot take long (a piece has at most 128 tags).
const PIECE_BYTES: usize = 256;

/// Why HTML was not written out. Holds no mail content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum HtmlRefused {
    /// Building its tree passed the budget: too many elements, too much
    /// markup or tree work, or too long.
    #[error("the HTML is too complex to show")]
    TooComplex,
}

/// The limits of one parse; tests use other ones.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    elements: usize,
    markup_bytes: usize,
    html_bytes: usize,
    work: usize,
    time: Duration,
}

impl Limits {
    /// The limits HTML is shown within.
    pub(crate) const DEFAULT: Self = Self {
        elements: MAX_HTML_ELEMENTS,
        markup_bytes: MAX_HTML_MARKUP_BYTES,
        html_bytes: MAX_HTML_MARKUP_BYTES,
        work: MAX_HTML_TREE_WORK,
        time: MAX_HTML_PARSE_TIME,
    };
}

#[cfg(test)]
impl Limits {
    /// No limits at all.
    pub(crate) const UNLIMITED: Self = Self {
        elements: usize::MAX,
        markup_bytes: usize::MAX,
        html_bytes: usize::MAX,
        work: usize::MAX,
        time: Duration::MAX,
    };

    /// The default limits without the time limit, so that what refuses
    /// is the budget alone, however slow the machine.
    pub(crate) const UNTIMED: Self = Self {
        time: Duration::MAX,
        ..Self::DEFAULT
    };
}

/// What the tree has used so far; spent for good once any limit is passed.
#[derive(Debug)]
pub(crate) struct Budget {
    limits: Limits,
    elements: Cell<usize>,
    markup_bytes: Cell<usize>,
    work: Cell<usize>,
    spent: Cell<bool>,
}

impl Budget {
    fn new(limits: Limits) -> Self {
        Self {
            limits,
            elements: Cell::new(0),
            markup_bytes: Cell::new(0),
            work: Cell::new(0),
            spent: Cell::new(false),
        }
    }

    /// Charges one element of `markup_bytes`; whether it fits.
    pub fn charge_element(&self, markup_bytes: usize) -> bool {
        self.charge(&self.elements, 1, self.limits.elements) && self.charge_markup(markup_bytes)
    }

    /// Charges bytes of names and attributes; whether they fit.
    pub fn charge_markup(&self, bytes: usize) -> bool {
        self.charge(&self.markup_bytes, bytes, self.limits.markup_bytes)
    }

    /// Charges tree work; whether it fits.
    pub fn charge_work(&self, work: usize) -> bool {
        self.charge(&self.work, work, self.limits.work)
    }

    /// Whether a limit was passed.
    pub fn is_spent(&self) -> bool {
        self.spent.get()
    }

    /// Everything charged, in one unit: elements, markup bytes and work.
    #[cfg(test)]
    fn charged(&self) -> usize {
        self.elements.get() + self.markup_bytes.get() + self.work.get()
    }

    fn charge(&self, used: &Cell<usize>, amount: usize, limit: usize) -> bool {
        used.set(used.get().saturating_add(amount));
        if used.get() > limit {
            self.spent.set(true);
        }
        !self.spent.get()
    }
}

/// Parses `html` as `ammonia` does (a fragment in a `<div>`) and writes
/// it back out, well-formed; refuses with [`HtmlRefused::TooComplex`] as
/// soon as building the tree passes [`MAX_HTML_ELEMENTS`],
/// [`MAX_HTML_MARKUP_BYTES`], [`MAX_HTML_TREE_WORK`] or
/// [`MAX_HTML_PARSE_TIME`]. Comments, processing instructions and
/// `<template>` contents are left out, as `ammonia` leaves them out, and so
/// are tracking pictures, which are counted.
pub(crate) fn bounded_html(html: &str) -> Result<Written, HtmlRefused> {
    bounded_html_within(html, Limits::DEFAULT)
}

/// [`bounded_html`] within `limits`.
pub(crate) fn bounded_html_within(html: &str, limits: Limits) -> Result<Written, HtmlRefused> {
    write_within(html, &Rc::new(Budget::new(limits)))
}

/// [`bounded_html_within`], and everything its budget was charged.
#[cfg(test)]
pub(crate) fn charged_within(html: &str, limits: Limits) -> Result<(Written, usize), HtmlRefused> {
    let budget = Rc::new(Budget::new(limits));
    let html = write_within(html, &budget)?;
    Ok((html, budget.charged()))
}

fn write_within(html: &str, budget: &Rc<Budget>) -> Result<Written, HtmlRefused> {
    let tree = build(html, budget)?;
    if !budget.charge_work(reparse_work(&tree)) {
        return Err(HtmlRefused::TooComplex);
    }
    to_html(&tree, budget.limits.html_bytes).ok_or(HtmlRefused::TooComplex)
}

/// Builds the tree of `html` within `budget`.
fn build(html: &str, budget: &Rc<Budget>) -> Result<Tree, HtmlRefused> {
    let started = Instant::now();
    let sink = BudgetedSink::new(Rc::clone(budget));
    let context = QualName::new(None, ns!(html), local_name!("div"));
    let mut parser = parse_fragment(sink, ParseOpts::default(), context, Vec::new(), false);
    let mut rest = html;
    while !rest.is_empty() {
        let piece = piece_of(rest);
        rest = &rest[piece.len()..];
        parser.process(StrTendril::from_slice(piece));
        if budget.is_spent() || started.elapsed() > budget.limits.time {
            return Err(HtmlRefused::TooComplex);
        }
    }
    parser.finish()
}

/// The first [`PIECE_BYTES`] of `text`, or a little less, ending on a
/// character boundary.
fn piece_of(text: &str) -> &str {
    let mut end = PIECE_BYTES.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The tree of `html`, with no limits (for tests).
#[cfg(test)]
pub(crate) fn tree_of(html: &str) -> Tree {
    build(html, &Rc::new(Budget::new(Limits::UNLIMITED))).expect("no limits")
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNLIMITED: Limits = Limits::UNLIMITED;

    fn written(result: Result<Written, HtmlRefused>) -> Result<String, HtmlRefused> {
        result.map(|written| written.html)
    }

    /// Formatting elements left open are made again after every closed
    /// block: `k` of them and `c` blocks make `k × c` elements.
    fn reopened(k: usize, c: usize) -> String {
        let open: String = (0..k).map(|i| format!("<b id={i}>")).collect();
        format!("<div>{open}</div>{}", "<div>x</div>".repeat(c))
    }

    #[test]
    fn html_is_written_back_well_formed() {
        let html = "<p>a<b>b<i>c</p>d<!-- note --><table><td>e</table><br>";
        assert_eq!(
            written(bounded_html(html)).as_deref(),
            Ok(
                "<p>a<b>b<i>c</i></b></p><b><i>d<table><tbody><tr><td>e</td></tr></tbody></table><br></i></b>"
            )
        );
    }

    /// Fragment parsing makes two elements of its own (`<html>` and the
    /// `<div>` context), then one per element of the HTML.
    #[test]
    fn elements_are_counted_as_the_parser_makes_them() {
        let four = Limits {
            elements: 4,
            ..UNLIMITED
        };
        assert!(bounded_html_within("<p>a<b>b</b></p>", four).is_ok());
        assert_eq!(
            bounded_html_within("<p>a<b>b</b><i>c</i></p>", four),
            Err(HtmlRefused::TooComplex)
        );
        // 100 formatting elements reopened in 100 blocks: about 10,000
        // elements from 2 KiB.
        let html = reopened(100, 100);
        assert!(html.len() < 2_500);
        let limit = |elements| Limits {
            elements,
            ..UNLIMITED
        };
        assert_eq!(
            bounded_html_within(&html, limit(10_000)),
            Err(HtmlRefused::TooComplex)
        );
        assert!(bounded_html_within(&html, limit(10_400)).is_ok());
    }

    /// Copies of a formatting element carry its attributes; they are
    /// counted as made.
    #[test]
    fn copied_attributes_are_counted() {
        let html = format!(
            "<div><b title=\"{}\"></div>{}",
            "A".repeat(1_000),
            "<div>x</div>".repeat(100)
        );
        let limit = |markup_bytes| Limits {
            markup_bytes,
            ..UNLIMITED
        };
        // `html` and `div` twice (the context and the first block), then
        // `b` with its title, then a `div` and a copy of `b` per block.
        let needed = 4 + 3 + 3 + 6 + 1_000 + 100 * (3 + 6 + 1_000);
        assert_eq!(
            bounded_html_within(&html, limit(needed - 1)),
            Err(HtmlRefused::TooComplex)
        );
        assert!(bounded_html_within(&html, limit(needed)).is_ok());
    }

    /// Each `<html a=…>` adds its attribute to the root after the ones
    /// already there are compared.
    #[test]
    fn attributes_added_to_the_root_are_charged() {
        let html: String = (0..100).map(|i| format!("<html a{i}>")).collect();
        let limit = |work| Limits { work, ..UNLIMITED };
        let needed: usize = (1..=100).sum();
        assert_eq!(
            bounded_html_within(&html, limit(needed - 1)),
            Err(HtmlRefused::TooComplex)
        );
        assert!(bounded_html_within(&html, limit(needed)).is_ok());
    }

    /// The adoption agency moves the children of a block into a copy of
    /// the formatting element closed around it.
    #[test]
    fn moved_children_are_charged() {
        let html = format!("<b><div>{}</b>", "<span></span>".repeat(10));
        let limit = |work| Limits { work, ..UNLIMITED };
        assert_eq!(
            bounded_html_within(&html, limit(9)),
            Err(HtmlRefused::TooComplex)
        );
        assert!(bounded_html_within(&html, limit(10)).is_ok());
    }

    /// What `ammonia`'s parse will compare is charged before writing out.
    #[test]
    fn the_reparse_is_charged() {
        let html = "<b><b><b>x";
        let limit = |work| Limits { work, ..UNLIMITED };
        assert_eq!(
            bounded_html_within(html, limit(2)),
            Err(HtmlRefused::TooComplex)
        );
        assert!(bounded_html_within(html, limit(3)).is_ok());
    }

    #[test]
    fn written_out_html_is_limited() {
        let html = "&".repeat(1_000);
        let limit = |html_bytes| Limits {
            html_bytes,
            ..UNLIMITED
        };
        assert_eq!(
            bounded_html_within(&html, limit(4_999)),
            Err(HtmlRefused::TooComplex)
        );
        assert_eq!(
            written(bounded_html_within(&html, limit(5_000))),
            Ok("&amp;".repeat(1_000))
        );
    }

    #[test]
    fn slow_html_is_refused_in_time() {
        let html = "<div></b>".repeat(20_000);
        let no_time = Limits {
            time: Duration::ZERO,
            ..UNLIMITED
        };
        assert_eq!(
            bounded_html_within(&html, no_time),
            Err(HtmlRefused::TooComplex)
        );
    }

    #[test]
    fn pieces_end_on_character_boundaries() {
        let text = format!("{}é", "a".repeat(PIECE_BYTES - 1));
        assert_eq!(piece_of(&text).len(), PIECE_BYTES - 1);
        assert_eq!(piece_of("é"), "é");
    }
}
