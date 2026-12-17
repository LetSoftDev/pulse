//! The quote of an HTML-only reply, found in the HTML itself.
//!
//! The text converter keeps no structure, so a reply's quote is found
//! before converting, by the markup that mail programs put around it. One
//! pass over the tags, linear in the input; nothing is parsed. When in
//! doubt, everything stays in the body: a quote left in a bubble is
//! untidy, an answer hidden in a quote is lost.

use crate::html_tags::{Tag, tags};
use crate::html_text::html_to_text;
use crate::quote::{attribution_start, is_forward, starts_outlook_block};

/// Endings of the attribution line above a quote ("On Mon, Anna wrote:"),
/// lower case: English, Russian, German, French and Spanish.
const ATTRIBUTION_ENDINGS: &[&str] = &[
    "wrote:",
    "написал:",
    "написала:",
    "написал(а):",
    "пишет:",
    "schrieb:",
    "a écrit :",
    "a écrit:",
    "escribió:",
];

/// What shows that a place in the HTML starts the quote; each kind of
/// markup needs its own evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Evidence {
    /// A quote marker of Gmail (`class="gmail_quote"`), Thunderbird
    /// (`class="moz-cite-prefix"`) or Apple Mail (`<blockquote
    /// type="cite">`): the quote must end the message.
    QuoteMarker,
    /// Outlook's markers (`id="appendonsend"`, `id="divRplyFwdMsg"`, a
    /// top-border `style`): the text after them must start with Outlook's
    /// header block.
    OutlookMarker,
    /// A plain `<blockquote>`: it must end the message, and an attribution
    /// line must be right above it.
    Blockquote,
}

/// The new text and, if found, the quote, from an HTML body. A forward is
/// never split, nor a message that would be left without new text or
/// with an empty quote; then the whole HTML becomes the text.
pub(crate) fn split_html_quote(html: &str, subject: Option<&str>) -> (String, Option<String>) {
    let whole = || (html_to_text(html), None);
    let Some((start, evidence)) = quote_start(html) else {
        return whole();
    };
    let mut quote = html_to_text(&html[start..]);
    if quote.trim().is_empty()
        || (evidence == Evidence::OutlookMarker && !starts_with_headers(&quote))
    {
        return whole();
    }
    let mut body = html_to_text(&html[..start]);
    let lines: Vec<&str> = body.lines().collect();
    let attribution =
        attribution_start(&lines, lines.len()).filter(|&at| is_attribution(&lines[at..]));
    if let Some(at) = attribution {
        quote = format!("{}\n{quote}", lines[at..].join("\n"));
        body = lines[..at].join("\n").trim_end().to_owned();
    } else if evidence == Evidence::Blockquote {
        return whole();
    }
    if body.is_empty() || is_forward(&body, subject) || is_forward(&quote, None) {
        return whole();
    }
    (body, Some(quote))
}

/// Where the quote would start and what must be checked there: the first
/// quote marker decides; without one, the first `<blockquote>`. A marker
/// or blockquote that is not followed to the end by the quote counts as
/// no quote at all.
fn quote_start(html: &str) -> Option<(usize, Evidence)> {
    let (mut marker, mut first_blockquote, mut after_last_blockquote) = (None, None, None);
    for tag in tags(html) {
        if tag.is(html, "blockquote") {
            if tag.closing {
                after_last_blockquote = Some(tag.span.end);
            } else {
                first_blockquote.get_or_insert(tag.span.start);
            }
        }
        if marker.is_none() && !tag.closing {
            marker = marker_in(html, &tag).map(|evidence| (tag.span.start, evidence));
        }
    }
    let quote_ends_message = |start: usize| {
        after_last_blockquote
            .is_some_and(|after| after > start && html_to_text(&html[after..]).trim().is_empty())
    };
    match marker {
        Some((_, Evidence::OutlookMarker)) => marker,
        Some((start, evidence)) => quote_ends_message(start).then_some((start, evidence)),
        None => first_blockquote
            .filter(|&start| quote_ends_message(start))
            .map(|start| (start, Evidence::Blockquote)),
    }
}

/// The quote marker in the `class`, `id`, `type` or `style` of a start
/// tag, if there is one; markers in other attributes, comments or text
/// do not count.
fn marker_in(html: &str, tag: &Tag) -> Option<Evidence> {
    tag.attributes(html).find_map(|(name, value)| {
        let value = value.to_ascii_lowercase();
        match name.to_ascii_lowercase().as_str() {
            "class" => value
                .split_ascii_whitespace()
                .any(|class| class == "gmail_quote" || class == "moz-cite-prefix")
                .then_some(Evidence::QuoteMarker),
            "type" => (tag.is(html, "blockquote") && value.trim() == "cite")
                .then_some(Evidence::QuoteMarker),
            "id" => (value == "appendonsend" || value == "divrplyfwdmsg")
                .then_some(Evidence::OutlookMarker),
            "style" => {
                let style: String = value.split_ascii_whitespace().collect();
                style
                    .contains("border:none;border-top:solid")
                    .then_some(Evidence::OutlookMarker)
            }
            _ => None,
        }
    })
}

/// Whether the text starts with Outlook's header block ("From: … Sent:
/// … To: …") or its separator line.
fn starts_with_headers(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    lines
        .iter()
        .position(|line| !line.trim().is_empty())
        .is_some_and(|first| starts_outlook_block(&lines, first))
}

/// Whether the last non-blank of `lines` is an attribution line ("On …
/// Anna wrote:"), not any line that ends with a colon.
fn is_attribution(lines: &[&str]) -> bool {
    lines
        .iter()
        .rev()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| {
            let line = line.trim().to_lowercase();
            ATTRIBUTION_ENDINGS
                .iter()
                .any(|ending| line.ends_with(ending))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(html: &str) -> (String, Option<String>) {
        split_html_quote(html, Some("Re: Lunch"))
    }

    #[test]
    fn gmail_quotes_are_split_off_with_their_attribution() {
        let html = "<div dir=\"ltr\">Yes.</div><br><div class=\"gmail_quote\">\
            <div dir=\"ltr\" class=\"gmail_attr\">On Mon, Anna wrote:<br></div>\
            <blockquote class=\"gmail_quote\">Lunch?</blockquote></div>";
        let (body, quote) = split(html);
        assert_eq!(body, "Yes.");
        assert_eq!(quote.as_deref(), Some("On Mon, Anna wrote:\nLunch?"));
    }

    #[test]
    fn apple_and_thunderbird_quotes_are_split_off() {
        let apple = "<div>Yes.</div><div><br><blockquote type=\"cite\">\
            <div>On 16 Dec 2026, at 09:00, Anna wrote:</div><div>Lunch?</div></blockquote></div>";
        let (body, quote) = split(apple);
        assert_eq!(body, "Yes.");
        assert!(quote.is_some_and(|q| q.starts_with("On 16 Dec") && q.ends_with("Lunch?")));
        // The attribution above the quote goes with it.
        let above =
            "<p>Yes.</p><p>On Mon, Anna wrote:</p><BLOCKQUOTE TYPE=\"CITE\">Lunch?</BLOCKQUOTE>";
        assert_eq!(
            split(above),
            ("Yes.".into(), Some("On Mon, Anna wrote:\nLunch?".into()))
        );
        let thunderbird = "<p>Yes.</p><div class=\"moz-cite-prefix\">On Mon, Anna wrote:<br></div>\
            <blockquote type=\"cite\">Lunch?</blockquote>";
        assert_eq!(
            split(thunderbird),
            ("Yes.".into(), Some("On Mon, Anna wrote:\nLunch?".into()))
        );
    }

    #[test]
    fn outlook_header_blocks_are_split_off() {
        let web = "<div>Yes.</div><div id=\"appendonsend\"></div><hr>\
            <div id=\"divRplyFwdMsg\"><b>From:</b> Anna<br><b>Sent:</b> Monday<br><b>To:</b> Ben</div>\
            <div>Lunch?</div>";
        let (body, quote) = split(web);
        assert_eq!(body, "Yes.");
        assert!(quote.is_some_and(|q| q.starts_with("From: Anna") && q.ends_with("Lunch?")));
        let windows = "<p class=MsoNormal>Yes.</p><div style='border:none;border-top:solid #E1E1E1 1.0pt'>\
            <p class=MsoNormal><b>From:</b> Anna<br><b>Sent:</b> Monday<br><b>Subject:</b> Lunch</p></div>\
            <p class=MsoNormal>Lunch?</p>";
        assert_eq!(split(windows).0, "Yes.");
    }

    /// A plain `<blockquote>` is a quote only at the end: with text after
    /// it, it is a reply written between the quoted lines, or a citation.
    #[test]
    fn a_plain_blockquote_counts_only_at_the_end() {
        let trailing = "<p>Yes.</p><p>Anna wrote:</p><blockquote>Lunch?</blockquote><br>";
        assert_eq!(
            split(trailing),
            ("Yes.".into(), Some("Anna wrote:\nLunch?".into()))
        );
        let interleaved =
            "<blockquote>Lunch?</blockquote><p>Yes.</p><blockquote>Where?</blockquote><p>Cafe.</p>";
        assert_eq!(split(interleaved).1, None);
        // `<blockquotes>` is not a blockquote.
        assert_eq!(split("<p>Yes.</p><blockquotes>Lunch?").1, None);
    }

    #[test]
    fn forwards_and_quotes_without_new_text_stay_whole() {
        let forward = "<div>FYI</div><div class=\"gmail_quote\">---------- Forwarded message ---------<br>\
            From: Anna</div>";
        assert_eq!(split(forward).1, None);
        assert_eq!(
            split_html_quote("<div>FYI</div><blockquote>x</blockquote>", Some("Fwd: x")).1,
            None
        );
        let only_quote =
            "<div class=\"gmail_quote\">On Mon, Anna wrote:<blockquote>Lunch?</blockquote></div>";
        assert_eq!(
            split(only_quote),
            ("On Mon, Anna wrote:\nLunch?".into(), None)
        );
    }

    /// Markers in the text are words, not markup.
    #[test]
    fn markers_in_text_do_not_count() {
        assert_eq!(split("<p>Set type=\"cite\" and gmail_quote.</p>").1, None);
    }

    /// Replies written between the quoted lines keep everything in the
    /// body: splitting would hide the answers.
    #[test]
    fn inline_replies_stay_whole() {
        let gmail = "<div dir=ltr>Answers inline.</div><br><div class=\"gmail_quote\">\
            <div class=\"gmail_attr\">On Mon, Anna wrote:</div><blockquote class=\"gmail_quote\">Budget?</blockquote>\
            <div>Approved, 10k.</div><blockquote class=\"gmail_quote\">Hiring?</blockquote><div>Two people in March.</div></div>";
        assert_eq!(split(gmail).1, None);
        let apple = "<div>See below.</div><blockquote type=\"cite\">Budget?</blockquote><div>Approved, 10k.</div>\
            <blockquote type=\"cite\">Hiring?</blockquote><div>Two people in March.</div>";
        assert_eq!(split(apple).1, None);
    }

    /// A `<blockquote>` without an attribution above it is layout or a
    /// citation, not a reply's quote.
    #[test]
    fn blockquotes_without_an_attribution_stay() {
        let layout = "<h1>Weekly news</h1><blockquote><p>Story one: a long article.</p><p>Story two: another.</p></blockquote>";
        assert_eq!(split(layout).1, None);
        let testimonial = "<p>We launched the new plan.</p><p>What customers say:</p><blockquote>Great product!</blockquote>";
        assert_eq!(split(testimonial).1, None);
        let indent = "<div dir=ltr>Hi Anna, the new address is:<blockquote style=\"margin:0 0 0 40px;border:none;padding:0px\">\
            <div>Main street 1</div><div>Office 42</div></blockquote></div>";
        assert_eq!(split(indent).1, None);
    }

    /// Outlook's markers count only before a header block.
    #[test]
    fn a_top_border_without_headers_is_layout() {
        let word = "<p class=MsoNormal>Report below.</p><div style='border:none;border-top:solid windowtext 1.0pt;padding:1.0pt 0in 0in 0in'>\
            <p class=MsoNormal>Q4 results: revenue up 12%.</p></div><p class=MsoNormal>Details follow.</p>";
        assert_eq!(split(word).1, None);
    }

    /// Markers count only in `class`, `id`, `type` and `style` values.
    #[test]
    fn markers_in_links_and_comments_do_not_count() {
        let link = "<p>Read <a href=\"https://docs.example/gmail_quote-guide\">this</a> please.</p><p>And the rest of the message.</p>";
        assert_eq!(split(link).1, None);
        let comment = "<p>Hello.</p><!-- appendonsend --><p>The real content.</p>";
        assert_eq!(split(comment).1, None);
        let fake = "<p>Hello.</p><!-- <div class=\"gmail_quote\"> --><p>The real content.</p>";
        assert_eq!(split(fake).1, None);
    }

    #[test]
    fn an_empty_quote_is_none() {
        assert_eq!(
            split("<p>Hi</p><p>Anna wrote:</p><blockquote>"),
            ("Hi\nAnna wrote:".into(), None)
        );
        assert_eq!(split("<p>Hi</p><div class=\"gmail_quote\"></div>").1, None);
    }
}
