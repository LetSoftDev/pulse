//! A linear scan over the tags of HTML, for finding markup without
//! parsing it (quotes of replies, `html_quote.rs`). Comments and the
//! contents of `<script>` and `<style>` are skipped, and a `>` inside a
//! quoted attribute value does not end a tag. One pass, no allocation.

use std::ops::Range;

/// Elements whose contents are not markup.
const RAW_TEXT: &[&str] = &["script", "style"];

/// A start or end tag, as places in the scanned input (it holds no text,
/// so it can be debug-printed safely).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tag {
    /// From the tag's `<` to just past its `>` (or the input's end).
    pub span: Range<usize>,
    /// The tag's name.
    pub name: Range<usize>,
    /// Whether it is an end tag (`</name>`).
    pub closing: bool,
}

impl Tag {
    /// Whether the tag's name is `name` (lower case), in any case.
    pub fn is(&self, html: &str, name: &str) -> bool {
        html[self.name.clone()].eq_ignore_ascii_case(name)
    }

    /// The tag's attributes as (name, value) pairs, as written; a bare
    /// attribute has an empty value.
    pub fn attributes<'a>(&self, html: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        let text = &html[self.name.end..self.span.end];
        let mut at = 0;
        std::iter::from_fn(move || {
            let bytes = text.as_bytes();
            at += count(&bytes[at..], |b| b.is_ascii_whitespace() || b == b'/');
            let name_start = at;
            at += count(&bytes[at..], |b| {
                !b.is_ascii_whitespace() && !matches!(b, b'=' | b'>' | b'/')
            });
            if at == name_start {
                return None;
            }
            let name = &text[name_start..at];
            let blank = count(&bytes[at..], |b| b.is_ascii_whitespace());
            if bytes.get(at + blank) != Some(&b'=') {
                return Some((name, ""));
            }
            at += blank + 1;
            at += count(&bytes[at..], |b| b.is_ascii_whitespace());
            let value = match bytes.get(at) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let len = count(&bytes[at + 1..], |b| b != quote);
                    let value = &text[at + 1..at + 1 + len];
                    at = (at + len + 2).min(text.len());
                    value
                }
                _ => {
                    let len = count(&bytes[at..], |b| !b.is_ascii_whitespace() && b != b'>');
                    at += len;
                    &text[at - len..at]
                }
            };
            Some((name, value))
        })
    }
}

/// The tags of `html`, in order.
pub(crate) fn tags(html: &str) -> impl Iterator<Item = Tag> + '_ {
    let bytes = html.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        while let Some(offset) = html[at..].find('<') {
            let start = at + offset;
            if bytes[start..].starts_with(b"<!--") {
                at = html[start + 4..]
                    .find("-->")
                    .map_or(html.len(), |end| start + 4 + end + 3);
                continue;
            }
            let closing = bytes.get(start + 1) == Some(&b'/');
            let name_start = start + 1 + usize::from(closing);
            if !bytes.get(name_start).is_some_and(u8::is_ascii_alphabetic) {
                at = start + 1;
                continue;
            }
            let name_end = name_start + count(&bytes[name_start..], |b| b.is_ascii_alphanumeric());
            let tag = Tag {
                span: start..tag_end(bytes, name_end),
                name: name_start..name_end,
                closing,
            };
            at = tag.span.end;
            if let Some(raw) = RAW_TEXT.iter().find(|raw| !closing && tag.is(html, raw)) {
                at = raw_text_end(html, at, raw);
            }
            return Some(tag);
        }
        None
    })
}

/// Just past the `>` that ends the tag whose attributes start at `from`;
/// a quote starts a value only after `=`.
fn tag_end(bytes: &[u8], from: usize) -> usize {
    let (mut quote, mut after_equals) = (None, false);
    for (index, &byte) in bytes.iter().enumerate().skip(from) {
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None if byte == b'>' => return index + 1,
            None if after_equals && (byte == b'"' || byte == b'\'') => quote = Some(byte),
            None => {}
        }
        if !byte.is_ascii_whitespace() {
            after_equals = byte == b'=';
        }
    }
    bytes.len()
}

/// Where the raw text of `name`, starting at `from`, ends: at its end tag.
fn raw_text_end(html: &str, from: usize, name: &str) -> usize {
    let bytes = html.as_bytes();
    let mut at = from;
    while let Some(offset) = html[at..].find("</") {
        let start = at + offset;
        let name_end = start + 2 + name.len();
        if bytes
            .get(start + 2..name_end)
            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name.as_bytes()))
        {
            return start;
        }
        at = start + 2;
    }
    html.len()
}

/// How many leading bytes match.
fn count(bytes: &[u8], matches: impl Fn(u8) -> bool) -> usize {
    bytes.iter().take_while(|&&byte| matches(byte)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(html: &str) -> Vec<String> {
        tags(html)
            .map(|tag| {
                let slash = if tag.closing { "/" } else { "" };
                format!("{slash}{}", &html[tag.name])
            })
            .collect()
    }

    #[test]
    fn start_and_end_tags_are_found() {
        assert_eq!(
            names("<P>a<br/>b</p><x-y>"),
            ["P", "br", "/p", "x"].map(String::from)
        );
        // Not tags: a lone `<`, a number, a declaration.
        assert_eq!(
            names("a < b <3 <!doctype html><?xml?>"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn comments_scripts_and_quoted_values_hide_tags() {
        assert_eq!(names("<!-- <div class=x> --><p>"), ["p"].map(String::from));
        assert_eq!(names("<!-- unclosed <div>"), Vec::<String>::new());
        assert_eq!(
            names("<script>'<div>'</SCRIPT><style>a{}</style><b>"),
            ["script", "/SCRIPT", "style", "/style", "b"].map(String::from)
        );
        assert_eq!(
            names("<a title=\"x>y\" href='>'><i>"),
            ["a", "i"].map(String::from)
        );
        // A quote that does not start a value is just a character.
        assert_eq!(names("<p don't>x</p>"), ["p", "/p"].map(String::from));
    }

    #[test]
    fn attributes_are_read_as_written() {
        let html = "<div CLASS=\"a b\" id=x hidden style='c: d' data-x = \"y\"/>";
        let tag = tags(html).next().unwrap();
        let attributes: Vec<_> = tag.attributes(html).collect();
        assert_eq!(
            attributes,
            [
                ("CLASS", "a b"),
                ("id", "x"),
                ("hidden", ""),
                ("style", "c: d"),
                ("data-x", "y")
            ]
        );
        let cut = "<div class=\"a";
        let tag = tags(cut).next().unwrap();
        assert_eq!(tag.attributes(cut).collect::<Vec<_>>(), [("class", "a")]);
    }
}
