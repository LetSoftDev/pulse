//! Writes the budgeted tree (`html_tree.rs`) back out as HTML, with
//! `html5ever`'s serializer: well-formed, escaped, and at most a given
//! length, so `ammonia` only ever parses bounded, well-formed HTML.

use std::io;

use html5ever::serialize::{Serialize, SerializeOpts, Serializer, TraversalScope, serialize};

use crate::html_tree::{Tree, Visit};

/// The HTML of what the parser put in the root `<html>` element (a
/// fragment, as `ammonia` parses it), or `None` if it is over
/// `max_bytes`.
pub(crate) fn to_html(tree: &Tree, max_bytes: usize) -> Option<String> {
    let mut out = Bounded {
        bytes: Vec::new(),
        max: max_bytes,
    };
    let opts = SerializeOpts {
        traversal_scope: TraversalScope::ChildrenOnly(None),
        // As the tree was parsed (and as `ammonia` parses): the text of a
        // `<noscript>` is text there, so it must be escaped here.
        scripting_enabled: false,
        ..SerializeOpts::default()
    };
    serialize(&mut out, &Html(tree), opts).ok()?;
    String::from_utf8(out.bytes).ok()
}

/// The tree's HTML fragment, for `html5ever`'s serializer.
struct Html<'a>(&'a Tree);

impl Serialize for Html<'_> {
    fn serialize<S: Serializer>(&self, out: &mut S, _: TraversalScope) -> io::Result<()> {
        self.0.walk(|visit| match visit {
            Visit::Start(name, attrs) => {
                let attrs = attrs.iter().map(|attr| (&attr.name, &attr.value[..]));
                out.start_elem(name.clone(), attrs)
            }
            Visit::Text(text) => out.write_text(text),
            Visit::End(name) => out.end_elem(name.clone()),
        })
    }
}

/// A writer that fails once more than `max` bytes are written.
struct Bounded {
    bytes: Vec<u8>,
    max: usize,
}

impl io::Write for Bounded {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.bytes.len() + buf.len() > self.max {
            return Err(io::Error::other("the HTML is longer than allowed"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html_tree::tests::{element, rooted};

    #[test]
    fn deep_trees_need_no_recursion_and_long_html_is_refused() {
        let (mut tree, mut parent) = rooted();
        for _ in 0..200_000 {
            let child = element(&mut tree, "div");
            tree.append(parent, child);
            parent = child;
        }
        let html = to_html(&tree, usize::MAX).unwrap();
        assert_eq!(html.len(), 200_000 * "<div></div>".len());
        assert_eq!(to_html(&tree, html.len()), Some(html.clone()));
        assert_eq!(to_html(&tree, html.len() - 1), None);
    }

    #[test]
    fn text_and_attributes_are_escaped_and_void_elements_left_open() {
        let (mut tree, root) = rooted();
        let p = element(&mut tree, "p");
        let br = element(&mut tree, "br");
        tree.append(root, p);
        tree.append_text(p, "a<b>&\u{a0}\"".into());
        tree.append(p, br);
        assert_eq!(
            to_html(&tree, usize::MAX).as_deref(),
            Some("<p>a&lt;b&gt;&amp;&nbsp;\"<br></p>")
        );
    }

    /// Written with scripting enabled, the text would come out raw and
    /// be markup when parsed again.
    #[test]
    fn noscript_text_stays_text() {
        let (mut tree, root) = rooted();
        let noscript = element(&mut tree, "noscript");
        tree.append(root, noscript);
        tree.append_text(noscript, "<img src=x>".into());
        assert_eq!(
            to_html(&tree, usize::MAX).as_deref(),
            Some("<noscript>&lt;img src=x&gt;</noscript>")
        );
    }
}
