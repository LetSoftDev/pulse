//! What `ammonia`'s own parse of the written-out HTML will compare, so
//! that it can be charged to the budget before `ammonia` runs.
//!
//! The written-out HTML is well-formed, so `html5ever` parses it again
//! without copying anything; but every copy of a formatting element that
//! our parse made silently is a start tag there, and for each formatting
//! start tag `html5ever` compares the new element with every entry of its
//! list of formatting elements since the last marker, sorting the
//! attributes of each pair with the same name. One 70 KiB message whose
//! 50 open `<b>` tags (300 attributes each) were copied into 60 blocks
//! took 57 ms to build and 1.8 s to clean.
//!
//! Counted here, from the tree, per formatting element: one unit per
//! entry of the list, plus their attributes and its own for each entry,
//! which bounds the comparisons from above. The list is followed as
//! `html5ever` keeps it: an element is added when it opens and removed
//! when it closes; a marker starts a new list, dropped when the marker
//! closes; and the "Noah's Ark" clause keeps at most three identical
//! entries (same name and attributes), so deeply nested identical tags
//! (unclosed `<font size=2>`) cost little.

use std::collections::HashMap;
use std::convert::Infallible;
use std::hash::{BuildHasher, RandomState};

use html5ever::{Attribute, LocalName, QualName, local_name, ns};

use crate::html_tree::{Tree, Visit};

/// Formatting elements: the ones the parser copies and compares.
const FORMATTING: &[LocalName] = &[
    local_name!("a"),
    local_name!("b"),
    local_name!("big"),
    local_name!("code"),
    local_name!("em"),
    local_name!("font"),
    local_name!("i"),
    local_name!("nobr"),
    local_name!("s"),
    local_name!("small"),
    local_name!("strike"),
    local_name!("strong"),
    local_name!("tt"),
    local_name!("u"),
];

/// Elements that put a marker in the list of formatting elements, so the
/// comparisons inside them stop there.
const MARKERS: &[LocalName] = &[
    local_name!("applet"),
    local_name!("caption"),
    local_name!("marquee"),
    local_name!("object"),
    local_name!("td"),
    local_name!("template"),
    local_name!("th"),
];

/// Identical entries the list keeps at most.
const NOAHS_ARK: usize = 3;

/// The list of formatting elements since the last marker.
#[derive(Default)]
struct List {
    entries: usize,
    attributes: usize,
    /// Entries per identity (a hash of the name and sorted attributes).
    identical: HashMap<u64, usize>,
}

/// An element the walk is inside of.
enum Opened {
    /// A marker, with the list from before it.
    Marker(List),
    /// A formatting element: its identity and attribute count.
    Formatting(u64, usize),
    Other,
}

/// An upper bound of the comparisons parsing the tree's HTML makes.
pub(crate) fn reparse_work(tree: &Tree) -> usize {
    let hasher = RandomState::new();
    let (mut work, mut list, mut opened) = (0usize, List::default(), Vec::new());
    let Ok(()) = tree.walk(|visit| {
        match visit {
            Visit::Start(name, attrs) => opened.push(match kind(name) {
                Kind::Marker => Opened::Marker(std::mem::take(&mut list)),
                Kind::Formatting => {
                    let own = attrs.len();
                    let compared = list.entries.saturating_mul(1 + own);
                    work = work.saturating_add(compared.saturating_add(list.attributes));
                    let identity = identity(&hasher, name, attrs);
                    let count = list.identical.entry(identity).or_default();
                    // At the limit, the earliest identical entry goes.
                    if *count < NOAHS_ARK {
                        *count += 1;
                        list.entries += 1;
                        list.attributes += own;
                    }
                    Opened::Formatting(identity, own)
                }
                Kind::Other => Opened::Other,
            }),
            Visit::End(_) => match opened.pop() {
                Some(Opened::Marker(before)) => list = before,
                Some(Opened::Formatting(identity, own)) => {
                    // The innermost identical elements are the ones in the
                    // list, and elements close innermost first.
                    if let Some(count) = list.identical.get_mut(&identity).filter(|c| **c > 0) {
                        *count -= 1;
                        list.entries -= 1;
                        list.attributes -= own;
                    }
                }
                Some(Opened::Other) | None => {}
            },
            Visit::Text(_) => {}
        }
        Ok::<(), Infallible>(())
    });
    work
}

enum Kind {
    Marker,
    Formatting,
    Other,
}

fn kind(name: &QualName) -> Kind {
    if name.ns != ns!(html) {
        Kind::Other
    } else if MARKERS.contains(&name.local) {
        Kind::Marker
    } else if FORMATTING.contains(&name.local) {
        Kind::Formatting
    } else {
        Kind::Other
    }
}

/// A hash of the name and the attributes in sorted order: equal for
/// elements the parser counts as identical.
fn identity(hasher: &RandomState, name: &QualName, attrs: &[Attribute]) -> u64 {
    let mut sorted: Vec<&Attribute> = attrs.iter().collect();
    sorted.sort();
    let pairs: Vec<(&QualName, &str)> = sorted
        .iter()
        .map(|attr| (&attr.name, &attr.value[..]))
        .collect();
    hasher.hash_one((&name.local, pairs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html_budget::tree_of;

    fn work(html: &str) -> usize {
        reparse_work(&tree_of(html))
    }

    #[test]
    fn nested_formatting_is_counted() {
        assert_eq!(work("<p>plain <b>bold</b> <i>italic</i></p>"), 0);
        // The second `b` is compared with the first, the third with both.
        assert_eq!(work("<b><b><b>x"), 1 + 2);
        // At most three identical entries: then three per element.
        assert_eq!(work(&"<b>".repeat(10)), 1 + 2 + 3 * 7);
        assert_eq!(work(&"<b>x</b>".repeat(10)), 0);
        // Attributes count for each comparison: 1 + 1 for the second
        // (one element, its own attribute), then 2 + 2 × 1 + 1.
        assert_eq!(work("<b id=1><b id=2><b>x"), 2 + 5);
    }

    #[test]
    fn markers_and_closed_elements_end_the_comparisons() {
        assert_eq!(work("<b><table><tr><td><b><b>x"), 1);
        assert_eq!(work("<b>x</b><b>y</b><b>z</b>"), 0);
        assert_eq!(work("<svg><b><b>x</b></b></svg>"), 1);
        // Closing the inner ones leaves the outer ones out of the list.
        let inner_closed = format!("{}</b></b><b>", "<b>".repeat(5));
        assert_eq!(work(&inner_closed), 1 + 2 + 3 + 3 + 1);
    }

    /// The copies made after each closed block are compared again in
    /// every block.
    #[test]
    fn copies_are_counted_in_every_block() {
        let open: String = (0..10).map(|i| format!("<b id={i}>")).collect();
        let html = format!("<div>{open}</div>{}", "<div>x</div>".repeat(5));
        let per_block: usize = (0..10).map(|d| d * 2 + d).sum();
        assert_eq!(work(&html), 6 * per_block);
    }
}
