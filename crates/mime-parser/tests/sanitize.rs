//! Cleaning HTML for "Show original" (ADR 0014): what may stay in the
//! sandboxed frame, and what must not.
//!
//! The output is read back with `html5ever`'s tokenizer, the way the
//! frame reads it: the cleaned HTML has no raw-text element (no
//! `script`, `style`, `title`, …), so every tag the tokenizer sees is a
//! tag the browser makes.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use pulse_core::CoreError;
use pulse_core::model::RemoteImages::{Allowed, Blocked};
use pulse_core::model::{CleanHtml, EmbeddedImages, RemoteImages};
use pulse_core::ports::MimeCodec;
use pulse_mime::{MailCodec, clean_html};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn clean(html: &str, images: RemoteImages) -> CleanHtml {
    clean_html(html, images, EmbeddedImages::default()).unwrap()
}

/// A start tag of the cleaned HTML: its name and attributes.
#[derive(Debug)]
struct StartTag {
    name: String,
    attrs: Vec<(String, String)>,
}

impl StartTag {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Default)]
struct Collect(RefCell<Vec<StartTag>>);

impl TokenSink for Collect {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        if let Token::TagToken(tag) = token
            && tag.kind == TagKind::StartTag
        {
            self.0.borrow_mut().push(StartTag {
                name: tag.name.to_string(),
                attrs: tag
                    .attrs
                    .iter()
                    .map(|a| (a.name.local.to_string(), a.value.to_string()))
                    .collect(),
            });
        }
        TokenSinkResult::Continue
    }
}

/// The start tags of `html`, as the frame's parser reads them.
fn start_tags(html: &str) -> Vec<StartTag> {
    let tokenizer = Tokenizer::new(Collect::default(), TokenizerOpts::default());
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from_slice(html));
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    tokenizer.sink.0.take()
}

/// Every `href`, `src` and `background` value of `html`.
fn urls(html: &str) -> Vec<String> {
    start_tags(html)
        .into_iter()
        .flat_map(|tag| tag.attrs)
        .filter(|(name, _)| matches!(name.as_str(), "href" | "src" | "background"))
        .map(|(_, value)| value)
        .collect()
}

#[test]
fn scripts_and_handlers_are_removed() {
    let html = fixture("hostile_scripts.html");
    for images in [Blocked, Allowed] {
        let clean = clean(&html, images);
        let tags = start_tags(clean.html());
        let forbidden = [
            "script", "svg", "math", "iframe", "object", "embed", "form", "input", "button",
            "meta", "base", "link", "style", "noscript", "video", "source", "animate", "title",
        ];
        for tag in &tags {
            assert!(!forbidden.contains(&tag.name.as_str()), "{tag:?}");
            for (name, value) in &tag.attrs {
                assert!(!name.starts_with("on"), "{tag:?}");
                assert!(
                    !matches!(name.as_str(), "srcdoc" | "action" | "formaction" | "poster"),
                    "{tag:?}"
                );
                assert!(
                    !value.to_ascii_lowercase().contains("javascript"),
                    "{tag:?}"
                );
            }
        }
        // The frame's text is what the sender wrote, not script source.
        assert!(!clean.html().contains("alert(1)</"), "{}", clean.html());
        assert!(clean.html().contains("Hello <b>Anna</b>"));
        assert!(clean.html().contains("<p style=\"color:red\">styled</p>"));
    }
}

#[test]
fn remote_images_are_removed_unless_allowed() {
    let html = "<img src=\"https://img.example/a.png\" alt=\"Logo\">\
                <img src=\"http://img.example/b.png\">\
                <table background=\"https://img.example/c.png\"><tr>\
                <td background=\"https://img.example/d.png\">x</td></tr></table>";

    let blocked = clean(html, Blocked);
    assert_eq!(urls(blocked.html()), Vec::<String>::new());
    assert_eq!(blocked.remote_images_removed(), 4);
    assert!(blocked.html().contains("<img alt=\"Logo\">"));

    let allowed = clean(html, Allowed);
    assert_eq!(
        urls(allowed.html()),
        [
            "https://img.example/a.png",
            "http://img.example/b.png",
            "https://img.example/c.png",
            "https://img.example/d.png"
        ]
    );
    assert_eq!(allowed.remote_images_removed(), 0);
}

/// No CSS property that can load anything stays, whatever the image
/// choice: the sanitizer, the sandbox and the frame's CSP each stop
/// remote content on their own.
#[test]
fn css_url_properties_are_removed() {
    let style = "color:red;background:url(https://t.example/a);\
                 background-image:url(https://t.example/b);\
                 BACKGROUND-IMAGE:url(https://t.example/c);\
                 back\\ground:url(https://t.example/d);\
                 list-style-image:url(https://t.example/e);\
                 content:url(https://t.example/f);\
                 cursor:url(https://t.example/g),auto;\
                 border-image:url(https://t.example/h) 30;\
                 border-image-source:url(https://t.example/i);\
                 --x:url(https://t.example/j);\
                 font-size:12px;background-color:#fff;padding:4px";
    let html = format!("<div style=\"{style}\">x</div>");
    for images in [Blocked, Allowed] {
        let clean = clean(&html, images);
        assert_eq!(
            clean.html(),
            "<div style=\"color:red;font-size:12px;background-color:#fff;padding:4px\">x</div>"
        );
        assert_eq!(clean.remote_images_removed(), 0);
    }
}

/// On paper the mail stands under Pulse's own lines about its sender, in one
/// document: no style may lay it over them.
#[test]
fn css_that_lays_a_box_over_others_is_removed() {
    let html = "<div style=\"position:absolute;top:0;inset:0;z-index:9;transform:none;\
                translate:0 -9px;opacity:.9;filter:none;isolation:isolate;float:left;\
                will-change:transform;mix-blend-mode:normal;color:red\">x</div>";
    let clean = clean(html, Blocked);
    assert_eq!(clean.html(), "<div style=\"color:red\">x</div>");
}

#[test]
fn only_safe_link_schemes_stay() {
    let clean = clean(&fixture("hostile_links.html"), Allowed);
    let links: Vec<_> = start_tags(clean.html())
        .into_iter()
        .filter(|tag| tag.name == "a")
        .collect();
    assert_eq!(links.len(), 10);
    let hrefs: Vec<_> = links.iter().filter_map(|a| a.attr("href")).collect();
    assert_eq!(
        hrefs,
        ["https://news.example/a", "mailto:anna@pulse.example"]
    );
    for link in &links {
        assert_eq!(link.attr("rel"), Some("noopener noreferrer"), "{link:?}");
    }
    assert!(clean.html().contains("<blockquote>quote</blockquote>"));
}

/// Until they are fetched, the message's own pictures are left out and
/// counted apart from remote ones.
#[test]
fn embedded_images_not_given_are_counted() {
    let html = "<img src=\"cid:logo@news.example\" alt=\"Logo\">\
                <table><tr><td background=\"cid:back@news.example\">x</table>";
    for images in [Blocked, Allowed] {
        let clean = clean(html, images);
        assert_eq!(urls(clean.html()), Vec::<String>::new(), "{images:?}");
        assert_eq!(clean.remote_images_removed(), 0, "{images:?}");
        assert_eq!(clean.embedded_images_missing(), 2, "{images:?}");
    }
}

/// `cid:` is for images only: nothing else may use the scheme.
#[test]
fn cid_links_are_removed() {
    let html = "<a href=\"cid:logo@news.example\">x</a>\
                <blockquote cite=\"cid:logo@news.example\">y</blockquote>";
    let clean = clean(html, Allowed);
    assert_eq!(urls(clean.html()), Vec::<String>::new());
    assert_eq!(clean.embedded_images_missing(), 0);
}

#[test]
fn obfuscated_schemes_are_caught() {
    let hrefs = [
        "java\tscript:alert(1)",
        "java\nscript:alert(1)",
        "&#106;avascript:alert(1)",
        "&#x6A;avascript:alert(1)",
        "JAVASCRIPT:alert(1)",
        " \u{1}javascript:alert(1)",
        "javascript&colon;alert(1)",
        "vbscript\t:msgbox(1)",
        "\u{0}javascript:alert(1)",
    ];
    for href in hrefs {
        let html =
            format!("<a href=\"{href}\">x</a><img src=\"{href}\"><td background=\"{href}\">");
        for images in [Blocked, Allowed] {
            let clean = clean(&html, images);
            assert_eq!(urls(clean.html()), Vec::<String>::new(), "{href:?}");
        }
    }
}

/// RUSTSEC-2026-0716: `ammonia` 4.2.6 lets a script link through on
/// `<set>` inside `<math>` when a policy allows both. Pulse's does not.
#[test]
fn a_script_link_on_a_foreign_set_tag_is_removed() {
    for (open, close) in [("<math>", "</math>"), ("<svg>", "</svg>"), ("", "")] {
        let html = format!("{open}<set href=\"javascript:alert(1)\"><mi>x</mi></set>{close}");
        for images in [Blocked, Allowed] {
            let clean = clean(&html, images);
            assert!(!clean.html().contains('<'), "{html}: {}", clean.html());
        }
    }
}

#[test]
fn title_and_style_text_is_not_shown() {
    let html = "<title>Secret title</title><style>p{color:red}</style><p>Hi</p>";
    assert_eq!(clean(html, Blocked).html(), "<p>Hi</p>");
}

#[tokio::test]
async fn too_complex_html_is_refused() {
    // Formatting elements left open, copied into every block: 43 KiB
    // that would make 4 million elements.
    let open: String = (0..2_000).map(|i| format!("<b id={i}>")).collect();
    let html = format!("<div>{open}</div>{}", "<div>x</div>".repeat(2_000));
    let codec: &dyn MimeCodec = &MailCodec;
    let refused = codec
        .clean_html(html, Blocked, EmbeddedImages::default())
        .await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn the_port_cleans_html() {
    let codec: &dyn MimeCodec = &MailCodec;
    let clean = codec
        .clean_html(
            "<p onclick=\"x()\">Hi</p>".into(),
            Blocked,
            EmbeddedImages::default(),
        )
        .await
        .unwrap();
    assert_eq!(clean.html(), "<p>Hi</p>");
}

#[test]
fn ordinary_newsletter_keeps_its_layout() {
    let html = fixture("newsletter.html");
    let clean = clean(&html, Blocked);
    let shown = clean.html();
    for kept in [
        "<table width=\"600\" align=\"center\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\">",
        "<td style=\"padding:8px\">",
        "<td align=\"right\">",
        "<td colspan=\"2\" style=\"padding:8px;font-size:12px;color:#777777\">",
        "<h1>This week in Pulse</h1>",
        "<font color=\"#333333\" size=\"2\">",
        "<a href=\"https://news.example/notes?a=1&amp;b=2\" rel=\"noopener noreferrer\">",
        "<a href=\"mailto:leave@news.example\" rel=\"noopener noreferrer\">",
        "caf\u{e9} finds cafe",
        "<li>Search inside a chat",
    ] {
        assert!(shown.contains(kept), "{kept} missing from {shown}");
    }
    assert!(!shown.contains("font-family"), "the <style> text stayed");
    assert!(!shown.contains("[if mso]"), "a comment stayed");
    let images: Vec<_> = start_tags(shown)
        .into_iter()
        .filter(|tag| tag.name == "img")
        .collect();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].attr("src"), None);
    assert_eq!(images[0].attr("alt"), Some("Pulse Weekly"));
    assert_eq!(images[0].attr("width"), Some("120"));
    assert_eq!(clean.remote_images_removed(), 1);

    let allowed = clean_html(&html, Allowed, EmbeddedImages::default()).unwrap();
    assert_eq!(urls(allowed.html())[0], "https://news.example/logo.png");
}

/// Loading the images is a wish to see them, not to be seen.
#[test]
fn tracking_pictures_never_load() {
    let html = "<p>Hi<img src=\"https://img.example/photo.png\" width=600>\
                <img src=\"https://t.example/open?id=7\" width=1 height=1>\
                <img src=\"https://t.example/seen\" style=\"display:none\"></p>";
    let blocked = clean(html, Blocked);
    assert_eq!(urls(blocked.html()), Vec::<String>::new());
    assert_eq!(
        (blocked.remote_images_removed(), blocked.trackers_removed()),
        (1, 2)
    );
    let allowed = clean(html, Allowed);
    assert_eq!(urls(allowed.html()), ["https://img.example/photo.png"]);
    assert_eq!(
        (allowed.remote_images_removed(), allowed.trackers_removed()),
        (0, 2)
    );
}
