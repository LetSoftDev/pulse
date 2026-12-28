//! Plain text from HTML mail, for a chat bubble and the search index.
//!
//! Ingest runs on every message that arrives, so it must stay linear in
//! the input by construction: this uses `mail-parser`'s converter, a
//! single pass over the bytes with no tree and no stack of open elements.
//! A tree-building HTML parser takes time in the square of the nesting,
//! which hostile mail can hide from any cheap check, and a tree-to-text
//! converter (`html2text`) writes indentation per level and table cell. The price:
//! lists lose their bullets and indentation, images their alt text.

/// The text of `html`: tags removed, entities decoded, block elements and
/// `<br>` on their own lines, `<script>` and `<style>` dropped. Never
/// longer than the input.
#[must_use]
pub fn html_to_text(html: &str) -> String {
    tidy(&mail_parser::html_to_text(html))
}

/// Trailing spaces off every line, at most one blank line in a row, no
/// blank lines at either end.
fn tidy(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim_end) {
        if line.is_empty() && out.last().is_none_or(|last| last.is_empty()) {
            continue;
        }
        out.push(line);
    }
    while out.last().is_some_and(|last| last.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_becomes_bubble_text() {
        let html = "<html><body><h1>Plan</h1><p>Hi <b>Anna</b>, see <a href=\"https://pulse.example/x\">the doc</a>.</p>\
                    <ul><li>budget</li><li>hiring</li></ul><img src=\"cid:logo\" alt=\"Logo\"></body></html>";
        assert_eq!(
            html_to_text(html),
            "Plan\nHi Anna, see the doc.\nbudget\nhiring"
        );
    }

    #[test]
    fn long_lines_are_not_wrapped_and_scripts_are_dropped() {
        let long = "word ".repeat(400);
        let html = format!("<p>{long}</p><script>alert(1)</script><style>p{{}}</style>");
        let text = html_to_text(&html);
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(!text.contains("alert"));
    }

    /// `mail-parser` before 1.1 dropped the text after such a `<`.
    #[test]
    fn a_less_than_sign_in_the_text_hides_nothing() {
        assert_eq!(html_to_text("<p>I <3 you, Anna</p>"), "I <3 you, Anna");
        assert_eq!(html_to_text("<p>if 1 < 2 then</p>"), "if 1 < 2 then");
    }

    /// What made `html2text` write hundreds of megabytes: deep lists and
    /// quotes, and wide tables. The text is never longer than the HTML.
    #[test]
    fn deep_or_wide_html_gives_short_text() {
        for (open, item) in [
            ("<ul>".repeat(500), "<li>x"),
            ("<blockquote>".repeat(500), "x<br>"),
            ("<table><tr>".to_owned(), "<td>x</td>"),
            (
                "<table><tr><td>".repeat(15),
                "<table><tr><td>a</td><td>b</td></tr></table>",
            ),
        ] {
            let html = open + &item.repeat(100_000 / item.len());
            let text = html_to_text(&html);
            assert!(text.len() <= html.len(), "{item}: {} bytes", text.len());
            assert!(text.contains('x') || text.contains('a'), "{item}");
        }
    }
}
